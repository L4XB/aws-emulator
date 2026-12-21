// SPDX-License-Identifier: CC0-1.0

//! The CHANGE HISTORY of a hosted zone: the change batches submitted against it, the
//! individual record-set changes inside them, and the tier feature that decides whether a
//! caller may read them at all.
//!
//! `ChangeHistoryFeature$Status`: "Route 53 turns Change History on or off when the hosted
//! zone moves to or from a tier that includes it", and `HostedZoneTier`'s own documentation
//! names that tier: "`ADVANCED` is a tier that includes Change History". So the history is
//! readable exactly while the zone is in that tier, and `RetentionStartsAt` — "the earliest
//! date and time from which you can read the change history", returned "only when `Status`
//! is `ENABLED`" — is where the retained ledger begins: the instant the zone was created.
//! Every retained batch is therefore readable, the one `CreateHostedZone` submitted
//! included, which is what `ChangeBatchSummary$Operation` reports that operation for.
//!
//! The LEDGER is written by the operations that submit a change batch, whatever tier the
//! zone is in: a batch is a fact of what happened to the zone, and the tier decides what a
//! READ may report, never what is recorded. That is also why a read never writes here: it
//! filters the batches the zone already holds.

use crate::ops::types::{
    Change, ChangeBatch, ChangeBatchSummary, ChangeHistoryFeature, FeatureNotEnabled,
    ResourceRecordSet, ResourceRecordSetChange,
};
use crate::state::{count_as_i64, StoredZone, HOSTED_ZONE_TIER_ADVANCED};

/// The `ChangeHistoryFeature$Status` of a zone whose change history can be read
/// (`FeatureEnablement$ENABLED`).
pub const CHANGE_HISTORY_ENABLED: &str = "ENABLED";

/// The `ChangeHistoryFeature$Status` of a zone whose change history cannot be read
/// (`FeatureEnablement$DISABLED`).
pub const CHANGE_HISTORY_DISABLED: &str = "DISABLED";

/// The `ChangeHistoryOperation` of a batch `CreateHostedZone` submitted.
pub const OPERATION_CREATE_HOSTED_ZONE: &str = "CreateHostedZone";

/// The `ChangeHistoryOperation` of a batch `ChangeResourceRecordSets` submitted.
pub const OPERATION_CHANGE_RESOURCE_RECORD_SETS: &str = "ChangeResourceRecordSets";

/// The `ChangeHistorySortOrder` that reports the oldest batch first.
pub const SORT_ORDER_ASCENDING: &str = "ASCENDING";

/// The `ChangeHistorySortOrder` that reports the newest batch first.
pub const SORT_ORDER_DESCENDING: &str = "DESCENDING";

/// The most change batches one zone's history retains: see
/// [`super::change_ledger::MAX_RETAINED_CHANGE_BATCHES`], the module that holds the
/// retention and the eviction enforcing it.
pub use super::change_ledger::MAX_RETAINED_CHANGE_BATCHES;

/// One change inside a recorded batch: what it did, and the record set it did it to.
#[derive(Debug, Clone)]
pub struct RecordedChange {
    /// The `ChangeAction` the change carried.
    pub action: String,
    /// The record set the change wrote or deleted, "in the same form that
    /// `ListResourceRecordSets` returns" (`ResourceRecordSetChange$ResourceRecordSet`) —
    /// which is the form this store holds it in.
    pub record: ResourceRecordSet,
}

/// One change batch in a zone's history, as the operation that submitted it recorded it.
#[derive(Debug, Clone)]
pub struct StoredChangeBatch {
    /// The BARE change id of the batch, the same id `GetChange` resolves and the one
    /// `ChangeResourceRecordSets` reported in `ChangeInfo/Id`.
    pub change_id: String,
    /// The `ChangeHistoryOperation` that submitted it.
    pub operation: String,
    /// When it was submitted, in milliseconds since the Unix epoch.
    pub submitted_at_millis: i64,
    /// The ARN of the principal that submitted it, as the token service reports that
    /// principal; `None` when there was no principal to record.
    pub submitted_by: Option<String>,
    /// The `ChangeBatch` comment, when the submitter gave one.
    pub comment: Option<String>,
    /// The id of the REQUEST that submitted it — the same id the response to that request
    /// named itself with
    /// (`::service_common::query_error_envelope::answered_under_one_request_id`).
    ///
    /// `None` for a batch recorded outside a request, which the model's own wording covers:
    /// `ChangeBatchSummary$RequestId` "is absent when there was no request".
    pub request_id: Option<String>,
    /// The changes the batch carried, in the order it carried them. Empty for a batch an
    /// operation that changes no record set submitted — `CreateHostedZone`, for which
    /// "the value is 0" (`ChangeBatchSummary$ChangeCount`).
    pub changes: Vec<RecordedChange>,
}

impl StoredChangeBatch {
    /// The modelled `ChangeBatchSummary` for this batch.
    ///
    /// `RequestId` is "the request ID of the call that submitted the change batch", the id
    /// CloudTrail records for that call — so it is the id the response to that call named
    /// itself with, recorded on the batch when it was submitted.
    pub fn to_summary(&self) -> ChangeBatchSummary {
        ChangeBatchSummary {
            change_id: self.change_id.clone(),
            operation: self.operation.clone(),
            submitted_at: ::aws_smithy_types::DateTime::from_millis(self.submitted_at_millis),
            submitted_by: self.submitted_by.clone(),
            request_id: self.request_id.clone(),
            comment: self.comment.clone(),
            change_count: count_as_i64(self.changes.len()),
        }
    }

    /// The modelled `ChangeBatch` this batch carried: its comment and its changes.
    pub fn to_change_batch(&self) -> ChangeBatch {
        ChangeBatch {
            comment: self.comment.clone(),
            changes: self
                .changes
                .iter()
                .map(|change| Change {
                    action: change.action.clone(),
                    resource_record_set: change.record.clone(),
                })
                .collect(),
        }
    }

    /// One of this batch's changes as `ListResourceRecordSetChanges` reports it: the change
    /// itself, and the batch's own identity beside it.
    ///
    /// One entry at a time, so a listing builds only the entries of the page it serves.
    pub fn to_record_set_change(&self, change: &RecordedChange) -> ResourceRecordSetChange {
        ResourceRecordSetChange {
            change_id: self.change_id.clone(),
            operation: self.operation.clone(),
            submitted_at: ::aws_smithy_types::DateTime::from_millis(self.submitted_at_millis),
            submitted_by: self.submitted_by.clone(),
            request_id: self.request_id.clone(),
            action: change.action.clone(),
            resource_record_set: change.record.clone(),
        }
    }

    /// This batch's changes as `ListResourceRecordSetChanges` reports them: one entry per
    /// change, each carrying the batch's own identity beside the change itself.
    ///
    /// Bounded by what ONE batch may carry, which `ChangeResourceRecordSets` clamps before
    /// it accepts a batch at all.
    pub fn to_record_set_changes(&self) -> Vec<ResourceRecordSetChange> {
        self.changes
            .iter()
            .map(|change| self.to_record_set_change(change))
            .collect()
    }
}

/// The batches of a zone's history a read may report: the retained ones submitted at or
/// after the instant the history BEGAN ([`StoredZone::change_history_since_millis`]), in the
/// order the read asks for.
///
/// A LAZY walk over the ledger ([`super::change_ledger::readable`]), so a reader holds only
/// what it keeps. A batch submitted before the feature was turned on is no part of the
/// history a read may report: `RetentionStartsAt` is "the earliest date and time from which
/// you can read the change history", so the ledger is reported from there on, and a zone
/// whose tier does not include the feature reports none of it at all.
pub fn readable(
    zone: &StoredZone,
    descending: bool,
) -> Box<dyn Iterator<Item = &StoredChangeBatch> + '_> {
    let since = zone.change_history_since_millis;
    Box::new(
        super::change_ledger::readable(&zone.change_batches, descending)
            .filter(move |batch| since.is_some_and(|from| batch.submitted_at_millis >= from)),
    )
}

/// Whether a zone's change history can be read: the zone is in a tier that includes it.
///
/// Read off the tier the zone HOLDS ([`StoredZone::hosted_zone_tier`]), so whatever moves
/// the zone between tiers moves what the history reads report by itself.
pub fn is_enabled(zone: &StoredZone) -> bool {
    zone.hosted_zone_tier() == HOSTED_ZONE_TIER_ADVANCED
}

/// The instant a zone's change history begins for a zone put in the tier `tier` at `at`, and
/// `None` for a tier that does not include the feature.
///
/// The ONE place the retention instant is decided, so a zone created in a tier that includes
/// Change History and a zone moved into one begin their readable history the same way.
pub fn retention_from(tier: &str, at: i64) -> Option<i64> {
    (tier == HOSTED_ZONE_TIER_ADVANCED).then_some(at)
}

/// The `ChangeHistoryFeature` a hosted-zone projection reports for this zone: whether the
/// feature is on, and for a zone it is on for, the instant from which the history can be
/// read.
pub fn feature(zone: &StoredZone) -> ChangeHistoryFeature {
    let enabled = is_enabled(zone);
    ChangeHistoryFeature {
        status: Some(
            if enabled {
                CHANGE_HISTORY_ENABLED
            } else {
                CHANGE_HISTORY_DISABLED
            }
            .to_string(),
        ),
        // "Route 53 returns this value only when Status is ENABLED" — and the instant it
        // reports is where the feature BEGAN for this zone
        // ([`StoredZone::change_history_since_millis`]), which is also where a read starts
        // reporting the ledger ([`readable`]).
        retention_starts_at: enabled
            .then_some(zone.change_history_since_millis)
            .flatten()
            .map(::aws_smithy_types::DateTime::from_millis),
    }
}

/// The refusal text a change-history read asking about a window that opens before the zone's
/// history began is answered with (`InvalidInput`, HTTP 400).
///
/// `RetentionStartsAt` is "the earliest date and time from which you can read the change
/// history", so a bound before it asks about a stretch of time the history does not cover,
/// and the refusal names that instant so the caller knows where to ask from. The ONE place
/// the two change-history listings word it, so neither can drift from the other; `member` is
/// the member the bound arrived in, taken from the request, and `earliest_millis` is the
/// instant the zone's history begins, read off the zone.
pub fn before_retention_start_message(member: &str, earliest_millis: i64) -> String {
    format!(
        "{member} is earlier than the earliest retained change history ({}).",
        retention_instant(earliest_millis)
    )
}

/// The instant a refusal spells the start of a zone's retained history as: the ISO 8601
/// instant `RetentionStartsAt` itself reports, so the sentence quotes the value the caller
/// read off the zone.
///
/// The fractional second is a FIXED three-digit millisecond field — the width Route 53 writes
/// a timestamp into one of these sentences at — so an instant whose milliseconds end in a zero
/// reads `…:25.160Z` rather than a fraction trimmed to its last significant digit. The two
/// denote the same instant, but a client matching the sentence compares the TEXT, and one
/// building it from the instant it read off the zone writes that field at a fixed width. The
/// rendering itself is the one this tree renders an instant outside a modelled member with
/// (`service_common::date_time_json::date_time_text_with`), asked for that width.
fn retention_instant(millis: i64) -> String {
    ::service_common::date_time_json::date_time_text_with(
        &::aws_smithy_types::DateTime::from_millis(millis),
        ::service_common::date_time_json::FractionalSeconds::Milliseconds,
    )
    .unwrap_or_default()
}

/// Which bound of the window `submitted_after`/`submitted_before` asks about lies before the
/// instant `zone`'s history began, if either does — by the member name a refusal states it
/// at, beside that instant.
pub fn bound_before_retention_start(
    zone: &StoredZone,
    submitted_after: Option<i64>,
    submitted_before: Option<i64>,
) -> Option<(&'static str, i64)> {
    let since = zone.change_history_since_millis?;
    [
        ("SubmittedAfter", submitted_after),
        ("SubmittedBefore", submitted_before),
    ]
    .into_iter()
    .find(|(_, bound)| bound.is_some_and(|at| at < since))
    .map(|(member, _)| (member, since))
}

/// The sentence a change-history read of a zone whose tier does not include the feature is
/// refused with.
///
/// WHOLLY FIXED text: the message "explains which feature isn't turned on"
/// (`FeatureNotEnabled$message`), and which feature that is does not depend on the request —
/// so nothing of the request, the zone it addressed included, is interpolated into it.
pub const CHANGE_HISTORY_NOT_ENABLED_MESSAGE: &str =
    "Change History is not enabled for the specified hosted zone.";

/// The modelled `FeatureNotEnabled` (HTTP 403) for a change-history read of a zone whose
/// tier does not include the feature.
///
/// The ONE place this service words that refusal, so the three change-history reads answer
/// it identically ([`CHANGE_HISTORY_NOT_ENABLED_MESSAGE`]).
pub fn feature_not_enabled() -> FeatureNotEnabled {
    FeatureNotEnabled {
        message: Some(CHANGE_HISTORY_NOT_ENABLED_MESSAGE.to_string()),
    }
}

/// The refusal text a change-history read naming a change the zone's retained history does
/// not hold is answered with (`NoSuchChange`, HTTP 404).
///
/// WHOLLY FIXED text: it says that the change is not in this hosted zone's retained change
/// history, which is the one fact the refusal states — so a change another zone submitted,
/// one submitted before this zone's history began, one the retention evicted and one nothing
/// ever created are all refused alike, and nothing of the request is interpolated into it.
pub const NOT_RETAINED_MESSAGE: &str =
    "The specified change is not in this hosted zone's retained change history.";

/// The refusal text a `ChangeHistoryTimeBound` that is not an instant is answered with
/// (`InvalidInput`, HTTP 400).
///
/// The ONE place the two change-history listings word that refusal, so neither can drift
/// from the other: both read their bounds through [`time_bound_millis`], and this is the
/// sentence for the value it cannot read. `member` is the member the value arrived in, taken
/// from the request, and the value is quoted from it.
pub fn unreadable_time_bound_message(member: &str, value: &str) -> String {
    format!("Invalid request: {member} {value:?} is not an ISO 8601 date and time")
}

/// Whether a `SortOrder` asks for the newest batch first.
///
/// A request that names no order is served in [`SORT_ORDER_ASCENDING`], the submission order
/// the history is recorded in.
pub fn is_descending(sort_order: Option<&str>) -> bool {
    sort_order == Some(SORT_ORDER_DESCENDING)
}

/// Whether a change-BATCH listing reports the newest batch first.
///
/// The batch listing's own default is the opposite of the change listing's: a request that
/// names no order is served NEWEST first, read off what `ListHostedZoneChangeBatches`
/// answers a request carrying no `SortOrder`, so only a request asking for the submission
/// order gets it.
pub fn batches_are_descending(sort_order: Option<&str>) -> bool {
    sort_order != Some(SORT_ORDER_ASCENDING)
}

/// The instant one `ChangeHistoryTimeBound` names, in milliseconds since the Unix epoch, or
/// `None` for text that is not a timestamp at all.
///
/// The bound is an ISO 8601 instant — the member's modelled `@pattern` admits a UTC `Z` as
/// well as a numeric offset — so it is read through the maintained date-time reader rather
/// than by looking at the text here, in both spellings.
pub fn time_bound_millis(value: &str) -> Option<i64> {
    const FORMATS: [::aws_smithy_types::date_time::Format; 2] = [
        ::aws_smithy_types::date_time::Format::DateTimeWithOffset,
        ::aws_smithy_types::date_time::Format::DateTime,
    ];
    FORMATS.iter().find_map(|format| {
        ::aws_smithy_types::DateTime::from_str(value, *format)
            .ok()
            .and_then(|at| at.to_millis().ok())
    })
}

/// Whether a batch submitted at `submitted_at_millis` lies inside the half-open window a
/// request asked for.
///
/// `SubmittedAfter` and `SubmittedBefore` bound the window the read reports; a request that
/// names neither reports the whole readable history.
pub fn within_window(submitted_at_millis: i64, after: Option<i64>, before: Option<i64>) -> bool {
    after.is_none_or(|from| submitted_at_millis >= from)
        && before.is_none_or(|until| submitted_at_millis <= until)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the instant a change-history refusal quotes is rendered with a FIXED three-digit
    /// millisecond field, so the text a client compares does not change width with the value —
    /// and the fixed part of the sentence names the member the bound arrived in.
    ///
    /// The rows span what the rule generalises over: a whole second, each width the fraction
    /// could be trimmed to (one, two and three significant digits), both ends of the
    /// millisecond range, an instant whose fraction is the shortest non-zero one, and an
    /// instant before the epoch, whose fraction is still inside the second it falls in. The
    /// expected text is written out rather than derived from the formatter, so what is pinned
    /// is the rendering itself.
    #[test]
    fn a_refused_window_quotes_the_retention_instant_at_three_millisecond_digits() {
        // (case, the whole second the instant falls in, the date and time it is written as)
        let seconds: [(&str, i64, &str); 2] = [
            ("the epoch itself", 0, "1970-01-01T00:00:00"),
            (
                "an instant inside this emulator's own era",
                1_797_000_000_000,
                "2026-12-11T14:40:00",
            ),
        ];
        // (case, the millisecond offset, the fraction the sentence must carry)
        let fractions: [(&str, i64, &str); 7] = [
            ("a whole second", 0, "000"),
            ("a fraction of one significant digit", 100, "100"),
            ("a fraction of two significant digits", 160, "160"),
            ("a fraction ending in a zero", 930, "930"),
            ("a fraction of three significant digits", 123, "123"),
            ("the shortest non-zero fraction", 1, "001"),
            ("the last millisecond of the second", 999, "999"),
        ];
        for (when, second, written) in seconds {
            for (case, offset, fraction) in fractions {
                for member in ["SubmittedAfter", "SubmittedBefore"] {
                    let stated = before_retention_start_message(member, second + offset);
                    let expected = format!(
                        "{member} is earlier than the earliest retained change history \
                         ({written}.{fraction}Z)."
                    );
                    assert_eq!(
                        stated, expected,
                        "case {when:?} with {case:?} at {member}: expected {expected:?}, got \
                         {stated:?}"
                    );
                }
            }
        }

        // An instant BEFORE the epoch keeps its fraction inside the second it falls in, so the
        // rendering never borrows a negative fraction from the seconds beside it.
        let stated = before_retention_start_message("SubmittedAfter", -500);
        let expected = "SubmittedAfter is earlier than the earliest retained change history \
                        (1969-12-31T23:59:59.500Z)."
            .to_string();
        assert_eq!(
            stated, expected,
            "case an instant before the epoch: expected {expected:?}, got {stated:?}"
        );
    }
}
