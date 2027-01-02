// SPDX-License-Identifier: CC0-1.0

//! The ORGANIZATIONAL REPORTS of the agent plane: the asynchronously materialised
//! snapshot `CreateAgentOrganizationalReport` records, and the artifact
//! `GetAgentOrganizationalReportData` hands out a download location for.
//!
//! A report is "an asynchronously-materialized, point-in-time snapshot of recommendations
//! across all Agent Profiles within the caller's AWS Organization. You can optionally
//! narrow the scope with filters" (`smithy_query(query="doc",
//! shape="CreateAgentOrganizationalReport")`), so the three halves of one live here:
//!
//! * WHAT it holds ([`OrganizationalReportRecord::rows`]): the recommendations this
//!   emulator's store held when the report was created, narrowed by the filters the create
//!   carried. The rows are captured at that instant and never recomputed, which is what
//!   makes the artifact a POINT-IN-TIME snapshot: a recommendation created, moved or
//!   deleted afterwards does not change a report already taken.
//! * WHEN it is ready ([`OrganizationalReportRecord::state`]): the state "advances through
//!   the asynchronous pipeline" (`smithy_query(query="doc",
//!   shape="OrganizationalReportState")`) — `DISCOVERING`, `SNAPSHOTTING`, `AGGREGATING`,
//!   `COMPRESSING`, then `COMPLETED`. Every transition is owed by the CLOCK and derived
//!   from the one instant the create recorded, so nothing sleeps for it and no read has to
//!   write.
//! * HOW LONG it is held ([`OrganizationalReportRecord::expires_at`]): "Reports are
//!   retained for 90 days from creation, after which they are automatically deleted"
//!   (the create's own doc), so a report past that span is gone from every read — the
//!   deletion the clock already made due, materialised by the next caller that looks
//!   ([`ComAmazonawsWellarchitectedWellarchitectedapiservicelambdaState::purge_expired_organizational_reports`]).
//!
//! WHERE the artifact is downloaded from, and the bytes a fetch of that address answers,
//! are in [`super::organizational_report_artifact`].

use super::*;

use crate::ops::types::{OrganizationalReportFilters, TimeWindow};

/// `OrganizationalReportState$DISCOVERING`: "expanding the caller-supplied scope into the
/// full list of in-scope accounts and profiles" — the state a report is created in.
pub const ORGANIZATIONAL_REPORT_DISCOVERING: &str = "DISCOVERING";

/// `OrganizationalReportState$SNAPSHOTTING`: "materializing per-account profile and
/// recommendation snapshots".
pub const ORGANIZATIONAL_REPORT_SNAPSHOTTING: &str = "SNAPSHOTTING";

/// `OrganizationalReportState$AGGREGATING`: "merging snapshots into the final artifact".
pub const ORGANIZATIONAL_REPORT_AGGREGATING: &str = "AGGREGATING";

/// `OrganizationalReportState$COMPRESSING`: "writing the final CSV, JSON, or Parquet
/// artifacts to Amazon S3".
pub const ORGANIZATIONAL_REPORT_COMPRESSING: &str = "COMPRESSING";

/// `OrganizationalReportState$COMPLETED`: "the report is ready to download" — the terminal
/// state every report this emulator records reaches.
///
/// The enum's other two members describe a report this emulator never records: `FAILED`
/// ("terminal failure"), because a create it cannot serve is refused instead of recorded,
/// and `DELETING` ("the report is being removed"), because a delete takes the report out of
/// the store rather than leaving it in that state.
pub const ORGANIZATIONAL_REPORT_COMPLETED: &str = "COMPLETED";

/// The pipeline a report walks before it is ready, in the order the model documents it.
/// One entry per state the report is observably IN; `COMPLETED` is what follows the last of
/// them.
pub const ORGANIZATIONAL_REPORT_PIPELINE: &[&str] = &[
    ORGANIZATIONAL_REPORT_DISCOVERING,
    ORGANIZATIONAL_REPORT_SNAPSHOTTING,
    ORGANIZATIONAL_REPORT_AGGREGATING,
    ORGANIZATIONAL_REPORT_COMPRESSING,
];

/// How long after the create a report is READY — the span it spends walking the pipeline
/// above before it reaches [`ORGANIZATIONAL_REPORT_COMPLETED`].
///
/// AWS publishes no duration for the materialisation, so this is this emulator's own span:
/// non-zero on purpose, so a caller asking for the data straight after the create still
/// observes a report that is not ready yet, and short enough not to hold a workflow up.
/// Nothing sleeps for it — [`OrganizationalReportRecord::state`] compares the stored
/// instant with the clock on every read.
pub const ORGANIZATIONAL_REPORT_MATERIALISATION: Duration = Duration::from_secs(3);

/// How long a report is held before the service deletes it: "Reports are retained for 90
/// days from creation, after which they are automatically deleted"
/// (`smithy_query(query="doc", shape="CreateAgentOrganizationalReport")`) — a DOCUMENTED
/// duration, so it keeps its value.
pub const ORGANIZATIONAL_REPORT_RETENTION: Duration = Duration::from_secs(90 * 24 * 60 * 60);

/// `ResourceNotFoundException$ResourceType` / `ConflictException$ResourceType` for an
/// Organizational Report. `ExceptionResourceType` is a free-form string, so it names the
/// kind of resource that was missing: a report.
pub const ORGANIZATIONAL_REPORT_RESOURCE_TYPE: &str = "REPORT";

/// The most Organizational Reports this emulator holds for its one account and Region.
///
/// `CreateAgentOrganizationalReport` models `ServiceQuotaExceededException` (HTTP 402,
/// "The user has reached their resource quota") for the metered case, and the real quota is
/// adjustable through Service Quotas, so this is this emulator's own ceiling for the reason
/// [`MAX_WORKLOADS_PER_ACCOUNT_REGION`] gives — and it is what bounds the report map, each
/// of whose records carries a snapshot of the store.
pub const MAX_ORGANIZATIONAL_REPORTS: usize = 100;

/// The most rows one report's snapshot holds.
///
/// A report covers "recommendations across all Agent Profiles" and the store holds a
/// recommendation per pillar of every generation of every agent profile, so without a bound
/// here one request could make a report CARRY that whole product — and
/// [`MAX_ORGANIZATIONAL_REPORTS`] of them could hold it over again. The ceiling is this
/// emulator's own (AWS publishes none): it bounds what one snapshot copies out of the store,
/// so no sequence of requests can grow this service's memory by more than the reports
/// ceiling times this one.
pub const MAX_ORGANIZATIONAL_REPORT_ROWS: usize = 5_000;

/// The modelled input member a `format` finding names
/// (`GetAgentOrganizationalReportDataRequest$format`,
/// `SendAgentOrganizationalReportDataToS3Request$format`), as
/// `ValidationExceptionField$Name` reports it.
pub const ORGANIZATIONAL_REPORT_FORMAT_MEMBER: &str = "format";

/// [`resource_not_found`] for a `reportId` that names no Organizational Report this store
/// holds — one this account never created in this Region, one a delete removed, and one
/// whose retention the clock has run out, which are the same absence to a caller.
///
/// Shared by every operation that resolves a report, so they cannot word it differently.
pub fn organizational_report_not_found(report_id: &str) -> ResourceNotFoundException {
    resource_not_found(
        ORGANIZATIONAL_REPORT_RESOURCE_TYPE,
        report_id.to_string(),
        &format!("Organizational Report with ID {report_id}"),
    )
}

/// One row of a report's artifact: one recommendation of one agent profile, as the
/// snapshot captured it.
///
/// The columns are the members `AgentRecommendationSummary` publishes for a recommendation
/// (`smithy_query(query="shape", shape="AgentRecommendationSummary")`) that identify it and
/// place it in the organization, so a row of the artifact reports nothing a read of that
/// recommendation does not also report. Every value is copied from the stored
/// recommendation at snapshot time, which is what makes the artifact readable after the
/// recommendation itself has moved on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrganizationalReportRow {
    /// The `RecommendationArn` that names the recommendation.
    pub recommendation_arn: String,
    /// The `AgentProfileArn` of the profile it belongs to.
    pub profile_arn: String,
    /// The account that profile belongs to, read off its ARN — what the create's
    /// `filters.accountIds` narrows the snapshot by.
    pub account_id: String,
    /// The generation that produced the recommendation.
    pub generation_id: String,
    /// Its `Pillar`.
    pub pillar: String,
    /// Its `RecommendationType`.
    pub recommendation_type: String,
    /// Its `RecommendationStatus`.
    pub status: String,
    /// Its `Priority`.
    pub priority: String,
    /// Its title, as the finding publishes it.
    pub title: String,
    /// When it came into being.
    pub created_at: SystemTime,
    /// When it was last moved, or nothing while nothing has moved it.
    pub last_modified_at: Option<SystemTime>,
}

/// One stored Organizational Report: the asynchronous snapshot
/// `CreateAgentOrganizationalReport` records, `GetAgentOrganizationalReportData` hands out
/// the artifact of, and the clock deletes once its retention is up.
///
/// The record holds what the SERVICE owns — the id it minted, the instant it recorded the
/// create at and the rows it captured then — plus what the request carried (the label and
/// the filters the snapshot was taken under). The lifecycle `state` is DERIVED from the
/// stored instant rather than held beside it, so it cannot drift from the clock and no read
/// has to write.
#[derive(Debug, Clone)]
pub struct OrganizationalReportRecord {
    /// The minted `UUID` this report is named by, everywhere.
    pub report_id: String,
    /// `label` — "Optional human-readable label supplied by the caller at creation time",
    /// absent when the create supplied none.
    pub label: Option<String>,
    /// `filters` — "Filters captured when the report was created. Absent when no filters
    /// were supplied (meaning the report covered the whole organization)". Held as sent,
    /// because they are what the snapshot was taken under.
    pub filters: Option<OrganizationalReportFilters>,
    /// When the create was recorded: the instant every transition of this report is owed
    /// from, and the instant its retention runs from.
    pub created_at: SystemTime,
    /// The snapshot itself — see the module docs.
    pub rows: Vec<OrganizationalReportRow>,
    /// The fingerprint of the request that created it, so a repeat of that request —
    /// `CreateAgentOrganizationalReport` is "idempotent on the caller-supplied clientToken"
    /// — can be told from a different request reusing the token.
    pub fingerprint: String,
}

impl OrganizationalReportRecord {
    /// The `OrganizationalReportState` this report is in as of `now`: one pipeline state
    /// per equal share of [`ORGANIZATIONAL_REPORT_MATERIALISATION`], then the terminal
    /// `COMPLETED`.
    pub fn state(&self, now: SystemTime) -> &'static str {
        let elapsed = now
            .duration_since(self.created_at)
            .unwrap_or_default()
            .as_nanos();
        let span = ORGANIZATIONAL_REPORT_MATERIALISATION.as_nanos();
        let stages = ORGANIZATIONAL_REPORT_PIPELINE.len() as u128;
        // The share of the span that has elapsed, counted in stages: a report whose whole
        // span has passed is past the last stage, which is what `COMPLETED` is.
        let reached = elapsed
            .saturating_mul(stages)
            .checked_div(span)
            .unwrap_or(stages);
        match usize::try_from(reached)
            .ok()
            .and_then(|reached| ORGANIZATIONAL_REPORT_PIPELINE.get(reached))
        {
            Some(state) => state,
            None => ORGANIZATIONAL_REPORT_COMPLETED,
        }
    }

    /// Whether the report is "ready to download" as of `now` — the one state whose artifact
    /// there is anything to hand out.
    pub fn is_ready(&self, now: SystemTime) -> bool {
        self.state(now) == ORGANIZATIONAL_REPORT_COMPLETED
    }

    /// When the service deletes this report: [`ORGANIZATIONAL_REPORT_RETENTION`] after it
    /// was created.
    pub fn expires_at(&self) -> SystemTime {
        self.created_at + ORGANIZATIONAL_REPORT_RETENTION
    }

    /// Whether the clock has already deleted it as of `now`.
    pub fn has_expired(&self, now: SystemTime) -> bool {
        now >= self.expires_at()
    }
}

impl ComAmazonawsWellarchitectedWellarchitectedapiservicelambdaState {
    /// A fresh report id, in the five dashed groups the modelled `UUID` pattern requires
    /// (`^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`), and unused by any
    /// report this store holds.
    pub fn mint_organizational_report_id(&mut self) -> String {
        loop {
            let id = self.next_uuid();
            if !self.organizational_reports.contains_key(&id) {
                return id;
            }
        }
    }

    /// The report `report_id` names, if this store still holds one.
    ///
    /// Whether the clock has already deleted it is NOT decided here: a caller resolves a
    /// report after [`Self::purge_expired_organizational_reports`] has run, so a report past
    /// its retention is gone from the store rather than hidden by each read.
    pub fn organizational_report(&self, report_id: &str) -> Option<&OrganizationalReportRecord> {
        self.organizational_reports.get(report_id)
    }

    /// Drop every report whose retention the clock has already run out, as of `now`, with
    /// the create tokens that resolved to it — so a token outliving its report cannot serve
    /// a replay naming a report nothing holds.
    ///
    /// The deletion is owed by the CLOCK ("Reports are retained for 90 days from creation,
    /// after which they are automatically deleted"), and nothing in this emulator runs
    /// between requests, so it is materialised by the next operation that looks at the
    /// reports: the write a reporting operation is allowed to make, because it was due at
    /// that instant whether or not anybody called.
    pub fn purge_expired_organizational_reports(&mut self, now: SystemTime) {
        let expired: Vec<String> = self
            .organizational_reports
            .iter()
            .filter(|(_, record)| record.has_expired(now))
            .map(|(report_id, _)| report_id.clone())
            .collect();
        for report_id in expired {
            self.organizational_reports.remove(&report_id);
            self.create_agent_organizational_report_tokens
                .retain(|token| token.report_id != report_id);
        }
    }

    /// The rows a report created at `now` captures: every recommendation this store holds
    /// that the create's `filters` select, oldest first and then in ARN order.
    ///
    /// A recommendation belongs to the agent profile that generated it, and a profile to
    /// the account its ARN names, so the organizational narrowing (`accountIds`,
    /// `organizationalUnitIds`) is applied to the PROFILE and the per-recommendation
    /// narrowing (`pillars`, `recommendationTypes`, `statuses`, `priorities`, the two time
    /// windows) to the recommendation itself.
    ///
    /// Reads only: the recommendations the clock has made due are materialised by the
    /// caller before this runs, so the snapshot sees exactly what a read of those
    /// recommendations would report at the same instant.
    pub fn organizational_report_rows(
        &self,
        filters: Option<&OrganizationalReportFilters>,
    ) -> Vec<OrganizationalReportRow> {
        let mut rows: Vec<OrganizationalReportRow> = self
            .agent_recommendations
            .iter()
            .filter(|(profile_arn, _)| self.profile_in_report_scope(profile_arn, filters))
            .flat_map(|(profile_arn, recommendations)| {
                recommendations
                    .values()
                    .map(move |record| (profile_arn, record))
            })
            .filter(|(_, record)| recommendation_in_report_scope(record, filters))
            .map(|(profile_arn, record)| OrganizationalReportRow {
                recommendation_arn: record.arn.clone(),
                profile_arn: record.profile_arn.clone(),
                account_id: arn_account(profile_arn).to_string(),
                generation_id: record.generation_id.clone(),
                pillar: record.content.pillar.to_string(),
                recommendation_type: record.recommendation_type.clone(),
                status: record.status.clone(),
                priority: record.content.priority.to_string(),
                title: record.content.title.to_string(),
                created_at: record.created_at,
                last_modified_at: record.last_modified_at,
            })
            .collect();
        // One stable order for every artifact, so two reports over the same snapshot are
        // byte for byte one document: when the finding came into being, then the ARN that
        // names it, which is unique.
        rows.sort_by(|left, right| {
            left.created_at
                .cmp(&right.created_at)
                .then_with(|| left.recommendation_arn.cmp(&right.recommendation_arn))
        });
        // What one snapshot may copy out of the store is bounded
        // ([`MAX_ORGANIZATIONAL_REPORT_ROWS`]); the order above is what decides which rows a
        // report at that ceiling holds, so it holds the oldest findings rather than an
        // arbitrary selection.
        rows.truncate(MAX_ORGANIZATIONAL_REPORT_ROWS);
        rows
    }

    /// Whether the agent profile `profile_arn` is inside the ORGANIZATIONAL scope `filters`
    /// narrow a report to: the account it belongs to, and the organizational units its own
    /// monitoring boundary names.
    ///
    /// A filter member that is absent, or that names nothing, narrows nothing — every list
    /// of `OrganizationalReportFilters` is modelled optional and its emptiness says "no
    /// narrowing on this member" rather than "nothing is in scope".
    fn profile_in_report_scope(
        &self,
        profile_arn: &str,
        filters: Option<&OrganizationalReportFilters>,
    ) -> bool {
        let Some(filters) = filters else {
            return true;
        };
        if let Some(account_ids) = selecting(filters.account_ids.as_deref()) {
            if !account_ids.iter().any(|account| account == arn_account(profile_arn)) {
                return false;
            }
        }
        if let Some(unit_ids) = selecting(filters.organizational_unit_ids.as_deref()) {
            let covered = self
                .agent_profiles
                .get(profile_arn)
                .and_then(|profile| profile.organizational_aggregation_configuration.as_ref())
                .and_then(|boundary| boundary.organizational_units.as_ref())
                .is_some_and(|units| {
                    units
                        .iter()
                        .any(|unit| unit_ids.contains(&unit.organizational_unit_id))
                });
            if !covered {
                return false;
            }
        }
        true
    }
}

/// Whether the recommendation `record` is inside the per-recommendation scope `filters`
/// narrow a report to, as [`ComAmazonawsWellarchitectedWellarchitectedapiservicelambdaState::profile_in_report_scope`]
/// decides the organizational half of it.
fn recommendation_in_report_scope(
    record: &AgentRecommendationRecord,
    filters: Option<&OrganizationalReportFilters>,
) -> bool {
    let Some(filters) = filters else {
        return true;
    };
    let selected = [
        (filters.pillars.as_deref(), record.content.pillar),
        (
            filters.recommendation_types.as_deref(),
            record.recommendation_type.as_str(),
        ),
        (filters.statuses.as_deref(), record.status.as_str()),
        (filters.priorities.as_deref(), record.content.priority),
    ]
    .into_iter()
    .all(|(named, value)| match selecting(named) {
        Some(named) => named.iter().any(|named| named == value),
        None => true,
    });
    if !selected {
        return false;
    }
    // "createdAtRange" selects on when the recommendation came into being; "updatedAtRange"
    // on when it was last moved, which for one nothing has moved is when it came into being
    // — that is the last thing that happened to it.
    within_window(record.created_at, filters.created_at_range.as_ref())
        && within_window(
            record.last_modified_at.unwrap_or(record.created_at),
            filters.updated_at_range.as_ref(),
        )
}

/// The values a filter member NARROWS by, or `None` when it narrows nothing: a member the
/// request left out, and one that names nothing, each select every row.
fn selecting(named: Option<&[String]>) -> Option<&[String]> {
    named.filter(|named| !named.is_empty())
}

/// Whether `instant` falls inside the `TimeWindow` a filter names, both bounds INCLUSIVE and
/// each of them optional: a window that names neither bound narrows nothing.
fn within_window(instant: SystemTime, window: Option<&TimeWindow>) -> bool {
    let Some(window) = window else {
        return true;
    };
    let after = window
        .from
        .as_ref()
        .is_none_or(|from| instant >= window_instant(from));
    let before = window
        .to
        .as_ref()
        .is_none_or(|to| instant <= window_instant(to));
    after && before
}

/// The instant a `TimeWindow` bound names, read TOTALLY: `Timestamp` carries whatever
/// seconds a caller sent, and neither end of that range may decide what the store does.
///
/// A bound before the epoch is read as the epoch — this service records no instant before it,
/// so such a bound excludes nothing as a lower bound and everything as an upper one, which is
/// what it says — and a bound past the furthest instant this clock can name saturates at that
/// instant, which says the same thing at the other end. The arithmetic is CHECKED, so a bound
/// no instant can be built from answers a bound rather than unwinding the request.
fn window_instant(bound: &::aws_smithy_types::DateTime) -> SystemTime {
    let secs = u64::try_from(bound.secs()).unwrap_or_default();
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(secs))
        .and_then(|instant| {
            instant.checked_add(Duration::from_nanos(u64::from(bound.subsec_nanos())))
        })
        .unwrap_or_else(furthest_instant)
}

/// How far from the epoch a bound of this service saturates at: far past any instant this
/// emulator records, so a bound beyond it selects every stored row as an upper bound and none
/// as a lower one — and near enough the middle of the range that adding a span to the instant
/// it names cannot overflow either.
const FURTHEST_SECONDS_FROM_EPOCH: u64 = u64::MAX / 4;

/// The instant [`FURTHEST_SECONDS_FROM_EPOCH`] names, or the epoch where this platform's
/// clock cannot name it at all — which is still an instant, so the reading stays total.
fn furthest_instant() -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(FURTHEST_SECONDS_FROM_EPOCH))
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

/// What a `CreateAgentOrganizationalReport` idempotency token resolves to: the report the
/// original request created, plus that request's parameter fingerprint, so a retry carrying
/// the token can be told from a later request that happens to reuse it for other values.
#[derive(Debug, Clone)]
pub struct CreateAgentOrganizationalReportToken {
    pub report_id: String,
    pub fingerprint: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pipeline is walked IN ORDER as the materialisation span elapses, and the state is
    /// a function of the stored instant alone: the same `now` always answers the same state,
    /// the span is never zero — a caller reading straight after the create still sees the
    /// first state — and once the span has passed the report stays `COMPLETED`.
    #[test]
    fn a_report_walks_the_documented_pipeline_as_its_span_elapses() {
        let created_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let record = OrganizationalReportRecord {
            report_id: "0140c998-d495-4e63-8b16-6aedee07c22a".to_string(),
            label: None,
            filters: None,
            created_at,
            rows: Vec::new(),
            fingerprint: String::new(),
        };
        let stage = ORGANIZATIONAL_REPORT_MATERIALISATION / ORGANIZATIONAL_REPORT_PIPELINE.len() as u32;
        for (index, expected) in ORGANIZATIONAL_REPORT_PIPELINE.iter().enumerate() {
            let entered = created_at + stage * index as u32;
            for sampled in [entered, entered + stage / 2] {
                let state = record.state(sampled);
                assert_eq!(
                    state, *expected,
                    "case {index:?} at {sampled:?}: expected {expected:?}, got {state:?}"
                );
                assert!(
                    !record.is_ready(sampled),
                    "case {index:?} at {sampled:?}: a report still in {state:?} is not ready"
                );
            }
        }
        for sampled in [
            created_at + ORGANIZATIONAL_REPORT_MATERIALISATION,
            created_at + ORGANIZATIONAL_REPORT_MATERIALISATION * 10,
            created_at + ORGANIZATIONAL_REPORT_RETENTION,
        ] {
            let state = record.state(sampled);
            assert_eq!(
                state, ORGANIZATIONAL_REPORT_COMPLETED,
                "case {sampled:?}: expected the terminal state, got {state:?}"
            );
            assert!(
                record.is_ready(sampled),
                "case {sampled:?}: a report past its span is ready to download"
            );
        }
        assert_eq!(
            record.expires_at(),
            created_at + ORGANIZATIONAL_REPORT_RETENTION,
            "the retention runs from the create"
        );
        assert!(
            !record.has_expired(created_at + ORGANIZATIONAL_REPORT_RETENTION - stage),
            "a report inside its retention is still held"
        );
        assert!(
            record.has_expired(created_at + ORGANIZATIONAL_REPORT_RETENTION),
            "a report at its retention is gone"
        );
    }

    /// Every state this emulator reports for a report is a value the MODEL publishes, so a
    /// renamed enum value cannot leave it reporting a state no client knows.
    #[test]
    fn the_pipeline_names_only_modelled_states() {
        for state in ORGANIZATIONAL_REPORT_PIPELINE
            .iter()
            .chain([&ORGANIZATIONAL_REPORT_COMPLETED])
        {
            assert!(
                crate::ops::types::ORGANIZATIONAL_REPORT_STATE_VALUES.contains(state),
                "case {state:?}: expected a modelled OrganizationalReportState, got one \
                 outside {:?}",
                crate::ops::types::ORGANIZATIONAL_REPORT_STATE_VALUES
            );
        }
    }

    /// A `TimeWindow` bound is read TOTALLY, whatever seconds the request carried: a bound at
    /// either end of the `Timestamp` range answers an instant rather than unwinding, and the
    /// window it describes still selects what it says — everything at or after a lower bound
    /// the store is past, nothing at or before one it has not reached.
    ///
    /// The rows differ along what the rule generalises over: how far the bound sits from the
    /// epoch, and at which end of the range it falls.
    #[test]
    fn a_time_window_bound_is_read_at_either_end_of_the_timestamp_range() {
        let instant = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let cases: &[(&str, i64, bool, bool)] = &[
            ("the epoch itself", 0, true, false),
            ("a bound the store is past", 1, true, false),
            ("a bound before the epoch", i64::MIN, true, false),
            ("the bound the store sits at", 1_700_000_000, true, true),
            ("a bound the store has not reached", 4_102_444_800, false, true),
            ("the furthest bound a timestamp can name", i64::MAX, false, true),
        ];
        for (case, secs, after, before) in cases {
            let bound = ::aws_smithy_types::DateTime::from_secs(*secs);
            let window = TimeWindow {
                from: Some(bound),
                to: None,
            };
            assert_eq!(
                within_window(instant, Some(&window)),
                *after,
                "case {case:?}: expected the lower bound to select {after}"
            );
            let window = TimeWindow {
                from: None,
                to: Some(bound),
            };
            assert_eq!(
                within_window(instant, Some(&window)),
                *before,
                "case {case:?}: expected the upper bound to select {before}"
            );
        }
    }
}
