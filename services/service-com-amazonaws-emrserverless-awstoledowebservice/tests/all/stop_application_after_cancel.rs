// SPDX-License-Identifier: CC0-1.0

//! `StopApplication`'s documented precondition, end to end over HTTP.
//!
//! Every case goes through the real router (restJson1, SigV4 signing name
//! `emr-serverless`), so each one exercises routing, the handler's precondition, the
//! persisted records and serialization — the same path an SDK client takes.
//!
//! The rule under test: "All scheduled and running jobs must be completed or cancelled
//! before stopping an application." A job run is CANCELLED for that sentence the moment
//! its `CancelJobRun` is ACCEPTED — `JobRunState` enumerates the in-flight `CANCELLING`
//! ahead of the terminal `CANCELLED`, and the terminal state the clock still owes such a
//! run is the service's own bookkeeping, not work the caller has left to do. So a stop is
//! admitted once every run has either finished or had its cancellation accepted, and
//! refused — naming exactly the runs that are neither — otherwise.
//!
//! The rows span what the rule generalises over: how many runs the application holds (none,
//! one, several submitted together), how many of them have been cancelled (all, some,
//! none), and how long the caller asked the cancellation to take, including a shutdown
//! grace far longer than any poll of this test, so a row that is admitted is admitted on
//! the ACCEPTED cancel and never on a terminal state that happened to fall due. The
//! companion case — a run left to finish on its own — is pinned in
//! `application_lifecycle.rs`.
//!
//! Every wait here is on a CONDITION, polled for until it holds or a generous deadline
//! passes; nothing waits out a span.

use std::time::{Duration, Instant};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use super::application_lifecycle::{
    cancel_job_run, create_application, delete_application, emulator, get_application,
    get_job_run, minimal_create, minimal_job_run, start_application, start_job_run,
    stop_application, Answer,
};

/// How long a case polls for a state before it gives up. Generous: every state polled for
/// here is owed within one clock-owed transition span, so this budget is only ever spent
/// on a host that has stopped making progress.
const BUDGET: Duration = Duration::from_secs(60);

/// How often a case looks again while it polls.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The fixed sentence a stop refused on this precondition carries, up to and including the
/// colon the job run ids follow. Written out here rather than read from `crate::state`, so
/// a wrong sentence in `src/` cannot make this suite pass.
const NOT_CANCELLED_PREFIX: &str = "Application has job runs that are not completed or cancelled: ";

/// One row of the table: how many runs the application holds, which of them are left
/// uncancelled, and the shutdown grace the cancels ask for.
struct Row {
    case: &'static str,
    runs: usize,
    /// The indices, into the submission order, of the runs whose cancel is NOT issued.
    uncancelled: &'static [usize],
    /// The query string every cancel of this row carries.
    grace: &'static str,
}

/// The rows, spanning run count, how much of the work has been cancelled, and the wait the
/// caller asked the cancellation to take.
const ROWS: &[Row] = &[
    Row {
        case: "an application holding no job runs at all",
        runs: 0,
        uncancelled: &[],
        grace: "",
    },
    Row {
        case: "one job run whose cancel was accepted",
        runs: 1,
        uncancelled: &[],
        grace: "",
    },
    Row {
        case: "six job runs submitted together, every cancel accepted",
        runs: 6,
        uncancelled: &[],
        grace: "",
    },
    Row {
        case: "six job runs cancelled with the longest shutdown grace the service admits",
        runs: 6,
        uncancelled: &[],
        grace: "?shutdownGracePeriodInSeconds=1800",
    },
    Row {
        case: "three job runs, the middle one never cancelled",
        runs: 3,
        uncancelled: &[1],
        grace: "",
    },
    Row {
        case: "two job runs, neither cancelled",
        runs: 2,
        uncancelled: &[0, 1],
        grace: "",
    },
];

/// Poll `GetApplication` until the application reports `want`, and answer that read.
async fn poll_until_state(
    router: &MultiServiceRouter,
    case: &str,
    application_id: &str,
    want: &str,
) -> Answer {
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
            return answer;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the application must reach {want:?}, last saw {state:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// An application brought up to `STARTED`, polling for each state rather than waiting a
/// span out.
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

/// The state one job run reports now.
async fn job_run_state(router: &MultiServiceRouter, application_id: &str, job_run_id: &str) -> String {
    get_job_run(router, application_id, job_run_id)
        .await
        .at("/jobRun/state")
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The whole table: a stop is admitted exactly when every job run has finished or had its
/// cancellation accepted, and an admitted stop carries the application to `STOPPED` and
/// leaves it deletable.
#[tokio::test]
async fn stop_application_counts_an_accepted_cancel_as_cancelled() {
    for row in ROWS {
        let case = row.case;
        let router = emulator();
        let application_id = started_application(&router, case, "tok-stop-after-cancel").await;

        // Submit the row's runs, each with its own client token, and keep the ids in
        // submission order.
        let mut job_run_ids: Vec<String> = Vec::new();
        for index in 0..row.runs {
            let submitted = start_job_run(
                &router,
                &application_id,
                minimal_job_run(&format!("job-{index}")),
            )
            .await;
            assert_eq!(
                submitted.status, 200,
                "case {case:?}: StartJobRun {index} expected 200, got {} with {:?}",
                submitted.status, submitted.body
            );
            let id = submitted
                .at("/jobRunId")
                .as_str()
                .unwrap_or_default()
                .to_string();
            assert!(
                !job_run_ids.contains(&id),
                "case {case:?}: StartJobRun {index} must mint a distinct job run id, got {id:?} \
                 again among {job_run_ids:?}"
            );
            job_run_ids.push(id);
        }

        // Cancel every run the row does not hold back, and read each one back as
        // `CANCELLING`: the cancel is ACCEPTED and its terminal state is still owed.
        for (index, job_run_id) in job_run_ids.iter().enumerate() {
            if row.uncancelled.contains(&index) {
                continue;
            }
            let cancelled = cancel_job_run(&router, &application_id, job_run_id, row.grace).await;
            assert_eq!(
                cancelled.status, 200,
                "case {case:?}: CancelJobRun {index} expected 200, got {} with {:?}",
                cancelled.status, cancelled.body
            );
            let state = job_run_state(&router, &application_id, job_run_id).await;
            assert!(
                matches!(state.as_str(), "CANCELLING" | "CANCELLED"),
                "case {case:?}: job run {index} must read back cancelling or cancelled, got \
                 {state:?}"
            );
        }

        let mut blocking: Vec<String> = row
            .uncancelled
            .iter()
            .filter_map(|index| job_run_ids.get(*index).cloned())
            .collect();
        blocking.sort();

        let stopped = stop_application(&router, &application_id).await;
        if blocking.is_empty() {
            assert_eq!(
                stopped.status, 200,
                "case {case:?}: StopApplication expected 200, got {} with {:?}",
                stopped.status, stopped.body
            );
            assert!(
                stopped.body.is_null()
                    || stopped
                        .body
                        .as_object()
                        .is_some_and(serde_json::Map::is_empty),
                "case {case:?}: StopApplication's output shape is empty, got {:?}",
                stopped.body
            );
            // The accepted stop carries the application to STOPPED on its own, within a
            // span a polling client observes, and the application is then deletable.
            poll_until_state(&router, case, &application_id, "STOPPED").await;
            let deleted = delete_application(&router, &application_id).await;
            assert_eq!(
                deleted.status, 200,
                "case {case:?}: DeleteApplication expected 200, got {} with {:?}",
                deleted.status, deleted.body
            );
        } else {
            assert_eq!(
                stopped.status, 400,
                "case {case:?}: StopApplication expected 400, got {} with {:?}",
                stopped.status, stopped.body
            );
            assert_eq!(
                stopped.error_code(),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {:?}",
                stopped.body
            );
            assert_eq!(
                stopped.at("/message"),
                json!(format!("{NOT_CANCELLED_PREFIX}{}", blocking.join(", "))),
                "case {case:?}: the refusal must name exactly the runs that are neither \
                 completed nor cancelled, got {:?}",
                stopped.at("/message")
            );
            let state = get_application(&router, &application_id)
                .await
                .at("/application/state");
            assert_eq!(
                state,
                json!("STARTED"),
                "case {case:?}: the refused stop must leave the application STARTED, got \
                 {state:?}"
            );
        }
    }
}

/// A cancellation whose grace period outlasts the stop proves which fact admits the stop:
/// the application reaches `STOPPED` while its runs are still `CANCELLING`, so the
/// precondition is satisfied by the ACCEPTED cancel and not by a terminal state.
#[tokio::test]
async fn an_application_stops_while_its_cancelled_runs_are_still_cancelling() {
    let case = "a cancel with the longest shutdown grace the service admits";
    let router = emulator();
    let application_id = started_application(&router, case, "tok-grace-stop").await;

    let submitted = start_job_run(&router, &application_id, minimal_job_run("job-grace")).await;
    assert_eq!(
        submitted.status, 200,
        "case {case:?}: StartJobRun expected 200, got {} with {:?}",
        submitted.status, submitted.body
    );
    let job_run_id = submitted
        .at("/jobRunId")
        .as_str()
        .unwrap_or_default()
        .to_string();

    let cancelled = cancel_job_run(
        &router,
        &application_id,
        &job_run_id,
        "?shutdownGracePeriodInSeconds=1800",
    )
    .await;
    assert_eq!(
        cancelled.status, 200,
        "case {case:?}: CancelJobRun expected 200, got {} with {:?}",
        cancelled.status, cancelled.body
    );

    let stopped = stop_application(&router, &application_id).await;
    assert_eq!(
        stopped.status, 200,
        "case {case:?}: StopApplication expected 200, got {} with {:?}",
        stopped.status, stopped.body
    );
    poll_until_state(&router, case, &application_id, "STOPPED").await;

    let state = job_run_state(&router, &application_id, &job_run_id).await;
    assert_eq!(
        state, "CANCELLING",
        "case {case:?}: the run keeps the grace period its caller asked for, got {state:?}"
    );
}
