// SPDX-License-Identifier: CC0-1.0

//! The resilience-SCORING side of this service's store.
//!
//! Scoring is configured for the ACCOUNT rather than per service — a `ScoringConfiguration`
//! "contains the resilience scoring configuration of an account" — so ONE record sits on the
//! store ([`super::ComAmazonawsResiliencehubv2NgrhservicecoreState::scoring_configuration`])
//! and every service's score is computed under it. An account that has never set one has
//! scoring off ([`default_scoring_configuration`]), which is a state rather than an absence:
//! the configuration's `status` is `@required`, and scoring is a capability an account turns
//! on.
//!
//! What a SCORE is lives here too, so every reader of one answers the same way:
//!
//! * [`resilience_score`] folds the signals a configuration enables into one score — each
//!   signal measured from what this store HOLDS behind it ([`measure`]), weighted by the
//!   weight the configuration gives it, and reporting `INSUFFICIENT_DATA` rather than a
//!   sub-score when the store holds nothing to measure it from.
//! * [`band_for`] places a score in the band the configuration's thresholds map it into.
//!
//! A change to the configuration changes the basis of every stored service's score, so each
//! service keeps a SCORE event log beside its service event log
//! ([`ServiceScoreEventRecord`], held inside the parent record for the reason
//! [`super::service_events`] holds the other one there) — what `ListServiceScoreEvents`
//! reports, with the score before and after the change.

use std::time::SystemTime;

use crate::ops::types::{
    FailureModeFindingResolutionRateDetails, ResilienceScore, ResilienceScoreSummary, ScoreSignal,
    ScoreSignalDetails, ScoreThresholds, ScoringConfiguration, ScoringSignals, ServiceScoreEvent,
    ServiceScoreEventDetails, TestRunSuccessRateDetails, ValidationException,
    ValidationExceptionField,
};

use super::{to_date_time, ComAmazonawsResiliencehubv2NgrhservicecoreState, ServiceRecord};

/// `EnablementStatus`' two values, which both the configuration's own `status` and each
/// signal's `status` take.
pub const SCORING_ENABLED: &str = "ENABLED";
/// See [`SCORING_ENABLED`].
pub const SCORING_DISABLED: &str = "DISABLED";

/// `ScoringConfigurationScope`'s two values: a configuration set for the account itself, or
/// the standard an organization sets for its accounts.
pub const SCORING_SCOPE_ACCOUNT: &str = "ACCOUNT";
/// See [`SCORING_SCOPE_ACCOUNT`].
pub const SCORING_SCOPE_ORG_STANDARD: &str = "ORG_STANDARD";

/// `ScoringConfigurationSource`'s two values — "the source of the active scoring
/// configuration": the account's own, or its organization's.
pub const SCORING_SOURCE_SELF: &str = "SELF";
/// See [`SCORING_SOURCE_SELF`].
pub const SCORING_SOURCE_ORG: &str = "ORG";

/// `ScoreSignalStatus`' two values: the signal was measured, or the data it is measured
/// from is not there.
pub const SIGNAL_STATUS_SCORED: &str = "SCORED";
/// See [`SIGNAL_STATUS_SCORED`].
pub const SIGNAL_STATUS_INSUFFICIENT_DATA: &str = "INSUFFICIENT_DATA";

/// `ScoreBand`'s three values, from the highest band down.
pub const SCORE_BAND_GOOD: &str = "GOOD";
/// See [`SCORE_BAND_GOOD`].
pub const SCORE_BAND_FAIR: &str = "FAIR";
/// See [`SCORE_BAND_GOOD`].
pub const SCORE_BAND_NEEDS_ATTENTION: &str = "NEEDS_ATTENTION";

/// `ScoreSignalName`'s values, one per signal a scoring configuration can enable.
pub const SIGNAL_FAILURE_MODE_FINDING_SEVERITY: &str = "FAILURE_MODE_FINDING_SEVERITY";
/// See [`SIGNAL_FAILURE_MODE_FINDING_SEVERITY`].
pub const SIGNAL_FAILURE_MODE_FINDING_RESOLUTION_RATE: &str =
    "FAILURE_MODE_FINDING_RESOLUTION_RATE";
/// See [`SIGNAL_FAILURE_MODE_FINDING_SEVERITY`].
pub const SIGNAL_POLICY_ACHIEVABILITY: &str = "POLICY_ACHIEVABILITY";
/// See [`SIGNAL_FAILURE_MODE_FINDING_SEVERITY`].
pub const SIGNAL_FAILURE_MODE_ASSESSMENT_RECENCY: &str = "FAILURE_MODE_ASSESSMENT_RECENCY";
/// See [`SIGNAL_FAILURE_MODE_FINDING_SEVERITY`].
pub const SIGNAL_TEST_RUN_SUCCESS_RATE: &str = "TEST_RUN_SUCCESS_RATE";

/// The `ServiceScoreEventType` value this crate records: the account's scoring
/// configuration changed, which changes the basis of every service's score.
pub const SCORE_EVENT_SCORING_CONFIGURATION_CHANGED: &str = "SCORING_CONFIGURATION_CHANGED";

/// What a `SCORING_CONFIGURATION_CHANGED` event's `eventDetails` states — fixed text for
/// this event class, which carries no value of its own beyond the scores the event already
/// reports.
pub const SCORING_CONFIGURATION_CHANGED_TITLE: &str = "Scoring configuration changed";
/// See [`SCORING_CONFIGURATION_CHANGED_TITLE`].
pub const SCORING_CONFIGURATION_CHANGED_DESCRIPTION: &str =
    "The resilience scoring configuration of the account was changed.";

/// The ceiling on how many score events one service's log keeps, so a caller repeating
/// `PutScoringConfiguration` cannot grow the process's memory without limit.
///
/// CHOSEN, not documented: the model publishes no retention for the log, so this mirrors
/// the ceiling the service event log is bounded by
/// ([`super::MAX_EVENTS_PER_SERVICE`]). Past it the log keeps its most recent entries and
/// drops the oldest, for the reason that one does.
pub const MAX_SCORE_EVENTS_PER_SERVICE: usize = super::MAX_EVENTS_PER_SERVICE;

/// The two ends of a score and of a sub-score: `ResilienceScore$score` is "the resilience
/// score of the service, from 0 to 100" and `ScoreSignal$subScore` "the sub-score of the
/// signal, from 0 to 100".
pub const SCORE_MIN: f64 = 0.0;
/// See [`SCORE_MIN`].
pub const SCORE_MAX: f64 = 100.0;

/// The account's resilience scoring configuration, as `PutScoringConfiguration` wrote it.
///
/// What the caller SET is kept exactly as the request stated it — the two optional blocks
/// included, so a configuration that states no signal settings reads back stating none —
/// and only `source` is derived, from the scope the configuration was written with (see
/// [`Self::source`]).
#[derive(Debug, Clone)]
pub struct ScoringConfigurationRecord {
    /// `EnablementStatus` — whether scoring is on for the account.
    pub status: String,
    /// `ScoringConfigurationScope` — whom the configuration was written for.
    pub scope: String,
    pub signals: Option<ScoringSignals>,
    pub score_thresholds: Option<ScoreThresholds>,
    /// When this configuration was written: `ScoringConfiguration$updatedAt`.
    pub updated_at: SystemTime,
}

impl ScoringConfigurationRecord {
    /// This record as the `ScoringConfiguration` shape `PutScoringConfiguration` and
    /// `GetScoringConfiguration` return.
    pub fn to_scoring_configuration(&self) -> ScoringConfiguration {
        ScoringConfiguration {
            status: self.status.clone(),
            scope: Some(self.scope.clone()),
            source: Some(self.source().to_string()),
            signals: self.signals.clone(),
            score_thresholds: self.score_thresholds.clone(),
            updated_at: Some(to_date_time(self.updated_at)),
        }
    }

    /// Where the active configuration came from, read off the scope it was written with: a
    /// configuration written as an organization's standard is the organization's, and one
    /// written for the account is the account's own. Derived rather than stored, so the two
    /// members can never disagree.
    pub fn source(&self) -> &'static str {
        if self.scope == SCORING_SCOPE_ORG_STANDARD {
            SCORING_SOURCE_ORG
        } else {
            SCORING_SOURCE_SELF
        }
    }

    /// Whether scoring is on under this configuration.
    pub fn enabled(&self) -> bool {
        self.status == SCORING_ENABLED
    }

    /// Everything about this configuration that decides a score, flattened to the scalars
    /// it consists of — what tells a `PutScoringConfiguration` that CHANGED the account's
    /// configuration from one that re-stated the configuration already there.
    ///
    /// Stated over the scalars rather than by comparing the shapes themselves, because the
    /// two blocks are model-rendered shapes re-rendered on every model update, the way the
    /// policy side of this store compares a create's parameters.
    fn comparable(&self) -> (&str, &str, Vec<SignalSettings>, Option<i32>, Option<i32>) {
        (
            self.status.as_str(),
            self.scope.as_str(),
            signal_settings(self.signals.as_ref()),
            self.score_thresholds.as_ref().and_then(|t| t.good),
            self.score_thresholds.as_ref().and_then(|t| t.fair),
        )
    }

    /// Whether `other` configures scoring exactly as this record does.
    pub fn same_settings(&self, other: &Self) -> bool {
        self.comparable() == other.comparable()
    }
}

/// The configuration of an account that has never written one: scoring is off.
///
/// `ScoringConfiguration$status` is `@required`, so a reader reports the status scoring is
/// in rather than withholding the configuration; every other member says how scoring is
/// configured, and nothing has configured it, so none of them is reported.
pub fn default_scoring_configuration() -> ScoringConfiguration {
    ScoringConfiguration {
        status: SCORING_DISABLED.to_string(),
        scope: None,
        source: None,
        signals: None,
        score_thresholds: None,
        updated_at: None,
    }
}

/// The refusal MESSAGE for a `scoreThresholds` pair whose two bounds contradict each other.
///
/// Fixed text for this error class: both members are named with the rule they break, and
/// neither submitted value is echoed — the rule is the same whatever the two numbers were.
pub const SCORE_THRESHOLDS_OUT_OF_ORDER_MESSAGE: &str =
    "The lowest score in the GOOD band must be greater than or equal to the lowest score in \
     the FAIR band.";

/// The refusal a `scoreThresholds` block that contradicts itself is answered with, or
/// `None` when the bounds it states can define bands.
///
/// `good` is "the lowest score in the GOOD band" and `fair` "the lowest score in the FAIR
/// band", and GOOD is the higher band, so a block stating a `good` below its `fair` asks
/// for two different orders of the same bands at once. A block that states only one bound
/// states no order to break.
pub fn score_thresholds_rejection(
    thresholds: Option<&ScoreThresholds>,
) -> Option<ValidationException> {
    let thresholds = thresholds?;
    let good = thresholds.good?;
    let fair = thresholds.fair?;
    if good >= fair {
        return None;
    }
    Some(ValidationException {
        message: SCORE_THRESHOLDS_OUT_OF_ORDER_MESSAGE.to_string(),
        reason: Some(VALIDATION_REASON_INVALID_FIELD_VALUE.to_string()),
        field_list: Some(vec![ValidationExceptionField {
            name: SCORE_THRESHOLDS_GOOD_FIELD.to_string(),
            message: SCORE_THRESHOLDS_OUT_OF_ORDER_MESSAGE.to_string(),
        }]),
    })
}

/// The member a thresholds refusal reports the violation against: the bound that has to sit
/// at or above the other.
pub const SCORE_THRESHOLDS_GOOD_FIELD: &str = "scoreThresholds.good";

/// `ValidationExceptionReason`'s value for a member whose value is not one the service
/// accepts — what a refusal of a stated value carries.
const VALIDATION_REASON_INVALID_FIELD_VALUE: &str = "INVALID_FIELD_VALUE";

/// What a configuration says about ONE signal: whether it enables it, with what weight, and
/// the day count the signal takes where it has one (`resolutionTargetDays`,
/// `stalenessThresholdDays`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignalSettings {
    /// One of the `ScoreSignalName` values above.
    pub name: &'static str,
    /// Whether the signal's own `status` says `ENABLED`. A signal whose settings state no
    /// status is not enabled: a signal contributes to the score only where the
    /// configuration says it does.
    pub enabled: bool,
    /// `SignalWeight` (`range 0..100`) — "the weight of the signal in the resilience
    /// score". A signal enabled with no weight stated carries none, so it is reported in
    /// the score and contributes nothing to it.
    pub weight: i32,
    /// The signal's own day parameter, where the modelled settings carry one.
    pub days: Option<i32>,
}

/// The settings `signals` states for each signal, in the order `ScoreSignalName` publishes
/// its values.
///
/// A signal whose settings block is absent is NOT configured, so it has no entry: it is
/// neither enabled nor weighted, which is also the state of every signal under a
/// configuration that states no signals at all.
pub fn signal_settings(signals: Option<&ScoringSignals>) -> Vec<SignalSettings> {
    let mut settings = Vec::new();
    let assessment = signals.and_then(|signals| signals.failure_mode_assessment.as_ref());
    if let Some(signal) = assessment.and_then(|block| block.failure_mode_assessment_recency.as_ref())
    {
        settings.push(setting(
            SIGNAL_FAILURE_MODE_ASSESSMENT_RECENCY,
            signal.status.as_deref(),
            signal.weight,
            signal.staleness_threshold_days,
        ));
    }
    if let Some(signal) =
        assessment.and_then(|block| block.failure_mode_finding_resolution_rate.as_ref())
    {
        settings.push(setting(
            SIGNAL_FAILURE_MODE_FINDING_RESOLUTION_RATE,
            signal.status.as_deref(),
            signal.weight,
            signal.resolution_target_days,
        ));
    }
    if let Some(signal) = assessment.and_then(|block| block.failure_mode_finding_severity.as_ref()) {
        settings.push(setting(
            SIGNAL_FAILURE_MODE_FINDING_SEVERITY,
            signal.status.as_deref(),
            signal.weight,
            None,
        ));
    }
    if let Some(signal) = assessment.and_then(|block| block.policy_achievability.as_ref()) {
        settings.push(setting(
            SIGNAL_POLICY_ACHIEVABILITY,
            signal.status.as_deref(),
            signal.weight,
            None,
        ));
    }
    if let Some(signal) = signals
        .and_then(|signals| signals.resilience_testing.as_ref())
        .and_then(|block| block.test_run_success_rate.as_ref())
    {
        settings.push(setting(
            SIGNAL_TEST_RUN_SUCCESS_RATE,
            signal.status.as_deref(),
            signal.weight,
            None,
        ));
    }
    settings
}

/// One signal's settings, from the members every signal's settings block carries.
fn setting(
    name: &'static str,
    status: Option<&str>,
    weight: Option<i32>,
    days: Option<i32>,
) -> SignalSettings {
    SignalSettings {
        name,
        enabled: status == Some(SCORING_ENABLED),
        weight: weight.unwrap_or_default(),
        days,
    }
}

/// The resilience score of `record` under the signal settings `signals` and the bands
/// `thresholds` defines.
///
/// Every signal the configuration ENABLES is reported, with the weight the configuration
/// gives it and the sub-score this store measures for it; the score itself is those
/// sub-scores weighted by those weights, over the signals that could be measured. A signal
/// the store holds no data for is reported `INSUFFICIENT_DATA` and takes no part in the
/// score, so a score is never carried by a signal nothing measured.
pub fn resilience_score(
    record: &ServiceRecord,
    signals: Option<&ScoringSignals>,
    thresholds: Option<&ScoreThresholds>,
) -> ResilienceScore {
    let scored: Vec<ScoreSignal> = signal_settings(signals)
        .into_iter()
        .filter(|settings| settings.enabled)
        .map(|settings| score_signal(&settings, record))
        .collect();
    let score = weighted_score(&scored);
    ResilienceScore {
        score,
        band: score
            .and_then(|score| band_for(score, thresholds))
            .map(str::to_string),
        signals: Some(scored),
    }
}

/// One enabled signal as the score reports it.
fn score_signal(settings: &SignalSettings, record: &ServiceRecord) -> ScoreSignal {
    let measured = measure(settings.name, record);
    let status = if measured.is_some() {
        SIGNAL_STATUS_SCORED
    } else {
        SIGNAL_STATUS_INSUFFICIENT_DATA
    };
    ScoreSignal {
        name: settings.name.to_string(),
        weight: settings.weight,
        status: status.to_string(),
        sub_score: measured.as_ref().map(|measured| measured.sub_score),
        details: measured.and_then(|measured| measured.details),
    }
}

/// The score the measured signals add up to: their sub-scores weighted by the weights the
/// configuration gives them.
///
/// `None` when no measured signal carries a weight above zero — there is then nothing to
/// average, and a score of 0 would say the service scored badly rather than that it was
/// not scored.
fn weighted_score(signals: &[ScoreSignal]) -> Option<f64> {
    let mut total_weight = 0.0;
    let mut weighted = 0.0;
    for signal in signals
        .iter()
        .filter(|signal| signal.status == SIGNAL_STATUS_SCORED)
    {
        let weight = f64::from(signal.weight.max(0));
        total_weight += weight;
        weighted += weight * signal.sub_score.unwrap_or_default();
    }
    (total_weight > 0.0).then(|| (weighted / total_weight).clamp(SCORE_MIN, SCORE_MAX))
}

/// The band `score` falls into under `thresholds`.
///
/// `ScoreThresholds$good` is "the lowest score, from 0 to 100, in the GOOD band" and
/// `$fair` "the lowest score in the FAIR band", so a score at or above `good` is `GOOD`,
/// one at or above `fair` is `FAIR`, and one below the stated bounds `NEEDS_ATTENTION`. A
/// threshold the configuration does not state names no boundary; with neither stated there
/// are no bands, so there is no band to report.
pub fn band_for(score: f64, thresholds: Option<&ScoreThresholds>) -> Option<&'static str> {
    let thresholds = thresholds?;
    if thresholds.good.is_some_and(|good| score >= f64::from(good)) {
        return Some(SCORE_BAND_GOOD);
    }
    if thresholds.fair.is_some_and(|fair| score >= f64::from(fair)) {
        return Some(SCORE_BAND_FAIR);
    }
    (thresholds.good.is_some() || thresholds.fair.is_some()).then_some(SCORE_BAND_NEEDS_ATTENTION)
}

/// What one signal measures, and the data behind it.
struct Measurement {
    sub_score: f64,
    details: Option<ScoreSignalDetails>,
}

/// What this store holds behind the signal `name` for `record`, or `None` when it holds
/// nothing to measure it from — which is what `INSUFFICIENT_DATA` reports.
fn measure(name: &str, record: &ServiceRecord) -> Option<Measurement> {
    match name {
        SIGNAL_TEST_RUN_SUCCESS_RATE => test_run_success_rate(record),
        SIGNAL_FAILURE_MODE_FINDING_RESOLUTION_RATE => finding_resolution_rate(record),
        // The data behind the other three signals is produced by the failure mode
        // assessment: the severity of each open finding, the achievability of the
        // service's policy targets, and when the latest assessment ran. No operation of
        // this crate runs an assessment yet, so this store holds none of it and the
        // signals report that rather than a sub-score nothing measured.
        _ => None,
    }
}

/// The test-run success rate of `record`: how many of the runs of its tests passed.
///
/// Measured from the run counters the service's own tests carry
/// ([`super::TestRecord::total_test_runs`]), so a service whose tests have never been run
/// has nothing to measure.
fn test_run_success_rate(record: &ServiceRecord) -> Option<Measurement> {
    let total: i64 = record
        .tests
        .values()
        .map(|test| i64::from(test.total_test_runs.max(0)))
        .sum();
    let passed: i64 = record
        .tests
        .values()
        .map(|test| i64::from(test.successful_test_runs.max(0)))
        .sum();
    if total == 0 {
        return None;
    }
    Some(Measurement {
        sub_score: percentage(passed, total),
        details: Some(ScoreSignalDetails::testRunSuccessRate(
            TestRunSuccessRateDetails {
                total_test_run_count: Some(bounded(total)),
                passed_test_run_count: Some(bounded(passed)),
            },
        )),
    })
}

/// The finding resolution rate of `record`: how many of its failure mode findings have been
/// resolved.
///
/// Measured from the finding counters the service record carries, so a service with no
/// findings either way has nothing to measure.
fn finding_resolution_rate(record: &ServiceRecord) -> Option<Measurement> {
    let open = i64::from(record.open_findings_count.max(0));
    let resolved = i64::from(record.resolved_findings_count.max(0));
    let total = open + resolved;
    if total == 0 {
        return None;
    }
    Some(Measurement {
        sub_score: percentage(resolved, total),
        details: Some(ScoreSignalDetails::failureModeFindingResolutionRate(
            FailureModeFindingResolutionRateDetails {
                resolved_finding_count: Some(bounded(resolved)),
                open_finding_count: Some(bounded(open)),
                // The days a finding has been open, and the days its resolution took, are
                // carried by the findings themselves, which this store does not hold:
                // absent rather than a number nothing counted.
                total_resolution_days: None,
                total_open_days: None,
            },
        )),
    })
}

/// `part` as a percentage of `total`, inside the 0–100 a sub-score is bounded to.
fn percentage(part: i64, total: i64) -> f64 {
    if total <= 0 {
        return SCORE_MIN;
    }
    ((part as f64 / total as f64) * SCORE_MAX).clamp(SCORE_MIN, SCORE_MAX)
}

/// `count` as the `Integer` a detail member holds, saturating rather than wrapping.
fn bounded(count: i64) -> i32 {
    i32::try_from(count).unwrap_or(i32::MAX)
}

/// One entry of a service's SCORE event log, and the sole source of every
/// `ServiceScoreEvent` body this crate returns.
#[derive(Debug, Clone)]
pub struct ServiceScoreEventRecord {
    /// The minted `eventId`; unique for the life of the process.
    pub event_id: String,
    /// When the change this event records was made.
    pub timestamp: SystemTime,
    /// One of the `ServiceScoreEventType` values.
    pub event_type: String,
    /// The service's score before the change, and after it. Either is absent when there
    /// was no score to report at that point — a configuration that enables no measurable
    /// signal leaves nothing to score.
    pub old_score: Option<f64>,
    /// See [`Self::old_score`].
    pub new_score: Option<f64>,
    /// The band the score after the change falls into, where there is one.
    pub band: Option<String>,
    /// The event's title and description.
    pub details: ServiceScoreEventDetails,
    /// Position in the store's monotonic counter, so the log has a total order even for two
    /// events recorded in the same millisecond, and a `nextToken` can name a position in it
    /// the way every other listing in this crate does.
    pub sequence: u64,
}

impl ServiceScoreEventRecord {
    /// This record as the `ServiceScoreEvent` shape `ListServiceScoreEvents` reports.
    ///
    /// `serviceArn` is the ARN of the service whose log this entry sits in — the log is
    /// nested in that service's record, so it is passed in rather than duplicated in every
    /// entry.
    pub fn to_service_score_event(&self, service_arn: &str) -> ServiceScoreEvent {
        ServiceScoreEvent {
            event_id: self.event_id.clone(),
            timestamp: to_date_time(self.timestamp),
            service_arn: service_arn.to_string(),
            event_type: self.event_type.clone(),
            old_score: self.old_score,
            new_score: self.new_score,
            band: self.band.clone(),
            event_details: Some(self.details.clone()),
        }
    }
}

impl ServiceRecord {
    /// This service's score event log, in the order the events were recorded — which is
    /// ascending `sequence` order, the order every listing in this crate scans in.
    pub fn score_events_in_log_order(&self) -> &[ServiceScoreEventRecord] {
        &self.score_events
    }
}

impl ComAmazonawsResiliencehubv2NgrhservicecoreState {
    /// The account's scoring configuration as a reader reports it: the one that was written,
    /// or the default for an account that has never written one.
    pub fn scoring_configuration_view(&self) -> ScoringConfiguration {
        self.scoring_configuration
            .as_ref()
            .map_or_else(default_scoring_configuration, |record| {
                record.to_scoring_configuration()
            })
    }

    /// The resilience score of `record` under the account's stored configuration, or `None`
    /// when scoring is not enabled for the account — a service has no score then.
    pub fn resilience_score_of(&self, record: &ServiceRecord) -> Option<ResilienceScore> {
        self.previewed_resilience_score(record, None, None)
    }

    /// The same score, narrowed to the members `ResilienceScoreSummary` carries — what a
    /// listing reports.
    pub fn resilience_score_summary(
        &self,
        record: &ServiceRecord,
    ) -> Option<ResilienceScoreSummary> {
        let score = self.resilience_score_of(record)?;
        Some(ResilienceScoreSummary {
            score: score.score,
            band: score.band,
        })
    }

    /// The resilience score of `record` under a PROPOSED configuration: `signals` and
    /// `thresholds` take the place of the account's stored ones wherever the proposal states
    /// them.
    ///
    /// A proposal is a configuration of its own, so a score is computed under one even while
    /// the account's own scoring is off; with nothing proposed the score is the one the
    /// stored configuration gives, and there is none at all while that configuration does
    /// not enable scoring.
    pub fn previewed_resilience_score(
        &self,
        record: &ServiceRecord,
        signals: Option<&ScoringSignals>,
        thresholds: Option<&ScoreThresholds>,
    ) -> Option<ResilienceScore> {
        let stored = self.scoring_configuration.as_ref();
        let proposed = signals.is_some() || thresholds.is_some();
        if !proposed && !stored.is_some_and(ScoringConfigurationRecord::enabled) {
            return None;
        }
        Some(resilience_score(
            record,
            signals.or_else(|| stored.and_then(|stored| stored.signals.as_ref())),
            thresholds.or_else(|| stored.and_then(|stored| stored.score_thresholds.as_ref())),
        ))
    }

    /// The score of every stored service as it stands, keyed by the service's ARN — what a
    /// change to the configuration reads BEFORE it writes, so each event can report the
    /// score the change moved the service off.
    pub fn service_scores(&self) -> Vec<(String, Option<f64>)> {
        self.services
            .values()
            .map(|record| {
                (
                    record.service_arn.clone(),
                    self.resilience_score_of(record)
                        .and_then(|score| score.score),
                )
            })
            .collect()
    }

    /// Record a `SCORING_CONFIGURATION_CHANGED` event in every stored service's score log.
    ///
    /// Called by `PutScoringConfiguration` AFTER it has written a configuration that
    /// CHANGED the account's scoring, so the log holds an entry only for a change the store
    /// really took and a put that re-states the configuration already there records
    /// nothing. `before` is [`Self::service_scores`] as it stood before the write; the new
    /// score and its band are computed under the configuration now stored.
    pub fn record_scoring_configuration_change(
        &mut self,
        before: &[(String, Option<f64>)],
        now: SystemTime,
    ) {
        let after: Vec<(String, Option<f64>, Option<String>)> = self
            .services
            .values()
            .map(|record| {
                let score = self.resilience_score_of(record);
                (
                    record.service_arn.clone(),
                    score.as_ref().and_then(|score| score.score),
                    score.and_then(|score| score.band),
                )
            })
            .collect();
        for (service_arn, new_score, band) in after {
            let old_score = before
                .iter()
                .find(|(arn, _)| *arn == service_arn)
                .and_then(|(_, score)| *score);
            let sequence = self.next_sequence();
            let Some(record) = self.services.get_mut(&service_arn) else {
                continue;
            };
            record.score_events.push(ServiceScoreEventRecord {
                event_id: super::mint_uuid(&service_arn),
                timestamp: now,
                event_type: SCORE_EVENT_SCORING_CONFIGURATION_CHANGED.to_string(),
                old_score,
                new_score,
                band,
                details: ServiceScoreEventDetails {
                    title: SCORING_CONFIGURATION_CHANGED_TITLE.to_string(),
                    description: Some(SCORING_CONFIGURATION_CHANGED_DESCRIPTION.to_string()),
                },
                sequence,
            });
            // The log is bounded (see [`MAX_SCORE_EVENTS_PER_SERVICE`]): past the ceiling
            // the oldest entries go, so the log keeps the newest ones.
            if record.score_events.len() > MAX_SCORE_EVENTS_PER_SERVICE {
                let beyond_the_bound = record.score_events.len() - MAX_SCORE_EVENTS_PER_SERVICE;
                record.score_events.drain(..beyond_the_bound);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::collections::BTreeMap;
    use std::time::Duration;

    use crate::ops::types::{
        FailureModeAssessmentRecencySignal, FailureModeAssessmentSignals,
        FailureModeFindingResolutionRateSignal, FailureModeFindingSeveritySignal,
        PolicyAchievabilitySignal, ResilienceTestingSignals, TestRunSuccessRateSignal,
        SCORE_BAND_VALUES, SCORE_SIGNAL_NAME_VALUES,
    };
    use crate::state::{disabled_dependency_discovery, TestRecord, ASSESSMENT_STATUS_NOT_STARTED};

    /// One row of the enabled-signals table: the case, the signal settings a configuration
    /// states, and the signals a score has to report under them with their weights.
    type SignalCase = (&'static str, ScoringSignals, Vec<(&'static str, i32)>);

    /// One row of the counters table: the case, a service's test-run and finding counters
    /// (total runs, passed runs, open findings, resolved findings), and the sub-score each
    /// of the two measured signals has to report under them.
    type CounterCase = (
        &'static str,
        i32,
        i32,
        i32,
        i32,
        Option<f64>,
        Option<f64>,
    );

    /// A stored service with nothing behind any signal: no findings either way and no
    /// tests, so every signal has to report that it has no data.
    fn service_record() -> ServiceRecord {
        let now = SystemTime::UNIX_EPOCH;
        ServiceRecord {
            service_arn: "arn:aws:resiliencehub:us-east-1:000000000000:service/payments"
                .to_string(),
            name: "payments".to_string(),
            description: None,
            associated_systems: Vec::new(),
            policy_arn: None,
            regions: vec!["us-east-1".to_string()],
            permission_model: None,
            dependency_discovery: disabled_dependency_discovery(now),
            dependency_discovery_due: None,
            report_configuration: None,
            dev_ops_agent_configuration: None,
            dev_ops_agent_due: None,
            kms_key_id: None,
            tags: BTreeMap::new(),
            assessment_status: ASSESSMENT_STATUS_NOT_STARTED.to_string(),
            rerun_assessment: false,
            open_findings_count: 0,
            resolved_findings_count: 0,
            ou_id: None,
            account_id: "000000000000".to_string(),
            created_at: now,
            updated_at: now,
            sequence: 1,
            service_functions: BTreeMap::new(),
            service_function_idempotency: BTreeMap::new(),
            assertions: BTreeMap::new(),
            assertion_idempotency: BTreeMap::new(),
            tests: BTreeMap::new(),
            events: Vec::new(),
            score_events: Vec::new(),
        }
    }

    /// The same service, carrying one test that has been run `total` times of which
    /// `passed` passed, and `open` / `resolved` failure mode findings.
    fn service_with(total: i32, passed: i32, open: i32, resolved: i32) -> ServiceRecord {
        let mut record = service_record();
        record.open_findings_count = open;
        record.resolved_findings_count = resolved;
        record.tests.insert(
            "test-1".to_string(),
            TestRecord {
                test_id: "test-1".to_string(),
                test_template_arn: "arn:aws:resiliencehub:us-east-1::test-template/az-impairment"
                    .to_string(),
                name: "Test-test-1".to_string(),
                logging_configuration: None,
                stop_conditions: None,
                role_name: None,
                parameters: None,
                total_test_runs: total,
                successful_test_runs: passed,
                created_at: SystemTime::UNIX_EPOCH,
                sequence: 2,
                sources: BTreeMap::new(),
            },
        );
        record
    }

    /// A configuration's signal settings, stating `(status, weight)` for exactly the
    /// signals the arguments name and leaving every other signal unconfigured.
    fn configured(
        severity: Option<(&str, i32)>,
        resolution: Option<(&str, i32)>,
        achievability: Option<(&str, i32)>,
        recency: Option<(&str, i32)>,
        testing: Option<(&str, i32)>,
    ) -> ScoringSignals {
        let assessment = severity.is_some()
            || resolution.is_some()
            || achievability.is_some()
            || recency.is_some();
        ScoringSignals {
            failure_mode_assessment: assessment.then(|| FailureModeAssessmentSignals {
                failure_mode_finding_severity: severity.map(|(status, weight)| {
                    FailureModeFindingSeveritySignal {
                        status: Some(status.to_string()),
                        weight: Some(weight),
                    }
                }),
                failure_mode_finding_resolution_rate: resolution.map(|(status, weight)| {
                    FailureModeFindingResolutionRateSignal {
                        status: Some(status.to_string()),
                        weight: Some(weight),
                        resolution_target_days: None,
                    }
                }),
                policy_achievability: achievability.map(|(status, weight)| {
                    PolicyAchievabilitySignal {
                        status: Some(status.to_string()),
                        weight: Some(weight),
                    }
                }),
                failure_mode_assessment_recency: recency.map(|(status, weight)| {
                    FailureModeAssessmentRecencySignal {
                        status: Some(status.to_string()),
                        weight: Some(weight),
                        staleness_threshold_days: None,
                    }
                }),
            }),
            resilience_testing: testing.map(|(status, weight)| ResilienceTestingSignals {
                test_run_success_rate: Some(TestRunSuccessRateSignal {
                    status: Some(status.to_string()),
                    weight: Some(weight),
                }),
            }),
        }
    }

    fn thresholds(good: Option<i32>, fair: Option<i32>) -> ScoreThresholds {
        ScoreThresholds { good, fair }
    }

    /// The signal in a score by name, if it is reported at all.
    fn signal<'a>(score: &'a ResilienceScore, name: &str) -> Option<&'a ScoreSignal> {
        score
            .signals
            .as_ref()?
            .iter()
            .find(|signal| signal.name == name)
    }

    /// RULE: a score at or above the GOOD band's lowest score is GOOD, one at or above the
    /// FAIR band's is FAIR, and one below the stated bounds NEEDS_ATTENTION; a bound the
    /// configuration does not state names no boundary, and with neither stated there are no
    /// bands to place a score in.
    ///
    /// The rows span both published ends of `ScoreThresholds` (`range 0..100`), each stated
    /// bound exactly and just below it, and each combination of stated bounds.
    #[test]
    fn a_band_is_the_range_above_its_own_lowest_score() {
        let cases: [(&str, f64, Option<ScoreThresholds>, Option<&str>); 13] = [
            ("no thresholds at all", 75.0, None, None),
            (
                "both bounds, a perfect score",
                100.0,
                Some(thresholds(Some(80), Some(50))),
                Some(SCORE_BAND_GOOD),
            ),
            (
                "both bounds, exactly the GOOD bound",
                80.0,
                Some(thresholds(Some(80), Some(50))),
                Some(SCORE_BAND_GOOD),
            ),
            (
                "both bounds, just below the GOOD bound",
                79.9,
                Some(thresholds(Some(80), Some(50))),
                Some(SCORE_BAND_FAIR),
            ),
            (
                "both bounds, exactly the FAIR bound",
                50.0,
                Some(thresholds(Some(80), Some(50))),
                Some(SCORE_BAND_FAIR),
            ),
            (
                "both bounds, just below the FAIR bound",
                49.9,
                Some(thresholds(Some(80), Some(50))),
                Some(SCORE_BAND_NEEDS_ATTENTION),
            ),
            (
                "both bounds, the lowest score there is",
                0.0,
                Some(thresholds(Some(80), Some(50))),
                Some(SCORE_BAND_NEEDS_ATTENTION),
            ),
            (
                "the GOOD bound at the range's ceiling, a perfect score",
                100.0,
                Some(thresholds(Some(100), None)),
                Some(SCORE_BAND_GOOD),
            ),
            (
                "the GOOD bound at the range's ceiling, just below it",
                99.9,
                Some(thresholds(Some(100), None)),
                Some(SCORE_BAND_NEEDS_ATTENTION),
            ),
            (
                "the GOOD bound at the range's floor",
                0.0,
                Some(thresholds(Some(0), None)),
                Some(SCORE_BAND_GOOD),
            ),
            (
                "only the FAIR bound, above it",
                60.0,
                Some(thresholds(None, Some(50))),
                Some(SCORE_BAND_FAIR),
            ),
            (
                "only the FAIR bound, below it",
                40.0,
                Some(thresholds(None, Some(50))),
                Some(SCORE_BAND_NEEDS_ATTENTION),
            ),
            (
                "a thresholds block stating neither bound",
                75.0,
                Some(thresholds(None, None)),
                None,
            ),
        ];
        for (case, score, bounds, expected) in cases {
            let band = band_for(score, bounds.as_ref());
            assert_eq!(
                band, expected,
                "case {case:?}: expected band {expected:?} for score {score}, got {band:?}"
            );
            if let Some(band) = band {
                assert!(
                    SCORE_BAND_VALUES.contains(&band),
                    "case {case:?}: {band:?} is not one of the modelled bands \
                     {SCORE_BAND_VALUES:?}"
                );
            }
        }
    }

    /// RULE: only the signals a configuration ENABLES are part of a score — a signal whose
    /// settings are absent, or state no status, or state `DISABLED`, is not reported — and
    /// each reported signal carries the weight the configuration gave it.
    #[test]
    fn a_score_reports_the_signals_the_configuration_enables() {
        let record = service_record();
        let cases: [SignalCase; 5] = [
            (
                "no signal configured at all",
                configured(None, None, None, None, None),
                Vec::new(),
            ),
            (
                "one signal enabled",
                configured(None, None, None, None, Some((SCORING_ENABLED, 40))),
                vec![(SIGNAL_TEST_RUN_SUCCESS_RATE, 40)],
            ),
            (
                "one signal configured but disabled",
                configured(None, None, None, None, Some((SCORING_DISABLED, 40))),
                Vec::new(),
            ),
            (
                "two signals enabled, one of them disabled",
                configured(
                    Some((SCORING_ENABLED, 25)),
                    Some((SCORING_DISABLED, 25)),
                    None,
                    None,
                    Some((SCORING_ENABLED, 50)),
                ),
                vec![
                    (SIGNAL_FAILURE_MODE_FINDING_SEVERITY, 25),
                    (SIGNAL_TEST_RUN_SUCCESS_RATE, 50),
                ],
            ),
            (
                "every modelled signal enabled",
                configured(
                    Some((SCORING_ENABLED, 20)),
                    Some((SCORING_ENABLED, 20)),
                    Some((SCORING_ENABLED, 20)),
                    Some((SCORING_ENABLED, 20)),
                    Some((SCORING_ENABLED, 20)),
                ),
                SCORE_SIGNAL_NAME_VALUES
                    .iter()
                    .map(|name| (*name, 20))
                    .collect(),
            ),
        ];
        for (case, signals, expected) in cases {
            let score = resilience_score(&record, Some(&signals), None);
            let reported: Vec<(&str, i32)> = score
                .signals
                .as_deref()
                .unwrap_or_default()
                .iter()
                .map(|signal| (signal.name.as_str(), signal.weight))
                .collect();
            let mut sorted = reported.clone();
            sorted.sort_unstable();
            let mut wanted = expected.clone();
            wanted.sort_unstable();
            assert_eq!(
                sorted, wanted,
                "case {case:?}: expected the signals {wanted:?}, got {reported:?}"
            );
        }
    }

    /// RULE: a signal the store holds no data behind reports `INSUFFICIENT_DATA` with no
    /// sub-score and no details, and takes no part in the score — so a configuration that
    /// enables only such signals leaves the service with no score and no band.
    #[test]
    fn a_signal_with_nothing_behind_it_is_not_scored() {
        // Every signal is enabled, over a service with no findings and no test runs.
        let record = service_record();
        let signals = configured(
            Some((SCORING_ENABLED, 20)),
            Some((SCORING_ENABLED, 20)),
            Some((SCORING_ENABLED, 20)),
            Some((SCORING_ENABLED, 20)),
            Some((SCORING_ENABLED, 20)),
        );
        let score = resilience_score(&record, Some(&signals), Some(&thresholds(Some(80), Some(50))));
        for name in SCORE_SIGNAL_NAME_VALUES {
            let reported = signal(&score, name)
                .unwrap_or_else(|| panic!("case {name:?}: the enabled signal is not reported"));
            assert_eq!(
                reported.status, SIGNAL_STATUS_INSUFFICIENT_DATA,
                "case {name:?}: nothing is stored behind it, so expected \
                 {SIGNAL_STATUS_INSUFFICIENT_DATA}, got {:?}",
                reported.status
            );
            assert!(
                reported.sub_score.is_none() && reported.details.is_none(),
                "case {name:?}: an unmeasured signal reports no sub-score and no details, \
                 got {:?} / {:?}",
                reported.sub_score,
                reported.details
            );
        }
        assert!(
            score.score.is_none() && score.band.is_none(),
            "case \"nothing measured\": expected no score and no band, got {:?} / {:?}",
            score.score,
            score.band
        );
    }

    /// RULE: the score is the sub-scores of the MEASURED signals weighted by the weights the
    /// configuration gives them — a signal with no weight carries none of it, and with no
    /// weighted measured signal there is no score at all.
    ///
    /// The rows span the two signals this store measures, each weight at the ends and the
    /// middle of `SignalWeight`'s `range 0..100`, and a service whose counters make the two
    /// sub-scores differ (3 of 4 findings resolved, 1 of 4 test runs passed).
    #[test]
    fn the_score_is_the_measured_sub_scores_weighted() {
        let record = service_with(4, 1, 1, 3);
        let cases: [(&str, i32, i32, Option<f64>); 6] = [
            ("the resolution rate alone", 100, 0, Some(75.0)),
            ("the test run success rate alone", 0, 100, Some(25.0)),
            ("both, weighted equally", 50, 50, Some(50.0)),
            ("both, three parts to one", 75, 25, Some(62.5)),
            ("both at the weight range's ceiling", 100, 100, Some(50.0)),
            ("both at the weight range's floor", 0, 0, None),
        ];
        for (case, resolution_weight, testing_weight, expected) in cases {
            let signals = configured(
                None,
                Some((SCORING_ENABLED, resolution_weight)),
                None,
                None,
                Some((SCORING_ENABLED, testing_weight)),
            );
            let score = resilience_score(&record, Some(&signals), None);
            match (score.score, expected) {
                (Some(actual), Some(expected)) => assert!(
                    (actual - expected).abs() < f64::EPSILON,
                    "case {case:?}: expected a score of {expected}, got {actual}"
                ),
                (actual, expected) => assert_eq!(
                    actual, expected,
                    "case {case:?}: expected a score of {expected:?}, got {actual:?}"
                ),
            }
            // Each measured signal reports its own sub-score and the counters behind it.
            for (name, sub_score) in [
                (SIGNAL_FAILURE_MODE_FINDING_RESOLUTION_RATE, 75.0),
                (SIGNAL_TEST_RUN_SUCCESS_RATE, 25.0),
            ] {
                let reported = signal(&score, name)
                    .unwrap_or_else(|| panic!("case {case:?}: {name} is not reported"));
                assert_eq!(
                    reported.status, SIGNAL_STATUS_SCORED,
                    "case {case:?}: {name} is measured from stored counters, so expected \
                     {SIGNAL_STATUS_SCORED}, got {:?}",
                    reported.status
                );
                assert_eq!(
                    reported.sub_score,
                    Some(sub_score),
                    "case {case:?}: expected {name} to sub-score {sub_score}, got {:?}",
                    reported.sub_score
                );
                assert!(
                    reported.details.is_some(),
                    "case {case:?}: a measured signal reports the data behind it, \
                     {name} reported none"
                );
            }
        }
    }

    /// RULE: a signal is measured from the service's own stored counters, so the sub-score
    /// follows those counters — including the two ends, nothing passed and everything
    /// passed.
    #[test]
    fn a_measured_sub_score_follows_the_stored_counters() {
        let cases: [CounterCase; 5] = [
            ("no runs and no findings", 0, 0, 0, 0, None, None),
            ("every run passed, every finding resolved", 3, 3, 0, 2, Some(100.0), Some(100.0)),
            ("no run passed, no finding resolved", 3, 0, 2, 0, Some(0.0), Some(0.0)),
            ("half of each", 4, 2, 2, 2, Some(50.0), Some(50.0)),
            ("runs but no findings", 5, 4, 0, 0, Some(80.0), None),
        ];
        for (case, total, passed, open, resolved, expected_testing, expected_resolution) in cases {
            let record = service_with(total, passed, open, resolved);
            let signals = configured(
                None,
                Some((SCORING_ENABLED, 50)),
                None,
                None,
                Some((SCORING_ENABLED, 50)),
            );
            let score = resilience_score(&record, Some(&signals), None);
            for (name, expected) in [
                (SIGNAL_TEST_RUN_SUCCESS_RATE, expected_testing),
                (
                    SIGNAL_FAILURE_MODE_FINDING_RESOLUTION_RATE,
                    expected_resolution,
                ),
            ] {
                let reported = signal(&score, name)
                    .unwrap_or_else(|| panic!("case {case:?}: {name} is not reported"));
                assert_eq!(
                    reported.sub_score, expected,
                    "case {case:?}: expected {name} to sub-score {expected:?}, got {:?}",
                    reported.sub_score
                );
            }
        }
    }

    /// RULE: the active configuration's `source` is where it came from, read off the scope
    /// it was written with — an organization's standard is the organization's, a
    /// configuration written for the account is the account's own — and everything else a
    /// reader reports is what was written.
    #[test]
    fn the_configurations_source_follows_its_scope() {
        let written = configured(None, None, None, None, Some((SCORING_ENABLED, 60)));
        let cases: [(&str, &str, &str); 2] = [
            ("written for the account", SCORING_SCOPE_ACCOUNT, SCORING_SOURCE_SELF),
            (
                "written as the organization's standard",
                SCORING_SCOPE_ORG_STANDARD,
                SCORING_SOURCE_ORG,
            ),
        ];
        for (case, scope, expected) in cases {
            let record = ScoringConfigurationRecord {
                status: SCORING_ENABLED.to_string(),
                scope: scope.to_string(),
                signals: Some(written.clone()),
                score_thresholds: Some(thresholds(Some(80), Some(50))),
                updated_at: SystemTime::UNIX_EPOCH,
            };
            let reported = record.to_scoring_configuration();
            assert_eq!(
                reported.source.as_deref(),
                Some(expected),
                "case {case:?}: expected source {expected:?}, got {:?}",
                reported.source
            );
            assert_eq!(
                (reported.status.as_str(), reported.scope.as_deref()),
                (SCORING_ENABLED, Some(scope)),
                "case {case:?}: a reader reports the status and scope that were written"
            );
            assert_eq!(
                signal_settings(reported.signals.as_ref()),
                signal_settings(Some(&written)),
                "case {case:?}: a reader reports the signal settings that were written"
            );
        }
        // An account that has never written one has scoring off, and nothing else to
        // report about how it is configured.
        let default = default_scoring_configuration();
        assert_eq!(
            default.status, SCORING_DISABLED,
            "case \"never configured\": expected {SCORING_DISABLED}, got {:?}",
            default.status
        );
        assert!(
            default.scope.is_none()
                && default.source.is_none()
                && default.signals.is_none()
                && default.score_thresholds.is_none()
                && default.updated_at.is_none(),
            "case \"never configured\": nothing has configured scoring, so nothing about \
             its configuration is reported, got {default:?}"
        );
    }

    /// RULE: two configurations are the same configuration when every setting that decides
    /// a score matches — which is what tells a put that CHANGED the account's scoring from
    /// one that re-stated what was already there.
    #[test]
    fn a_configuration_differs_by_any_setting_that_decides_a_score() {
        let stored = ScoringConfigurationRecord {
            status: SCORING_ENABLED.to_string(),
            scope: SCORING_SCOPE_ACCOUNT.to_string(),
            signals: Some(configured(
                None,
                Some((SCORING_ENABLED, 40)),
                None,
                None,
                Some((SCORING_ENABLED, 60)),
            )),
            score_thresholds: Some(thresholds(Some(80), Some(50))),
            updated_at: SystemTime::UNIX_EPOCH,
        };
        let mut restated = stored.clone();
        // A later instant is not a different configuration: `updatedAt` says when it was
        // written, not how it scores.
        restated.updated_at = SystemTime::UNIX_EPOCH + Duration::from_secs(60);
        let cases: [(&str, ScoringConfigurationRecord, bool); 6] = [
            ("the same settings, written later", restated, true),
            (
                "scoring turned off",
                ScoringConfigurationRecord {
                    status: SCORING_DISABLED.to_string(),
                    ..stored.clone()
                },
                false,
            ),
            (
                "a different scope",
                ScoringConfigurationRecord {
                    scope: SCORING_SCOPE_ORG_STANDARD.to_string(),
                    ..stored.clone()
                },
                false,
            ),
            (
                "one signal weighted differently",
                ScoringConfigurationRecord {
                    signals: Some(configured(
                        None,
                        Some((SCORING_ENABLED, 41)),
                        None,
                        None,
                        Some((SCORING_ENABLED, 60)),
                    )),
                    ..stored.clone()
                },
                false,
            ),
            (
                "one more signal enabled",
                ScoringConfigurationRecord {
                    signals: Some(configured(
                        Some((SCORING_ENABLED, 10)),
                        Some((SCORING_ENABLED, 40)),
                        None,
                        None,
                        Some((SCORING_ENABLED, 60)),
                    )),
                    ..stored.clone()
                },
                false,
            ),
            (
                "a band boundary moved",
                ScoringConfigurationRecord {
                    score_thresholds: Some(thresholds(Some(90), Some(50))),
                    ..stored.clone()
                },
                false,
            ),
        ];
        for (case, other, expected) in cases {
            let same = stored.same_settings(&other);
            assert_eq!(
                same, expected,
                "case {case:?}: expected same_settings to be {expected}, got {same}"
            );
        }
    }

    /// RULE: a `scoreThresholds` pair whose GOOD floor sits below its FAIR floor states two
    /// contradictory orders of the same bands, so it is refused; a pair that states one
    /// bound, or none, states no order to break.
    #[test]
    fn contradictory_score_thresholds_are_refused() {
        let cases: [(&str, Option<ScoreThresholds>, bool); 7] = [
            ("no thresholds at all", None, false),
            ("neither bound stated", Some(thresholds(None, None)), false),
            ("only the GOOD bound", Some(thresholds(Some(80), None)), false),
            ("only the FAIR bound", Some(thresholds(None, Some(50))), false),
            ("GOOD above FAIR", Some(thresholds(Some(80), Some(50))), false),
            ("the two bounds equal", Some(thresholds(Some(50), Some(50))), false),
            ("GOOD below FAIR", Some(thresholds(Some(50), Some(80))), true),
        ];
        for (case, bounds, refused) in cases {
            let rejection = score_thresholds_rejection(bounds.as_ref());
            assert_eq!(
                rejection.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {rejection:?}"
            );
            if let Some(rejection) = rejection {
                assert_eq!(
                    rejection.message, SCORE_THRESHOLDS_OUT_OF_ORDER_MESSAGE,
                    "case {case:?}: expected the refusal's fixed sentence, got {:?}",
                    rejection.message
                );
                let named: Vec<String> = rejection
                    .field_list
                    .unwrap_or_default()
                    .into_iter()
                    .map(|field| field.name)
                    .collect();
                assert_eq!(
                    named,
                    vec![SCORE_THRESHOLDS_GOOD_FIELD.to_string()],
                    "case {case:?}: the refusal names the member that broke the rule, \
                     got {named:?}"
                );
            }
        }
    }
}

