// SPDX-License-Identifier: CC0-1.0

//! The Amazon SNS notifications OpsCenter publishes about an OpsItem, read off the Amazon SQS
//! queue subscribed to the topics the OpsItem names.
//!
//! RULE under test: AN OPSITEM IS NOTIFIED THROUGH THE TOPICS IT NAMES AS THE LAST WRITE LEFT
//! IT. "The Amazon Resource Name (ARN) of an Amazon Simple Notification Service (Amazon SNS)
//! topic where notifications are sent when this OpsItem is edited or changed"
//! (`smithy_query(query="shape", shape="OpsItemNotification",
//! model_path="services/service-com-amazonaws-ssm-amazonssm/smithy-model/com-amazonaws-ssm-amazonssm.json")`),
//! so:
//!
//! 1. a create publishes one `CREATE_OPSITEM` notification to each topic the OpsItem names and
//!    an edit publishes one `UPDATE_OPSITEM` notification to each topic it names AFTER that
//!    edit — so moving the OpsItem to another topic starts notifying the new one and stops
//!    notifying the old, and an OpsItem naming no topic is notified nowhere;
//! 2. the notification is the document a subscriber reads: WHICH change it is
//!    (`notificationEventType`) and WHICH OpsItem it happened to (`opsItemId`, the id the read
//!    of that OpsItem resolves), and nothing else — the item's own attributes are read through
//!    `GetOpsItem`;
//! 3. an entry of `Notifications` that is not written as the ARN of an Amazon SNS topic names
//!    no topic at all, so BOTH writes of an OpsItem are refused for that member
//!    (`OpsItemInvalidParameterException`, HTTP 400, `ParameterNames` naming it, and the
//!    sentence OpsCenter words for THAT member rather than the error shape's documentation
//!    text, which would read the same for every member of a write) and the write persists
//!    nothing.
//!
//! Every call goes through a front door: `AmazonSSM.<Operation>` over `awsJson1_1`, the topic
//! and its subscription over Amazon SNS's awsQuery wire, and the queue over
//! `AmazonSQS.<Operation>`. Nothing reaches into a state struct.
//!
//! The rows span what the rule generalises over: how many topics an OpsItem names, whether an
//! edit keeps, moves or clears them, and — for the refusal — the FORM the rejected value takes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ops_items::minimal;
use crate::parameter_store::{call, error_code, error_message, ACCOUNT, REGION};

/// The notification OpsCenter publishes when an OpsItem is opened, and the one it publishes
/// when an OpsItem is edited — spelled out here rather than imported from the service crate,
/// so a wrong constant in the implementation cannot make this suite pass.
const CREATE_NOTIFICATION: &str = "CREATE_OPSITEM";

/// See [`CREATE_NOTIFICATION`].
const UPDATE_NOTIFICATION: &str = "UPDATE_OPSITEM";

/// The error class a write of an OpsItem reports a member it may not carry under
/// (`smithy_query(query="operation", operation="CreateOpsItem")`: httpError 400).
const INVALID_PARAMETER: &str = "OpsItemInvalidParameterException";

/// Where the frame Systems Manager trails a refusal it worded itself with opens, up to the
/// request id it names, and where it closes — the proxy field, which an in-process answer came
/// through none of.
const ENVELOPE_HEAD: &str = " (Service: AmazonSSM; Status Code: 400; Error Code: \
                             OpsItemInvalidParameterException; Request ID: ";

/// See [`ENVELOPE_HEAD`].
const ENVELOPE_TAIL: &str = "; Proxy: null)";

/// The sentence that frame trails for this refusal: the per-member wording OpsCenter answers
/// for a `Notifications` entry that is not written as the ARN of an Amazon SNS topic, stated
/// here from the recorded answer rather than imported from the service crate, so a different
/// sentence in the implementation cannot make this suite pass.
const NOT_VALID_SENTENCE: &str = "The SNS ARN entered for Notifications is not valid.";

/// The error shape's own documentation text
/// (`smithy_query(query="shape", shape="OpsItemInvalidParameterException")`), which says only
/// that SOME argument was wrong: a refusal of this member states which member instead, so this
/// text is what the answer must NOT fall back to.
const SHAPE_DOCUMENTATION: &str =
    "A specified parameter argument isn't valid. Verify the available arguments and try again.";

/// How long a poll loop looks for a notification before failing the case.
///
/// Generous on purpose: the loop waits for the NOTIFICATIONS, looked for again until they are
/// there, so this deadline only bounds one that never arrives — a loaded or a slow host still
/// sees one that does.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// RFC 3986's unreserved characters, the only ones left literal in one
/// `application/x-www-form-urlencoded` component of an awsQuery request body.
const FORM: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// This service, Amazon SNS and Amazon SQS over ONE shared engine, as `core/router/src/lib.rs`
/// mounts them: a notification this service publishes reaches SNS's own handler, which fans it
/// out to the queue subscribed to the topic.
pub(crate) fn router_with_sns_and_sqs() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_sns_amazonsimplenotificationservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 `Authorization` whose credential scope names `service`, which is what routes the
/// request. The signature is never checked here.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTEST/20240101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000"
    )
}

/// One Amazon SNS awsQuery call (API version 2010-03-31) that must answer 200, as its XML body.
async fn sns(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    members: &[(&str, &str)],
) -> String {
    let mut body = format!("Action={action}&Version=2010-03-31");
    for (key, value) in members {
        body.push('&');
        body.push_str(&utf8_percent_encode(key, FORM).to_string());
        body.push('=');
        body.push_str(&utf8_percent_encode(value, FORM).to_string());
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("sns.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("sns"))
        .body(Bytes::from(body))
        .expect("a valid test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let rendered = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: SNS {action} must be served, got {status} with {rendered}"
    );
    rendered
}

/// The text of the first `<name>` element of an awsQuery answer.
fn element(case: &str, body: &str, name: &str) -> String {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    body.split_once(open.as_str())
        .and_then(|(_, rest)| rest.split_once(close.as_str()))
        .map(|(value, _)| value.to_string())
        .unwrap_or_else(|| panic!("case {case:?}: expected a <{name}> in {body}"))
}

/// One Amazon SQS call (`awsJson1_0`, `AmazonSQS.<Operation>`) that must answer 200.
async fn sqs(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("sqs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("AmazonSQS.{operation}"))
        .header("authorization", authorization("sqs"))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a valid test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    assert_eq!(
        status, 200,
        "case {case:?}: SQS {operation} must be served, got {status} with {parsed}"
    );
    parsed
}

/// A topic called `name` with one Amazon SQS subscriber, answered as (the topic's ARN, the url
/// its notifications are read on).
///
/// The queue carries the policy AWS documents for an SQS subscriber — the queue's own policy is
/// what admits the delivery from the topic — and the topic keeps the access policy Amazon SNS
/// gives a new one, under which the account that owns it may publish.
pub(crate) async fn given_topic_with_a_queue(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> (String, String) {
    let created = sns(router, case, "CreateTopic", &[("Name", name)]).await;
    let topic_arn = element(case, &created, "TopicArn");

    let queue = sqs(router, case, "CreateQueue", &json!({ "QueueName": name })).await;
    let url = queue["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateQueue({name}) reported no QueueUrl"))
        .to_string();
    let attributes = sqs(
        router,
        case,
        "GetQueueAttributes",
        &json!({ "QueueUrl": url, "AttributeNames": ["QueueArn"] }),
    )
    .await;
    let queue_arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueArn for {name} in {attributes}"))
        .to_string();
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "sns.amazonaws.com" },
            "Action": "sqs:SendMessage",
            "Resource": queue_arn,
            "Condition": { "ArnEquals": { "aws:SourceArn": topic_arn } },
        }],
    })
    .to_string();
    sqs(
        router,
        case,
        "SetQueueAttributes",
        &json!({ "QueueUrl": url, "Attributes": { "Policy": policy } }),
    )
    .await;
    sns(
        router,
        case,
        "Subscribe",
        &[
            ("TopicArn", topic_arn.as_str()),
            ("Protocol", "sqs"),
            ("Endpoint", queue_arn.as_str()),
            ("ReturnSubscriptionArn", "true"),
        ],
    )
    .await;
    (topic_arn, url)
}

/// Every notification waiting on the queue at `url`, oldest first, taken off it.
///
/// Drained in several receives because one `ReceiveMessage` answers at most ten messages and a
/// received message is invisible afterwards, so the loop sees each message once. What is
/// answered is the DOCUMENT each notification carried, parsed out of the Amazon SNS envelope
/// the queue holds (`Message`).
pub(crate) async fn drain(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<Value> {
    /// How many `ReceiveMessage` calls one drain makes at most.
    const MAX_RECEIVES: usize = 4;
    let mut notifications = Vec::new();
    for _ in 0..MAX_RECEIVES {
        let received = sqs(
            router,
            case,
            "ReceiveMessage",
            &json!({ "QueueUrl": url, "MaxNumberOfMessages": 10 }),
        )
        .await;
        let messages = received["Messages"].as_array().cloned().unwrap_or_default();
        if messages.is_empty() {
            break;
        }
        for message in messages {
            let envelope: Value =
                serde_json::from_str(message["Body"].as_str().unwrap_or_default())
                    .unwrap_or(Value::Null);
            let body = envelope["Message"].as_str().unwrap_or_default().to_string();
            notifications.push(serde_json::from_str(&body).unwrap_or(Value::String(body)));
        }
    }
    notifications
}

/// Poll the queue at `url` until it has handed over at least `wanted` notifications, or until
/// [`POLL_DEADLINE`] passes.
///
/// The case waits for the NOTIFICATIONS rather than for a span: one not delivered yet is looked
/// for again, and one that is never delivered fails the case at the deadline rather than
/// hanging it.
pub(crate) async fn notified_at_least(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    wanted: usize,
) -> Vec<Value> {
    let deadline = Instant::now() + POLL_DEADLINE;
    let mut notifications = Vec::new();
    loop {
        notifications.extend(drain(router, case, url).await);
        if notifications.len() >= wanted {
            return notifications;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected at least {wanted} notification(s) on {url:?} within \
             {POLL_DEADLINE:?}, got {notifications:?}"
        );
        // Hand the runtime back, so anything the emulator is doing beside this task makes
        // progress between attempts rather than only when this one happens to block.
        ::tokio::task::yield_now().await;
    }
}

/// `CreateOpsItem` that must be served, answered as the OpsItem's id.
async fn create_ops_item(router: &MultiServiceRouter, case: &str, body: &Value) -> String {
    let (status, response) = call(router, "CreateOpsItem", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateOpsItem must be served, got {status} {response}"
    );
    response["OpsItemId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create reports an OpsItemId, got {response}"))
        .to_string()
}

/// `UpdateOpsItem` that must be served.
async fn update_ops_item(router: &MultiServiceRouter, case: &str, body: &Value) {
    let (status, response) = call(router, "UpdateOpsItem", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateOpsItem must be served, got {status} {response}"
    );
}

/// The OpsItem `ops_item_id` as `GetOpsItem` reports it.
async fn read_ops_item(router: &MultiServiceRouter, case: &str, ops_item_id: &str) -> Value {
    let (status, response) = call(router, "GetOpsItem", &json!({ "OpsItemId": ops_item_id })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetOpsItem must be served, got {status} {response}"
    );
    response["OpsItem"].clone()
}

/// A `Notifications` list naming each of `topics`.
fn notifications(topics: &[&str]) -> Value {
    Value::Array(
        topics
            .iter()
            .map(|arn| json!({ "Arn": arn }))
            .collect::<Vec<Value>>(),
    )
}

/// The notification types this queue received about the OpsItem `ops_item_id`, in arrival
/// order.
fn types_about(notifications: &[Value], ops_item_id: &str) -> Vec<String> {
    notifications
        .iter()
        .filter(|notification| notification["opsItemId"] == json!(ops_item_id))
        .map(|notification| {
            notification["notificationEventType"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// RULE 1 and 2: each write of an OpsItem notifies the topics the OpsItem names as that write
/// left it, and the notification states the OpsItem the read of it reports.
///
/// The rows span the axis the rule generalises over — how many topics the OpsItem names, and
/// whether the edit keeps, moves, adds or clears them.
#[tokio::test]
async fn each_write_notifies_the_topics_the_ops_item_names_after_it() {
    /// One row: the topics (by index into the suite's four topics) the create names, and the
    /// ones the edit leaves the OpsItem naming.
    struct Row<'a> {
        case: &'a str,
        created_with: &'a [usize],
        edited_to: &'a [usize],
    }

    let router = router_with_sns_and_sqs();
    // Four topics, each with its own queue, so what reached which topic is read off that
    // topic's own subscriber.
    let mut topics = Vec::new();
    for index in 0..4 {
        topics.push(
            given_topic_with_a_queue(
                &router,
                "the suite's topics",
                &format!("ops-item-notifications-{index}"),
            )
            .await,
        );
    }

    let rows = [
        Row {
            case: "one topic the edit keeps",
            created_with: &[0],
            edited_to: &[0],
        },
        Row {
            case: "one topic the edit moves away from",
            created_with: &[1],
            edited_to: &[2],
        },
        Row {
            case: "two topics the edit narrows to one",
            created_with: &[1, 3],
            edited_to: &[3],
        },
        Row {
            case: "no topic at all, then one the edit adds",
            created_with: &[],
            edited_to: &[0],
        },
    ];

    for row in &rows {
        // Drain whatever earlier rows left, so each row reads its OWN notifications.
        for (_, url) in &topics {
            drain(&router, row.case, url).await;
        }

        let created_arns: Vec<&str> = row
            .created_with
            .iter()
            .map(|index| topics[*index].0.as_str())
            .collect();
        let mut body = minimal(&format!("An OpsItem for {}", row.case));
        body["Notifications"] = notifications(&created_arns);
        let ops_item_id = create_ops_item(&router, row.case, &body).await;

        // Every topic the CREATE named got the create notification; no other topic did.
        for (index, (_, url)) in topics.iter().enumerate() {
            if row.created_with.contains(&index) {
                let seen = notified_at_least(&router, row.case, url, 1).await;
                assert_eq!(
                    types_about(&seen, &ops_item_id),
                    vec![CREATE_NOTIFICATION.to_string()],
                    "case {}: topic {index} was named by the create, so it is notified once \
                     about the OpsItem being opened, got {seen:?}",
                    row.case
                );
                // RULE 2: the notification is the two-member document — which change it is and
                // which OpsItem it happened to — and the id is the one the create minted, which
                // is the id the read of that OpsItem resolves.
                let read = read_ops_item(&router, row.case, &ops_item_id).await;
                let notification = seen
                    .iter()
                    .find(|seen| seen["opsItemId"] == json!(ops_item_id))
                    .unwrap_or_else(|| panic!("case {}: {seen:?}", row.case));
                assert_eq!(
                    notification,
                    &json!({
                        "notificationEventType": CREATE_NOTIFICATION,
                        "opsItemId": read["OpsItemId"],
                    }),
                    "case {}: expected the notification to name the change and the OpsItem the \
                     read reports ({}), got {notification}",
                    row.case,
                    read["OpsItemId"]
                );
            } else {
                let seen = drain(&router, row.case, url).await;
                assert!(
                    types_about(&seen, &ops_item_id).is_empty(),
                    "case {}: topic {index} was not named by the create, so nothing about \
                     this OpsItem reaches it, got {seen:?}",
                    row.case
                );
            }
        }

        // The EDIT leaves the OpsItem naming another set of topics, and it is THAT set the
        // update notification goes to.
        let edited_arns: Vec<&str> = row
            .edited_to
            .iter()
            .map(|index| topics[*index].0.as_str())
            .collect();
        update_ops_item(
            &router,
            row.case,
            &json!({
                "OpsItemId": ops_item_id,
                "Notifications": notifications(&edited_arns),
                "Status": "InProgress",
            }),
        )
        .await;

        for (index, (_, url)) in topics.iter().enumerate() {
            if row.edited_to.contains(&index) {
                let seen = notified_at_least(&router, row.case, url, 1).await;
                assert_eq!(
                    types_about(&seen, &ops_item_id),
                    vec![UPDATE_NOTIFICATION.to_string()],
                    "case {}: topic {index} is named by the OpsItem after the edit, so it is \
                     notified once about the edit, got {seen:?}",
                    row.case
                );
                // The edit's notification names the same OpsItem and says it was EDITED, so a
                // subscriber reading it resolves the work item the edit left behind.
                let read = read_ops_item(&router, row.case, &ops_item_id).await;
                let notification = seen
                    .iter()
                    .find(|seen| seen["opsItemId"] == json!(ops_item_id))
                    .unwrap_or_else(|| panic!("case {}: {seen:?}", row.case));
                assert_eq!(
                    notification,
                    &json!({
                        "notificationEventType": UPDATE_NOTIFICATION,
                        "opsItemId": read["OpsItemId"],
                    }),
                    "case {}: expected the notification to name the edit and the OpsItem the \
                     read reports ({}), got {notification}",
                    row.case,
                    read["OpsItemId"]
                );
                assert_eq!(
                    read["Status"],
                    json!("InProgress"),
                    "case {}: the edit the notification is about is the one the read reports, \
                     got {read}",
                    row.case
                );
            } else {
                let seen = drain(&router, row.case, url).await;
                assert!(
                    types_about(&seen, &ops_item_id).is_empty(),
                    "case {}: topic {index} is not named by the OpsItem after the edit, so \
                     the edit notifies it nothing, got {seen:?}",
                    row.case
                );
            }
        }
    }
}

/// RULE 3: an entry of `Notifications` that is not the ARN of an Amazon SNS topic is refused by
/// BOTH writes of an OpsItem, naming that member, and the refused write persists nothing.
///
/// The rows span the FORM the rejected value takes — an ARN of another service, a bare name, a
/// truncated ARN, text that only opens like one, the empty string, an entry with no `Arn` at
/// all — beside the forms that ARE topic ARNs, including one in another account and partition.
#[tokio::test]
async fn a_notification_that_names_no_topic_is_refused_by_both_writes() {
    /// One row: the value an entry of `Notifications` carries, and whether the write is served.
    struct Row<'a> {
        case: &'a str,
        entry: Value,
        served: bool,
    }

    let router = router_with_sns_and_sqs();
    let rows = [
        Row {
            case: "a topic of this account",
            entry: json!({ "Arn": format!("arn:aws:sns:{REGION}:{ACCOUNT}:ops-alerts") }),
            served: true,
        },
        Row {
            case: "a topic of another account in another Region",
            entry: json!({ "Arn": "arn:aws:sns:eu-west-1:111122223333:page-the-oncall" }),
            served: true,
        },
        Row {
            case: "a FIFO topic in another partition",
            entry: json!({ "Arn": "arn:aws-cn:sns:cn-north-1:000000000000:ops.fifo" }),
            served: true,
        },
        Row {
            case: "a queue rather than a topic",
            entry: json!({ "Arn": format!("arn:aws:sqs:{REGION}:{ACCOUNT}:ops-alerts") }),
            served: false,
        },
        Row {
            case: "the topic name alone",
            entry: json!({ "Arn": "ops-alerts" }),
            served: false,
        },
        Row {
            case: "an ARN missing its resource field",
            entry: json!({ "Arn": format!("arn:aws:sns:{REGION}:{ACCOUNT}") }),
            served: false,
        },
        Row {
            case: "text that only opens like an ARN",
            entry: json!({ "Arn": "arn:not-an-arn" }),
            served: false,
        },
        Row {
            case: "a URL rather than an ARN",
            entry: json!({ "Arn": "https://sns.us-west-2.amazonaws.com/ops-alerts" }),
            served: false,
        },
        Row {
            case: "the empty string",
            entry: json!({ "Arn": "" }),
            served: false,
        },
        Row {
            case: "an entry naming no Arn at all",
            entry: json!({}),
            served: false,
        },
    ];

    // The OpsItem every edit below is held against: opened naming one real topic, so a refused
    // edit is observable as the topic it still names.
    let held_topic = format!("arn:aws:sns:{REGION}:{ACCOUNT}:ops-alerts");
    let mut held_body = minimal("An OpsItem whose notifications are edited");
    held_body["Notifications"] = notifications(&[held_topic.as_str()]);
    let held = create_ops_item(&router, "the edited OpsItem", &held_body).await;

    for row in &rows {
        // One source per row, so the query below reads this row's create alone.
        let source = format!("sim2real-{}", row.case.replace(' ', "-"));
        let mut body = minimal(&format!("An OpsItem naming {}", row.case));
        body["Source"] = json!(source);
        body["Notifications"] = json!([row.entry]);
        let (status, response) = call(&router, "CreateOpsItem", &body).await;
        let edit = json!({ "OpsItemId": held, "Notifications": [row.entry] });
        let (edit_status, edit_response) = call(&router, "UpdateOpsItem", &edit).await;

        if row.served {
            assert_eq!(
                status, 200,
                "case {}: the create names a topic, so it is served, got {status} {response}",
                row.case
            );
            assert_eq!(
                edit_status, 200,
                "case {}: the edit names a topic, so it is served, got {edit_status} \
                 {edit_response}",
                row.case
            );
            let read = read_ops_item(&router, row.case, &held).await;
            assert_eq!(
                read["Notifications"],
                json!([row.entry]),
                "case {}: expected the edit's topic to round-trip, got {read}",
                row.case
            );
            // Put the OpsItem back to the topic the next row's refusal is held against.
            update_ops_item(
                &router,
                row.case,
                &json!({
                    "OpsItemId": held,
                    "Notifications": notifications(&[held_topic.as_str()]),
                }),
            )
            .await;
            continue;
        }

        for (what, status, response) in [
            ("the create", status, &response),
            ("the edit", edit_status, &edit_response),
        ] {
            assert_eq!(
                status, 400,
                "case {}: {what} names no topic, so it is refused, got {status} {response}",
                row.case
            );
            assert_eq!(
                error_code(response),
                INVALID_PARAMETER,
                "case {}: expected {INVALID_PARAMETER} from {what}, got {response}",
                row.case
            );
            assert_eq!(
                response["ParameterNames"],
                json!(["Notifications"]),
                "case {}: expected {what} to name Notifications, got {response}",
                row.case
            );
            // And the refusal reads as the sentence OpsCenter words for THIS member, followed
            // by the frame Systems Manager trails a refusal it worded itself with, whose only
            // variable part is the serving response's own request id.
            let message = error_message(response);
            assert!(
                !message.contains(SHAPE_DOCUMENTATION),
                "case {}: expected {what} not to fall back to the error shape's documentation \
                 text, got {message:?}",
                row.case
            );
            let request_id = message
                .strip_prefix(NOT_VALID_SENTENCE)
                .and_then(|rest| rest.strip_prefix(ENVELOPE_HEAD))
                .and_then(|rest| rest.strip_suffix(ENVELOPE_TAIL))
                .unwrap_or_else(|| {
                    panic!(
                        "case {}: expected {what} to answer {NOT_VALID_SENTENCE:?} then \
                         {ENVELOPE_HEAD:?}<request id>{ENVELOPE_TAIL:?}, got {message:?}",
                        row.case
                    )
                });
            assert!(
                !request_id.is_empty()
                    && request_id
                        .chars()
                        .all(|c| c.is_ascii_hexdigit() || c == '-'),
                "case {}: expected {what}'s frame to name a request id, got {request_id:?}",
                row.case
            );
        }

        // Neither write persisted anything: no OpsItem was opened for this row's source, and
        // the edited OpsItem still names the topic it named before.
        let (query_status, listed) = call(
            &router,
            "DescribeOpsItems",
            &json!({
                "OpsItemFilters": [
                    { "Key": "Source", "Operator": "Equal", "Values": [source] }
                ]
            }),
        )
        .await;
        assert_eq!(
            query_status, 200,
            "case {}: the query must be served, got {query_status} {listed}",
            row.case
        );
        assert_eq!(
            listed["OpsItemSummaries"],
            json!([]),
            "case {}: a refused create opens no OpsItem, got {listed}",
            row.case
        );
        let read = read_ops_item(&router, row.case, &held).await;
        assert_eq!(
            read["Notifications"],
            notifications(&[held_topic.as_str()]),
            "case {}: a refused edit leaves the OpsItem's topics as they were, got {read}",
            row.case
        );
    }
}
