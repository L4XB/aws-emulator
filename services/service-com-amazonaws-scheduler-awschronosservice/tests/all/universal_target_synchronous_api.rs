// SPDX-License-Identifier: CC0-1.0

//! A universal target naming an operation the called service serves SYNCHRONOUSLY, driven
//! over the real `restJson1` front door on BOTH operations that write a schedule.
//!
//! RULE: EventBridge Scheduler invokes a universal target ASYNCHRONOUSLY — it makes the
//! call the `Target$Arn` names when the schedule is due and there is no caller of its own
//! waiting for the answer — so the operation has to be one that leaves something behind
//! for the call to have been worth making. An operation whose whole product is its answer
//! is no such operation, whether the answer only reports state or carries the outcome of
//! work the call itself performed, so the write is refused 400 `ValidationException` with
//! `Invalid RequestJson provided. Reason <operation> API is not supported.`, and nothing
//! is created or changed.
//!
//! WHICH operations a service serves that way is the called service's own fact, read from
//! the tree's single statement of the APIs a universal target may name
//! (`service_common::universal_target_apis`), so the rows below walk the kinds of
//! operation that statement classes — the synchronous twin of a start, the asynchronous
//! twin of the same work, a read and a write of another service — rather than the one
//! recorded operation, and each row is driven through `CreateSchedule` and through
//! `UpdateSchedule`.
//!
//! The operation the sentence names is the one the statement it was judged from carries:
//! for an API the service does not support at all, the name the CALLED model declares
//! (`StartSyncExecution`), whatever case the target wrote it in; for an operation that
//! only reports state, the api as the request's own value spelled it.

use smithy_server_runtime::MultiServiceRouter;

use crate::wire_harness::{call, error_code, error_message, scheduler_router};

/// The expression a seeded schedule carries, which a refused update must leave on it.
const SEEDED_EXPRESSION: &str = "rate(1 hour)";

/// The universal target naming `service`'s `operation`.
fn universal_target(service: &str, operation: &str) -> String {
    format!("arn:aws:scheduler:::aws-sdk:{service}:{operation}")
}

/// A write body whose target names `arn` and hands it `input` as the request the invoked
/// operation is made with.
fn body(arn: &str, input: Option<&str>) -> serde_json::Value {
    let mut target = serde_json::json!({
        "Arn": arn,
        "RoleArn": "arn:aws:iam::000000000000:role/r",
    });
    if let (Some(members), Some(input)) = (target.as_object_mut(), input) {
        members.insert("Input".to_string(), serde_json::json!(input));
    }
    serde_json::json!({
        "ScheduleExpression": SEEDED_EXPRESSION,
        "FlexibleTimeWindow": { "Mode": "OFF" },
        "State": "DISABLED",
        "Target": target
    })
}

/// The refusal an operation this service supports no schedule for carries.
fn unsupported(operation: &str) -> String {
    format!("Invalid RequestJson provided. Reason {operation} API is not supported.")
}

/// The refusal a value naming no operation of a service at all carries — the sentence the
/// pair's own FORM earns, which a value naming a service by a name no AWS SDK gives it
/// falls under before any question about the operation is asked.
fn invalid_pair(service: &str, operation: &str) -> String {
    format!(
        "Invalid RequestJson provided. Reason The api {operation} is not valid for the \
         service aws-sdk:{service}."
    )
}

/// The target a seeded schedule is created with and restored to, which every accepted row
/// must be able to replace and every refused row must leave in place.
fn seed_target() -> String {
    universal_target("sqs", "sendMessage")
}

/// The `Input` the seeded schedule's own target carries.
const SEED_INPUT: &str = r#"{"QueueUrl":"http://127.0.0.1/orders","MessageBody":"a message"}"#;

/// Create the schedule a row's update is applied to, and answer its name.
async fn seeded(router: &MultiServiceRouter, name: &str) -> String {
    let (status, answer) = call(
        router,
        "POST",
        &format!("/schedules/{name}"),
        Some(body(&seed_target(), Some(SEED_INPUT))),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateSchedule {name} must succeed, got {status} {answer}"
    );
    name.to_string()
}

/// The `Target$Arn` a schedule read back carries.
fn stored_target(read: &serde_json::Value) -> String {
    read.get("Target")
        .and_then(|target| target.get("Arn"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// One case: a universal target, the payload the write states for it, and the refusal
/// that write earns.
struct Row {
    /// What this row is a case of.
    case: &'static str,
    /// The SDK service the target's ARN names.
    service: &'static str,
    /// The operation it names, as the ARN spells one.
    operation: &'static str,
    /// `Target$Input` as the write states it, or `None` where it states none.
    input: Option<&'static str>,
    /// The whole refusal the write earns, or `None` where the write is accepted.
    refusal: Option<String>,
}

#[tokio::test]
async fn a_universal_target_naming_a_synchronously_served_operation_is_refused() {
    let rows: [Row; 7] = [
        Row {
            // The recorded case: the synchronous start answers the finished run's own
            // outcome, which a schedule has nobody to hand to.
            case: "the synchronous start of an express run",
            service: "sfn",
            operation: "startSyncExecution",
            input: Some(
                r#"{"StateMachineArn":"arn:aws:states:eu-west-2:000000000000:stateMachine:nightly"}"#,
            ),
            refusal: Some(unsupported("StartSyncExecution")),
        },
        Row {
            // The same operation with no payload at all: it is the API that is not
            // invokable, so the refusal does not depend on what the Input states.
            case: "the same synchronous start, stating no Input",
            service: "sfn",
            operation: "startSyncExecution",
            input: None,
            refusal: Some(unsupported("StartSyncExecution")),
        },
        Row {
            // Its asynchronous twin leaves the execution behind, so a schedule invokes it.
            case: "the asynchronous twin of the same work",
            service: "sfn",
            operation: "startExecution",
            input: Some(
                r#"{"StateMachineArn":"arn:aws:states:eu-west-2:000000000000:stateMachine:nightly"}"#,
            ),
            refusal: None,
        },
        Row {
            // The same sentence covers the other half of the rule: an operation whose
            // only effect is its own answer.
            case: "a read of another service",
            service: "sqs",
            operation: "getQueueUrl",
            input: Some(r#"{"QueueName":"orders"}"#),
            refusal: Some(unsupported("getQueueUrl")),
        },
        Row {
            case: "a write of another service",
            service: "sqs",
            operation: "sendMessage",
            input: Some(SEED_INPUT),
            refusal: None,
        },
        Row {
            // `states` is the endpoint prefix and the signing name of the service whose
            // SDK service id is `sfn`, and no AWS SDK names it so, so the pair's FORM is
            // what this write is refused on rather than the operation it names.
            case: "the synchronous start under the service's endpoint prefix",
            service: "states",
            operation: "startSyncExecution",
            input: None,
            refusal: Some(invalid_pair("states", "startSyncExecution")),
        },
        Row {
            // A service the shared statement holds no APIs for is not judged on its
            // operations, so a schedule naming one is written.
            case: "an operation of a service the statement holds nothing for",
            service: "cloudfront",
            operation: "createInvalidation",
            input: Some(r#"{"DistributionId":"E1"}"#),
            refusal: None,
        },
    ];

    let router = scheduler_router();
    let held = seeded(&router, "held.synchronous_api").await;

    for (index, row) in rows.iter().enumerate() {
        let Row {
            case,
            service,
            operation,
            input,
            refusal,
        } = row;
        let name = format!("synchronous-{index}");
        let arn = universal_target(service, operation);
        let (status, answer) = call(
            &router,
            "POST",
            &format!("/schedules/{name}"),
            Some(body(&arn, *input)),
        )
        .await;
        let (read_status, read) = call(&router, "GET", &format!("/schedules/{name}"), None).await;

        if let Some(expected) = refusal {
            assert_eq!(
                (status, error_code(&answer).as_str()),
                (400, "ValidationException"),
                "case {case:?}: CreateSchedule must refuse {arn} 400 ValidationException, \
                 got {status} {answer}"
            );
            assert_eq!(
                &error_message(&answer),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                error_message(&answer)
            );
            assert_eq!(
                (read_status, error_code(&read).as_str()),
                (404, "ResourceNotFoundException"),
                "case {case:?}: a refused create persists nothing, got {read_status} {read}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: CreateSchedule must accept {arn}, got {status} {answer}"
            );
            assert_eq!(
                stored_target(&read),
                arn,
                "case {case:?}: the target must round-trip, got {read}"
            );
        }

        // The same rule on the other write path, over a schedule that already holds a
        // target a schedule may invoke.
        let (status, answer) = call(
            &router,
            "PUT",
            &format!("/schedules/{held}"),
            Some(body(&arn, *input)),
        )
        .await;
        let (_, held_read) = call(&router, "GET", &format!("/schedules/{held}"), None).await;
        let stored = stored_target(&held_read);
        if let Some(expected) = refusal {
            assert_eq!(
                (status, error_code(&answer).as_str()),
                (400, "ValidationException"),
                "case {case:?}: UpdateSchedule must refuse {arn} 400 ValidationException, \
                 got {status} {answer}"
            );
            assert_eq!(
                &error_message(&answer),
                expected,
                "case {case:?}: expected the same sentence from the update, got {:?}",
                error_message(&answer)
            );
            assert_eq!(
                stored,
                seed_target(),
                "case {case:?}: a refused update changes nothing, got {held_read}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: UpdateSchedule must accept {arn}, got {status} {answer}"
            );
            assert_eq!(
                stored, arn,
                "case {case:?}: an accepted update must be applied, got {held_read}"
            );
            let (status, answer) = call(
                &router,
                "PUT",
                &format!("/schedules/{held}"),
                Some(body(&seed_target(), Some(SEED_INPUT))),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: restoring the held schedule, got {status} {answer}"
            );
        }
    }
}
