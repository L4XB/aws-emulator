// SPDX-License-Identifier: CC0-1.0

//! The queue url a stack PUBLISHES for an `AWS::SQS::Queue`, put to work: every
//! queue-addressed Amazon SQS call a client makes with it, and the notification the same
//! stack's topic fans out to that queue, read through that very string.
//!
//! RULE: a handle one service publishes for a resource ANOTHER service owns is the handle that
//! service assigned, so EVERY operation of the owning service that takes the handle accepts it
//! — for an `AWS::SQS::Queue` the url CloudFormation republishes (`Ref`, `Fn::GetAtt
//! <Queue>.QueueUrl`, the `PhysicalResourceId` both `DescribeStackResource` and
//! `DescribeStackResources` report, and an `Output` built from them) is one string, and a
//! client sending it to any queue-addressed operation — the read path included — is answered
//! rather than refused for a queue that does not exist. A url a stack COMPOSED from a
//! service's published regional host names an endpoint this emulator does not answer on, so a
//! client handed it could neither read nor write the queue the stack just created.
//!
//! What this suite reaches that the url-agreement suites of this target do not
//! (`queue_url_published_matches_amazon_sqs.rs` pins which STRING each surface carries,
//! `redeployed_queue_keeps_its_reported_url.rs` what the next deployment does with it): the
//! published handle is driven through the whole data plane — the attribute read, the tag read,
//! the send, the RECEIVE, the visibility change and the delete — and through the delivery the
//! stack's own `AWS::SNS::Subscription` performs onto the queue, which is how a client reads a
//! stack-deployed fan-out at all.
//!
//! The rows differ along what the rule generalises over: whether the template NAMES the queue
//! or leaves the name to CloudFormation, and the envelope the declared subscription asks for
//! (the notification document, or the bare body `RawMessageDelivery` delivers) — and each row
//! drives the operation table against every surface the stack republishes the url on.
//!
//! Amazon SNS and Amazon SQS are mounted beside CloudFormation on the one engine, as the queue
//! suites of this target already do it: the three services have to AGREE for the rule to hold.
//!
//! Nothing here waits out a span: the stack is polled to its terminal status and the queue is
//! looked at again until the delivery has arrived or a generous deadline passes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

use crate::declared_topic_policy_decides_the_alarm_action::sqs;
use crate::harness::{
    call, create_stack, member, physical_resource_id, settled_stack, settled_stack_status,
    stack_event_reasons, xml_texts, REGION,
};
use crate::replaced_resource_minted_identity::outputs_of;
use crate::stack_lifecycle::sns;

/// One address this emulator can be SERVED at, which this suite's router announces as its own
/// endpoint.
///
/// The rule is only OBSERVABLE with a base set: the url Amazon SQS reports names the endpoint
/// the call reached, while an emulator served nowhere falls back to that service's published
/// regional host — the very string a provider that composed the url from the queue's name would
/// produce, so the two surfaces would agree by accident and every call would still be answered.
const SERVED_AT: &str = "https://127.0.0.1:9297";

/// The endpoint root Amazon SQS reports a queue url at for an emulator served at
/// [`SERVED_AT`]: that very address, because a reported queue url is a string the client sends
/// back and so has to name an endpoint this emulator answers on — never a host composed under it,
/// which no resolver answers.
const REPORTED_ROOT: &str = "https://127.0.0.1:9297/";

/// The logical ids every row's template declares its resources under.
const QUEUE_ID: &str = "Queue";
const TOPIC_ID: &str = "Topic";

/// The output keys a row publishes the queue's url and its topic's ARN under.
const REF_OUTPUT: &str = "QueueUrlByRef";
const ATTRIBUTE_OUTPUT: &str = "QueueUrlByAttribute";
const TOPIC_OUTPUT: &str = "TopicArn";

/// The service principal Amazon SNS performs a delivery to a subscribed queue as, which that
/// queue's own policy has to allow.
const SNS_PRINCIPAL: &str = "sns.amazonaws.com";

/// The body every row publishes to its topic, so an arrived message is known by its content.
const NOTIFIED: &str = "a notification for the stack's own queue";

/// The `Type` member Amazon SNS's notification envelope carries, which a subscriber that did
/// not ask for raw delivery receives the published body inside.
const NOTIFICATION: &str = "Notification";

/// The visibility timeout the row's `ChangeMessageVisibility` asks for. Its value is
/// immaterial to the rule — what is under test is that the call carrying the stack's handle is
/// answered — so it is the default an unconfigured queue already has.
const VISIBILITY_TIMEOUT: i64 = 30;

/// How long a row looks for the delivery it expects, and how often it looks again. Generous, so
/// a loaded host cannot decide a row: the wait is on the CONDITION (a message on the queue) and
/// never on a span of the clock.
const DELIVERY_DEADLINE: Duration = Duration::from_secs(30);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// A router carrying CloudFormation, Amazon SNS and Amazon SQS on ONE engine — the shape
/// `core/router/src/lib.rs` mounts every service in — served at [`SERVED_AT`].
///
/// Its own router rather than the shared harness's, for the reason the other queue suites of
/// this target record: mounting Amazon SQS for every suite would change what the accounts those
/// suites build hold.
fn router_with_a_queue_service() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sns_amazonsimplenotificationservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        engine,
    ));
    router.set_url_base(EndpointUrl::parse(SERVED_AT).expect("the suite's base URL must parse"));
    router
}

/// One row: the queue a stack declares, and the envelope its declared subscription asks for.
struct Row {
    case: &'static str,
    stack: &'static str,
    topic: &'static str,
    /// The `QueueName` the template states, or `None` where CloudFormation names the queue.
    queue_name: Option<&'static str>,
    /// Whether the subscription asks for the bare published body rather than the notification
    /// document, which is what `RawMessageDelivery` asks for.
    raw: bool,
}

const ROWS: &[Row] = &[
    // The shape a template that hands its queue to a consumer takes: no `QueueName` at all, so
    // the name — and therefore the url — is CloudFormation's to obtain from Amazon SQS.
    Row {
        case: "a queue CloudFormation names, subscribed for the notification envelope",
        stack: "published-url-data-plane-generated",
        topic: "published-url-data-plane-generated-topic",
        queue_name: None,
        raw: false,
    },
    Row {
        case: "a queue CloudFormation names, subscribed for the raw published body",
        stack: "published-url-data-plane-raw",
        topic: "published-url-data-plane-raw-topic",
        queue_name: None,
        raw: true,
    },
    Row {
        case: "a queue the template names, subscribed for the notification envelope",
        stack: "published-url-data-plane-named",
        topic: "published-url-data-plane-named-topic",
        queue_name: Some("published-url-data-plane-named-queue"),
        raw: false,
    },
];

/// The template a row deploys: the queue, the topic, the queue policy that lets the topic send
/// to it, the subscription itself, and the outputs that republish the queue's url.
fn template(row: &Row) -> String {
    let mut queue_properties = serde_json::Map::new();
    if let Some(name) = row.queue_name {
        queue_properties.insert("QueueName".to_string(), json!(name));
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            QUEUE_ID: {
                "Type": "AWS::SQS::Queue",
                "Properties": Value::Object(queue_properties),
            },
            TOPIC_ID: {
                "Type": "AWS::SNS::Topic",
                "Properties": { "TopicName": row.topic },
            },
            "QueuePolicy": {
                "Type": "AWS::SQS::QueuePolicy",
                "Properties": {
                    "Queues": [{ "Ref": QUEUE_ID }],
                    "PolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Sid": "AllowTheStacksTopicToSend",
                            "Effect": "Allow",
                            "Principal": { "Service": SNS_PRINCIPAL },
                            "Action": "sqs:SendMessage",
                            "Resource": { "Fn::GetAtt": [QUEUE_ID, "Arn"] },
                        }],
                    },
                },
            },
            "Subscription": {
                "Type": "AWS::SNS::Subscription",
                "Properties": {
                    "TopicArn": { "Ref": TOPIC_ID },
                    "Protocol": "sqs",
                    "Endpoint": { "Fn::GetAtt": [QUEUE_ID, "Arn"] },
                    "RawMessageDelivery": row.raw,
                },
            },
        },
        "Outputs": {
            REF_OUTPUT: { "Value": { "Ref": QUEUE_ID } },
            ATTRIBUTE_OUTPUT: { "Value": { "Fn::GetAtt": [QUEUE_ID, "QueueUrl"] } },
            TOPIC_OUTPUT: { "Value": { "Ref": TOPIC_ID } },
        },
    })
    .to_string()
}

/// The `PhysicalResourceId` `DescribeStackResources` — the plural read, which reports every
/// resource of the stack — carries for `logical_id`.
async fn physical_id_in_the_plural_read(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    logical_id: &str,
) -> Option<String> {
    let (status, body) = call(
        router,
        "DescribeStackResources",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStackResources, got {status} with {body}"
    );
    xml_texts(&body, "LogicalResourceId")
        .into_iter()
        .zip(xml_texts(&body, "PhysicalResourceId"))
        .find(|(logical, _)| logical == logical_id)
        .map(|(_, physical)| physical)
}

/// One queue-addressed Amazon SQS call made with the handle the stack published, asserted to be
/// ANSWERED: a handle the service does not resolve is refused, so the status alone decides it.
async fn accepted(
    router: &MultiServiceRouter,
    case: &str,
    surface: &str,
    operation: &str,
    request: &Value,
) -> Value {
    let (status, answered) = sqs(router, operation, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected Amazon SQS to answer {operation} made with the url the stack \
         published as {surface} ({:?}), got {status} with {answered}",
        request.get("QueueUrl")
    );
    answered
}

/// Drive the whole queue-addressed data plane with ONE published handle: the attribute read,
/// the tag read, a send, the RECEIVE of what was sent, the visibility change on what came back
/// and its delete. Every one of these takes the queue's url as its required `QueueUrl` member,
/// so each is a call the published handle has to be accepted by.
async fn every_queue_addressed_call_is_answered(
    router: &MultiServiceRouter,
    case: &str,
    surface: &str,
    url: &str,
) {
    accepted(
        router,
        case,
        surface,
        "GetQueueAttributes",
        &json!({ "QueueUrl": url, "AttributeNames": ["All"] }),
    )
    .await;
    accepted(
        router,
        case,
        surface,
        "ListQueueTags",
        &json!({ "QueueUrl": url }),
    )
    .await;

    let body = format!("{surface} sent this");
    accepted(
        router,
        case,
        surface,
        "SendMessage",
        &json!({ "QueueUrl": url, "MessageBody": body }),
    )
    .await;
    let received = accepted(
        router,
        case,
        surface,
        "ReceiveMessage",
        &json!({ "QueueUrl": url, "MaxNumberOfMessages": 10 }),
    )
    .await;
    let message = received["Messages"]
        .as_array()
        .and_then(|messages| messages.first())
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the receive made with the url published as {surface} to \
                 carry the message sent through it, got {received}"
            )
        });
    assert_eq!(
        message["Body"].as_str(),
        Some(body.as_str()),
        "case {case:?}: expected the message received through {surface} to carry {body:?}, got \
         {message}"
    );
    let receipt = message["ReceiptHandle"].as_str().unwrap_or_else(|| {
        panic!("case {case:?}: expected a receipt handle for the received message, got {message}")
    });

    accepted(
        router,
        case,
        surface,
        "ChangeMessageVisibility",
        &json!({
            "QueueUrl": url,
            "ReceiptHandle": receipt,
            "VisibilityTimeout": VISIBILITY_TIMEOUT,
        }),
    )
    .await;
    accepted(
        router,
        case,
        surface,
        "DeleteMessage",
        &json!({ "QueueUrl": url, "ReceiptHandle": receipt }),
    )
    .await;
}

/// Every body waiting on the queue at `url`, taken off it so a later look sees only what
/// arrived since.
async fn drained(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<String> {
    let received = accepted(
        router,
        case,
        "the published handle",
        "ReceiveMessage",
        &json!({ "QueueUrl": url, "MaxNumberOfMessages": 10 }),
    )
    .await;
    let messages = received["Messages"].as_array().cloned().unwrap_or_default();
    let mut bodies = Vec::new();
    for message in &messages {
        if let Some(receipt) = message["ReceiptHandle"].as_str() {
            accepted(
                router,
                case,
                "the published handle",
                "DeleteMessage",
                &json!({ "QueueUrl": url, "ReceiptHandle": receipt }),
            )
            .await;
        }
        bodies.push(message["Body"].as_str().unwrap_or_default().to_string());
    }
    bodies
}

/// Look at the queue at `url` until a message has arrived or the deadline passes, reading it at
/// least once.
async fn arrived(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<String> {
    let deadline = Instant::now() + DELIVERY_DEADLINE;
    let mut held = drained(router, case, url).await;
    while held.is_empty() && Instant::now() < deadline {
        tokio::time::sleep(LOOK_AGAIN).await;
        held.extend(drained(router, case, url).await);
    }
    held
}

#[tokio::test]
async fn the_url_a_stack_publishes_is_accepted_by_every_queue_addressed_call() {
    for row in ROWS {
        let case = row.case;
        let router = router_with_a_queue_service();
        let (status, created) = create_stack(&router, row.stack, &template(row), &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {created}"
        );
        let reached = settled_stack_status(case, &router, REGION, row.stack).await;
        let reasons = stack_event_reasons(&router, REGION, row.stack).await;
        assert_eq!(
            reached, "CREATE_COMPLETE",
            "case {case:?}: expected the create to complete, got {reached} with {reasons:?}"
        );

        // The four surfaces the stack republishes the queue's url on, which carry ONE string.
        let described = settled_stack(case, &router, REGION, row.stack).await;
        let outputs = outputs_of(case, &described);
        let published = |key: &str| {
            outputs.get(key).cloned().unwrap_or_else(|| {
                panic!("case {case:?}: expected the stack to publish {key}, got {described}")
            })
        };
        let singular = physical_resource_id(&router, case, row.stack, QUEUE_ID).await;
        let plural = physical_id_in_the_plural_read(case, &router, row.stack, QUEUE_ID)
            .await
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected DescribeStackResources to report {QUEUE_ID}")
            });
        let surfaces: Vec<(&str, String)> = vec![
            ("the Ref output", published(REF_OUTPUT)),
            ("the Fn::GetAtt QueueUrl output", published(ATTRIBUTE_OUTPUT)),
            ("the PhysicalResourceId of DescribeStackResource", singular),
            ("the PhysicalResourceId of DescribeStackResources", plural),
        ];
        let handle = surfaces[0].1.clone();
        for (surface, value) in &surfaces {
            assert_eq!(
                value, &handle,
                "case {case:?}: expected {surface} to carry the same queue url as the Ref output \
                 ({handle:?}), got {value:?}"
            );
            assert!(
                value.starts_with(REPORTED_ROOT),
                "case {case:?}: expected {surface} to carry a url under {REPORTED_ROOT}, got \
                 {value:?}"
            );
        }

        // Every queue-addressed call, made with each surface's own string.
        for (surface, value) in &surfaces {
            every_queue_addressed_call_is_answered(&router, case, surface, value).await;
        }
    }
}

#[tokio::test]
async fn a_stacks_fan_out_is_read_through_the_url_the_stack_published() {
    for row in ROWS {
        let case = row.case;
        let router = router_with_a_queue_service();
        let (status, created) = create_stack(&router, row.stack, &template(row), &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {created}"
        );
        let reached = settled_stack_status(case, &router, REGION, row.stack).await;
        let reasons = stack_event_reasons(&router, REGION, row.stack).await;
        assert_eq!(
            reached, "CREATE_COMPLETE",
            "case {case:?}: expected the create to complete, got {reached} with {reasons:?}"
        );
        let described = settled_stack(case, &router, REGION, row.stack).await;
        let outputs = outputs_of(case, &described);
        let url = outputs.get(REF_OUTPUT).cloned().unwrap_or_else(|| {
            panic!("case {case:?}: expected the stack to publish {REF_OUTPUT}, got {described}")
        });
        let topic = outputs.get(TOPIC_OUTPUT).cloned().unwrap_or_else(|| {
            panic!("case {case:?}: expected the stack to publish {TOPIC_OUTPUT}, got {described}")
        });

        // The publish the stack's own subscription delivers to its queue.
        let (status, answered) = sns(
            &router,
            "Publish",
            &[("TopicArn", &topic), ("Message", NOTIFIED)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from Publish, got {status} with {answered}"
        );

        // ...read through the url the stack published, which is the only handle a client that
        // deployed the template holds.
        let bodies = arrived(&router, case, &url).await;
        assert_eq!(
            bodies.len(),
            1,
            "case {case:?}: expected one delivery on the queue the stack published at {url:?}, \
             got {bodies:?}"
        );
        if row.raw {
            assert_eq!(
                bodies[0], NOTIFIED,
                "case {case:?}: expected the raw-delivery subscriber to receive the published \
                 body, got {:?}",
                bodies[0]
            );
            continue;
        }
        let envelope: Value = serde_json::from_str(&bodies[0]).unwrap_or_else(|error| {
            panic!(
                "case {case:?}: expected the delivery to carry the notification envelope \
                 ({error}), got {:?}",
                bodies[0]
            )
        });
        let carried = (
            envelope["Type"].as_str(),
            envelope["Message"].as_str(),
            envelope["TopicArn"].as_str(),
        );
        assert_eq!(
            carried,
            (Some(NOTIFICATION), Some(NOTIFIED), Some(topic.as_str())),
            "case {case:?}: expected the envelope to name the topic and carry the published \
             body, got {envelope}"
        );
    }
}
