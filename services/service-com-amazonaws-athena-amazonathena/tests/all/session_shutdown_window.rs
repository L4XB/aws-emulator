// SPDX-License-Identifier: CC0-1.0

//! The WINDOW a Spark session's shutdown settles in, read back over the same router the
//! emulator boots (awsJson1_1, `x-amz-target: AmazonAthena.<Operation>`).
//!
//! THE RULE UNDER TEST: a shutdown RELEASES a session's resources rather than acquiring any,
//! and a caller waits on it — the execution role, the results bucket and the workgroup a
//! session ran under are only safe to delete once the session reports them gone ("TERMINATED -
//! The session and its resources are no longer running", `SessionStatus$State`). So the span a
//! shutdown is owed completes inside the window a caller that has just finished its work has,
//! for the shutdown a `TerminateSession` asks for and for the one a session's idle window owes
//! alike — and it is still never zero, so the state a session passes through on the way
//! ("TERMINATING - The session is in the process of shutting down") is observable both in the
//! answer the terminate gives and in a read made straight after it. Everything that follows
//! from the shutdown being complete follows with it: `SessionStatus$EndDateTime` ("The date and
//! time that the session ended") and the roster `ListExecutors` reports settling to the
//! terminal state the session's executors reached.
//!
//! Each rule is asserted over a TABLE rather than one session: the rows differ along what the
//! rule generalises over — which of the two things began the shutdown, how far into it the
//! clock has moved (the instant it began, one span in, one and then many of a caller's looks
//! later), the idle window the start configured, and what the session was doing when the
//! terminate arrived.
//!
//! Nothing here waits out a span on the wall clock: a session that must be at a given point of
//! its shutdown is SEEDED with the instants that put it there, and the one test that drives a
//! live terminate POLLS the service for the state it is waiting on under a deadline far above
//! any span this emulator owes.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    self, SessionRecord, EXECUTOR_STATE_TERMINATED, EXECUTOR_STATE_TERMINATING,
    PYSPARK_ENGINE_VERSION, SESSION_CREATION, SESSION_STATE_IDLE, SESSION_STATE_TERMINATED,
    SESSION_STATE_TERMINATING, SESSION_TERMINATION,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, engine_and_router};

/// The Spark enabled workgroup every session below runs in.
const WORK_GROUP: &str = "spark-teardown";

/// The execution role a Spark workgroup reaches a caller's resources through, inside the
/// modelled `RoleArn` pattern.
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/AthenaSparkExecution";

/// How long after terminating a session a caller that has just finished its work looks again,
/// before it deletes what that session ran under.
///
/// The window the shutdown has to be complete in: a caller that tears a session down asks for
/// the shutdown and then reads the session's state to learn its resources are gone, so a
/// shutdown still due by the time such a caller looks is one it can never act on.
const A_TEARDOWN_LOOK: Duration = Duration::from_secs(1);

/// Seconds in a minute, the unit a session's idle window is configured in.
const SECONDS_PER_MINUTE: u64 = 60;

/// How long between the looks of a poll for a transition the clock owes, and how many looks it
/// takes. The deadline the two make is far above every span this service owes, so the CONDITION
/// is what is waited on rather than a span of the host's own speed.
const POLL_INTERVAL: Duration = Duration::from_millis(25);
/// See [`POLL_INTERVAL`].
const POLL_LOOKS: u32 = 2_400;

/// Create the Spark enabled workgroup every session below is started in.
async fn given_spark_work_group(router: &MultiServiceRouter) {
    let (status, created) = call(
        router,
        "CreateWorkGroup",
        &json!({
            "Name": WORK_GROUP,
            "Configuration": {
                "EngineVersion": { "SelectedEngineVersion": PYSPARK_ENGINE_VERSION },
                "ExecutionRole": EXECUTION_ROLE,
                "ResultConfiguration": { "OutputLocation": "s3://athena-results/sessions/" }
            }
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the Spark workgroup must be created, got {status} with {created:?}"
    );
}

/// The idle window `configured` minutes is, as a span.
fn window(configured: i32) -> Duration {
    Duration::from_secs(u64::from(configured.unsigned_abs()) * SECONDS_PER_MINUTE)
}

/// `now` less `ago`.
fn ago(now: SystemTime, ago: Duration) -> SystemTime {
    now.checked_sub(ago)
        .expect("an instant inside the clock's range")
}

/// Seed one session of [`WORK_GROUP`] whose shutdown BEGAN `began_ago` ago into `engine`'s
/// store, and hand back its `SessionId`.
///
/// `asked` picks what began it: a caller's `TerminateSession` where it is true, and the
/// session's idle window running out where it is false. Either way the session's resources came
/// up a whole idle window before the shutdown began, so the point of the shutdown a row places
/// the session at is the only thing that differs between them.
fn given_shut_down_session(
    engine: &Arc<engine::InMemoryEngine>,
    configured: i32,
    asked: bool,
    began_ago: Duration,
) -> String {
    let now = SystemTime::now();
    let began_at = ago(now, began_ago);
    let started_at = ago(now, SESSION_CREATION + window(configured) + began_ago);
    let id = state::new_session_id(None);
    let mut record = SessionRecord::started(id.clone(), WORK_GROUP.to_string(), None, started_at);
    record.configuration.session_idle_timeout_in_minutes = Some(configured);
    if asked {
        // Work submitted at the instant the caller asked, so this session's idle window has NOT
        // run out: the terminate is the only thing that began its shutdown.
        record.last_activity_at = Some(began_at);
        record.terminate_requested_at = Some(began_at);
    }
    let store = state::service_state(&**engine).expect("this service's state");
    store.lock().sessions.insert(record);
    id
}

/// Start one session of [`WORK_GROUP`] over the wire and hand back its `SessionId`.
async fn given_started_session(router: &MultiServiceRouter, case: &str) -> String {
    let (status, started) = call(
        router,
        "StartSession",
        &json!({
            "WorkGroup": WORK_GROUP,
            "EngineConfiguration": {
                "CoordinatorDpuSize": 1,
                "MaxConcurrentDpus": 2,
                "DefaultExecutorDpuSize": 1
            },
            "SessionIdleTimeoutInMinutes": 5
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the session must start, got {status} with {started:?}"
    );
    started["SessionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a start must answer with a SessionId"))
        .to_string()
}

/// The whole `SessionStatus` `GetSessionStatus` reports for `session_id`.
async fn status_of(router: &MultiServiceRouter, case: &str, session_id: &str) -> Value {
    let (status, body) = call(
        router,
        "GetSessionStatus",
        &json!({ "SessionId": session_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetSessionStatus must answer 200, got {status} with {body:?}"
    );
    body["Status"].clone()
}

/// The `SessionStatus` `GetSession` reports for the same session, which must agree.
async fn read_status(router: &MultiServiceRouter, case: &str, session_id: &str) -> Value {
    let (status, body) = call(router, "GetSession", &json!({ "SessionId": session_id })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetSession must answer 200, got {status} with {body:?}"
    );
    body["Status"].clone()
}

/// Poll until `session_id` reports `wanted`, and hand back the status it did.
///
/// The CONDITION is what is waited on: every look asks the service what state the session is
/// in, under a deadline far above the span the transition is due after.
async fn settled_in(
    router: &MultiServiceRouter,
    case: &str,
    session_id: &str,
    wanted: &str,
) -> Value {
    for _ in 0..POLL_LOOKS {
        let status = status_of(router, case, session_id).await;
        if status["State"].as_str() == Some(wanted) {
            return status;
        }
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("case {case:?}: the session {session_id} never reached {wanted}");
}

/// The roster `ListExecutors` reports for `session_id`, as `(ExecutorState, whether it reports
/// when the executor was terminated)` pairs.
async fn roster(router: &MultiServiceRouter, case: &str, session_id: &str) -> Vec<(String, bool)> {
    let (status, body) = call(router, "ListExecutors", &json!({ "SessionId": session_id })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListExecutors must answer 200, got {status} with {body:?}"
    );
    body["ExecutorsSummary"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|summary| {
            (
                summary["ExecutorState"]
                    .as_str()
                    .unwrap_or("<no ExecutorState>")
                    .to_string(),
                summary["TerminationDateTime"].as_f64().is_some(),
            )
        })
        .collect()
}

/// Whether the workgroup's own listing — the one that reports its ACTIVE sessions — holds
/// `session_id`.
async fn in_active_listing(router: &MultiServiceRouter, case: &str, session_id: &str) -> bool {
    let (status, body) = call(
        router,
        "ListSessions",
        &json!({ "WorkGroup": WORK_GROUP, "MaxResults": 50 }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListSessions must answer 200, got {status} with {body:?}"
    );
    body["Sessions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .any(|summary| summary["SessionId"].as_str() == Some(session_id))
}

/// RULE: the shutdown a session is owed — the one a caller asked for and the one its idle window
/// owes alike — is COMPLETE by the time a caller that has just finished its work looks again,
/// and is observable while it is still due.
#[tokio::test]
async fn a_shutdown_completes_inside_the_window_a_teardown_caller_has() {
    let (engine, router) = engine_and_router();
    given_spark_work_group(&router).await;

    // (case, the idle window the start configured in minutes, whether a CALLER asked for the
    // shutdown, how long ago it began, the state the session is in). The windows span the
    // modelled `@range` (1 to 480); the offsets span the instant the shutdown began, the span
    // it is owed, and one and then many of a tearing-down caller's looks.
    let rows: [(&str, i32, bool, Duration, &str); 8] = [
        (
            "a terminate a caller has just asked for",
            5,
            true,
            Duration::ZERO,
            SESSION_STATE_TERMINATING,
        ),
        (
            "a terminate one whole shutdown span ago",
            5,
            true,
            SESSION_TERMINATION,
            SESSION_STATE_TERMINATED,
        ),
        (
            "a terminate one teardown look ago",
            5,
            true,
            A_TEARDOWN_LOOK,
            SESSION_STATE_TERMINATED,
        ),
        (
            "a terminate many looks ago",
            1,
            true,
            A_TEARDOWN_LOOK * 10,
            SESSION_STATE_TERMINATED,
        ),
        (
            "a terminate of a session started under the widest window the model admits",
            480,
            true,
            A_TEARDOWN_LOOK,
            SESSION_STATE_TERMINATED,
        ),
        (
            "an idle window that has just run out",
            5,
            false,
            Duration::ZERO,
            SESSION_STATE_TERMINATING,
        ),
        (
            "an idle window that ran out one teardown look ago",
            1,
            false,
            A_TEARDOWN_LOOK,
            SESSION_STATE_TERMINATED,
        ),
        (
            "an idle window that ran out many looks ago",
            480,
            false,
            A_TEARDOWN_LOOK * 60,
            SESSION_STATE_TERMINATED,
        ),
    ];

    for (case, configured, asked, began_ago, expected) in rows {
        let id = given_shut_down_session(&engine, configured, asked, began_ago);
        let status = status_of(&router, case, &id).await;
        assert_eq!(
            status["State"].as_str(),
            Some(expected),
            "case {case:?}: expected {expected}, got {status:?}"
        );
        // The two reads of one session agree, because both project the same record.
        assert_eq!(
            read_status(&router, case, &id).await["State"].as_str(),
            Some(expected),
            "case {case:?}: GetSession and GetSessionStatus must report the same state"
        );
        // A session reports when it ended exactly once its shutdown is complete.
        let ended = expected == SESSION_STATE_TERMINATED;
        assert_eq!(
            status["EndDateTime"].as_f64().is_some(),
            ended,
            "case {case:?}: a session reports when it ended only once it has, got {status:?}"
        );
        // And its executors go with it: shutting down while the shutdown is due, gone — with
        // the instant they were terminated — once it is complete.
        let expected_roster = vec![(
            if ended {
                EXECUTOR_STATE_TERMINATED.to_string()
            } else {
                EXECUTOR_STATE_TERMINATING.to_string()
            },
            ended,
        )];
        let reported = roster(&router, case, &id).await;
        assert_eq!(
            reported, expected_roster,
            "case {case:?}: expected the coordinator {expected_roster:?}, got {reported:?}"
        );
        assert!(
            !in_active_listing(&router, case, &id).await,
            "case {case:?}: a session on its way out is in no active listing"
        );
    }
}

/// RULE, over the live path a client takes: a terminate answers with the shutdown it began, and
/// the session reaches TERMINATED — with the instant it ended and its roster settled — without
/// the caller sitting out a span of this emulator's own.
#[tokio::test]
async fn a_live_terminate_begins_a_shutdown_the_session_then_completes() {
    let (_engine, router) = engine_and_router();
    given_spark_work_group(&router).await;

    // The rows differ along what the session was doing when the terminate arrived: still
    // acquiring its resources, and running with them up.
    for (case, resources_up) in [
        ("a session still acquiring its resources", false),
        ("a session whose resources are up", true),
    ] {
        let id = given_started_session(&router, case).await;
        if resources_up {
            settled_in(&router, case, &id, SESSION_STATE_IDLE).await;
        }
        let (status, terminated) =
            call(&router, "TerminateSession", &json!({ "SessionId": id })).await;
        assert_eq!(
            (status, terminated["State"].as_str()),
            (200, Some(SESSION_STATE_TERMINATING)),
            "case {case:?}: a terminate must report the shutdown it began, got {status} with \
             {terminated:?}"
        );

        let settled = settled_in(&router, case, &id, SESSION_STATE_TERMINATED).await;
        assert!(
            settled["EndDateTime"].as_f64().is_some(),
            "case {case:?}: a session whose shutdown is complete reports when it ended, got \
             {settled:?}"
        );
        let reported = roster(&router, case, &id).await;
        assert_eq!(
            reported,
            vec![(EXECUTOR_STATE_TERMINATED.to_string(), true)],
            "case {case:?}: the roster of a session whose resources are gone is settled, got \
             {reported:?}"
        );
        // A terminate of the now-inactive session succeeds and has no effect, which is the
        // state a caller that looks again is answered with.
        let (status, again) = call(&router, "TerminateSession", &json!({ "SessionId": id })).await;
        assert_eq!(
            (status, again["State"].as_str()),
            (200, Some(SESSION_STATE_TERMINATED)),
            "case {case:?}: a repeated terminate reports the state it is in, got {status} with \
             {again:?}"
        );
    }
}
