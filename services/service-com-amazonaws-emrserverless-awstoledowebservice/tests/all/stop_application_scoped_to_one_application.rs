// SPDX-License-Identifier: CC0-1.0

//! THE DOCUMENTED TEARDOWN OF ONE APPLICATION, with OTHER applications of the account
//! holding work that is neither completed nor cancelled.
//!
//! RULE: `StopApplication`'s documented precondition — "All scheduled and running jobs must
//! be completed or cancelled before stopping an application" — and the clock-owed stop it
//! admits are judged over the job runs of the application the call ADDRESSES and over no
//! other. A job run is cancelled for that sentence from the moment its own `CancelJobRun`
//! was accepted, so an application whose every run has finished or been cancelled is
//! stoppable however much uncancelled work other applications hold, and the accepted stop
//! carries THAT application to the terminal `STOPPED` while leaving every other
//! application's state and job runs exactly as they were. An application still holding such
//! work is refused, and the refusal names exactly its OWN runs.
//!
//! The rows differ along what the rule generalises over: how many runs the application being
//! torn down holds, how many OTHER applications stand beside it, how much uncancelled work
//! each of those holds and in which `JobRunState` it stands, and how long the caller asked
//! the cancellations to take — a shutdown grace far longer than the whole suite, so the row
//! that asks for one is admitted with its runs demonstrably still `CANCELLING` rather than on
//! a terminal state that happened to fall due.
//!
//! The sibling suites judge the same precondition for ONE application: `stop_application_
//! after_cancel.rs` and `concurrent_submission_teardown.rs` drive the submit → cancel → stop
//! sequence over HTTP, and `stop_application_job_run_state_gate.rs` presents the gate with
//! every value of the state enum. None of them has a second application in the store, so
//! none of them can tell a precondition read off the addressed application from one read off
//! the whole account. Their helpers are what this suite polls, submits and asserts refusals
//! with.
//!
//! Every call goes through the real router (restJson1, SigV4 signing name `emr-serverless`),
//! and every wait is on a CONDITION, polled for until it holds or a generous deadline
//! passes: nothing here waits a span out and nothing asserts on elapsed time.

use std::collections::BTreeSet;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use super::application_lifecycle::{
    cancel_job_run, create_application, delete_application, emulator_with_engine, get_application,
    matches_resource_id, minimal_create, start_application, stop_application,
};
use super::concurrent_submission_teardown::{listed_job_run_ids, poll_until_state};
use super::stop_application_job_run_state_gate::{
    assert_refused, job_run_state, park_job_run_on, submitted_job_run,
};

/// One row: how many runs the application being torn down holds, what the OTHER applications
/// of the store hold — one entry per application, giving the `JobRunState` each of its runs
/// is left standing in — and the shutdown grace every cancel of the row asks for.
struct Row {
    case: &'static str,
    torn_down_runs: usize,
    bystanders: &'static [&'static [&'static str]],
    grace: &'static str,
}

/// The rows. The states the bystanders' runs stand in are values of the model's `JobRunState`
/// enum that name work still scheduled or running (source:
/// `smithy_query(query="shape",shape="JobRunState")` — `SUBMITTED`, `PENDING`, `SCHEDULED`,
/// `RUNNING`, `SUCCESS`, `FAILED`, `CANCELLING`, `CANCELLED`, `QUEUED`), so each of them
/// really does hold its own application open while the row tears another one down.
const ROWS: &[Row] = &[
    Row {
        case: "one run torn down beside an application holding a running run",
        torn_down_runs: 1,
        bystanders: &[&["RUNNING"]],
        grace: "",
    },
    Row {
        case: "three runs torn down beside an application holding scheduled and submitted work",
        torn_down_runs: 3,
        bystanders: &[&["SCHEDULED", "SUBMITTED"]],
        grace: "",
    },
    Row {
        case: "six runs torn down beside one application holding three runs, one holding none, \
               cancelled with the longest shutdown grace the service admits",
        torn_down_runs: 6,
        bystanders: &[&["RUNNING", "QUEUED", "PENDING"], &[]],
        grace: "?shutdownGracePeriodInSeconds=1800",
    },
];

/// Create `count` applications and answer their ids, every one of them `STARTED`.
///
/// The creates are issued first and polled for afterwards, so the create transition of every
/// application of a row is owed from about the same instant rather than one after another.
async fn started_applications(
    router: &MultiServiceRouter,
    case: &str,
    count: usize,
) -> Vec<String> {
    let mut ids = Vec::with_capacity(count);
    for ordinal in 0..count {
        let created =
            create_application(router, minimal_create(&format!("tok-scope-{ordinal}"))).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateApplication {ordinal} expected 200, got {} with {:?}",
            created.status, created.body
        );
        let id = created
            .at("/applicationId")
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            matches_resource_id(&id),
            "case {case:?}: CreateApplication {ordinal} must mint an ApplicationId matching \
             ^[0-9a-z]+$ of length 1..64, got {id:?}"
        );
        ids.push(id);
    }
    for id in &ids {
        poll_until_state(router, case, id, "CREATED").await;
    }
    for (ordinal, id) in ids.iter().enumerate() {
        let started = start_application(router, id).await;
        assert_eq!(
            started.status, 200,
            "case {case:?}: StartApplication {ordinal} expected 200, got {} with {:?}",
            started.status, started.body
        );
    }
    for id in &ids {
        poll_until_state(router, case, id, "STARTED").await;
    }
    ids
}

/// The whole table: the teardown of one application is judged over that application's own job
/// runs, and leaves every other application of the store untouched.
#[tokio::test]
async fn the_stop_precondition_is_judged_over_the_addressed_applications_own_job_runs() {
    for row in ROWS {
        let case = row.case;
        let (router, engine) = emulator_with_engine();

        // One application to tear down, and the row's bystanders beside it.
        let ids = started_applications(&router, case, 1 + row.bystanders.len()).await;
        let (torn_down, bystander_ids) = ids.split_first().expect("the row creates at least one");

        // The bystanders' work: one run per state the row names, left standing in it with
        // nothing owed, so what the row tears down cannot be admitted by a bystander's run
        // happening to settle while the teardown is in flight. Each run is kept with the
        // state it was parked on, so the read after the teardown is judged run by run.
        let mut bystander_runs: Vec<Vec<(String, &'static str)>> =
            Vec::with_capacity(bystander_ids.len());
        for (ordinal, (application_id, states)) in
            bystander_ids.iter().zip(row.bystanders).enumerate()
        {
            let mut runs = Vec::with_capacity(states.len());
            for (index, state) in states.iter().enumerate() {
                let job_run_id = submitted_job_run(
                    &router,
                    case,
                    application_id,
                    &format!("job-bystander-{ordinal}-{index}"),
                )
                .await;
                park_job_run_on(&engine, application_id, &job_run_id, state);
                let parked = job_run_state(&router, application_id, &job_run_id).await;
                assert_eq!(
                    parked, *state,
                    "case {case:?}: the bystander's run must stand in that state, got {parked:?}"
                );
                runs.push((job_run_id, *state));
            }
            runs.sort();
            bystander_runs.push(runs);
        }

        // The application under teardown: its own runs, every one of them cancelled.
        let mut job_run_ids: Vec<String> = Vec::with_capacity(row.torn_down_runs);
        for index in 0..row.torn_down_runs {
            let job_run_id =
                submitted_job_run(&router, case, torn_down, &format!("job-torn-{index}")).await;
            assert!(
                !job_run_ids.contains(&job_run_id),
                "case {case:?}: StartJobRun {index} must mint a distinct job run id, got \
                 {job_run_id:?} again among {job_run_ids:?}"
            );
            job_run_ids.push(job_run_id);
        }
        for (index, job_run_id) in job_run_ids.iter().enumerate() {
            let cancelled = cancel_job_run(&router, torn_down, job_run_id, row.grace).await;
            assert_eq!(
                cancelled.status, 200,
                "case {case:?}: CancelJobRun {index} expected 200, got {} with {:?}",
                cancelled.status, cancelled.body
            );
            // What the stop is admitted ON: the run whose cancellation was accepted. Where
            // the row asked for a shutdown grace outlasting the whole suite, the terminal
            // `CANCELLED` is still owed, so the run must read back `CANCELLING` — the stop
            // below cannot be admitted by a terminal state that fell due.
            let state = job_run_state(&router, torn_down, job_run_id).await;
            if row.grace.is_empty() {
                assert!(
                    matches!(state.as_str(), "CANCELLING" | "CANCELLED"),
                    "case {case:?}: run {index} must read back cancelling or cancelled, got \
                     {state:?}"
                );
            } else {
                assert_eq!(
                    state, "CANCELLING",
                    "case {case:?}: run {index} keeps the grace period its caller asked for, so \
                     it must still read back CANCELLING, got {state:?}"
                );
            }
        }

        // The stop is admitted on this application's own runs, with the bystanders' work
        // still neither completed nor cancelled.
        let stopped = stop_application(&router, torn_down).await;
        assert_eq!(
            stopped.status, 200,
            "case {case:?}: StopApplication must be admitted once every run of the addressed \
             application was cancelled, got {} with {:?}",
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
        poll_until_state(&router, case, torn_down, "STOPPED").await;
        let deleted = delete_application(&router, torn_down).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: DeleteApplication expected 200, got {} with {:?}",
            deleted.status, deleted.body
        );
        assert_eq!(
            get_application(&router, torn_down)
                .await
                .at("/application/state"),
            json!("TERMINATED"),
            "case {case:?}: the deleted application must report the terminal state"
        );

        // Every bystander is exactly as it was: its own runs, each in the state it held, and
        // its own precondition — refused for its own runs alone, and admitted when it holds
        // none.
        let torn_down_runs: BTreeSet<String> = job_run_ids.iter().cloned().collect();
        for (ordinal, (application_id, runs)) in
            bystander_ids.iter().zip(&bystander_runs).enumerate()
        {
            let listed = listed_job_run_ids(&router, case, application_id).await;
            let own: BTreeSet<String> = runs.iter().map(|(id, _)| id.clone()).collect();
            assert_eq!(
                listed, own,
                "case {case:?}: bystander {ordinal} must still report exactly its own runs, \
                 expected {own:?}, got {listed:?}"
            );
            assert!(
                listed.is_disjoint(&torn_down_runs),
                "case {case:?}: bystander {ordinal} must report none of the torn-down \
                 application's runs, got {listed:?} against {torn_down_runs:?}"
            );
            for (index, (job_run_id, parked)) in runs.iter().enumerate() {
                let state = job_run_state(&router, application_id, job_run_id).await;
                assert_eq!(
                    state, *parked,
                    "case {case:?}: bystander {ordinal}'s run {index} must be left standing in \
                     the state it held, got {state:?}"
                );
            }

            let answer = stop_application(&router, application_id).await;
            if runs.is_empty() {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: bystander {ordinal} holds no runs of its own, so its stop \
                     must be admitted, got {} with {:?}",
                    answer.status, answer.body
                );
                poll_until_state(&router, case, application_id, "STOPPED").await;
            } else {
                // The refusal reports the runs in the order the application holds them,
                // which is id order.
                let blocking: Vec<String> = runs.iter().map(|(id, _)| id.clone()).collect();
                assert_refused(case, &answer, &blocking);
                assert_eq!(
                    get_application(&router, application_id)
                        .await
                        .at("/application/state"),
                    json!("STARTED"),
                    "case {case:?}: bystander {ordinal} must be left started by another \
                     application's teardown"
                );
            }
        }
    }
}
