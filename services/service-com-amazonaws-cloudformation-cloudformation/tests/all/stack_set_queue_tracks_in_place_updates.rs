// SPDX-License-Identifier: CC0-1.0

//! What a StackSet rollout does to an `AWS::SQS::Queue` an instance already deployed, end to
//! end over the awsQuery wire and read back in the service that owns the queue.
//!
//! RULE under test: **a deployment that re-declares a resource it already created with a
//! changed MUTABLE property applies that change through the owning service's own update API,
//! keeping the resource's physical id and everything it holds — so the operation driving that
//! deployment reports success, not the already-exists refusal a second create would earn.** A
//! queue's mutable surface is its attributes (`SetQueueAttributes`) and its tags
//! (`TagQueue`/`UntagQueue`), none of which models an already-exists error; `CreateQueue` is
//! the one operation that does, and AWS raises it for a create naming an existing queue with
//! different attribute values.
//!
//! The rollout a StackSet drives is the surface this suite OWNS: `sqs_queue_provisioning.rs`
//! holds the same rule for a stack a client updates directly, and nothing pinned it for the
//! path where the deployment is one of a stack-set operation's — where the refusal surfaces
//! as a `FAILED` operation with the queue's own message in `StatusReason` rather than as a
//! rolled-back stack. So the assertions here are the operation's status, the instance's
//! status, and the queue itself in Amazon SQS.
//!
//! The rows differ along what the rule generalises over: WHICH part of the mutable surface the
//! revision changes (an attribute re-valued, an attribute added beside a re-valued one, the
//! tags alone) and whether the template NAMES the queue or leaves the name to CloudFormation.
//! No row changes a create-only property, which is what keeps every one of them an in-place
//! change rather than a replacement.
//!
//! Nothing here sleeps for a span the emulator owes: every wait polls for the CONDITION (an
//! operation or a stack reporting a terminal status) under a deadline far longer than any span
//! this emulator gives a transition, so a loaded host cannot decide a row.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::stack_sets::{
    instance_status, operation_status,
};

use crate::declared_topic_policy_decides_the_alarm_action::sqs;
use crate::harness::{call, member, physical_resource_id, settled_stack_status, xml_text, REGION};
use crate::stack_lifecycle::ACCOUNT_ID;

/// How long a row waits for a stack-set operation or an instance's stack to reach a terminal
/// status, and how often it looks again.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);
/// See [`SETTLE_DEADLINE`].
const LOOK_INTERVAL: Duration = Duration::from_millis(100);

/// The logical id every template here declares its queue under.
const QUEUE: &str = "Queue";

/// A router carrying CloudFormation and the Amazon SQS the declared queue really lives in, on
/// ONE engine — the shape `core/router/src/lib.rs` mounts every service in.
///
/// Its own router rather than the shared harness's, for the reason
/// `queue_handler_permissions_decide_the_deployment.rs` records: mounting Amazon SQS for every
/// suite of this target would change what the accounts those suites build hold.
fn router_with_a_queue_service() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        engine,
    ));
    router
}

/// The template a row deploys: one `AWS::SQS::Queue` carrying `properties`.
fn template(properties: &str) -> String {
    format!(r#"{{"Resources":{{"{QUEUE}":{{"Type":"AWS::SQS::Queue","Properties":{properties}}}}}}}"#)
}

/// One Amazon SQS call that must be served, answered with its parsed document.
async fn sqs_ok(router: &MultiServiceRouter, case: &str, operation: &str, request: &Value) -> Value {
    let (status, answer) = sqs(router, operation, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to succeed, got {status} with {answer}"
    );
    answer
}

/// The queue's whole attribute map, as Amazon SQS reports it.
async fn reported_attributes(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
) -> BTreeMap<String, String> {
    let answer = sqs_ok(
        router,
        case,
        "GetQueueAttributes",
        &json!({"QueueUrl": url, "AttributeNames": ["All"]}),
    )
    .await;
    answer
        .get("Attributes")
        .and_then(Value::as_object)
        .map(|attributes| {
            attributes
                .iter()
                .filter_map(|(name, value)| {
                    value.as_str().map(|value| (name.clone(), value.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The tags the queue carries, as Amazon SQS reports them.
async fn reported_tags(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
) -> BTreeMap<String, String> {
    let answer = sqs_ok(router, case, "ListQueueTags", &json!({"QueueUrl": url})).await;
    answer
        .get("Tags")
        .and_then(Value::as_object)
        .map(|tags| {
            tags.iter()
                .filter_map(|(key, value)| {
                    value.as_str().map(|value| (key.clone(), value.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Poll `DescribeStackSetOperation` the way a client's waiter does and answer the `Status` the
/// operation SETTLED on, beside the `StatusReason` it reported with it.
async fn settled_operation(
    router: &MultiServiceRouter,
    case: &str,
    stack_set: &str,
    operation_id: &str,
) -> (String, String) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let mut seen: Vec<String> = Vec::new();
    loop {
        let (status, body) = call(
            router,
            "DescribeStackSetOperation",
            &[
                member("StackSetName", stack_set),
                member("OperationId", operation_id),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeStackSetOperation to succeed, got {status} {body}"
        );
        let reported = xml_text(&body, "Status").unwrap_or_default();
        if !reported.is_empty() && !operation_status::is_in_flight(&reported) {
            return (reported, xml_text(&body, "StatusReason").unwrap_or_default());
        }
        if seen.last().map(String::as_str) != Some(reported.as_str()) {
            seen.push(reported);
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the operation to reach a terminal status, saw {seen:?}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// The `OperationId` a call that starts a stack-set operation answered with.
fn operation_id_of(case: &str, status: u16, body: &str) -> String {
    assert_eq!(
        status, 200,
        "case {case:?}: expected the call to start an operation, got {status} {body}"
    );
    xml_text(body, "OperationId")
        .unwrap_or_else(|| panic!("case {case:?}: no OperationId in {body}"))
}

/// `DescribeStackInstance` for the one instance a row deploys.
async fn describe_instance(router: &MultiServiceRouter, case: &str, stack_set: &str) -> String {
    let (status, body) = call(
        router,
        "DescribeStackInstance",
        &[
            member("StackSetName", stack_set),
            member("StackInstanceAccount", ACCOUNT_ID),
            member("StackInstanceRegion", REGION),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeStackInstance to succeed, got {status} {body}"
    );
    body
}

/// One row of the rollout table: the properties the queue is created with, the properties the
/// revision declares for it, and what Amazon SQS must report once the rollout has concluded.
struct Row {
    case: &'static str,
    /// The stack set, which is also what the row's queue is named after.
    stack_set: &'static str,
    /// The name the template declares for the queue, or `None` where CloudFormation generates
    /// it — a resource kept by its identity either way.
    declared_name: Option<&'static str>,
    /// The `Properties` object the created revision declares, as template text.
    created: &'static str,
    /// The `Properties` object the rolled-out revision declares, as template text.
    updated: &'static str,
    /// Attributes `GetQueueAttributes` must report once the rollout has concluded.
    expected_attributes: &'static [(&'static str, &'static str)],
    /// The tag map `ListQueueTags` must report then.
    expected_tags: &'static [(&'static str, &'static str)],
}

const ROWS: &[Row] = &[
    Row {
        case: "an attribute re-valued on a queue the template names",
        stack_set: "stackset-queue-timeout",
        declared_name: Some("stackset-queue-timeout-q"),
        created: r#"{"QueueName":"stackset-queue-timeout-q","VisibilityTimeout":30}"#,
        updated: r#"{"QueueName":"stackset-queue-timeout-q","VisibilityTimeout":45}"#,
        expected_attributes: &[("VisibilityTimeout", "45")],
        expected_tags: &[],
    },
    Row {
        case: "an attribute added beside a re-valued one, on a queue CloudFormation named",
        stack_set: "stackset-queue-retention",
        declared_name: None,
        created: r#"{"MessageRetentionPeriod":600}"#,
        updated: r#"{"MessageRetentionPeriod":1200,"DelaySeconds":5}"#,
        expected_attributes: &[("MessageRetentionPeriod", "1200"), ("DelaySeconds", "5")],
        expected_tags: &[],
    },
    Row {
        case: "the tags alone: one re-valued, one added, one dropped",
        stack_set: "stackset-queue-tags",
        declared_name: Some("stackset-queue-tags-q"),
        created: r#"{"QueueName":"stackset-queue-tags-q",
             "Tags":[{"Key":"stage","Value":"before"},{"Key":"retire","Value":"soon"}]}"#,
        updated: r#"{"QueueName":"stackset-queue-tags-q",
             "Tags":[{"Key":"stage","Value":"after"},{"Key":"tier","Value":"gold"}]}"#,
        // Neither revision declares an attribute, so the queue keeps `CreateQueue`'s
        // documented default visibility timeout throughout.
        expected_attributes: &[("VisibilityTimeout", "30")],
        expected_tags: &[("stage", "after"), ("tier", "gold")],
    },
];

#[tokio::test]
async fn a_rollout_applies_a_changed_queue_property_to_the_queue_the_instance_already_has() {
    let router = router_with_a_queue_service();

    for row in ROWS {
        let case = row.case;
        let (status, body) = call(
            &router,
            "CreateStackSet",
            &[
                member("StackSetName", row.stack_set),
                member("TemplateBody", &template(row.created)),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateStackSet to succeed, got {status} {body}"
        );

        let (status, body) = call(
            &router,
            "CreateStackInstances",
            &[
                member("StackSetName", row.stack_set),
                member("Accounts.member.1", ACCOUNT_ID),
                member("Regions.member.1", REGION),
            ],
        )
        .await;
        let deployment = operation_id_of(case, status, &body);
        let (concluded, reason) =
            settled_operation(&router, case, row.stack_set, &deployment).await;
        assert_eq!(
            (concluded.as_str(), reason.as_str()),
            (operation_status::SUCCEEDED, ""),
            "case {case:?}: expected the deployment to succeed before the rollout"
        );

        // The instance's own stack, and the queue the stack really created in Amazon SQS: the
        // url is the resource's physical id, because `Ref` returns the queue url for this type.
        let instance = describe_instance(&router, case, row.stack_set).await;
        let stack_id = xml_text(&instance, "StackId")
            .unwrap_or_else(|| panic!("case {case:?}: no StackId in {instance}"));
        let settled = settled_stack_status(case, &router, REGION, &stack_id).await;
        assert_eq!(
            settled, "CREATE_COMPLETE",
            "case {case:?}: expected the instance's stack to complete, got {settled:?}"
        );
        let url = physical_resource_id(&router, case, &stack_id, QUEUE).await;
        if let Some(declared) = row.declared_name {
            assert!(
                url.ends_with(&format!("/{declared}")),
                "case {case:?}: expected the declared queue's url, got {url:?}"
            );
        }

        // What the queue is BEFORE the rollout: the instant it was created, and one message it
        // holds. A re-created queue would carry neither afterwards.
        let created_timestamp = reported_attributes(&router, case, &url)
            .await
            .get("CreatedTimestamp")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: no CreatedTimestamp for {url}"));
        let payload = format!("before the rollout of {}", row.stack_set);
        sqs_ok(
            &router,
            case,
            "SendMessage",
            &json!({"QueueUrl": url, "MessageBody": payload}),
        )
        .await;

        // The rollout itself: the revision the row declares, to the one instance it holds.
        let (status, body) = call(
            &router,
            "UpdateStackSet",
            &[
                member("StackSetName", row.stack_set),
                member("TemplateBody", &template(row.updated)),
                member("Accounts.member.1", ACCOUNT_ID),
                member("Regions.member.1", REGION),
            ],
        )
        .await;
        let rollout = operation_id_of(case, status, &body);
        let (concluded, reason) = settled_operation(&router, case, row.stack_set, &rollout).await;
        assert_eq!(
            (concluded.as_str(), reason.as_str()),
            (operation_status::SUCCEEDED, ""),
            "case {case:?}: expected the rollout to be applied in place"
        );

        // The instance is up to date with the StackSet, and its stack carried the change.
        let instance = describe_instance(&router, case, row.stack_set).await;
        assert_eq!(
            xml_text(&instance, "Status").as_deref(),
            Some(instance_status::CURRENT),
            "case {case:?}: expected the instance to be current, got {instance}"
        );
        let settled = settled_stack_status(case, &router, REGION, &stack_id).await;
        assert_eq!(
            settled, "UPDATE_COMPLETE",
            "case {case:?}: expected the instance's stack to update, got {settled:?}"
        );

        // The resource kept its identity — the same queue url, the same queue — and Amazon SQS
        // reports the configuration the revision declares.
        let after = physical_resource_id(&router, case, &stack_id, QUEUE).await;
        assert_eq!(
            after, url,
            "case {case:?}: expected the queue to keep its physical id"
        );
        let attributes = reported_attributes(&router, case, &url).await;
        for (attribute, value) in row.expected_attributes {
            assert_eq!(
                attributes.get(*attribute).map(String::as_str),
                Some(*value),
                "case {case:?}: expected {attribute}={value} after the rollout, got {attributes:?}"
            );
        }
        assert_eq!(
            attributes.get("CreatedTimestamp").map(String::as_str),
            Some(created_timestamp.as_str()),
            "case {case:?}: expected the queue the deployment created, not a replacement"
        );
        let tags = reported_tags(&router, case, &url).await;
        let expected_tags: BTreeMap<String, String> = row
            .expected_tags
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        assert_eq!(
            tags, expected_tags,
            "case {case:?}: expected exactly the tags the revision declares"
        );

        // ...and it still holds what it held: the message sent before the rollout.
        let received = sqs_ok(
            &router,
            case,
            "ReceiveMessage",
            &json!({"QueueUrl": url, "MaxNumberOfMessages": 10}),
        )
        .await;
        let bodies: Vec<&str> = received
            .get("Messages")
            .and_then(Value::as_array)
            .map(|messages| {
                messages
                    .iter()
                    .filter_map(|message| message.get("Body").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            bodies,
            vec![payload.as_str()],
            "case {case:?}: expected the queue to keep what it holds, got {received}"
        );
    }
}
