// SPDX-License-Identifier: CC0-1.0

//! WHICH resource a maintenance-window task refusal names when the pair a request addresses
//! resolves to no task.
//!
//! ONE rule: **an operation that addresses a task of a maintenance window by `WindowId` and
//! `WindowTaskId` reports a pair that resolves to no task as the TASK that does not exist —
//! HTTP 400 `DoesNotExistException` carrying `Maintenance window task <WindowTaskId> does not
//! exist` — whichever half of the pair the Region holds nothing under.** A window holds the
//! tasks registered with it, so a window this endpoint holds none of holds no task under any
//! id either: the id the sentence names is the one the request addressed the task by, copied
//! verbatim, and the refusal happens before anything is written.
//!
//! The rows differ along what the rule generalises over:
//!
//! * WHY the pair resolves to no task: no create ever minted the window, the window belongs to
//!   another Region's endpoint, the window exists and no register minted the task id, and the
//!   window exists and another window of the Region holds the task;
//! * the OPERATION that addresses the task (`GetMaintenanceWindowTask`, the reporting one, and
//!   `UpdateMaintenanceWindowTask`, the mutating one — the two operations the model binds
//!   `WindowTaskId` on beside the deregistration, which treats a task the window no longer
//!   holds as the state the request asks for);
//! * the FORM of the id the request carries: the lower-case 8-4-4-4-12 hexadecimal a register
//!   mints, and the upper-case hexadecimal the published expression also admits
//!   (`smithy_query(query="shape",shape="MaintenanceWindowTaskId")`).
//!
//! `all/maintenance_window_task_not_found_sentence.rs` pins the same sentence over the window
//! that DOES exist; what is added here is the half that file's table does not carry — the
//! window the Region holds nothing under, which is the other way the one lookup comes to
//! nothing.
//!
//! Every call goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router — and the window and task each row leaves untouched are
//! read back through it, so nothing a refusal claims rests on anything but persisted state.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call_in_region, error_code, error_message, router, REGION};

/// A second Region's endpoint, so one row addresses a window whose create ran elsewhere.
const OTHER_REGION: &str = "eu-central-1";

/// A `WindowId` of the published form (`^mw-[0-9a-f]{17}$`) that no create has minted.
const UNMINTED_WINDOW_ID: &str = "mw-0a1b2c3d4e5f60718";

/// A `WindowTaskId` of the published 8-4-4-4-12 form that no register has minted.
const UNMINTED_TASK_ID: &str = "9f8e7d6c-5b4a-4321-8fed-cba987654321";

/// The same form in the UPPER-case hexadecimal the published expression also admits.
const UNMINTED_UPPER_TASK_ID: &str = "9F8E7D6C-5B4A-4321-8FED-CBA987654321";

/// The sentence the service refuses a pair holding no task with.
fn task_does_not_exist(window_task_id: &str) -> String {
    format!("Maintenance window task {window_task_id} does not exist")
}

/// Create a maintenance window at `region`'s endpoint and answer the id it minted.
async fn window(router: &MultiServiceRouter, case: &str, region: &str, name: &str) -> String {
    let (status, response) = call_in_region(
        router,
        region,
        "CreateMaintenanceWindow",
        &json!({
            "Name": name,
            "Schedule": "cron(0 3 ? * SUN *)",
            "Duration": 2,
            "Cutoff": 1,
            "AllowUnassociatedTargets": true,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the window this case needs must be created, got {status} {response}"
    );
    response["WindowId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a create reports a WindowId, got {response}"))
        .to_string()
}

/// Register one task with `window_id` at `region`'s endpoint and answer the id it minted.
async fn task(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    window_id: &str,
    priority: i32,
) -> String {
    let (status, response) = call_in_region(
        router,
        region,
        "RegisterTaskWithMaintenanceWindow",
        &json!({
            "WindowId": window_id,
            "TaskArn": "AWS-RunShellScript",
            "TaskType": "RUN_COMMAND",
            "Priority": priority,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the task this case needs must be registered, got {status} {response}"
    );
    response["WindowTaskId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a register reports an id, got {response}"))
        .to_string()
}

/// RULE: the pair is one lookup, and what it fails to find is the TASK — so the sentence names
/// the task id, never the window id, however the pair comes to hold nothing.
#[tokio::test]
async fn a_pair_holding_no_task_is_refused_by_the_task_id_alone() {
    let router = router();
    let case = "the task-not-found sentence";

    let here = window(&router, case, REGION, "pair-sentence-here").await;
    let sibling = window(&router, case, REGION, "pair-sentence-sibling").await;
    let far = window(&router, case, OTHER_REGION, "pair-sentence-far").await;

    // The task of THIS window that stays registered: what every refusal below must leave
    // untouched.
    let live_task = task(&router, case, REGION, &here, 1).await;
    let sibling_task = task(&router, case, REGION, &sibling, 2).await;
    let far_task = task(&router, case, OTHER_REGION, &far, 3).await;

    // (case, the window the request names, the task it names)
    let pairs: Vec<(String, &str, &str)> = vec![
        (
            "a window id no create minted, with a task id none minted either".to_string(),
            UNMINTED_WINDOW_ID,
            UNMINTED_TASK_ID,
        ),
        (
            "a window id no create minted, with a task id upper-cased".to_string(),
            UNMINTED_WINDOW_ID,
            UNMINTED_UPPER_TASK_ID,
        ),
        (
            "a window id no create minted, with a task id this Region holds".to_string(),
            UNMINTED_WINDOW_ID,
            live_task.as_str(),
        ),
        (
            "a window of another Region, with the task registered there".to_string(),
            far.as_str(),
            far_task.as_str(),
        ),
        (
            "a window this Region holds, with a task id no register minted".to_string(),
            here.as_str(),
            UNMINTED_TASK_ID,
        ),
        (
            "a window this Region holds, with a task of another window of it".to_string(),
            here.as_str(),
            sibling_task.as_str(),
        ),
    ];

    for (reason, window_id, window_task_id) in &pairs {
        // (case, the operation, the members it carries beside the two ids)
        let requests: Vec<(String, &str, Value)> = vec![
            (
                format!("{reason}, on the read"),
                "GetMaintenanceWindowTask",
                json!({}),
            ),
            (
                format!("{reason}, on an update carrying nothing else"),
                "UpdateMaintenanceWindowTask",
                json!({}),
            ),
            (
                format!("{reason}, on a one-member update"),
                "UpdateMaintenanceWindowTask",
                json!({ "Priority": 9 }),
            ),
        ];
        for (case, operation, extra) in requests {
            let mut body = json!({ "WindowId": window_id, "WindowTaskId": window_task_id });
            for (name, value) in extra.as_object().expect("the extra members are an object") {
                body[name] = value.clone();
            }
            let (status, response) = call_in_region(&router, REGION, operation, &body).await;
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, "DoesNotExistException"),
                "case {case:?}: expected the modelled refusal, got {status} {response}"
            );
            let stated = error_message(&response);
            let expected = task_does_not_exist(window_task_id);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
            assert!(
                !stated.contains(window_id),
                "case {case:?}: the task sentence carries no window id, got {stated:?}"
            );
        }
    }

    // None of those refusals wrote anything: the task this window holds is exactly as its
    // register left it, and so is the task of the window at the other endpoint.
    for (case, region, window_id, window_task_id, priority) in [
        ("this Region's task", REGION, &here, &live_task, 1),
        (
            "the other Region's task",
            OTHER_REGION,
            &far,
            &far_task,
            3,
        ),
    ] {
        let (status, read) = call_in_region(
            &router,
            region,
            "GetMaintenanceWindowTask",
            &json!({ "WindowId": window_id, "WindowTaskId": window_task_id }),
        )
        .await;
        assert_eq!(
            (status, read["Priority"].as_i64(), read["TaskArn"].as_str()),
            (200, Some(priority), Some("AWS-RunShellScript")),
            "case {case}: the task is as its register left it, got {status} {read}"
        );
    }
}
