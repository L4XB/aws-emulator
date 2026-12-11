// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the scheduling configuration a queue reports.
//!
//! The rules under test:
//!
//! * every queue schedules by one discipline, so `GetQueue` always reports
//!   `schedulingConfiguration`: the member of the union the create named, or `priorityFifo`
//!   — the documented default — for a queue that named none;
//! * `UpdateQueue` replaces the whole configuration, and a read of the queue reports the
//!   one it now holds.
//!
//! The harness (`Emulator`) is the one `farm_queue_job` already drives the service with, so
//! these tests go through routing, deserialization, constraint validation, the handler and
//! serialization, exactly as the router does in production.

use serde_json::{json, Value};

use crate::farm_queue_job::{string_at, Emulator};

/// `POST /2023-10-12/farms/{farmId}/queues`.
fn create_queue_path(farm_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/queues")
}

/// `GET`/`PATCH /2023-10-12/farms/{farmId}/queues/{queueId}`.
fn queue_path(farm_id: &str, queue_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}")
}

/// Create a queue from `request` and read it back, failing the test if either call is not
/// served.
async fn created_queue(emulator: &Emulator, farm_id: &str, request: Value, case: &str) -> Value {
    let (status, created) = emulator.post(&create_queue_path(farm_id), request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateQueue to answer 200, got {status} with {created}"
    );
    let queue_id = string_at(&created, "queueId");
    read_queue(emulator, farm_id, &queue_id, case).await
}

/// `GetQueue`, failing the test if it is not served.
async fn read_queue(emulator: &Emulator, farm_id: &str, queue_id: &str, case: &str) -> Value {
    let (status, queue) = emulator.get(&queue_path(farm_id, queue_id)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetQueue to answer 200, got {status} with {queue}"
    );
    queue
}

#[tokio::test]
async fn get_queue_reports_the_scheduling_configuration_the_queue_holds() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("scheduling").await;

    // The rule: the queue holds the configuration the create named, or the default
    // discipline when it named none. The rows walk every member of the union
    // (`smithy_query(query="shape", shape="SchedulingConfiguration")`): the mode with no
    // member of its own, the one with a buffer, and the weighted formula with every weight
    // and an override, plus the create that names nothing at all.
    let rows: Vec<(&str, Option<Value>, Value)> = vec![
        (
            "a create that names no scheduling configuration",
            None,
            json!({"priorityFifo": {}}),
        ),
        (
            "priority FIFO asked for",
            Some(json!({"priorityFifo": {}})),
            json!({"priorityFifo": {}}),
        ),
        (
            "priority balanced, with a rendering task buffer of its own",
            Some(json!({"priorityBalanced": {"renderingTaskBuffer": 5}})),
            json!({"priorityBalanced": {"renderingTaskBuffer": 5}}),
        ),
        (
            "the weighted formula, with an override",
            Some(json!({
                "weightedBalanced": {
                    "priorityWeight": 50.0,
                    "errorWeight": -5.0,
                    "submissionTimeWeight": 2.0,
                    "renderingTaskWeight": -20.0,
                    "renderingTaskBuffer": 2,
                    "maxPriorityOverride": {"alwaysScheduleFirst": {}},
                }
            })),
            json!({
                "weightedBalanced": {
                    "priorityWeight": 50.0,
                    "errorWeight": -5.0,
                    "submissionTimeWeight": 2.0,
                    "renderingTaskWeight": -20.0,
                    "renderingTaskBuffer": 2,
                    "maxPriorityOverride": {"alwaysScheduleFirst": {}},
                }
            }),
        ),
    ];

    for (case, asked, expected) in rows {
        let mut request = json!({"displayName": "scheduled"});
        if let Some(asked) = asked {
            request["schedulingConfiguration"] = asked;
        }
        let queue = created_queue(&emulator, &farm_id, request, case).await;
        assert_eq!(
            queue.get("schedulingConfiguration"),
            Some(&expected),
            "case {case:?}: expected schedulingConfiguration {expected}, got {queue}"
        );
    }
}

#[tokio::test]
async fn update_queue_replaces_the_scheduling_configuration_a_read_reports() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("rescheduling").await;
    let queue = created_queue(
        &emulator,
        &farm_id,
        json!({"displayName": "rescheduled"}),
        "the default the create left",
    )
    .await;
    let queue_id = string_at(&queue, "queueId");
    assert_eq!(
        queue.get("schedulingConfiguration"),
        Some(&json!({"priorityFifo": {}})),
        "expected a queue created without one to schedule priority FIFO, got {queue}"
    );

    // The rule: "the entire configuration is replaced" (`smithy_query(query="doc",
    // shape="UpdateQueueRequest", member="schedulingConfiguration")`), so the queue reports
    // the member the patch carried and nothing of the one it held. The rows move the queue
    // through each member of the union, each row reading back what the row before it wrote.
    let rows: Vec<(&str, Value)> = vec![
        (
            "to the balanced discipline",
            json!({"priorityBalanced": {"renderingTaskBuffer": 3}}),
        ),
        (
            "to the weighted formula",
            json!({
                "weightedBalanced": {
                    "priorityWeight": 10.0,
                    "errorWeight": -1.0,
                    "submissionTimeWeight": 1.0,
                    "renderingTaskWeight": -2.0,
                    "renderingTaskBuffer": 0,
                }
            }),
        ),
        ("back to priority FIFO", json!({"priorityFifo": {}})),
    ];

    for (case, configuration) in rows {
        let (status, body) = emulator
            .call(
                "PATCH",
                &queue_path(&farm_id, &queue_id),
                Some(json!({"schedulingConfiguration": configuration.clone()})),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateQueue to answer 200, got {status} with {body}"
        );
        let queue = read_queue(&emulator, &farm_id, &queue_id, case).await;
        assert_eq!(
            queue.get("schedulingConfiguration"),
            Some(&configuration),
            "case {case:?}: expected schedulingConfiguration {configuration}, got {queue}"
        );
    }
}
