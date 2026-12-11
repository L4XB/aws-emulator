// SPDX-License-Identifier: CC0-1.0

//! POINT-IN-TIME RECOVERY: how far back a cluster can be recovered to, and the
//! source a cluster was created FROM.
//!
//! A cluster carries a recovery period — "the number of days that you can recover
//! the cluster to an earlier point in time… A value of 0 means that the cluster is
//! opted out of point-in-time recovery" (`smithy_query(query="shape",
//! shape="RecoveryDetails")`) — and that one number decides everything three
//! operations report about recovery, so the window it opens is derived here once:
//!
//! * the window of a LIVE cluster reaches from [`recovery_details`]'s
//!   `earliestRecoverableTime` to now, which is the span a point in time has to
//!   fall in for a create to be made from that cluster
//!   ([`is_within_the_recovery_window`]);
//! * the window of a DELETED cluster stops at its deletion and closes a recovery
//!   period after it — "the time when the recovery window of a deleted cluster
//!   closes: its deletion time plus its recovery period. After this time, you can
//!   no longer recover the cluster" — which is what [`recovery_window_open`]
//!   answers and what keeps such a cluster readable, and its data restorable,
//!   until then.
//!
//! The SOURCE is the other half: `CreateCluster`'s `source` names "the data to
//! create the cluster from… The new cluster is `CREATING` until its data is
//! restored. While it is, *GetCluster* returns its progress in
//! `creationProgressPercent`" (`smithy_query(query="doc",
//! shape="CreateClusterInput", member="source")`). So the point in time the
//! request names is read here ([`requested_point_in_time`]), the cluster the
//! request names is resolved by the store
//! ([`crate::state::ComAmazonawsDsqlDsqlState::source_cluster`]), the source the
//! created cluster reports is rendered from its own record
//! ([`reported_source`]) and the progress of the restore the clock owes it is
//! derived from that clock ([`creation_progress_percent`]) — none of them from
//! the request.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::ops::types::{
    ClusterSource, ClusterSourceDetails, PointInTimeSourceDetails, PointInTimeTarget,
    RecoveryDetails,
};

use super::{Cluster, PendingTransition, SETTLE_AFTER, STATUS_CREATING, STATUS_DELETED};

/// One day of a recovery period. `RecoveryPeriodInDays` counts the window in
/// DAYS (`@range(min: 0, max: 35)`), so a period of `n` reaches back `n` of
/// these.
pub const RECOVERY_DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// The recovery period a cluster created without a `recoveryPeriodInDays` and
/// without a `source` holds: "if you don't specify `recoveryPeriodInDays` and you
/// create a new cluster, it defaults to 0" (`smithy_query(query="doc",
/// shape="CreateClusterInput", member="recoveryPeriodInDays")`) — a cluster opted
/// out of point-in-time recovery.
pub const DEFAULT_RECOVERY_PERIOD_IN_DAYS: i32 = 0;

/// The `ClusterStatusReasonCode` a cluster whose creation from a source could not
/// be performed reports, spelled as the enum spells it on the wire
/// (`smithy_query(query="shape", shape="ClusterStatusReasonCode")`).
///
/// The two below are the ones this service can establish about a restore it was
/// asked for: the point in time falling outside the source cluster's recovery
/// window — "the point in time is outside the source cluster's recovery window" —
/// and the restore itself failing, which is nothing about the request. The rest
/// are about a key KMS reports inaccessible or about the peer clusters of a
/// multi-Region cluster restored in several Regions at once, and no answer
/// grounds them here, so nothing reports them.
pub const STATUS_REASON_SOURCE_TIME_OUT_OF_RANGE: &str = "SOURCE_TIME_OUT_OF_RANGE";
/// See [`STATUS_REASON_SOURCE_TIME_OUT_OF_RANGE`].
pub const STATUS_REASON_INTERNAL_ERROR: &str = "INTERNAL_ERROR";

/// The recovery period a created cluster holds: the one the request named, the
/// SOURCE cluster's when the request names a source and no period of its own, and
/// [`DEFAULT_RECOVERY_PERIOD_IN_DAYS`] otherwise.
///
/// "If you don't specify `recoveryPeriodInDays` and you create a new cluster, it
/// defaults to 0. If you create a cluster from a source and don't specify it, the
/// new cluster copies the source cluster's recovery period"
/// (`smithy_query(query="doc", shape="CreateClusterInput",
/// member="recoveryPeriodInDays")`).
#[must_use]
pub fn created_recovery_period(requested: Option<i32>, source_period: Option<i32>) -> i32 {
    requested
        .or(source_period)
        .unwrap_or(DEFAULT_RECOVERY_PERIOD_IN_DAYS)
}

/// The `recoveryDetails` a read of `cluster` reports at `now`: its recovery
/// period, the earliest point it can be recovered to, and — for a deleted cluster
/// — the instant its recovery window closes.
///
/// * `recoveryPeriodInDays` is the cluster's own setting, which is `@required` in
///   the structure, so a cluster opted out of point-in-time recovery reports the
///   structure with a period of 0 rather than no structure at all.
/// * `earliestRecoverableTime` is "the earliest point in time that you can recover
///   the cluster to. Absent when `recoveryPeriodInDays` is 0": a recovery period
///   back from where the window ENDS, and never before the cluster existed.
/// * `recoverableUntil` is "present only when the status is `DELETED`", and is
///   that cluster's deletion time plus its recovery period.
#[must_use]
pub fn recovery_details(cluster: &Cluster, now: SystemTime) -> RecoveryDetails {
    let period = recovery_period(cluster);
    RecoveryDetails {
        earliest_recoverable_time: earliest_recoverable_time(cluster, now)
            .map(::aws_smithy_types::DateTime::from),
        recovery_period_in_days: cluster.recovery_period_in_days,
        recoverable_until: cluster
            .deletion_time
            .filter(|_| cluster.status == STATUS_DELETED)
            .map(|deleted_at| ::aws_smithy_types::DateTime::from(deleted_at + period)),
    }
}

/// The `recoveryDetails` the create of a cluster answered: the period the cluster
/// was created with, and the window that opens at the instant it was created.
///
/// A cluster created NOW has no earlier point of itself to recover to, so its
/// window reaches back exactly to its creation, and it is not deleted, so nothing
/// is closing it ([`recovery_details`] is the same answer read off a cluster that
/// has since lived on). Read by the create itself and by the retry of a create the
/// ledger recognised, so the two cannot report one cluster's window differently.
#[must_use]
pub fn created_recovery_details(created_at: SystemTime, period_in_days: i32) -> RecoveryDetails {
    RecoveryDetails {
        earliest_recoverable_time: (period_in_days > 0)
            .then(|| ::aws_smithy_types::DateTime::from(created_at)),
        recovery_period_in_days: period_in_days,
        recoverable_until: None,
    }
}

/// Whether `at` is a point in time `cluster` can be recovered to, as the window
/// stands at `now`.
///
/// "The point in time must be within the source cluster's recovery window"
/// (`smithy_query(query="shape", shape="PointInTimeSource")`): from the earliest
/// point the window reaches back to, up to where it ends — now for a live cluster,
/// and its deletion for a deleted one, since nothing happened to it after that. A
/// cluster opted out of point-in-time recovery has no window at all, so no point
/// in time is within it.
#[must_use]
pub fn is_within_the_recovery_window(cluster: &Cluster, at: SystemTime, now: SystemTime) -> bool {
    let Some(earliest) = earliest_recoverable_time(cluster, now) else {
        return false;
    };
    at >= earliest && at <= window_end(cluster, now)
}

/// Whether the recovery window of a DELETED cluster is still open at `now`, which
/// is what makes that cluster readable and its data restorable.
///
/// A cluster nobody has deleted has no closing window; a deleted cluster's closes
/// a recovery period after its deletion, so a deleted cluster opted out of
/// point-in-time recovery has none open at all.
#[must_use]
pub fn recovery_window_open(cluster: &Cluster, now: SystemTime) -> bool {
    cluster
        .deletion_time
        .is_some_and(|deleted_at| now < deleted_at + recovery_period(cluster))
}

/// The earliest point in time `cluster` can be recovered to at `now`, or `None`
/// for a cluster opted out of point-in-time recovery.
///
/// A recovery period back from where the cluster's window ends, and never further
/// back than the cluster's own creation: there is no earlier point of a cluster to
/// recover to.
#[must_use]
pub fn earliest_recoverable_time(cluster: &Cluster, now: SystemTime) -> Option<SystemTime> {
    let period = recovery_period(cluster);
    if period.is_zero() {
        return None;
    }
    let reaches_back_to = window_end(cluster, now)
        .checked_sub(period)
        .unwrap_or(UNIX_EPOCH);
    Some(reaches_back_to.max(cluster.creation_time))
}

/// Where `cluster`'s recovery window ENDS: now for a live cluster, and its
/// deletion time for a deleted one — a deleted cluster changed no further, so
/// nothing past that instant is a point of it.
fn window_end(cluster: &Cluster, now: SystemTime) -> SystemTime {
    cluster.deletion_time.unwrap_or(now)
}

/// `cluster`'s recovery period as a duration. A negative value is no window: the
/// member is modelled `@range(min: 0, max: 35)`, so only a caller that reached a
/// handler some other way can hold one.
fn recovery_period(cluster: &Cluster) -> Duration {
    RECOVERY_DAY * u32::try_from(cluster.recovery_period_in_days).unwrap_or_default()
}

/// The `source` a read of `cluster` reports: the ARN of the cluster it was created
/// from, or `None` for a cluster created empty.
///
/// `ClusterSourceDetails` "contains information about the source that you created a
/// cluster from, including the source cluster's ARN"
/// (`smithy_query(query="shape", shape="ClusterSourceDetails")`), and it is read
/// off the created cluster's own record: the source is what the cluster was made
/// from, so every read of that cluster reports the same one.
#[must_use]
pub fn reported_source(cluster: &Cluster) -> Option<ClusterSourceDetails> {
    let source_cluster_arn = cluster.source_cluster_arn.clone()?;
    Some(ClusterSourceDetails::pointInTime(PointInTimeSourceDetails {
        source_cluster_arn,
    }))
}

/// The cluster a `source` names and the point in its history the create asks for,
/// or `None` for a request that carries no source.
///
/// `ClusterSource` carries one member — "to create a cluster from a source
/// cluster's data at a point in time, specify `pointInTime`. If you don't specify a
/// source, the cluster is created empty" (`smithy_query(query="shape",
/// shape="ClusterSource")`) — so what a request names is the source cluster's id
/// or ARN together with that point in time. The point is `None` when the union's
/// target carries no instant this emulator can read, which the refusal of the
/// member reports.
#[must_use]
pub fn requested_point_in_time(source: &ClusterSource) -> (&str, Option<SystemTime>) {
    match source {
        ClusterSource::pointInTime(point_in_time) => (
            point_in_time.source_cluster_identifier.as_str(),
            target_instant(&point_in_time.target),
        ),
    }
}

/// The instant a `PointInTimeTarget` names.
///
/// The union "specifies a point in a source cluster's history, either as a
/// timestamp to millisecond precision or as a `Timespec` to nanosecond precision"
/// (`smithy_query(query="shape", shape="PointInTimeTarget")`), so both spell ONE
/// instant and the choice is only how precisely. A `Timespec` counts "whole
/// seconds since the Unix epoch" plus "nanoseconds after `seconds`"; a timestamp
/// carries its own epoch seconds and sub-second nanoseconds. `None` is a value
/// outside the instants this emulator can hold.
#[must_use]
pub fn target_instant(target: &PointInTimeTarget) -> Option<SystemTime> {
    match target {
        PointInTimeTarget::Timestamp(timestamp) => {
            let seconds = timestamp.secs();
            let nanoseconds = u64::from(timestamp.subsec_nanos());
            let whole = Duration::from_secs(seconds.unsigned_abs());
            if seconds < 0 {
                // An instant before the epoch: the sub-second part is still
                // counted FORWARD from the whole second, as the timestamp
                // carries it.
                UNIX_EPOCH
                    .checked_sub(whole)?
                    .checked_add(Duration::from_nanos(nanoseconds))
            } else {
                UNIX_EPOCH
                    .checked_add(whole)?
                    .checked_add(Duration::from_nanos(nanoseconds))
            }
        }
        PointInTimeTarget::Timespec(timespec) => UNIX_EPOCH
            .checked_add(Duration::from_secs(u64::try_from(timespec.seconds).ok()?))?
            .checked_add(Duration::from_nanos(u64::try_from(timespec.nanoseconds).ok()?)),
    }
}

/// The `creationProgressPercent` a read of `cluster` reports at `now`, or `None`
/// when the member does not apply.
///
/// "The percentage of the cluster's data restored so far when you create the
/// cluster from a source. Present only while a cluster that you create from a
/// source is `CREATING`" (`smithy_query(query="doc", shape="GetClusterOutput",
/// member="creationProgressPercent")`), so a cluster created empty reports none
/// however it is coming up, and one created from a source stops reporting it the
/// moment the clock has carried it out of `CREATING`.
///
/// The progress is read off that same clock: the restore is due at
/// [`PendingTransition::due_at`], a [`SETTLE_AFTER`] span after the create that
/// started it, so how far through that span `now` stands is how far the restore
/// has got. A cluster the clock owes nothing has nothing left to restore.
#[must_use]
pub fn creation_progress_percent(cluster: &Cluster, now: SystemTime) -> Option<i32> {
    if cluster.source_cluster_arn.is_none() || cluster.status != STATUS_CREATING {
        return None;
    }
    let Some(PendingTransition { due_at, .. }) = cluster.pending else {
        return Some(COMPLETE_PROGRESS_PERCENT);
    };
    let started_at = due_at.checked_sub(SETTLE_AFTER).unwrap_or(due_at);
    let elapsed = now
        .duration_since(started_at)
        .unwrap_or_default()
        .as_secs_f64();
    let span = SETTLE_AFTER.as_secs_f64();
    let through = if span > 0.0 { elapsed / span } else { 1.0 };
    Some(
        (through * f64::from(COMPLETE_PROGRESS_PERCENT))
            .round()
            .clamp(0.0, f64::from(COMPLETE_PROGRESS_PERCENT)) as i32,
    )
}

/// A restore that has nothing left to do, as `CreationProgressPercent` counts it
/// (`@range(min: 0, max: 100)`).
const COMPLETE_PROGRESS_PERCENT: i32 = 100;

/// Render a `source` into one fingerprint part, naming the source cluster and the
/// point in time it asks for, so two creates compare equal only when they ask for
/// the same data.
///
/// A member the request OMITS renders as the empty string
/// [`crate::state::fingerprint_optional`] reserves for it, and a member that is
/// there renders as a digest, which is never empty. The point in time is rendered
/// as the INSTANT it names and not as the union spelled it: the same instant
/// written as a timestamp and as a `Timespec` asks for the same point of the same
/// cluster ([`target_instant`]).
#[must_use]
pub fn fingerprint_source(source: Option<&ClusterSource>) -> String {
    match source {
        None => String::new(),
        Some(source) => {
            let (identifier, at) = requested_point_in_time(source);
            crate::state::fingerprint_sequence([
                identifier.to_string(),
                crate::state::fingerprint_optional(at.map(crate::state::encode_instant)),
            ])
        }
    }
}

#[cfg(test)]
mod tests {
    //! The window one recovery period opens, and the point in time a request's
    //! target names. What reaches the wire, for which request, is pinned over the
    //! service in `tests/all/cluster_point_in_time_recovery.rs`.

    use super::*;

    /// A cluster created `age` ago, holding `period` days of recovery, deleted
    /// `deleted_ago` ago when that is given.
    fn cluster(now: SystemTime, age: Duration, period: i32, deleted_ago: Option<Duration>) -> Cluster {
        Cluster {
            identifier: "aaaaaaaaaaaaaaaaaaaaaaaaaa".to_string(),
            vpc_endpoint_service_suffix: "abcd".to_string(),
            arn: "arn:aws:dsql:us-east-1:000000000000:cluster/aaaaaaaaaaaaaaaaaaaaaaaaaa"
                .to_string(),
            status: deleted_ago
                .map(|_| STATUS_DELETED.to_string())
                .unwrap_or_else(|| super::super::STATUS_ACTIVE.to_string()),
            creation_time: now - age,
            deletion_protection_enabled: false,
            kms_encryption_key: None,
            encryption_details: None,
            multi_region_properties: None,
            tags: Default::default(),
            metric_groups: Default::default(),
            policy: None,
            last_policy_version: 0,
            streams: Default::default(),
            pending: None,
            encryption_pending: None,
            recovery_period_in_days: period,
            source_cluster_arn: None,
            deletion_time: deleted_ago.map(|ago| now - ago),
            failure: None,
            database: None,
        }
    }

    /// The window reaches a recovery period back, never past the cluster's own
    /// creation, and a cluster opted out of recovery has none.
    #[test]
    fn the_window_reaches_a_recovery_period_back() {
        let now = SystemTime::now();
        let cases: [(i32, Duration, Option<Duration>); 4] = [
            // (period in days, the cluster's age, how far back the window reaches)
            (0, Duration::from_secs(3_600), None),
            (1, Duration::from_secs(3_600), Some(Duration::from_secs(3_600))),
            (1, RECOVERY_DAY * 10, Some(RECOVERY_DAY)),
            (35, RECOVERY_DAY * 100, Some(RECOVERY_DAY * 35)),
        ];
        for (period, age, reaches_back) in cases {
            let cluster = cluster(now, age, period, None);
            let expected = reaches_back.map(|back| now - back);
            let earliest = earliest_recoverable_time(&cluster, now);
            assert_eq!(
                earliest, expected,
                "case period {period} age {age:?}: expected {expected:?}, got {earliest:?}"
            );
            let details = recovery_details(&cluster, now);
            assert_eq!(
                details.recovery_period_in_days, period,
                "case period {period}: the reported period must be the cluster's, got {details:?}"
            );
            assert!(
                details.recoverable_until.is_none(),
                "case period {period}: a live cluster reports no closing window, got {details:?}"
            );
        }
    }

    /// A point in time inside the window is restorable; one before it, one after
    /// it and any point of a cluster opted out of recovery is not.
    #[test]
    fn only_a_point_inside_the_window_is_restorable() {
        let now = SystemTime::now();
        let recovering = cluster(now, RECOVERY_DAY * 10, 7, None);
        let opted_out = cluster(now, RECOVERY_DAY * 10, 0, None);
        let cases: [(&str, Duration, bool); 4] = [
            ("just inside the earliest point", RECOVERY_DAY * 7 - Duration::from_secs(1), true),
            ("in the middle of the window", RECOVERY_DAY * 3, true),
            ("at the end of the window", Duration::ZERO, true),
            ("a day before the window opens", RECOVERY_DAY * 8, false),
        ];
        for (case, ago, within) in cases {
            let at = now - ago;
            assert_eq!(
                is_within_the_recovery_window(&recovering, at, now),
                within,
                "case {case}: expected within = {within}"
            );
            assert!(
                !is_within_the_recovery_window(&opted_out, at, now),
                "case {case}: a cluster opted out of recovery has no window"
            );
        }
        assert!(
            !is_within_the_recovery_window(&recovering, now + Duration::from_secs(60), now),
            "case a point in the future: there is no such point of the cluster yet"
        );
    }

    /// A deleted cluster can be recovered until its deletion time plus its
    /// recovery period, and reports that instant; one opted out of recovery
    /// cannot be recovered at all.
    #[test]
    fn a_deleted_cluster_is_recoverable_until_its_window_closes() {
        let now = SystemTime::now();
        let cases: [(i32, Duration, bool); 5] = [
            // (period in days, how long ago it was deleted, still recoverable)
            (0, Duration::from_secs(1), false),
            (1, Duration::from_secs(1), true),
            (1, RECOVERY_DAY - Duration::from_secs(60), true),
            (1, RECOVERY_DAY + Duration::from_secs(60), false),
            (35, RECOVERY_DAY * 34, true),
        ];
        for (period, deleted_ago, open) in cases {
            let cluster = cluster(now, RECOVERY_DAY * 40, period, Some(deleted_ago));
            assert_eq!(
                recovery_window_open(&cluster, now),
                open,
                "case period {period} deleted {deleted_ago:?} ago: expected open = {open}"
            );
            let details = recovery_details(&cluster, now);
            let expected = cluster
                .deletion_time
                .map(|at| ::aws_smithy_types::DateTime::from(at + RECOVERY_DAY * u32::try_from(period).unwrap()));
            assert_eq!(
                details.recoverable_until, expected,
                "case period {period}: expected recoverableUntil {expected:?}, got {details:?}"
            );
        }
    }

    /// Both spellings of a point in time name the same instant, and so
    /// fingerprint alike.
    #[test]
    fn both_spellings_of_a_point_name_one_instant() {
        let cases: [(i64, u32); 4] = [(0, 0), (1, 500_000_000), (1_700_000_000, 0), (253_402_300_799, 999_999_999)];
        for (seconds, nanoseconds) in cases {
            let timestamp = PointInTimeTarget::Timestamp(
                ::aws_smithy_types::DateTime::from_secs_and_nanos(seconds, nanoseconds),
            );
            let timespec = PointInTimeTarget::Timespec(crate::ops::types::Timespec {
                seconds,
                nanoseconds: i32::try_from(nanoseconds).unwrap(),
            });
            let (left, right) = (target_instant(&timestamp), target_instant(&timespec));
            assert_eq!(
                left, right,
                "case {seconds}s {nanoseconds}ns: both spellings must name one instant, got {left:?} and {right:?}"
            );
            assert_eq!(
                left,
                Some(UNIX_EPOCH + Duration::new(u64::try_from(seconds).unwrap(), nanoseconds)),
                "case {seconds}s {nanoseconds}ns: expected the instant the target names"
            );
        }
    }

    /// The period a create holds: its own member, else the source's, else none.
    #[test]
    fn a_create_from_a_source_copies_its_period_unless_it_names_one() {
        let cases: [(Option<i32>, Option<i32>, i32); 5] = [
            (None, None, DEFAULT_RECOVERY_PERIOD_IN_DAYS),
            (Some(7), None, 7),
            (None, Some(14), 14),
            (Some(0), Some(14), 0),
            (Some(35), Some(1), 35),
        ];
        for (requested, source, expected) in cases {
            let period = created_recovery_period(requested, source);
            assert_eq!(
                period, expected,
                "case requested {requested:?} source {source:?}: expected {expected}, got {period}"
            );
        }
    }
}
