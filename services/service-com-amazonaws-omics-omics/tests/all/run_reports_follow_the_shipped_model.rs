// SPDX-License-Identifier: CC0-1.0

//! What the run slice's READS report, against the Smithy model shipped in this crate.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is
//! what a signed AWS SDK request observes. The HTTP harness is the one
//! `private_workflow_runs` owns, the workflow definitions are `run_execution`'s and the
//! model reader is `response_member_wire_form`'s; only the rows live here.
//!
//! RULE 1 — every member one of these reads reports is a member the shipped model declares
//! for that read's own output shape. The member set is read off the model rather than off a
//! copied list, so a model refresh that renames or drops a member is reported here instead
//! of being served as a member no client's model knows.
//!
//! RULE 2 — a member naming a resource another service owns is reported only when that
//! resource exists. A run's `logLocation` names the CloudWatch Logs streams the run wrote
//! and a task's `logStream` the one its command wrote; this emulator performs a task's
//! command in its own process and creates no log group, stream or run manifest, so NONE of
//! the streams `RunLogLocation` declares is reported — at any log level, in any terminal
//! status — rather than a well-formed ARN that resolves to nothing. The stream members are
//! read off the model too, so a stream a refresh adds is covered without editing a list.
//!
//! The rows differ along what the two rules generalise over: the read (`GetRun`,
//! `ListRuns`, `GetRunTask`, `ListRunTasks`) and so the output shape, the run's log level
//! (every value the modelled `RunLogLevel` admits), and the terminal status performing the
//! run came to, a cancelled run included.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::private_workflow_runs::{
    call, created_id, emulator, get_run, items, list_runs, start_run, start_run_body,
    POLL_INTERVAL, RUN_LOG_LEVELS, SETTLE_DEADLINE,
};
use crate::response_member_wire_form::model;
use crate::run_cancellation::{cancel_run, TERMINAL_RUN_STATUSES};
use crate::run_execution::{speaking_document, workflow_with};

/// This service's Smithy namespace: the prefix of every shape id in its model.
const NAMESPACE: &str = "com.amazonaws.omics";

/// The output shape of each read the rows below cover: a `GetRun` body, an item of a
/// `ListRuns` page, a `GetRunTask` body and an item of a `ListRunTasks` page.
/// Source: `smithy_query(query="operation",operation="GetRun,ListRuns,GetRunTask,
/// ListRunTasks")` -> output shapes `GetRunResponse`, `RunList` of `RunListItem`,
/// `GetRunTaskResponse`, `TaskList` of `TaskListItem`.
const GET_RUN: &str = "GetRunResponse";
const RUN_LIST_ITEM: &str = "RunListItem";
const GET_RUN_TASK: &str = "GetRunTaskResponse";
const TASK_LIST_ITEM: &str = "TaskListItem";

/// The member of a run report that names the run's log streams, and the member of a task
/// report that names the task's.
const RUN_LOG_LOCATION_MEMBER: &str = "logLocation";
const TASK_LOG_STREAM_MEMBER: &str = "logStream";

/// One document a read answered, and the model shape it must agree with.
struct Reported {
    case: String,
    shape: &'static str,
    document: Value,
}

/// The member names the shipped model declares for one structure of this service.
fn declared_members(model: &Value, shape: &str) -> BTreeSet<String> {
    let id = format!("{NAMESPACE}#{shape}");
    model
        .get("shapes")
        .and_then(|shapes| shapes.get(&id))
        .and_then(|shape| shape.get("members"))
        .and_then(Value::as_object)
        .unwrap_or_else(|| panic!("the model must declare the members of {id}"))
        .keys()
        .cloned()
        .collect()
}

/// Read the run until it rests in a terminal `RunStatus`, and answer that response.
///
/// Polling the CONDITION rather than sleeping a fixed span, and accepting whichever
/// terminal status the run came to, so nothing here depends on how fast the host runs.
async fn await_terminal_run(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = get_run(router, id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 reading run {id}, got {body:?}"
        );
        let reported = body.get("status").and_then(Value::as_str);
        if reported.is_some_and(|status| TERMINAL_RUN_STATUSES.contains(&status)) {
            return body;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected run {id} to reach one of {TERMINAL_RUN_STATUSES:?} \
             within {SETTLE_DEADLINE:?}, last read {body:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every document the run slice's reads answer for the table's runs: one `GetRun` body per
/// run, one `GetRunTask` body and one `ListRunTasks` item per task it performed, and one
/// `ListRuns` item per run in the store.
async fn reported_run_documents(router: &MultiServiceRouter) -> Vec<Reported> {
    // Two workflows, differing only in whether the task's command succeeds, so the runs
    // below reach both terminal statuses performing one really comes to and each carries a
    // task to read back.
    let completing = workflow_with(
        router,
        "reports-completing",
        "WDL",
        &[("main.wdl", speaking_document("echo spoken"))],
        None,
    )
    .await;
    let failing = workflow_with(
        router,
        "reports-failing",
        "WDL",
        &[("main.wdl", speaking_document("false"))],
        None,
    )
    .await;

    // Every run is started before any is polled, so the spans the clock owes them overlap
    // instead of adding up.
    let mut started: Vec<(String, String)> = Vec::new();
    for level in RUN_LOG_LEVELS {
        for (kind, workflow_id) in [("completing", &completing), ("failing", &failing)] {
            let case = format!("a {kind} run at log level {level}");
            let body = start_run_body(
                workflow_id,
                &format!("reports-{kind}-{level}"),
                &json!({ "logLevel": level }),
            );
            let (status, response) = start_run(router, &body).await;
            let id = created_id(&case, status, &response);
            started.push((case, id));
        }
    }

    // And one run asked to stop, so a cancelled run's report is a row too.
    let case = "a cancelled run".to_string();
    let body = start_run_body(&completing, "reports-cancelled", &json!({ "logLevel": "ALL" }));
    let (status, response) = start_run(router, &body).await;
    let id = created_id(&case, status, &response);
    let (status, cancelled) = cancel_run(router, &id).await;
    assert_eq!(
        status, 202,
        "case {case:?}: CancelRun must answer the modelled 202, got {cancelled:?}"
    );
    started.push((case, id));

    let mut rows: Vec<Reported> = Vec::new();
    for (case, run_id) in &started {
        rows.push(Reported {
            case: format!("GetRun: {case}"),
            shape: GET_RUN,
            document: await_terminal_run(router, case, run_id).await,
        });

        let (status, listed) = call(router, "GET", &format!("/run/{run_id}/task"), None).await;
        for item in items(case, status, &listed) {
            let task_id = item
                .get("taskId")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: a listed task carried no taskId, got {item:?}")
                })
                .to_string();
            rows.push(Reported {
                case: format!("ListRunTasks item {task_id}: {case}"),
                shape: TASK_LIST_ITEM,
                document: item,
            });

            let (status, task) = call(
                router,
                "GET",
                &format!("/run/{run_id}/task/{task_id}"),
                None,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: GetRunTask must answer 200 for task {task_id}, got {task:?}"
            );
            rows.push(Reported {
                case: format!("GetRunTask {task_id}: {case}"),
                shape: GET_RUN_TASK,
                document: task,
            });
        }
    }

    let (status, listed) = list_runs(router, "").await;
    for item in items("ListRuns", status, &listed) {
        let id = item.get("id").and_then(Value::as_str).unwrap_or("<no id>");
        rows.push(Reported {
            case: format!("ListRuns item {id}"),
            shape: RUN_LIST_ITEM,
            document: item,
        });
    }

    rows
}

/// Assert the table spans the class both rules generalise over: all four reads, every log
/// level's run, more than one terminal status, and at least one task read back.
fn assert_table_spans_the_class(rows: &[Reported]) {
    let shapes: BTreeSet<&str> = rows.iter().map(|row| row.shape).collect();
    let expected: BTreeSet<&str> =
        [GET_RUN, RUN_LIST_ITEM, GET_RUN_TASK, TASK_LIST_ITEM].into();
    assert_eq!(
        shapes, expected,
        "the table must cover every read of the slice, got {shapes:?}"
    );

    let runs = rows.iter().filter(|row| row.shape == GET_RUN).count();
    assert_eq!(
        runs,
        RUN_LOG_LEVELS.len() * 2 + 1,
        "the table must carry one run per log level per outcome plus the cancelled one, \
         got {runs}"
    );

    let statuses: BTreeSet<&str> = rows
        .iter()
        .filter(|row| row.shape == GET_RUN)
        .filter_map(|row| row.document.get("status").and_then(Value::as_str))
        .collect();
    assert!(
        statuses.len() >= 2,
        "the table must span more than one terminal status, got {statuses:?}"
    );

    let tasks = rows.iter().filter(|row| row.shape == GET_RUN_TASK).count();
    assert!(
        tasks >= 1,
        "the table must read back at least one performed task, got {tasks}"
    );
}

/// RULE 1: every member these reads report is one the shipped model declares for the
/// read's own output shape.
#[tokio::test]
async fn every_member_a_run_read_reports_is_one_the_model_declares() {
    let router = emulator();
    let rows = reported_run_documents(&router).await;
    assert_table_spans_the_class(&rows);

    let model = model();
    let mut declared: BTreeMap<&'static str, BTreeSet<String>> = BTreeMap::new();
    for row in &rows {
        let shape = row.shape;
        let members = declared
            .entry(shape)
            .or_insert_with(|| declared_members(&model, shape));
        let reported: BTreeSet<String> = row
            .document
            .as_object()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: expected a document, got {:?}",
                    row.case, row.document
                )
            })
            .keys()
            .cloned()
            .collect();

        let undeclared: Vec<&String> = reported.difference(members).collect();
        assert!(
            undeclared.is_empty(),
            "case {:?}: expected every reported member to be declared by {shape}, \
             got {undeclared:?} in {:?}",
            row.case,
            row.document
        );
        assert!(
            !reported.is_empty(),
            "case {:?}: expected the read to report the record's members, got {:?}",
            row.case,
            row.document
        );
    }
}

/// RULE 2: no log stream is reported for a run, a task or a run manifest, because this
/// emulator creates none.
#[tokio::test]
async fn no_log_stream_is_reported_for_work_no_log_stream_exists_for() {
    let model = model();

    // The streams a run report would name, read off the shipped model so every one of them
    // is covered, this refresh's run manifest included.
    let streams = declared_members(&model, "RunLogLocation");
    assert!(
        streams.len() >= 3,
        "the model must declare the run's log streams, got {streams:?}"
    );
    for stream in &streams {
        assert!(
            stream.ends_with("LogStream"),
            "every member of the run log location names a log stream, got {stream:?}"
        );
    }

    // Both members really are declared for these reads, so an absent one is this
    // emulator's answer and not a member the model never had.
    assert!(
        declared_members(&model, GET_RUN).contains(RUN_LOG_LOCATION_MEMBER),
        "the model must declare {RUN_LOG_LOCATION_MEMBER} for {GET_RUN}"
    );
    assert!(
        declared_members(&model, GET_RUN_TASK).contains(TASK_LOG_STREAM_MEMBER),
        "the model must declare {TASK_LOG_STREAM_MEMBER} for {GET_RUN_TASK}"
    );

    let router = emulator();
    let rows = reported_run_documents(&router).await;
    assert_table_spans_the_class(&rows);

    for row in &rows {
        for member in [RUN_LOG_LOCATION_MEMBER, TASK_LOG_STREAM_MEMBER] {
            assert!(
                row.document.get(member).is_none(),
                "case {:?}: expected no {member} for work no log stream exists for, \
                 got {:?} in {:?}",
                row.case,
                row.document.get(member),
                row.document
            );
        }
        for stream in &streams {
            assert!(
                row.document.get(stream.as_str()).is_none(),
                "case {:?}: expected no {stream}, got {:?} in {:?}",
                row.case,
                row.document.get(stream.as_str()),
                row.document
            );
        }
    }
}
