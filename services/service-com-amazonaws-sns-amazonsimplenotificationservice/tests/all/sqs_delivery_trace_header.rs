// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the tracing context a published message carries onto the SQS queues
//! subscribed to the topic, driven over the wire through the real `MultiServiceRouter` with SNS
//! and SQS mounted on one engine — so the delivery is observed where a consumer observes it: on
//! the queue.
//!
//! The RULE asserted here: a notification SNS hands to a subscribed queue carries the publish's
//! own tracing context in the one message system attribute Amazon SQS takes on a send
//! ("Currently, the only supported message system attribute is AWSTraceHeader",
//! `smithy_query(query="doc",shape="SendMessageRequest",member="MessageSystemAttributes")`), so
//! a consumer stitches the publish and the receive into ONE trace. Which hop that header
//! describes is the topic's tracing mode: "By default `TracingConfig` is set to `PassThrough`,
//! and the topic passes through the tracing header it receives from an Amazon SNS publisher to
//! its subscriptions. If set to `Active`, Amazon SNS will vend X-Ray segment data"
//! (`smithy_query(query="doc",shape="SetTopicAttributesInput",member="AttributeName")`) — a
//! passing-through topic hands the publisher's header on as written, while an actively tracing
//! one records work of its own and so names a span of its OWN as the parent the subscriber's
//! work hangs from, keeping the chain (`Root`) and the sampling decision the publisher named. A
//! publish that names no chain, and one whose header names no trace at all, carry none onward.
//!
//! The rows differ along what the rule generalises over: the topic's mode (unset, `PassThrough`,
//! `Active`), the kind of topic, the header the publisher supplied (a full one, one with no
//! parent, one that is not a tracing header, none at all), the sampling decision it took, and
//! whether the subscription asked for raw message delivery.

use serde_json::{json, Value};

use crate::sqs_subscription_delivery::{element, emulator, given_queue, sns, sqs, Emulator};

/// The Region every call below is signed for, as the shared harness signs one.
const REGION: &str = "us-east-1";

/// The header a request's tracing context travels on, as X-Ray spells it.
const TRACE_HEADER: &str = "x-amzn-trace-id";

/// The one message system attribute Amazon SQS takes on a send.
const AWS_TRACE_HEADER: &str = "AWSTraceHeader";

/// A well-formed trace id (`1-<8 hex>-<24 hex>`) and a well-formed span id (16 hex), the forms
/// X-Ray documents.
const ROOT: &str = "1-67a1b2c3-0123456789abcdef01234567";
const OTHER_ROOT: &str = "1-5f84c7a1-fedcba9876543210fedcba98";
const PUBLISHER_SPAN: &str = "abcdef0123456789";

/// One awsQuery call against SNS carrying `headers` beside the ones every call carries.
///
/// The suite's own builder rather than the shared one: what this suite is about is a header the
/// PUBLISHER sets on its request, which the shared helper does not carry.
async fn sns_call_carrying(
    emulator: &Emulator,
    action: &str,
    params: &[(&str, &str)],
    headers: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-03-31");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&crate::topics_subscriptions_publish::percent_encode(value));
    }
    let mut request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("sns.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTTESTTEST/20260101/{REGION}/sns/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        );
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let request = request
        .body(bytes::Bytes::from(body))
        .expect("the test request is well formed");
    let response = emulator.router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    (status, text)
}

/// The message system attributes of the first message waiting on the queue at `url`, or `None`
/// when the queue holds no message.
///
/// Every system attribute is selected, so the assertion reads what the delivery really put on
/// the message rather than only the attribute it was looking for.
async fn received_system_attributes(emulator: &Emulator, url: &str) -> Option<Value> {
    let received = sqs(
        emulator,
        "ReceiveMessage",
        &json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 10,
            "MessageSystemAttributeNames": ["All"],
        }),
    )
    .await;
    received["Messages"]
        .as_array()
        .and_then(|messages| messages.first())
        .map(|message| message["Attributes"].clone())
}

/// The value one field of a tracing header carries, reading each `name=value` field on its own.
fn field<'a>(header: &'a str, name: &str) -> Option<&'a str> {
    header
        .split(';')
        .filter_map(|field| field.split_once('='))
        .find(|(field, _)| *field == name)
        .map(|(_, value)| value)
}

/// Whether `value` is 16 hexadecimal digits: the form of an X-Ray segment id.
fn is_span_id(value: &str) -> bool {
    value.len() == 16 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// What the delivered header must be, beside the chain and the decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Parent {
    /// The publisher's own header reaches the queue unchanged.
    AsSupplied,
    /// The topic recorded work of its own, so the header names a span of the topic's.
    MintedByTheTopic,
    /// Nothing reaches the queue: there is no chain to carry.
    NoHeaderAtAll,
}

/// One row: the case, the mode written on the topic, the header the publisher sent, the chain
/// the delivered header must name, the decision it must carry, and what its `Parent` must be.
struct Row {
    case: &'static str,
    mode: Option<&'static str>,
    supplied: Option<String>,
    root: Option<&'static str>,
    sampled: Option<&'static str>,
    parent: Parent,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a topic with no mode of its own passes the publisher's header through",
            mode: None,
            supplied: Some(format!("Root={ROOT};Parent={PUBLISHER_SPAN};Sampled=1")),
            root: Some(ROOT),
            sampled: Some("1"),
            parent: Parent::AsSupplied,
        },
        Row {
            case: "a PassThrough topic passes an unsampled header through",
            mode: Some("PassThrough"),
            supplied: Some(format!("Root={OTHER_ROOT};Sampled=0")),
            root: Some(OTHER_ROOT),
            sampled: Some("0"),
            parent: Parent::AsSupplied,
        },
        Row {
            case: "an Active topic names a span of its own as the parent",
            mode: Some("Active"),
            supplied: Some(format!("Root={ROOT};Parent={PUBLISHER_SPAN};Sampled=1")),
            root: Some(ROOT),
            sampled: Some("1"),
            parent: Parent::MintedByTheTopic,
        },
        Row {
            case: "an Active topic keeps the publisher's decision not to sample",
            mode: Some("Active"),
            supplied: Some(format!("Root={OTHER_ROOT};Parent={PUBLISHER_SPAN};Sampled=0")),
            root: Some(OTHER_ROOT),
            sampled: Some("0"),
            parent: Parent::MintedByTheTopic,
        },
        Row {
            case: "an Active topic starts a chain for a publish that named none",
            mode: Some("Active"),
            supplied: None,
            root: None,
            sampled: Some("1"),
            parent: Parent::MintedByTheTopic,
        },
        Row {
            case: "a publish that named no chain carries none onward",
            mode: Some("PassThrough"),
            supplied: None,
            root: None,
            sampled: None,
            parent: Parent::NoHeaderAtAll,
        },
        Row {
            case: "a header that names no trace carries nothing onward",
            mode: None,
            supplied: Some("Self=1;Sampled=1".to_string()),
            root: None,
            sampled: None,
            parent: Parent::NoHeaderAtAll,
        },
        Row {
            case: "a header whose Root is not a trace id carries nothing onward",
            mode: None,
            supplied: Some("Root=not-a-trace-id;Sampled=1".to_string()),
            root: None,
            sampled: None,
            parent: Parent::NoHeaderAtAll,
        },
    ]
}

/// Every row of the table, over a STANDARD topic and a standard queue, with the subscription
/// taking the notification envelope and — in the second pass — the raw message, which carries no
/// envelope at all: the header travels BESIDE the message either way.
#[tokio::test]
async fn a_published_message_carries_its_tracing_context_onto_the_subscribed_queue() {
    let emulator = emulator();

    for raw in [false, true] {
        for (at, row) in rows().into_iter().enumerate() {
            let name = format!("trace-{}-{at:02}", u8::from(raw));
            let topic = element(
                &sns(&emulator, "CreateTopic", &[("Name", &name)]).await,
                "TopicArn",
            );
            if let Some(mode) = row.mode {
                sns(
                    &emulator,
                    "SetTopicAttributes",
                    &[
                        ("TopicArn", &topic),
                        ("AttributeName", "TracingConfig"),
                        ("AttributeValue", mode),
                    ],
                )
                .await;
            }
            let (url, arn) = given_queue(&emulator, &name).await;
            let mut subscribe: Vec<(&str, &str)> = vec![
                ("TopicArn", &topic),
                ("Protocol", "sqs"),
                ("Endpoint", &arn),
            ];
            if raw {
                subscribe.push(("Attributes.entry.1.key", "RawMessageDelivery"));
                subscribe.push(("Attributes.entry.1.value", "true"));
            }
            sns(&emulator, "Subscribe", &subscribe).await;

            let headers: Vec<(&str, &str)> = match row.supplied.as_deref() {
                Some(header) => vec![(TRACE_HEADER, header)],
                None => Vec::new(),
            };
            let (status, body) = sns_call_carrying(
                &emulator,
                "Publish",
                &[("TopicArn", &topic), ("Message", "traced")],
                &headers,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {:?} (raw {raw}): Publish expected 200, got {status} / {body}",
                row.case
            );

            let attributes = received_system_attributes(&emulator, &url)
                .await
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?} (raw {raw}): the publish must reach the queue",
                        row.case
                    )
                });
            let delivered = attributes[AWS_TRACE_HEADER].as_str();
            match row.parent {
                Parent::NoHeaderAtAll => {
                    assert_eq!(
                        delivered, None,
                        "case {:?} (raw {raw}): expected no {AWS_TRACE_HEADER}, got \
                         {attributes}",
                        row.case
                    );
                    continue;
                }
                Parent::AsSupplied | Parent::MintedByTheTopic => {}
            }
            let delivered = delivered.unwrap_or_else(|| {
                panic!(
                    "case {:?} (raw {raw}): expected an {AWS_TRACE_HEADER}, got {attributes}",
                    row.case
                )
            });
            if let Some(root) = row.root {
                assert_eq!(
                    field(delivered, "Root"),
                    Some(root),
                    "case {:?} (raw {raw}): expected the publisher's chain, got \
                     {delivered:?}",
                    row.case
                );
            } else {
                // A chain the topic started: a trace id of X-Ray's own form, named by nothing
                // the request carried.
                let started = field(delivered, "Root").unwrap_or_default();
                let mut parts = started.split('-');
                assert_eq!(
                    (parts.next(), parts.next().map(str::len), parts.next().map(str::len)),
                    (Some("1"), Some(8), Some(24)),
                    "case {:?} (raw {raw}): expected a trace id, got {delivered:?}",
                    row.case
                );
            }
            assert_eq!(
                field(delivered, "Sampled"),
                row.sampled,
                "case {:?} (raw {raw}): unexpected sampling decision, got {delivered:?}",
                row.case
            );
            match row.parent {
                Parent::AsSupplied => assert_eq!(
                    Some(delivered),
                    row.supplied.as_deref(),
                    "case {:?} (raw {raw}): a passing-through topic must hand the header on \
                     as written",
                    row.case
                ),
                Parent::MintedByTheTopic => {
                    let parent = field(delivered, "Parent").unwrap_or_default();
                    assert!(
                        is_span_id(parent),
                        "case {:?} (raw {raw}): expected a span id as the parent, got \
                         {delivered:?}",
                        row.case
                    );
                    assert_ne!(
                        parent, PUBLISHER_SPAN,
                        "case {:?} (raw {raw}): the topic must name a span of its own, got \
                         {delivered:?}",
                        row.case
                    );
                }
                Parent::NoHeaderAtAll => unreachable!("answered above"),
            }
        }
    }
}

/// A FIFO topic traces exactly as a standard one does: the mode is an attribute of either kind
/// of topic, and an actively tracing FIFO topic hands its own parent to the FIFO queue
/// subscribed to it.
#[tokio::test]
async fn an_actively_tracing_fifo_topic_hands_the_queue_its_own_parent() {
    let emulator = emulator();
    let topic = element(
        &sns(
            &emulator,
            "CreateTopic",
            &[
                ("Name", "traced-orders.fifo"),
                ("Attributes.entry.1.key", "FifoTopic"),
                ("Attributes.entry.1.value", "true"),
                ("Attributes.entry.2.key", "ContentBasedDeduplication"),
                ("Attributes.entry.2.value", "true"),
            ],
        )
        .await,
        "TopicArn",
    );
    sns(
        &emulator,
        "SetTopicAttributes",
        &[
            ("TopicArn", &topic),
            ("AttributeName", "TracingConfig"),
            ("AttributeValue", "Active"),
        ],
    )
    .await;

    let created = sqs(
        &emulator,
        "CreateQueue",
        &json!({
            "QueueName": "traced-orders.fifo",
            "Attributes": {"FifoQueue": "true", "ContentBasedDeduplication": "true"},
        }),
    )
    .await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateQueue: no QueueUrl in {created}"))
        .to_string();
    let arn = crate::sqs_subscription_delivery::queue_arn(&emulator, &url).await;
    crate::sqs_subscription_delivery::set_queue_policy(
        &emulator,
        &url,
        &crate::sqs_subscription_delivery::grant_to_sns(&arn),
    )
    .await;
    sns(
        &emulator,
        "Subscribe",
        &[
            ("TopicArn", &topic),
            ("Protocol", "sqs"),
            ("Endpoint", &arn),
        ],
    )
    .await;

    let supplied = format!("Root={ROOT};Parent={PUBLISHER_SPAN};Sampled=1");
    let (status, body) = sns_call_carrying(
        &emulator,
        "Publish",
        &[
            ("TopicArn", &topic),
            ("Message", "ordered"),
            ("MessageGroupId", "group-one"),
        ],
        &[(TRACE_HEADER, &supplied)],
    )
    .await;
    assert_eq!(
        status, 200,
        "Publish to the FIFO topic expected 200, got {status} / {body}"
    );

    let attributes = received_system_attributes(&emulator, &url)
        .await
        .expect("the publish must reach the FIFO queue");
    let delivered = attributes[AWS_TRACE_HEADER]
        .as_str()
        .unwrap_or_else(|| panic!("expected an {AWS_TRACE_HEADER}, got {attributes}"));
    assert_eq!(
        field(delivered, "Root"),
        Some(ROOT),
        "the FIFO delivery must keep the publisher's chain, got {delivered:?}"
    );
    assert_eq!(
        field(delivered, "Sampled"),
        Some("1"),
        "the FIFO delivery must keep the publisher's decision, got {delivered:?}"
    );
    let parent = field(delivered, "Parent").unwrap_or_default();
    assert!(
        is_span_id(parent) && parent != PUBLISHER_SPAN,
        "the actively tracing FIFO topic must name a span of its own, got {delivered:?}"
    );
}
