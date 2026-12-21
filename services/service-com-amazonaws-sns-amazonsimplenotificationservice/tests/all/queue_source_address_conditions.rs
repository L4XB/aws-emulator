// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for a queue policy conditioned on the ADDRESS a request was made from,
//! driven over the wire through the real `MultiServiceRouter` with SNS and SQS mounted on one
//! engine.
//!
//! The RULE asserted here: `aws:SourceIp` is "the requester's IP address" (IAM's global
//! condition keys) — a fact about the CLIENT's own connection. A request an AWS service
//! principal makes on behalf of one of its resources is not made over such a connection and
//! carries no value for the key, so a statement conditioned on it is decided from that ABSENCE
//! rather than from the address the hand-over happened to arrive on: a `Deny` confined to an
//! address refuses the client's own call from that address and leaves a notification SNS hands
//! over as `sns.amazonaws.com` admitted, because the comparison the statement asks for matches
//! nothing. IAM's own rule for a key with no value also says that "a negated condition operator
//! returns true" for it, so a deny written the other way round applies to the hand-over too —
//! both directions are asserted here. The queue still decides the hand-over against the rest of
//! its policy, which is what the grant to the service principal is for.
//!
//! The rows differ along what the rule generalises over: the address the policy names (the one
//! the client is calling from, another one, and a block containing the client's), the operator
//! the statement states it under (`IpAddress` and its negation), and which call is made — the
//! client's own `SendMessage` against the notification SNS delivers for a `Publish`.

use serde_json::{json, Value};

use crate::sqs_subscription_delivery::{
    element, emulator, grant_to_sns, queue_arn, set_queue_policy, sns, sqs, Emulator,
};

/// The Region every call below is signed for, as the shared harness signs one.
const REGION: &str = "us-east-1";

/// The header a proxy states the address it forwarded a request for in, whose first entry is the
/// client's own — which is how a test states the address its own call is made from.
const FORWARDED_FOR: &str = "x-forwarded-for";

/// The address the client's calls below are made from, and one no call is made from.
const PUBLISHER_ADDRESS: &str = "203.0.113.17";
const OTHER_ADDRESS: &str = "198.51.100.23";

/// The block the publisher's own address lies in, so the rule is asserted on a network and not
/// only on a single address.
const PUBLISHER_BLOCK: &str = "203.0.113.0/24";

/// One `awsJson1_0` call against SQS made from `address`, with whatever status it answered.
async fn sqs_call_from(
    emulator: &Emulator,
    operation: &str,
    body: &Value,
    address: &str,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("sqs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("AmazonSQS.{operation}"))
        .header(FORWARDED_FOR, address)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTTESTTEST/20260101/{REGION}/sqs/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = emulator.router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed: Value = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One awsQuery call against SNS made from `address`.
async fn sns_call_from(
    emulator: &Emulator,
    action: &str,
    params: &[(&str, &str)],
    address: &str,
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-03-31");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&crate::topics_subscriptions_publish::percent_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("sns.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(FORWARDED_FOR, address)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTTESTTEST/20260101/{REGION}/sns/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("the test request is well formed");
    let response = emulator.router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    (status, text)
}

/// The queue policy that grants SNS the send and states one address condition beside it.
///
/// `operator` is the condition operator the statement is written under and `effect` its effect,
/// so one builder states both the deny on an address and its negation.
fn policy_with_address_condition(
    queue_arn: &str,
    effect: &str,
    operator: &str,
    address: &str,
) -> String {
    let mut document = serde_json::from_str::<Value>(&grant_to_sns(queue_arn))
        .expect("the shared grant is a policy document");
    document["Statement"]
        .as_array_mut()
        .expect("the grant states an array of statements")
        .push(json!({
            "Sid": "AddressCondition",
            "Effect": effect,
            "Principal": "*",
            "Action": "sqs:SendMessage",
            "Resource": queue_arn,
            "Condition": {operator: {"aws:SourceIp": address}},
        }));
    document.to_string()
}

/// Every message body waiting on the queue at `url`.
async fn bodies(emulator: &Emulator, url: &str) -> Vec<String> {
    let received = sqs(
        emulator,
        "ReceiveMessage",
        &json!({"QueueUrl": url, "MaxNumberOfMessages": 10}),
    )
    .await;
    received["Messages"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|message| message["Body"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// One row: the case, the effect and operator the address condition is stated under, the address
/// it names, whether the client's own send from [`PUBLISHER_ADDRESS`] is refused by it, and
/// whether the notification SNS hands over is admitted.
///
/// The two answers come apart under a NEGATED operator, and that is IAM's own rule for a key the
/// request carries no value for: "if the key is not present … a negated condition operator
/// returns true". A service-principal hand-over carries no address, so a `Deny` written
/// `IpAddress` does not apply to it while one written `NotIpAddress` does — which is why a queue
/// confined to a network with a negated deny admits no notification either.
type Row = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    bool,
    bool,
);

const ROWS: &[Row] = &[
    (
        "a deny on the publisher's own address",
        "Deny",
        "IpAddress",
        PUBLISHER_ADDRESS,
        true,
        true,
    ),
    (
        "a deny on the block the publisher's address lies in",
        "Deny",
        "IpAddress",
        PUBLISHER_BLOCK,
        true,
        true,
    ),
    (
        "a deny on another address",
        "Deny",
        "IpAddress",
        OTHER_ADDRESS,
        false,
        true,
    ),
    (
        "a deny on every address but another one",
        "Deny",
        "NotIpAddress",
        OTHER_ADDRESS,
        true,
        false,
    ),
    (
        "a deny on every address but the publisher's block",
        "Deny",
        "NotIpAddress",
        PUBLISHER_BLOCK,
        false,
        false,
    ),
];

/// A queue policy conditioned on the requester's address decides the CLIENT's own send, and
/// leaves the notification SNS delivers for a publish admitted either way.
#[tokio::test]
async fn an_address_condition_decides_a_direct_send_and_admits_an_sns_delivery() {
    let emulator = emulator();

    for (at, (case, effect, operator, address, refuses_the_client, admits_the_notification)) in
        ROWS.iter().enumerate()
    {
        let name = format!("address-condition-{at:02}");
        let topic = element(
            &sns(&emulator, "CreateTopic", &[("Name", &name)]).await,
            "TopicArn",
        );
        let created = sqs(&emulator, "CreateQueue", &json!({"QueueName": name})).await;
        let url = created["QueueUrl"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no QueueUrl in {created}"))
            .to_string();
        let arn = queue_arn(&emulator, &url).await;
        set_queue_policy(
            &emulator,
            &url,
            &policy_with_address_condition(&arn, effect, operator, address),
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

        // The client's OWN send, from the address the policy is written about.
        let (status, answered) = sqs_call_from(
            &emulator,
            "SendMessage",
            &json!({"QueueUrl": url, "MessageBody": "direct"}),
            PUBLISHER_ADDRESS,
        )
        .await;
        if *refuses_the_client {
            assert_eq!(
                status, 403,
                "case {case:?}: the client's own send must be refused, got {status} with \
                 {answered}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: the client's own send must be served, got {status} with \
                 {answered}"
            );
        }

        // And the same payload published to the topic, from the same address: the hand-over is
        // made by the service principal, which carries no address of its own, so a statement
        // testing that address decides from its ABSENCE — a plain comparison matches nothing and
        // leaves the notification admitted, while a negated one holds and refuses it.
        let (status, body) = sns_call_from(
            &emulator,
            "Publish",
            &[("TopicArn", &topic), ("Message", "published")],
            PUBLISHER_ADDRESS,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: Publish expected 200, got {status} / {body}"
        );
        let delivered = bodies(&emulator, &url).await;
        let reached = delivered.iter().any(|body| body.contains("published"));
        assert_eq!(
            reached, *admits_the_notification,
            "case {case:?}: expected the notification to be admitted: \
             {admits_the_notification}, got {delivered:?}"
        );
    }
}

/// The CONTROL: a queue whose policy grants the service principal nothing still receives no
/// notification, so the admission above is the grant's doing and not a gate that stopped
/// deciding.
#[tokio::test]
async fn a_queue_that_grants_the_service_principal_nothing_receives_no_notification() {
    let emulator = emulator();
    let topic = element(
        &sns(&emulator, "CreateTopic", &[("Name", "ungranted-topic")]).await,
        "TopicArn",
    );
    let created = sqs(
        &emulator,
        "CreateQueue",
        &json!({"QueueName": "ungranted-queue"}),
    )
    .await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("no QueueUrl in {created}"))
        .to_string();
    let arn = queue_arn(&emulator, &url).await;
    // A policy that grants another account's principal the send, and this service principal
    // nothing: the queue states a document, and it admits no notification.
    set_queue_policy(
        &emulator,
        &url,
        &json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Sid": "AnotherPrincipal",
                "Effect": "Allow",
                "Principal": {"AWS": "arn:aws:iam::111122223333:root"},
                "Action": "sqs:SendMessage",
                "Resource": arn,
            }],
        })
        .to_string(),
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

    let (status, body) = sns_call_from(
        &emulator,
        "Publish",
        &[("TopicArn", &topic), ("Message", "withheld")],
        PUBLISHER_ADDRESS,
    )
    .await;
    assert_eq!(
        status, 200,
        "Publish expected 200, got {status} / {body}"
    );
    assert!(
        bodies(&emulator, &url).await.is_empty(),
        "a queue that grants the service principal nothing must receive no notification"
    );
}
