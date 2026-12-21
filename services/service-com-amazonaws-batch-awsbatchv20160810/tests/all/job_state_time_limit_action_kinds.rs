// SPDX-License-Identifier: CC0-1.0

//! Which `jobStateTimeLimitActions` entry a job queue may carry, end to end over the wire.
//!
//! The rule under test: **an entry's `action` must be the action the KIND of queue it is
//! attached to supports — `TERMINATE` for a queue whose work runs through service
//! environments, `CANCEL` for a queue over compute environments — and an entry's `state` must
//! be a state that member declares; anything else is refused with the modelled
//! `ClientException` (HTTP 400) carrying, BARE, the sentence that validator words it with
//! ("Invalid job action. Valid job actions: [<the actions that queue supports>]", "Invalid
//! job state. Valid job states: [<the states the member declares>]"), and nothing is
//! written.**
//!
//! `JobStateTimeLimitAction$action`'s own doc is where the per-kind split comes from: "For
//! job queues connected to a `ECS`, `FARGATE` or `EKS` compute environment, the only
//! supported value is `CANCEL`, which will cancel the job. For job queues connected to a
//! `SAGEMAKER_TRAINING` service environment, the only supported value is `TERMINATE`, which
//! will terminate the job."
//!
//! The rows vary what the rule generalises over: the kind of queue, the action (each
//! declared one, the other kind's, and values outside the enum in several forms), the
//! operation the entry arrives on (`CreateJobQueue` and `UpdateJobQueue`) and the position of
//! the offending entry in the list. The WAIT TIME the same validator reads is the subject of
//! `job_state_time_limit_action_wait_time`.

use serde_json::{json, Value};

use crate::job_lifecycle::{compute_environment, error_code, error_message, Batch};
use crate::service_job_submission::service_environment;

/// The one error shape a client branch of this service matches on.
const CLIENT_EXCEPTION: &str = "ClientException";

/// The prefix of Batch's frontend envelope, which this validator's sentences do NOT carry.
const ENVELOPE_PREFIX: &str = "Error executing request, Exception : ";

/// The action a queue whose work runs through service environments supports, from the member
/// doc quoted in this module's header.
const SERVICE_QUEUE_ACTION: &str = "TERMINATE";

/// The action a queue over compute environments supports; see [`SERVICE_QUEUE_ACTION`].
const COMPUTE_QUEUE_ACTION: &str = "CANCEL";

/// The one state `JobStateTimeLimitAction$state` declares
/// (`smithy_query(query="shape", shape="JobStateTimeLimitActionsState")`: [RUNNABLE]).
const DECLARED_STATE: &str = "RUNNABLE";

/// The documented minimum wait time, so no row is refused for its `maxTimeSeconds` instead.
const WAIT_SECONDS: i64 = 600;

/// One `jobStateTimeLimitActions` entry naming `action` in the state the member declares.
fn entry(action: &str) -> Value {
    json!({
        "reason": "MISCONFIGURATION:COMPUTE_ENVIRONMENT_MAX_RESOURCE",
        "state": DECLARED_STATE,
        "maxTimeSeconds": WAIT_SECONDS,
        "action": action,
    })
}

/// The `jobQueues` a describe of `reference` answers with.
async fn described_queues(batch: &Batch, reference: &str) -> Vec<Value> {
    let body = batch
        .ok("/v1/describejobqueues", json!({"jobQueues": [reference]}))
        .await;
    body["jobQueues"].as_array().cloned().unwrap_or_default()
}

/// The actions a queue's stored `jobStateTimeLimitActions` report, in order.
async fn stored_actions(batch: &Batch, reference: &str) -> Vec<String> {
    let queues = described_queues(batch, reference).await;
    queues
        .first()
        .and_then(|queue| queue["jobStateTimeLimitActions"].as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|action| action["action"].as_str().map(str::to_string))
        .collect()
}

/// One kind of job queue: how a create of it is built, and the action it supports.
struct QueueKind {
    /// What this row varies; named in every assertion.
    label: &'static str,
    /// The order (and, where the create states it, the type) a queue of this kind carries.
    order: Value,
    /// The one action an entry of this kind of queue may name.
    supported: &'static str,
}

/// Both kinds of queue, each over an environment the fixture holds.
fn queue_kinds(service_environment_arn: &str, compute_environment_arn: &str) -> Vec<QueueKind> {
    vec![
        QueueKind {
            label: "a queue over service environments",
            order: json!({
                "jobQueueType": "SAGEMAKER_TRAINING",
                "serviceEnvironmentOrder": [
                    {"order": 1, "serviceEnvironment": service_environment_arn},
                ],
            }),
            supported: SERVICE_QUEUE_ACTION,
        },
        QueueKind {
            label: "a queue over compute environments",
            order: json!({
                "computeEnvironmentOrder": [
                    {"order": 1, "computeEnvironment": compute_environment_arn},
                ],
            }),
            supported: COMPUTE_QUEUE_ACTION,
        },
    ]
}

/// A `CreateJobQueue` body for `name` of this kind, carrying `actions`.
fn create_body(kind: &QueueKind, name: &str, actions: Value) -> Value {
    let mut body = json!({
        "jobQueueName": name,
        "priority": 1,
        "jobStateTimeLimitActions": actions,
    });
    for (member, value) in kind.order.as_object().expect("an object") {
        body[member] = value.clone();
    }
    body
}

/// The sentence this validator words an unsupported action with.
fn invalid_action(supported: &str) -> String {
    format!("Invalid job action. Valid job actions: [{supported}]")
}

/// RULE: each kind of queue accepts the ONE action its own environments support, on the
/// create and on the update, and reads it back.
#[tokio::test]
async fn each_kind_of_queue_accepts_the_action_its_environments_support() {
    let batch = Batch::new();
    let service = service_environment(&batch, "se-actions").await;
    // A service environment serves ONE job queue, so the queue the UPDATE path builds below
    // names an environment of its own.
    let service_for_update = service_environment(&batch, "se-actions-updated").await;
    let compute = compute_environment(&batch, "ce-actions").await;
    let kinds_for_update = queue_kinds(&service_for_update, &compute);

    for (index, kind) in queue_kinds(&service, &compute).iter().enumerate() {
        let name = format!("q-supported-{index}");
        let created = batch
            .ok(
                "/v1/createjobqueue",
                create_body(kind, &name, json!([entry(kind.supported)])),
            )
            .await;
        assert_eq!(
            created["jobQueueName"],
            json!(&name),
            "case {}: expected the queue created, got {created}",
            kind.label
        );
        assert_eq!(
            stored_actions(&batch, &name).await,
            vec![kind.supported.to_string()],
            "case {}: expected the supported action stored, got nothing like it",
            kind.label
        );

        // The same action through the UPDATE path, onto a queue of the same kind created
        // without any entry at all.
        let updated_name = format!("q-supported-updated-{index}");
        batch
            .ok(
                "/v1/createjobqueue",
                create_body(&kinds_for_update[index], &updated_name, json!([])),
            )
            .await;
        batch
            .ok(
                "/v1/updatejobqueue",
                json!({
                    "jobQueue": &updated_name,
                    "jobStateTimeLimitActions": [entry(kind.supported)],
                }),
            )
            .await;
        assert_eq!(
            stored_actions(&batch, &updated_name).await,
            vec![kind.supported.to_string()],
            "case {} (update): expected the supported action stored",
            kind.label
        );
    }
}

/// RULE: an action the queue's own environments do NOT support — the other kind's action, or
/// a value outside the member's enum in any form — is refused 400 `ClientException` with the
/// bare sentence naming the actions that queue supports, and neither the create nor the
/// update writes anything.
#[tokio::test]
async fn an_action_the_queue_does_not_support_is_refused_and_writes_nothing() {
    let batch = Batch::new();
    let service = service_environment(&batch, "se-refused").await;
    let compute = compute_environment(&batch, "ce-refused").await;

    for (index, kind) in queue_kinds(&service, &compute).iter().enumerate() {
        // A queue of this kind that already carries its supported action, so a refused
        // update can be shown to have written nothing.
        let settled = format!("q-settled-{index}");
        batch
            .ok(
                "/v1/createjobqueue",
                create_body(kind, &settled, json!([entry(kind.supported)])),
            )
            .await;

        // The other kind's action, and values outside the enum: a declared action in another
        // case, one with a suffix, and one no enum of this service holds.
        let other = if kind.supported == SERVICE_QUEUE_ACTION {
            COMPUTE_QUEUE_ACTION
        } else {
            SERVICE_QUEUE_ACTION
        };
        let rejected: Vec<(String, Value)> = vec![
            ("the other kind's action".to_string(), json!([entry(other)])),
            (
                "the supported action in lower case".to_string(),
                json!([entry(&kind.supported.to_lowercase())]),
            ),
            (
                "the supported action with a suffix".to_string(),
                json!([entry(&format!("{}_NOW", kind.supported))]),
            ),
            (
                "a value no enum declares".to_string(),
                json!([entry("SUSPEND")]),
            ),
            (
                "the offending entry second, behind a supported one".to_string(),
                json!([entry(kind.supported), entry(other)]),
            ),
        ];

        for (position, (form, actions)) in rejected.into_iter().enumerate() {
            let case = format!("{}, {form}", kind.label);
            let name = format!("q-refused-{index}-{position}");
            let requests: Vec<(&str, &str, Value)> = vec![
                (
                    "CreateJobQueue",
                    "/v1/createjobqueue",
                    create_body(kind, &name, actions.clone()),
                ),
                (
                    "UpdateJobQueue",
                    "/v1/updatejobqueue",
                    json!({"jobQueue": &settled, "jobStateTimeLimitActions": actions}),
                ),
            ];
            for (operation, uri, body) in requests {
                let case = format!("{operation}, {case}");
                let (status, refused) = batch.call(uri, body).await;
                assert_eq!(
                    status, 400,
                    "case {case}: expected the modelled ClientException 400, got {status} \
                     {refused}"
                );
                assert_eq!(
                    error_code(&refused),
                    CLIENT_EXCEPTION,
                    "case {case}: expected the modelled {CLIENT_EXCEPTION}, got {refused}"
                );
                let message = error_message(&refused);
                assert_eq!(
                    message,
                    invalid_action(kind.supported),
                    "case {case}: expected the actions this queue supports named, got \
                     {message:?}"
                );
                assert!(
                    !message.starts_with(ENVELOPE_PREFIX),
                    "case {case}: this validator states its sentence alone, got {message:?}"
                );
            }

            // The refused create left no queue behind, and the refused update left the
            // queue it named exactly as it was.
            assert_eq!(
                described_queues(&batch, &name).await,
                Vec::<Value>::new(),
                "case {case}: a refused create must leave no job queue behind"
            );
            assert_eq!(
                stored_actions(&batch, &settled).await,
                vec![kind.supported.to_string()],
                "case {case}: a refused update must write nothing"
            );
        }
    }
}

/// RULE: a `JobStateTimeLimitAction$state` outside the states that member declares is refused
/// 400 `ClientException` with the bare sentence naming those states, whichever kind of queue
/// carries the entry.
#[tokio::test]
async fn a_state_outside_the_member_is_refused_in_the_same_validators_sentence() {
    let batch = Batch::new();
    let service = service_environment(&batch, "se-state").await;
    let compute = compute_environment(&batch, "ce-state").await;
    let expected = format!("Invalid job state. Valid job states: [{DECLARED_STATE}]");

    for (index, kind) in queue_kinds(&service, &compute).iter().enumerate() {
        for (position, state) in ["RUNNING", "runnable", "RUNNABLE_SOON", "PENDING"]
            .into_iter()
            .enumerate()
        {
            let case = format!("{}, the state {state}", kind.label);
            let name = format!("q-state-{index}-{position}");
            let mut action = entry(kind.supported);
            action["state"] = json!(state);
            let (status, refused) = batch
                .call(
                    "/v1/createjobqueue",
                    create_body(kind, &name, json!([action])),
                )
                .await;
            assert_eq!(
                status, 400,
                "case {case}: expected the modelled ClientException 400, got {status} {refused}"
            );
            let message = error_message(&refused);
            assert_eq!(
                message, expected,
                "case {case}: expected the states this member declares named, got {message:?}"
            );
            assert_eq!(
                described_queues(&batch, &name).await,
                Vec::<Value>::new(),
                "case {case}: a refused create must leave no job queue behind"
            );
        }
    }
}
