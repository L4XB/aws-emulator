// SPDX-License-Identifier: CC0-1.0

//! Opt-in execution for a trusted embedding application with an isolated runtime.
//! Only the embedder can attach a runner. A service request cannot install one.
//! The caller drives a serial clock and must visit every scheduled interval.

use super::{
    new_uuid, run_metrics, schedule_frequency_in_seconds, service_state, CanaryRunState,
    CanaryState, RunOutcome, StoredCanary, StoredCode, StoredRun, StoredRunConfig, RUN_SETTLE,
};
use std::time::{Duration, SystemTime};

/// The only data crossing the service-to-runtime interface. No caller credentials.
#[derive(Debug, Clone)]
pub struct Invocation {
    pub name: String,
    pub run_id: String,
    pub code: StoredCode,
    pub role: String,
    pub engine_arn: String,
    pub config: StoredRunConfig,
    pub artifacts: String,
    pub runtime: String,
}

impl Invocation {
    pub fn from_record(canary: &StoredCanary, run_id: String) -> Self {
        Self {
            name: canary.name.clone(),
            run_id,
            code: canary.code.clone(),
            role: canary.execution_role_arn.clone(),
            engine_arn: canary.engine_arn.clone(),
            config: canary.run_config.clone(),
            artifacts: canary.artifact_s3_location.clone(),
            runtime: canary.runtime_version.clone(),
        }
    }
}

/// The runner owns the script execution and report write. Either failure fails the run.
#[derive(Clone, Copy, Debug)]
pub struct Runtime {
    pub version: &'static str,
    pub execute: fn(&Invocation) -> Result<(), &'static str>,
}

impl Runtime {
    pub fn perform(self, job: &Invocation) -> RunOutcome {
        match (self.execute)(job) {
            Ok(()) => RunOutcome::passed(),
            Err(reason) => RunOutcome::execution_failure(reason),
        }
    }
}

fn due(
    expression: &str,
    previous: SystemTime,
    now: SystemTime,
    stop: Option<SystemTime>,
) -> Result<Option<SystemTime>, &'static str> {
    let Some(seconds) = schedule_frequency_in_seconds(expression) else {
        return Ok(None);
    };
    let step = Duration::from_secs(u64::try_from(seconds).map_err(|_| "negative rate")?);
    let at = previous.checked_add(step).ok_or("time overflow")?;
    if at > now || stop.is_some_and(|end| at >= end) {
        return Ok(None);
    }
    if now.duration_since(at).is_ok_and(|lag| lag >= step) {
        return Err("unobserved schedule interval");
    }
    Ok(Some(at))
}

/// Execute at most one due occurrence, on the same history used by GetCanaryRuns.
/// This is an explicit, single-driver clock for embedded testing. It never sleeps
/// or fabricates a sequence of historical successes from today's input.
pub fn advance<E: Send + Sync + 'static>(
    engine: &E,
    name: &str,
    now: SystemTime,
) -> Result<Option<String>, &'static str> {
    let state = service_state(engine).ok_or("missing service state")?;
    let (at, previous_id, modified, job, runtime) = {
        let mut store = state.lock();
        store.settle(now);
        run_metrics::publish_finished_runs(engine, &mut store);
        let canary = store.canaries.get(name).ok_or("unknown canary")?;
        if canary.state != CanaryState::Running {
            return Ok(None);
        }
        let runtime = store
            .external_runtime
            .filter(|rt| rt.version == canary.runtime_version)
            .ok_or("no installed execution runtime")?;
        let previous = canary
            .runs
            .iter()
            .find(|r| r.dry_run_id.is_none())
            .ok_or("missing first run")?;
        if previous.state == CanaryRunState::Running {
            return Ok(None);
        }
        let Some(at) = due(
            &canary.schedule.expression,
            previous.started,
            now,
            canary.stop_due,
        )?
        else {
            return Ok(None);
        };
        (
            at,
            previous.id.clone(),
            canary.last_modified,
            Invocation::from_record(canary, new_uuid()),
            runtime,
        )
    };
    let finished = at.checked_add(RUN_SETTLE).ok_or("time overflow")?;
    let outcome = runtime.perform(&job);
    let mut store = state.lock();
    let canary = store.canaries.get_mut(name).ok_or("canary removed")?;
    if canary.state != CanaryState::Running
        || canary.last_modified != modified
        || canary
            .runs
            .iter()
            .find(|r| r.dry_run_id.is_none())
            .map(|r| &r.id)
            != Some(&previous_id)
    {
        return Err("canary changed during execution");
    }
    canary.begin_run(StoredRun {
        id: job.run_id.clone(),
        name: job.name,
        state: CanaryRunState::Running,
        state_reason: None,
        state_reason_code: None,
        started: at,
        completed: None,
        outcome_due: Some(finished),
        outcome: Some(outcome),
        metric_timestamp: Some(finished),
        artifact_s3_location: job.artifacts,
        dry_run_id: None,
    });
    store.settle(now);
    run_metrics::publish_finished_runs(engine, &mut store);
    Ok(Some(job.run_id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::UNIX_EPOCH;

    #[test]
    fn only_a_due_interval_may_execute() {
        let interval = "rate(5 minutes)";
        let start = UNIX_EPOCH;
        let at = start + Duration::from_secs(300);
        assert_eq!(
            due(interval, start, at - Duration::from_nanos(1), None),
            Ok(None)
        );
        assert_eq!(due(interval, start, at, None), Ok(Some(at)));
        assert_eq!(due(interval, at, at, None), Ok(None));
        assert_eq!(due(interval, start, at, Some(at)), Ok(None));
        assert!(due(interval, start, at + Duration::from_secs(300), None).is_err());
    }

    #[test]
    fn zero_rate_and_different_intervals() {
        let start = UNIX_EPOCH;
        let hour = start + Duration::from_secs(3600);
        assert_eq!(due("rate(0 hour)", start, hour, None), Ok(None));
        assert_eq!(due("rate(1 hour)", start, hour, None), Ok(Some(hour)));
        assert_eq!(
            due(
                "rate(6 minutes)",
                start,
                start + Duration::from_secs(300),
                None
            ),
            Ok(None)
        );
    }
}
