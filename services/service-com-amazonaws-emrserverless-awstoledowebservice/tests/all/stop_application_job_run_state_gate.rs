// SPDX-License-Identifier: CC0-1.0

//! `StopApplication`'s job-run precondition, judged over the WHOLE `JobRunState` catalog.
//!
//! RULE: "All scheduled and running jobs must be completed or cancelled before stopping an
//! application." A stop is therefore admitted exactly when NO job run of the application is
//! in a state that is neither completed nor cancelled — a run that has finished, and a run
//! whose `CancelJobRun` has been ACCEPTED (`CANCELLING`, which the state enum names ahead of
//! the terminal `CANCELLED`), hold nothing open — and refused otherwise, naming exactly the
//! runs that are neither. An admitted stop then carries the application to the terminal
//! `STOPPED` on its own, within a span a polling client observes, and the application is
//! deletable from there, so the documented teardown converges.
//!
//! The rows differ along what the rule generalises over: the job run STATE the gate finds the
//! run in, spanning every value the enum admits — including the in-flight values no sequence
//! of calls leaves an application standing on for a test to look at — and, in the second
//! case, how many runs the application holds and how many of them block. That is what the
//! sibling suites cannot reach: `stop_application_after_cancel.rs` and
//! `concurrent_submission_teardown.rs` drive the submit → cancel → stop sequence over HTTP
//! and so only ever present the gate with the states that sequence produces.
//!
//! Every call goes through the real router (restJson1, SigV4 signing name `emr-serverless`),
//! and every wait is on a CONDITION, polled for until it holds or a generous deadline passes:
//! nothing here waits a span out and nothing asserts on elapsed time.

use std::time::{Duration, Instant};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_emrserverless_awstoledowebservice::state::ComAmazonawsEmrserverlessAwstoledowebserviceState;

use super::application_lifecycle::{
    cancel_job_run, create_application, delete_application, emulator_with_engine, get_application,
    get_job_run, minimal_create, minimal_job_run, start_application, start_job_run,
    stop_application, Answer,
};

/// How long a case polls for a state before it gives up. Generous: every state polled for
/// here is owed within one clock-owed transition span, so this budget is only ever spent on a
/// host that has stopped making progress.
const BUDGET: Duration = Duration::from_secs(60);

/// How often a case looks again while it polls.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The fixed sentence a stop refused on this precondition carries, up to and including the
/// colon the job run ids follow. Written out here rather than read from `crate::state`, so a
/// wrong sentence in `src/` cannot make this suite pass.
const NOT_CANCELLED_PREFIX: &str = "Application has job runs that are not completed or cancelled: ";

/// One row: the `JobRunState` the gate finds the application's single run in, and whether a
/// run in that state leaves the application stoppable.
struct Row {
    state: &'static str,
    stoppable: bool,
}

/// Every value of the `JobRunState` enum, with what the documented precondition says about a
/// run standing in it. Source:
/// `smithy_query(query="shape",shape="JobRunState")` — `SUBMITTED`, `PENDING`, `SCHEDULED`,
/// `RUNNING`, `SUCCESS`, `FAILED`, `CANCELLING`, `CANCELLED`, `QUEUED`; the catalog is written
/// out here rather than imported from `src/`, so a value dropped there cannot make this suite
/// pass. A run is "completed" in the three states a run never leaves, and "cancelled" from the
/// moment its cancellation was accepted; every other value names work still scheduled or
/// running.
const ROWS: &[Row] = &[
    Row {
        state: "SUBMITTED",
        stoppable: false,
    },
    Row {
        state: "PENDING",
        stoppable: false,
    },
    Row {
        state: "SCHEDULED",
        stoppable: false,
    },
    Row {
        state: "QUEUED",
        stoppable: false,
    },
    Row {
        state: "RUNNING",
        stoppable: false,
    },
    Row {
        state: "CANCELLING",
        stoppable: true,
    },
    Row {
        state: "CANCELLED",
        stoppable: true,
    },
    Row {
        state: "SUCCESS",
        stoppable: true,
    },
    Row {
        state: "FAILED",
        stoppable: true,
    },
];

/// Poll `GetApplication` until the application reports `want`.
async fn poll_until_state(router: &MultiServiceRouter, case: &str, application_id: &str, want: &str) {
    let deadline = Instant::now() + BUDGET;
    loop {
        let answer = get_application(router, application_id).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: GetApplication expected 200, got {} with {:?}",
            answer.status, answer.body
        );
        let state = answer
            .at("/application/state")
            .as_str()
            .unwrap_or_default()
            .to_string();
        if state == want {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the application must reach {want:?}, last saw {state:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// An application brought up to `STARTED`, polling for each state rather than waiting a span
/// out.
async fn started_application(router: &MultiServiceRouter, case: &str, token: &str) -> String {
    let created = create_application(router, minimal_create(token)).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateApplication expected 200, got {} with {:?}",
        created.status, created.body
    );
    let id = created
        .at("/applicationId")
        .as_str()
        .unwrap_or_default()
        .to_string();
    poll_until_state(router, case, &id, "CREATED").await;
    let started = start_application(router, &id).await;
    assert_eq!(
        started.status, 200,
        "case {case:?}: StartApplication expected 200, got {} with {:?}",
        started.status, started.body
    );
    poll_until_state(router, case, &id, "STARTED").await;
    id
}

/// Submit one job run and answer the id it was minted.
pub(crate) async fn submitted_job_run(
    router: &MultiServiceRouter,
    case: &str,
    application_id: &str,
    token: &str,
) -> String {
    let submitted = start_job_run(router, application_id, minimal_job_run(token)).await;
    assert_eq!(
        submitted.status, 200,
        "case {case:?}: StartJobRun expected 200, got {} with {:?}",
        submitted.status, submitted.body
    );
    submitted
        .at("/jobRunId")
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Park one job run on `state` with nothing owed, through the store the handlers share — the
/// same seam the application-status gate suite parks an application's own status on.
///
/// It is how a row presents the gate with a state no sequence of calls leaves a run standing
/// on: the clock moves a submitted run through its stages and its work settles it, so over
/// HTTP a reader finds it in whichever of them is current rather than in the one under test.
/// Every state is an ordinary value of the model's `JobRunState` enum and the gate has to
/// judge it like any other. The run is left owing nothing — no state change and no workload —
/// so the state a row parks it on is the state the gate finds.
pub(crate) fn park_job_run_on(
    engine: &engine::InMemoryEngine,
    application_id: &str,
    job_run_id: &str,
    state: &str,
) {
    let store = engine.state::<ComAmazonawsEmrserverlessAwstoledowebserviceState>();
    let mut store = store.lock();
    let record = store
        .applications
        .get_mut(application_id)
        .expect("the application the test created is in the store")
        .job_runs
        .get_mut(job_run_id)
        .expect("the job run the test submitted is in the store");
    record.pending.clear();
    record.workload_owed = false;
    record.workload_claimed = false;
    record.job_run.state = state.to_string();
}

/// The state one job run reports now, read back over HTTP.
pub(crate) async fn job_run_state(router: &MultiServiceRouter, application_id: &str, job_run_id: &str) -> String {
    get_job_run(router, application_id, job_run_id)
        .await
        .at("/jobRun/state")
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// What a stop refused on the precondition answers: the modelled client failure and the
/// sentence naming exactly `blocking`.
pub(crate) fn assert_refused(case: &str, answer: &Answer, blocking: &[String]) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: StopApplication expected 400, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        "ValidationException",
        "case {case:?}: expected ValidationException, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.at("/message"),
        json!(format!("{NOT_CANCELLED_PREFIX}{}", blocking.join(", "))),
        "case {case:?}: the refusal must name exactly the runs that are neither completed nor \
         cancelled, got {:?}",
        answer.at("/message")
    );
}

/// The whole catalog: a run in a state that is neither completed nor cancelled holds the
/// application open and is named by the refusal; a run in any other state leaves the stop
/// admitted, and the admitted stop carries the application to `STOPPED` and leaves it
/// deletable.
#[tokio::test]
async fn the_stop_precondition_is_judged_over_every_job_run_state() {
    for row in ROWS {
        let case = row.state;
        let (router, engine) = emulator_with_engine();
        let application_id = started_application(&router, case, "tok-gate").await;
        let job_run_id = submitted_job_run(&router, case, &application_id, "job-gate").await;
        park_job_run_on(&engine, &application_id, &job_run_id, row.state);

        let parked = job_run_state(&router, &application_id, &job_run_id).await;
        assert_eq!(
            parked, row.state,
            "case {case:?}: the run must stand in that state before the stop, got {parked:?}"
        );

        let stopped = stop_application(&router, &application_id).await;
        if row.stoppable {
            assert_eq!(
                stopped.status, 200,
                "case {case:?}: StopApplication must be admitted for a run that is completed or \
                 cancelled, got {} with {:?}",
                stopped.status, stopped.body
            );
            poll_until_state(&router, case, &application_id, "STOPPED").await;
            let deleted = delete_application(&router, &application_id).await;
            assert_eq!(
                deleted.status, 200,
                "case {case:?}: DeleteApplication expected 200, got {} with {:?}",
                deleted.status, deleted.body
            );
            let after = get_application(&router, &application_id).await;
            assert_eq!(
                after.at("/application/state"),
                json!("TERMINATED"),
                "case {case:?}: the deleted application must report the terminal state, got {:?}",
                after.at("/application/state")
            );
        } else {
            assert_refused(case, &stopped, std::slice::from_ref(&job_run_id));
            let after = get_application(&router, &application_id).await;
            assert_eq!(
                after.at("/application/state"),
                json!("STARTED"),
                "case {case:?}: a refused stop must change nothing, got {:?}",
                after.at("/application/state")
            );
            // ... and the run the refusal named is exactly the one the caller still has to
            // cancel: once its cancellation is accepted the same stop is admitted and the
            // application converges to STOPPED without anything else falling due.
            let cancelled = cancel_job_run(&router, &application_id, &job_run_id, "").await;
            assert_eq!(
                cancelled.status, 200,
                "case {case:?}: CancelJobRun expected 200, got {} with {:?}",
                cancelled.status, cancelled.body
            );
            let retried = stop_application(&router, &application_id).await;
            assert_eq!(
                retried.status, 200,
                "case {case:?}: StopApplication must be admitted once the cancel was accepted, \
                 got {} with {:?}",
                retried.status, retried.body
            );
            poll_until_state(&router, case, &application_id, "STOPPED").await;
        }
    }
}

/// An application holding several runs at once: the refusal names exactly the runs that are
/// neither completed nor cancelled — not the finished ones and not the ones already
/// cancelling — and the stop is admitted as soon as none is left.
#[tokio::test]
async fn the_refusal_names_exactly_the_runs_that_are_neither_completed_nor_cancelled() {
    let case = "five runs, two of them still scheduled or running";
    let (router, engine) = emulator_with_engine();
    let application_id = started_application(&router, case, "tok-gate-mixed").await;

    // One run per state the row holds, submitted in order and then parked.
    let parked_states = ["SUCCESS", "RUNNING", "CANCELLING", "SCHEDULED", "CANCELLED"];
    let mut blocking: Vec<String> = Vec::new();
    for (ordinal, state) in parked_states.iter().enumerate() {
        let job_run_id =
            submitted_job_run(&router, case, &application_id, &format!("job-mixed-{ordinal}")).await;
        park_job_run_on(&engine, &application_id, &job_run_id, state);
        if matches!(*state, "RUNNING" | "SCHEDULED") {
            blocking.push(job_run_id);
        }
    }
    // The refusal reports the runs in the order the application holds them, which is id order.
    blocking.sort();

    let refused = stop_application(&router, &application_id).await;
    assert_refused(case, &refused, &blocking);

    // Cancelling exactly those runs is what admits the stop.
    for job_run_id in &blocking {
        let cancelled = cancel_job_run(&router, &application_id, job_run_id, "").await;
        assert_eq!(
            cancelled.status, 200,
            "case {case:?}: CancelJobRun expected 200, got {} with {:?}",
            cancelled.status, cancelled.body
        );
    }
    let stopped = stop_application(&router, &application_id).await;
    assert_eq!(
        stopped.status, 200,
        "case {case:?}: StopApplication must be admitted once every blocking run was cancelled, \
         got {} with {:?}",
        stopped.status, stopped.body
    );
    poll_until_state(&router, case, &application_id, "STOPPED").await;
    let deleted = delete_application(&router, &application_id).await;
    assert_eq!(
        deleted.status, 200,
        "case {case:?}: DeleteApplication expected 200, got {} with {:?}",
        deleted.status, deleted.body
    );
}
