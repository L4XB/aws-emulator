// SPDX-License-Identifier: CC0-1.0

//! What a stack UPDATE that re-declares a MUTABLE attribute of an `AWS::SQS::Queue` the stack
//! already created reports about that resource — its row, its event stream and its identity —
//! and the stack-level behaviour that only becomes observable once such an update LANDS.
//!
//! RULE under test: **a deployment that re-declares a resource the stack created with a new
//! value for a property the owning service can change on the live resource applies that change
//! through that service's own update call: the resource's row reaches `UPDATE_COMPLETE` under
//! the SAME physical id, its event stream goes `UPDATE_IN_PROGRESS` then `UPDATE_COMPLETE`
//! without ever failing, the stack reaches `UPDATE_COMPLETE` carrying no failure summary, and
//! the owning service reports the value the new declaration states.** Only a property that
//! service fixes when the resource is created classifies `Replacement`. For an `AWS::SQS::Queue`
//! the mutable properties ARE the queue's own settable attributes under their own names, so such
//! a change is one `SetQueueAttributes` against the url the stack published — never a second
//! `CreateQueue` for a queue the stack already owns.
//!
//! Two services have to agree for that to hold (CloudFormation diffs the declaration and makes
//! the call, Amazon SQS owns the queue and decides what each attribute accepts), so Amazon SQS
//! is mounted beside CloudFormation on the one engine, the way every suite of this target that
//! deploys a queue already does.
//!
//! Overlap, stated rather than hidden: the sibling suite `sqs_queue_provisioning` holds the
//! CONFIGURATION half of the same rule — that the change reaches Amazon SQS as a
//! `SetQueueAttributes` plus a `TagQueue`/`UntagQueue`, that the queue keeps its url and its
//! messages, and that a property an update stops declaring is refused rather than dropped. What
//! only this suite reaches is what the STACK reports about the resource afterwards (the row's
//! status and physical id, the ordered event stream, the absent failure summary), and the
//! follow-on call that is unreachable while such an update fails: termination protection
//! switched on AFTER an update, which then refuses a `DeleteStack` addressed by either name the
//! stack answers to.
//!
//! The rows of the first table differ along what the rule generalises over: WHICH attribute the
//! one changed property is, the DIRECTION of the change (raised, lowered), where the new value
//! sits in the range the owning service publishes for it (its published minimum, its published
//! maximum, a value between them), the FORM the template spells the value in (a JSON number and
//! the text of one), and whether the template NAMES the queue or leaves the name to
//! CloudFormation. No row changes the queue's name, which is what makes each change an in-place
//! one rather than a replacement.
//!
//! Nothing here sleeps for a span: every wait polls for the CONDITION under a generous deadline,
//! so a loaded host is slow rather than wrong.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The CloudFormation wire, the XML readings and the stack waiter this target already has,
// rather than a second copy carried here.
use crate::harness::{call, member, refusal, settled_stack, xml_blocks, xml_text, REGION};
use crate::replaced_resource_minted_identity::outputs_of;

/// The logical id every template below declares its queue under, so the template and the
/// assertions cannot name two different resources.
const QUEUE_LOGICAL_ID: &str = "Queue";

/// The `OutputKey` every template publishes the queue's url under — `Ref` on this type "returns
/// the queue URL".
const URL_OUTPUT: &str = "QueueUrl";

/// The statuses a stack operation of this suite settles in, and the two a resource's row moves
/// through while an in-place update is applied to it.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";
const UPDATE_IN_PROGRESS: &str = "UPDATE_IN_PROGRESS";
const UPDATE_FAILED: &str = "UPDATE_FAILED";

/// How long a wait for a condition this suite requires may take, and how long it waits before
/// looking again. GENEROUS on purpose: what is under test is WHICH status is reached and what is
/// then reported, never how fast — so the deadline leaves room for a loaded host while still
/// failing a condition that never holds.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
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

/// One Amazon SQS call over the `awsJson1_0` wire that service speaks, answered with the HTTP
/// status and the parsed body — a refusal is an answer this suite reads rather than a failure.
async fn sqs(router: &MultiServiceRouter, operation: &str, request: &Value) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("sqs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("AmazonSQS.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/sqs/aws4_request, \
                 SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(Bytes::from(
            serde_json::to_vec(request).expect("the request serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// One Amazon SQS call that must be served.
async fn sqs_ok(router: &MultiServiceRouter, case: &str, operation: &str, request: Value) -> Value {
    let (status, parsed) = sqs(router, operation, &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from Amazon SQS {operation}, got {status} with {parsed}"
    );
    parsed
}

/// Every attribute Amazon SQS reports for the queue at `url`.
async fn reported_attributes(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
) -> BTreeMap<String, String> {
    let reported = sqs_ok(
        router,
        case,
        "GetQueueAttributes",
        json!({"QueueUrl": url, "AttributeNames": ["All"]}),
    )
    .await;
    reported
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

/// Run one stack operation that must be accepted, then poll until the stack settles, answering
/// the `DescribeStacks` body it settled with. `action` is `CreateStack` or `UpdateStack`.
async fn deploy_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    stack: &str,
    template: &str,
) -> String {
    let (status, body) = call(
        router,
        action,
        &[member("StackName", stack), member("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with {body}"
    );
    settled_stack(case, router, REGION, stack).await
}

/// The row `DescribeStackResource` reports for one logical id: its current status and the
/// physical id the owning service minted for it.
async fn resource_row(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> (String, String) {
    let (status, body) = call(
        router,
        "DescribeStackResource",
        &[
            member("StackName", stack),
            member("LogicalResourceId", logical_id),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeStackResource({stack}, {logical_id}) answered {status} with {body}"
    );
    (
        xml_text(&body, "ResourceStatus").unwrap_or_default(),
        xml_text(&body, "PhysicalResourceId").unwrap_or_default(),
    )
}

/// The `ResourceStatus` of every event `stack` recorded for one logical id, OLDEST FIRST:
/// `DescribeStackEvents` "returns all stack related events for a specified stack in reverse
/// chronological order", so the stream is read and then un-reversed.
async fn resource_event_statuses(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> Vec<String> {
    let (status, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeStackEvents({stack}) answered {status} with {body}"
    );
    let mut oldest_first: Vec<String> = xml_blocks(&body, "member")
        .iter()
        .filter(|event| xml_text(event, "LogicalResourceId").as_deref() == Some(logical_id))
        .map(|event| xml_text(event, "ResourceStatus").unwrap_or_default())
        .collect();
    oldest_first.reverse();
    oldest_first
}

/// The template one row deploys: one `AWS::SQS::Queue` carrying `properties`, publishing the url
/// its `Ref` resolves to, under [`QUEUE_LOGICAL_ID`].
fn one_queue_template(properties: &str) -> String {
    format!(
        r#"{{"AWSTemplateFormatVersion":"2010-09-09",
             "Resources":{{"{QUEUE_LOGICAL_ID}":{{"Type":"AWS::SQS::Queue",
               "Properties":{properties}}}}},
             "Outputs":{{"{URL_OUTPUT}":{{"Value":{{"Ref":"{QUEUE_LOGICAL_ID}"}}}}}}}}"#
    )
}

/// One row of the in-place table: the properties the queue is created with, the properties the
/// update declares for it, and the one attribute Amazon SQS must report differently afterwards.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The `Properties` object the create declares, as template text.
    created: &'static str,
    /// The `Properties` object the update declares, as template text.
    updated: &'static str,
    /// The attribute the update re-values, and the text Amazon SQS must report for it — an
    /// attribute value is a string on that service's wire whatever form the template spelled it
    /// in.
    expected: (&'static str, &'static str),
}

/// The ranges below are the owning service's own published ones, from the attribute
/// documentation of its update call
/// (`smithy_query(query="doc", shape="SetQueueAttributesRequest", member="Attributes",
/// model_path="services/service-com-amazonaws-sqs-amazonsqs/smithy-model/\
/// com-amazonaws-sqs-amazonsqs.json")`): `VisibilityTimeout` "an integer from 0 to 43,200 (12
/// hours)", `ReceiveMessageWaitTimeSeconds` "an integer from 0 to 20 (seconds)", `DelaySeconds`
/// "an integer from 0 to 900 (15 minutes)" and `MessageRetentionPeriod` "an integer representing
/// seconds, from 60 (1 minute) to 1,209,600 (14 days)".
const ROWS: &[Row] = &[
    Row {
        case: "the visibility timeout raised to a value between its published bounds",
        stack: "in-place-raised-stack",
        created: r#"{"QueueName":"in-place-raised-queue","VisibilityTimeout":31,
             "Tags":[{"Key":"k","Value":"v"}]}"#,
        updated: r#"{"QueueName":"in-place-raised-queue","VisibilityTimeout":97,
             "Tags":[{"Key":"k","Value":"v"}]}"#,
        expected: ("VisibilityTimeout", "97"),
    },
    Row {
        case: "the visibility timeout lowered to the published minimum of its range",
        stack: "in-place-lowered-stack",
        created: r#"{"QueueName":"in-place-lowered-queue","VisibilityTimeout":97}"#,
        updated: r#"{"QueueName":"in-place-lowered-queue","VisibilityTimeout":0}"#,
        expected: ("VisibilityTimeout", "0"),
    },
    Row {
        case: "the visibility timeout raised to the published maximum of its range",
        stack: "in-place-maximum-stack",
        created: r#"{"QueueName":"in-place-maximum-queue","VisibilityTimeout":30}"#,
        updated: r#"{"QueueName":"in-place-maximum-queue","VisibilityTimeout":43200}"#,
        expected: ("VisibilityTimeout", "43200"),
    },
    Row {
        case: "another attribute, at its own published maximum, written as the TEXT of a number",
        stack: "in-place-text-stack",
        created: r#"{"QueueName":"in-place-text-queue","ReceiveMessageWaitTimeSeconds":"0"}"#,
        updated: r#"{"QueueName":"in-place-text-queue","ReceiveMessageWaitTimeSeconds":"20"}"#,
        expected: ("ReceiveMessageWaitTimeSeconds", "20"),
    },
    Row {
        case: "an attribute of a queue whose name CloudFormation generated",
        stack: "in-place-generated-stack",
        created: r#"{"MessageRetentionPeriod":600}"#,
        updated: r#"{"MessageRetentionPeriod":1209600}"#,
        expected: ("MessageRetentionPeriod", "1209600"),
    },
];

/// An update whose only change to an `AWS::SQS::Queue` is a mutable attribute is applied to the
/// queue the stack already has: the resource row reports `UPDATE_COMPLETE` under the physical id
/// it already carried, its events go `UPDATE_IN_PROGRESS` then `UPDATE_COMPLETE` without ever
/// failing, the stack settles `UPDATE_COMPLETE` with no failure summary, and Amazon SQS reports
/// the declared value.
#[tokio::test]
async fn an_in_place_queue_attribute_update_completes_the_resource_row_it_changed() {
    let router = build_router();

    for row in ROWS {
        let case = row.case;
        let created = deploy_and_settle(
            &router,
            case,
            "CreateStack",
            row.stack,
            &one_queue_template(row.created),
        )
        .await;
        assert_eq!(
            xml_text(&created, "StackStatus").as_deref(),
            Some(CREATE_COMPLETE),
            "case {case:?}: expected the stack to complete before the update, got {created}"
        );
        let url = outputs_of(case, &created)
            .get(URL_OUTPUT)
            .unwrap_or_else(|| panic!("case {case:?}: the stack published no queue url: {created}"))
            .clone();
        let (_, physical_id) = resource_row(&router, case, row.stack, QUEUE_LOGICAL_ID).await;
        assert_eq!(
            physical_id, url,
            "case {case:?}: expected the row's physical id to be the url the stack published, \
             got {physical_id:?}"
        );

        let updated = deploy_and_settle(
            &router,
            case,
            "UpdateStack",
            row.stack,
            &one_queue_template(row.updated),
        )
        .await;
        assert_eq!(
            (
                xml_text(&updated, "StackStatus").unwrap_or_default(),
                xml_text(&updated, "StackStatusReason").unwrap_or_default()
            ),
            (UPDATE_COMPLETE.to_string(), String::new()),
            "case {case:?}: expected the update to be applied in place with nothing to report, \
             got {updated}"
        );

        // The resource the update changed: the SAME queue, reported as updated rather than
        // created, failed or replaced.
        let (status, after) = resource_row(&router, case, row.stack, QUEUE_LOGICAL_ID).await;
        assert_eq!(
            (status.as_str(), after.as_str()),
            (UPDATE_COMPLETE, url.as_str()),
            "case {case:?}: expected the row to report an in-place update of {url}, got \
             ({status:?}, {after:?})"
        );

        // What the stack recorded about that resource while it applied the change.
        let statuses = resource_event_statuses(&router, case, row.stack, QUEUE_LOGICAL_ID).await;
        assert!(
            !statuses.iter().any(|status| status == UPDATE_FAILED),
            "case {case:?}: expected no failed update of the queue, got {statuses:?}"
        );
        assert_eq!(
            statuses.iter().rev().take(2).collect::<Vec<_>>(),
            vec![UPDATE_COMPLETE, UPDATE_IN_PROGRESS],
            "case {case:?}: expected the update's own events, got {statuses:?}"
        );

        // And the configuration the owning service holds for the queue is the declared one.
        let attributes = reported_attributes(&router, case, &url).await;
        let (attribute, value) = row.expected;
        assert_eq!(
            attributes.get(attribute).map(String::as_str),
            Some(value),
            "case {case:?}: expected Amazon SQS to hold {attribute}={value} after the update, \
             got {attributes:?}"
        );
    }
}

/// One row of the protection table: the name the calls below address the updated stack by.
#[derive(Debug, Clone, Copy)]
enum AddressedBy {
    /// The name the stack was created under.
    Name,
    /// The stack id this service minted for it, which `DescribeStacks` reports.
    StackId,
}

/// What a stack whose queue an update changed in place then refuses: termination protection
/// switched on AFTER the update makes `DeleteStack` a `ValidationError` naming the stack as the
/// request addressed it, the stack stays `UPDATE_COMPLETE` with the flag it was given, and the
/// queue the update retuned goes on serving.
///
/// The rows differ along which of the two names the stack answers to the protection and the
/// refused deletion are addressed by — "you can specify either the stack's name or its unique
/// stack ID".
#[tokio::test]
async fn a_protected_stack_refuses_a_delete_after_its_queue_was_updated_in_place() {
    let router = build_router();

    for (case, stack, queue, addressed_by) in [
        (
            "the stack addressed by the name it was created under",
            "protected-by-name-stack",
            "protected-by-name-queue",
            AddressedBy::Name,
        ),
        (
            "the stack addressed by the stack id this service minted",
            "protected-by-id-stack",
            "protected-by-id-queue",
            AddressedBy::StackId,
        ),
    ] {
        let created = deploy_and_settle(
            &router,
            case,
            "CreateStack",
            stack,
            &one_queue_template(&format!(
                r#"{{"QueueName":"{queue}","VisibilityTimeout":30}}"#
            )),
        )
        .await;
        assert_eq!(
            xml_text(&created, "StackStatus").as_deref(),
            Some(CREATE_COMPLETE),
            "case {case:?}: expected the stack to complete before the update, got {created}"
        );
        let url = outputs_of(case, &created)
            .get(URL_OUTPUT)
            .unwrap_or_else(|| panic!("case {case:?}: the stack published no queue url: {created}"))
            .clone();

        let updated = deploy_and_settle(
            &router,
            case,
            "UpdateStack",
            stack,
            &one_queue_template(&format!(
                r#"{{"QueueName":"{queue}","VisibilityTimeout":75}}"#
            )),
        )
        .await;
        assert_eq!(
            xml_text(&updated, "StackStatus").as_deref(),
            Some(UPDATE_COMPLETE),
            "case {case:?}: expected the in-place update to complete, got {updated}"
        );
        let stack_id = xml_text(&updated, "StackId")
            .unwrap_or_else(|| panic!("case {case:?}: the stack reported no StackId: {updated}"));
        let addressed = match addressed_by {
            AddressedBy::Name => stack.to_string(),
            AddressedBy::StackId => stack_id.clone(),
        };

        let (status, body) = call(
            &router,
            "UpdateTerminationProtection",
            &[
                member("StackName", &addressed),
                member("EnableTerminationProtection", "true"),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from UpdateTerminationProtection, got {status} \
             with {body}"
        );
        assert_eq!(
            xml_text(&body, "StackId").as_deref(),
            Some(stack_id.as_str()),
            "case {case:?}: expected the answer to name the stack it protected, got {body}"
        );

        // "If a user attempts to delete a stack with termination protection enabled, the
        // operation fails and the stack remains unchanged."
        let (status, body) = call(&router, "DeleteStack", &[member("StackName", &addressed)]).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the delete to be refused, got {status} with {body}"
        );
        assert_eq!(
            refusal(&body),
            (
                "ValidationError".to_string(),
                format!(
                    "Stack [{addressed}] cannot be deleted while TerminationProtection is enabled"
                )
            ),
            "case {case:?}: expected the refusal to name the stack as the request did, got {body}"
        );

        let described = settled_stack(case, &router, REGION, &addressed).await;
        assert_eq!(
            (
                xml_text(&described, "StackStatus").unwrap_or_default(),
                xml_text(&described, "EnableTerminationProtection").unwrap_or_default()
            ),
            (UPDATE_COMPLETE.to_string(), "true".to_string()),
            "case {case:?}: expected the refused delete to leave the updated stack as it was, \
             got {described}"
        );

        // The queue the update retuned is still the stack's, still carrying the declared
        // timeout, and still serving.
        let attributes = reported_attributes(&router, case, &url).await;
        assert_eq!(
            attributes.get("VisibilityTimeout").map(String::as_str),
            Some("75"),
            "case {case:?}: expected the queue to hold the updated timeout, got {attributes:?}"
        );
        let payload = format!("sent after {stack} was protected");
        sqs_ok(
            &router,
            case,
            "SendMessage",
            json!({"QueueUrl": url, "MessageBody": payload}),
        )
        .await;
        assert!(
            received_bodies(&router, case, &url).await.contains(&payload),
            "case {case:?}: expected the protected stack's queue to serve the message sent to it"
        );
    }
}

/// Poll the queue at `url` until it hands over at least one message, answering every body it
/// then holds. The look takes no checkout (`VisibilityTimeout` 0), so nothing read here is
/// hidden from a later one, and the wait is for the CONDITION rather than for a span.
async fn received_bodies(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<String> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let received = sqs_ok(
            router,
            case,
            "ReceiveMessage",
            json!({"QueueUrl": url, "MaxNumberOfMessages": 10, "VisibilityTimeout": 0}),
        )
        .await;
        let bodies: Vec<String> = received
            .get("Messages")
            .and_then(Value::as_array)
            .map(|messages| {
                messages
                    .iter()
                    .filter_map(|message| {
                        message
                            .get("Body")
                            .and_then(Value::as_str)
                            .map(ToString::to_string)
                    })
                    .collect()
            })
            .unwrap_or_default();
        if !bodies.is_empty() {
            return bodies;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the queue at {url} handed over no message at all"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
