// SPDX-License-Identifier: CC0-1.0

//! The OUTCOME of a practice run: the verdict ARC reports for one, and when it reaches it.
//!
//! A practice run is a zonal shift ARC runs itself, and every read that reports one reports
//! the verdict it has reached — `practiceRunOutcome`, whose values the model enumerates and
//! documents (`PracticeRunOutcome`):
//!
//! * **PENDING** — "Outcome value when a practice run is in progress", so a run that is
//!   `ACTIVE` always carries it: there is a verdict member for every run, and a client
//!   polling for one can tell "running, no verdict yet" from a field nothing serves;
//! * **FAILED** — "Outcome value when the outcome alarm specified for the practice run
//!   configuration goes into an `ALARM` state during the practice run, and the practice run
//!   was not interrupted before it completed";
//! * **INTERRUPTED** — "Outcome value when the practice run was stopped before the expected
//!   30 minute zonal shift duration, or there was another problem with the practice run
//!   that created an inconclusive outcome", which is what a blocking alarm raised mid-run
//!   and a `CancelPracticeRun` each do;
//! * **SUCCEEDED** — "Outcome value when the outcome alarm specified for the practice run
//!   configuration does not go into an `ALARM` state during the practice run, and the
//!   practice run was not interrupted before it completed the expected 30 minute zonal
//!   shift".
//!
//! The alarms are Amazon CloudWatch's and their state is read where it LIVES
//! ([`super::alarms_in_alarm_state_of`]), never copied into this store: a run ends on the
//! alarm's own state at the instant the question is asked. ARC evaluates those alarms for
//! the whole length of a run, so the end an alarm owes is owed from the moment the alarm
//! went into the `ALARM` state, whether or not anybody called — which is why every
//! operation materialises what is owed ([`settle_practice_runs`]) before it reads or acts
//! on a shift, and no read can show one caller a practice run another caller would not also
//! see. Nothing else about a run is decided on a read: an outcome is written only where the
//! alarm state, or the clock, had already decided it.

use std::collections::BTreeSet;
use std::time::SystemTime;

use super::practice_run_shifts::{alarms_in_alarm_state_of, sounds};
use super::{
    ComAmazonawsArczonalshiftPercdataplaneState as ZonalShiftState, ShiftType, ZonalShiftStatus,
};
use crate::ops::types::PracticeRunConfiguration;

/// The outcome a practice run in progress reports (`PracticeRunOutcome`: `PENDING`).
pub const PRACTICE_RUN_OUTCOME_PENDING: &str = "PENDING";

/// The outcome of a run whose 30 minutes went by with no outcome alarm sounding and
/// nothing stopping it (`PracticeRunOutcome`: `SUCCEEDED`).
pub const PRACTICE_RUN_OUTCOME_SUCCEEDED: &str = "SUCCEEDED";

/// The outcome of a run the outcome alarm ended (`PracticeRunOutcome`: `FAILED`).
pub const PRACTICE_RUN_OUTCOME_FAILED: &str = "FAILED";

/// The outcome of a run that was stopped before its 30 minutes were up
/// (`PracticeRunOutcome`: `INTERRUPTED`).
pub const PRACTICE_RUN_OUTCOME_INTERRUPTED: &str = "INTERRUPTED";

/// How a practice run ENDS: the outcome ARC reports for it, and the status the shift takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PracticeRunEnd {
    /// The verdict (`PracticeRunOutcome`).
    pub outcome: &'static str,
    /// The status the shift reports once the run is over (`ZonalShiftStatus`).
    pub status: ZonalShiftStatus,
}

/// The end the alarms a configuration watches have already brought about, or `None` while
/// nothing they report ends the run.
///
/// Two of the enumerated outcomes are the alarms', in the order ARC takes them — the same
/// order a start reads them in ([`super::practice_run_blocker`]):
///
/// * an outcome alarm in the `ALARM` state ENDS the run and is the one thing that makes it
///   `FAILED` ("alarms that you specify that end a practice run when one or more of the
///   alarms is in an `ALARM` state", `PracticeRunConfiguration$outcomeAlarms`);
/// * a blocking alarm in the `ALARM` state STOPS the run before its 30 minutes are up,
///   which is an inconclusive end rather than a failed one, so the run is `INTERRUPTED`.
///
/// Either way the run is over, and a run ARC itself brought to an end reports the status of
/// a shift that is no longer running: `EXPIRED` ("The zonal shift has expired (the expiry
/// time was exceeded)", `ZonalShiftSummary$status`) — the same status a run whose 30
/// minutes simply went by reports, `CANCELED` being what a shift a CALLER canceled reports.
/// `red_alarms` holds the `alarmIdentifier`s CloudWatch reports in the `ALARM` state, read
/// before this store is locked.
#[must_use]
pub fn practice_run_end_due(
    configuration: &PracticeRunConfiguration,
    red_alarms: &BTreeSet<String>,
) -> Option<PracticeRunEnd> {
    if sounds(&configuration.outcome_alarms, red_alarms) {
        return Some(PracticeRunEnd {
            outcome: PRACTICE_RUN_OUTCOME_FAILED,
            status: ZonalShiftStatus::Expired,
        });
    }
    if sounds(
        configuration.blocking_alarms.as_deref().unwrap_or(&[]),
        red_alarms,
    ) {
        return Some(PracticeRunEnd {
            outcome: PRACTICE_RUN_OUTCOME_INTERRUPTED,
            status: ZonalShiftStatus::Expired,
        });
    }
    None
}

/// Materialise the practice-run ends the alarms have ALREADY brought about at `now`, so
/// every operation of this service sees the runs as they really are.
///
/// Three steps, and the two stores are never held at once: what the clock owes is
/// materialised under this store's lock
/// ([`ZonalShiftState::expire_due_shifts`]), the alarms every run in progress watches are
/// read out of the store that OWNS them with this one released, and the ends they bring
/// about are written back. A run nothing ended keeps the `PENDING` it has carried since it
/// started.
///
/// Called by every operation that reads or acts on a shift, before it locks the store.
pub fn settle_practice_runs<Eng: Send + Sync + 'static>(engine: &Eng, now: SystemTime) {
    let Some(state) = super::service_state(engine) else {
        return;
    };
    let in_progress = {
        let mut store = state.lock();
        // A run whose 30 minutes are up is over on the clock alone, which is also where its
        // SUCCEEDED verdict is written, so that sweep runs first: what is left is the runs
        // still going on.
        store.expire_due_shifts(now);
        store.practice_runs_in_progress()
    };
    if in_progress.is_empty() {
        return;
    }
    let watched: BTreeSet<String> = in_progress
        .iter()
        .flat_map(|(_, configuration)| {
            configuration
                .blocking_alarms
                .iter()
                .flatten()
                .chain(configuration.outcome_alarms.iter())
        })
        .map(|condition| condition.alarm_identifier.clone())
        .collect();
    let red_alarms = alarms_in_alarm_state_of(engine, &watched);
    if red_alarms.is_empty() {
        return;
    }
    let mut store = state.lock();
    for (zonal_shift_id, configuration) in &in_progress {
        let Some(end) = practice_run_end_due(configuration, &red_alarms) else {
            continue;
        };
        let Some(shift) = store.zonal_shifts.get_mut(zonal_shift_id) else {
            continue;
        };
        // The store was released while the alarms were read, so a run another caller ended
        // in between keeps the end it was given.
        if shift.status != ZonalShiftStatus::Active || shift.shift_type != ShiftType::PracticeRun {
            continue;
        }
        shift.status = end.status;
        shift.practice_run_outcome = Some(end.outcome.to_string());
    }
    // A run that ended here completed a shift, so this is one of the sites that bound the
    // store's completed records.
    store.prune_completed_shifts();
}

impl ZonalShiftState {
    /// Every practice run of this store that is still going on, with the practice run
    /// configuration ARC holds for the resource it runs against: the runs whose outcome the
    /// alarms that configuration names can still decide.
    ///
    /// A run whose resource holds no configuration at all is not reported: there are no
    /// alarms to read for it, so nothing can end it but the clock.
    #[must_use]
    pub fn practice_runs_in_progress(&self) -> Vec<(String, PracticeRunConfiguration)> {
        self.zonal_shifts
            .values()
            .filter(|shift| {
                shift.shift_type == ShiftType::PracticeRun
                    && shift.status == ZonalShiftStatus::Active
            })
            .filter_map(|shift| {
                self.practice_run_configuration(&shift.resource_identifier)
                    .map(|configuration| (shift.zonal_shift_id.clone(), configuration))
            })
            .collect()
    }
}
