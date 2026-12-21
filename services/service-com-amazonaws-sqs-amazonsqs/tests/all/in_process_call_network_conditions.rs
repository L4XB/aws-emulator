// SPDX-License-Identifier: CC0-1.0

//! What a queue policy conditioned on the NETWORK a call was made over decides, for the two
//! kinds of request this endpoint answers.
//!
//! The rule under test: `aws:SourceIp` is "the requester's IP address" (AWS General Reference,
//! *Global condition context keys*), a fact of the CONNECTION a request arrived on. A CLIENT's
//! request arrived on one, so the gate answers the key with the address it was made from — the
//! first hop a proxy stated it was forwarded for, else the loopback host every connection to
//! this emulator is made from. The call another emulated SERVICE makes into this one arrived on
//! no connection at all: it is made from inside this process, for a resource of that service,
//! so the request carries NO value for the key. Either way the key is one this gate MODELS, so
//! a statement conditioned on it is decided — from the value for a client, and from the absence
//! for a hand-over, where a plain comparison matches nothing while a negated one and a `Null`
//! asking for absence hold — rather than left undecided and read fail-closed.
//!
//! Why it matters: the network perimeter a queue's own policy carries for its DIRECT callers —
//! a `Deny` of the addresses they may not send from — is about no delivery another service
//! hands the queue on behalf of one of its own resources, so such a policy still takes the
//! notifications and fan-outs addressed to the queue while refusing the client it names.
//!
//! Nothing here is seeded into the queue's store: the queue is created and its `Policy` written
//! through this service's own operations, and a hand-over is marked the way the framework marks
//! one — by the chain-depth extension the in-process callback transport stamps on every call it
//! makes (`smithy_server_runtime::CallbackRecursionDepth`), which is a request EXTENSION and so
//! the one thing about a request a caller outside this process cannot state for itself.
//!
//! The rows differ along what the rule generalises over: which operator states the clause and
//! its polarity, whether the address it names is the one the caller is dialling from, and
//! whether the call is a client's own request or the hand-over another service makes.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    account, attribute_count, authorization_in, create_ok, emulator, expected_arn, host_in,
    message_of, ok, REGION,
};

/// The address every connection to this emulator is made from, and so the value the gate
/// answers for a client that nothing forwarded.
const LOOPBACK: &str = "127.0.0.1";

/// A network a clause names that no caller here dials from, out of the block RFC 5737 reserves
/// for documentation.
const OTHER_NETWORK: &str = "203.0.113.0/24";

/// Which kind of request one row drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Caller {
    /// A client of this endpoint, dialling it over a connection.
    Client,
    /// The hand-over another emulated service makes in-process, for a resource of its own.
    InProcessService,
}

/// Send `SendMessage` as `caller` makes it, and answer the HTTP status and the parsed body.
///
/// The in-process form is the same request a client makes, carrying the chain-depth extension
/// the callback transport stamps on every call one service makes into another — the stamp is
/// always the NEXT depth of the chain, so it is never zero.
async fn send_message(
    router: &MultiServiceRouter,
    caller: Caller,
    url: &str,
    body: &str,
) -> (u16, Value) {
    let mut request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", host_in(REGION))
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", "AmazonSQS.SendMessage")
        .header("authorization", authorization_in(REGION));
    if caller == Caller::InProcessService {
        request = request.extension(smithy_server_runtime::CallbackRecursionDepth(1));
    }
    let payload = json!({ "QueueUrl": url, "MessageBody": body });
    let request = request
        .body(Bytes::from(payload.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// A queue policy denying `sqs:SendMessage` to every principal under `condition`, which is the
/// shape a network perimeter on a queue takes.
fn deny_under(queue_arn: &str, condition: Value) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "DenyUnderTheNetworkClause",
            "Effect": "Deny",
            "Principal": "*",
            "Action": "sqs:SendMessage",
            "Resource": queue_arn,
            "Condition": condition,
        }],
    })
    .to_string()
}

/// One row: the case, the clause the `Deny` carries, who makes the call, and whether the send
/// is allowed.
struct Row {
    case: &'static str,
    condition: fn() -> Value,
    caller: Caller,
    allowed: bool,
}

/// The rows, spanning the forms a network clause takes and both kinds of caller.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a deny of the address a client is dialling from",
            condition: || json!({"IpAddress": {"aws:SourceIp": format!("{LOOPBACK}/32")}}),
            caller: Caller::Client,
            allowed: false,
        },
        Row {
            case: "a deny of the address a client is dialling from, met by a service's hand-over",
            condition: || json!({"IpAddress": {"aws:SourceIp": format!("{LOOPBACK}/32")}}),
            caller: Caller::InProcessService,
            allowed: true,
        },
        Row {
            case: "a deny of a network no caller dials from",
            condition: || json!({"IpAddress": {"aws:SourceIp": OTHER_NETWORK}}),
            caller: Caller::Client,
            allowed: true,
        },
        Row {
            case: "a deny of a network no caller dials from, met by a service's hand-over",
            condition: || json!({"IpAddress": {"aws:SourceIp": OTHER_NETWORK}}),
            caller: Caller::InProcessService,
            allowed: true,
        },
        Row {
            case: "a deny of every caller outside one network",
            condition: || json!({"NotIpAddress": {"aws:SourceIp": OTHER_NETWORK}}),
            caller: Caller::Client,
            allowed: false,
        },
        Row {
            // The negated comparison is what a key carrying NO value still settles, so the
            // absence refuses rather than leaving the statement undecided.
            case: "a deny of every caller outside one network, met by a service's hand-over",
            condition: || json!({"NotIpAddress": {"aws:SourceIp": OTHER_NETWORK}}),
            caller: Caller::InProcessService,
            allowed: false,
        },
        Row {
            case: "a deny of every caller carrying no address at all",
            condition: || json!({"Null": {"aws:SourceIp": "true"}}),
            caller: Caller::Client,
            allowed: true,
        },
        Row {
            case: "a deny of every caller carrying no address at all, met by a service's hand-over",
            condition: || json!({"Null": {"aws:SourceIp": "true"}}),
            caller: Caller::InProcessService,
            allowed: false,
        },
        Row {
            // The private address inside a VPC: no request reaches this emulator through a VPC
            // endpoint, so neither caller carries one.
            case: "a deny of a private address inside a VPC",
            condition: || json!({"IpAddress": {"aws:VpcSourceIp": OTHER_NETWORK}}),
            caller: Caller::InProcessService,
            allowed: true,
        },
    ]
}

/// A queue policy's `Deny` conditioned on the requester's network decides a client's own send
/// from the address it dialled from, and a service's in-process hand-over from the absence of
/// one.
#[tokio::test]
async fn a_network_condition_decides_a_client_and_a_service_hand_over_apart() {
    let router = emulator();
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let name = format!("network-condition-{index}");
        let url = create_ok(&router, &name, &json!({})).await;
        let arn = expected_arn(&name);
        assert!(
            arn.contains(account()),
            "case {case:?}: the queue ARN must name the account that owns it, got {arn}"
        );
        ok(
            &router,
            "SetQueueAttributes",
            json!({
                "QueueUrl": url,
                "Attributes": { "Policy": deny_under(&arn, (row.condition)()) },
            }),
        )
        .await;

        let (status, answer) = send_message(&router, row.caller, &url, case).await;
        let held = attribute_count(&router, &url, "ApproximateNumberOfMessages").await;
        if row.allowed {
            assert_eq!(
                status, 200,
                "case {case:?}: the clause must not cover this call, got {status} with {answer}"
            );
            assert_eq!(
                held, 1,
                "case {case:?}: an allowed send must leave its message in the queue, found {held}"
            );
            continue;
        }
        assert_eq!(
            status, 403,
            "case {case:?}: the clause must refuse this call, got {status} with {answer}"
        );
        assert!(
            message_of(&answer).ends_with("with an explicit deny in a resource-based policy"),
            "case {case:?}: expected the explicit-deny refusal, got {}",
            message_of(&answer)
        );
        assert_eq!(
            held, 0,
            "case {case:?}: a refused send must enqueue nothing, found {held}"
        );
    }
}
