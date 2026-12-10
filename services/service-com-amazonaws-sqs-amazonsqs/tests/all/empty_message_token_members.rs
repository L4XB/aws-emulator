// SPDX-License-Identifier: CC0-1.0

//! What a request that SUPPLIES a message token member with no text means, driven over the
//! wire (`POST /` with `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness in
//! [`super::support`].
//!
//! The rule: a member holding no character supplied that member no more than a request
//! leaving it out did, so the call takes the branch it takes for an ABSENT member — the
//! absent-parameter refusal where the queue requires it (`MessageGroupId` on a FIFO queue:
//! "if you do not provide a MessageGroupId when sending a message to a FIFO queue, the
//! action fails"), the derived value where the queue derives one (a deduplication token on
//! a queue with `ContentBasedDeduplication`), and no value at all where the member is
//! simply optional. The form rule a member publishes applies to a value it was SUPPLIED
//! with, so it never decides the empty case.
//!
//! The rows span what the rule generalises over: the MEMBER (`MessageGroupId`,
//! `MessageDeduplicationId`, `ReceiveRequestAttemptId`), the OPERATION that carries it
//! (`SendMessage`, `SendMessageBatch`, `ReceiveMessage`) and the queue the call addresses,
//! which is what decides whether the absent member is required, derived or ignored.

use serde_json::{json, Value};

use super::support::{
    call, create_ok, emulator, error_code, fifo_attributes as fifo, message_of, messages, ok,
};

/// Which of the three queues a row addresses.
#[derive(Debug, Clone, Copy)]
enum Addressed {
    /// A standard queue, where the FIFO members order and deduplicate nothing.
    Standard,
    /// A FIFO queue that derives no deduplication token of its own.
    Fifo,
    /// A FIFO queue with `ContentBasedDeduplication` enabled, which derives one.
    FifoContentBased,
}

/// What the call must answer.
enum Expected {
    /// HTTP 200: the member was simply not supplied, and the call is served without it.
    Served,
    /// HTTP 400 with this error code and this whole message.
    Refused {
        code: &'static str,
        message: String,
    },
}

/// One request supplying a member with no text.
struct Row {
    case: &'static str,
    queue: Addressed,
    operation: &'static str,
    /// The request, bar the `QueueUrl` the row's queue supplies.
    request: Value,
    expected: Expected,
}

/// How a refusal states that a parameter the call requires was not supplied. Spelled out
/// here rather than imported so a wrong template in the service cannot make a row pass.
fn must_contain(parameter: &str) -> String {
    format!("The request must contain the parameter {parameter}.")
}

/// How a FIFO send is refused when it names no deduplication token and the queue derives
/// none ("the queue should either have ContentBasedDeduplication enabled or
/// MessageDeduplicationId provided explicitly").
const NO_DEDUPLICATION_TOKEN: &str = "The queue should either have ContentBasedDeduplication \
                                      enabled or MessageDeduplicationId provided explicitly";

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a FIFO send whose MessageGroupId holds no character",
            queue: Addressed::Fifo,
            operation: "SendMessage",
            request: json!({
                "MessageBody": "payload",
                "MessageGroupId": "",
                "MessageDeduplicationId": "d",
            }),
            expected: Expected::Refused {
                code: "MissingParameter",
                message: must_contain("MessageGroupId"),
            },
        },
        Row {
            case: "a FIFO batch entry whose MessageGroupId holds no character",
            queue: Addressed::Fifo,
            operation: "SendMessageBatch",
            request: json!({
                "Entries": [
                    {
                        "Id": "grouped",
                        "MessageBody": "one",
                        "MessageGroupId": "g",
                        "MessageDeduplicationId": "d1",
                    },
                    {
                        "Id": "ungrouped",
                        "MessageBody": "two",
                        "MessageGroupId": "",
                        "MessageDeduplicationId": "d2",
                    },
                ],
            }),
            expected: Expected::Refused {
                code: "MissingParameter",
                message: must_contain("MessageGroupId"),
            },
        },
        Row {
            // On a standard queue the member is optional — "in standard queues, using
            // MessageGroupId enables fair queues" — so a request supplying none is served.
            case: "a standard send whose MessageGroupId holds no character",
            queue: Addressed::Standard,
            operation: "SendMessage",
            request: json!({ "MessageBody": "payload", "MessageGroupId": "" }),
            expected: Expected::Served,
        },
        Row {
            case: "a standard batch entry whose MessageGroupId holds no character",
            queue: Addressed::Standard,
            operation: "SendMessageBatch",
            request: json!({
                "Entries": [
                    { "Id": "plain", "MessageBody": "one" },
                    { "Id": "ungrouped", "MessageBody": "two", "MessageGroupId": "" },
                ],
            }),
            expected: Expected::Served,
        },
        Row {
            case: "a FIFO send whose MessageDeduplicationId holds no character",
            queue: Addressed::Fifo,
            operation: "SendMessage",
            request: json!({
                "MessageBody": "payload",
                "MessageGroupId": "g",
                "MessageDeduplicationId": "",
            }),
            expected: Expected::Refused {
                code: "InvalidParameterValue",
                message: NO_DEDUPLICATION_TOKEN.to_string(),
            },
        },
        Row {
            // The same empty token on a queue that DERIVES one: the send is served, under
            // the token the queue derives from the body.
            case: "a content-deduplicating send whose MessageDeduplicationId holds no \
                   character",
            queue: Addressed::FifoContentBased,
            operation: "SendMessage",
            request: json!({
                "MessageBody": "payload",
                "MessageGroupId": "g",
                "MessageDeduplicationId": "",
            }),
            expected: Expected::Served,
        },
        Row {
            case: "a FIFO batch entry whose MessageDeduplicationId holds no character, on a \
                   queue that derives one",
            queue: Addressed::FifoContentBased,
            operation: "SendMessageBatch",
            request: json!({
                "Entries": [
                    {
                        "Id": "tokenless",
                        "MessageBody": "one",
                        "MessageGroupId": "g",
                        "MessageDeduplicationId": "",
                    },
                ],
            }),
            expected: Expected::Served,
        },
        Row {
            // `ReceiveRequestAttemptId` names a receive to retry; an empty one names none,
            // so the receive is an ordinary first poll.
            case: "a FIFO receive whose ReceiveRequestAttemptId holds no character",
            queue: Addressed::Fifo,
            operation: "ReceiveMessage",
            request: json!({ "ReceiveRequestAttemptId": "" }),
            expected: Expected::Served,
        },
        Row {
            case: "a standard receive whose ReceiveRequestAttemptId holds no character",
            queue: Addressed::Standard,
            operation: "ReceiveMessage",
            request: json!({ "ReceiveRequestAttemptId": "" }),
            expected: Expected::Served,
        },
    ]
}

/// Every row: a member supplied with no text is the member not supplied.
#[tokio::test]
async fn a_member_holding_no_character_is_a_member_not_supplied() {
    for (index, row) in rows().iter().enumerate() {
        let router = emulator();
        let url = match row.queue {
            Addressed::Standard => {
                create_ok(&router, &format!("empty-member-{index}"), &json!({})).await
            }
            Addressed::Fifo => {
                create_ok(
                    &router,
                    &format!("empty-member-{index}.fifo"),
                    &fifo(&[("ContentBasedDeduplication", "false")]),
                )
                .await
            }
            Addressed::FifoContentBased => {
                create_ok(
                    &router,
                    &format!("empty-member-{index}.fifo"),
                    &fifo(&[("ContentBasedDeduplication", "true")]),
                )
                .await
            }
        };

        let mut request = row.request.clone();
        request["QueueUrl"] = json!(url);
        let (status, answer) = call(&router, row.operation, &request).await;

        match &row.expected {
            Expected::Served => {
                assert_eq!(
                    status, 200,
                    "case {}: expected HTTP 200, got {status} with {answer}",
                    row.case
                );
                assert!(
                    answer["Failed"]
                        .as_array()
                        .is_none_or(|failed| failed.is_empty()),
                    "case {}: no entry may be reported as failed, got {answer}",
                    row.case
                );
            }
            Expected::Refused { code, message } => {
                assert_eq!(
                    (status, error_code(&answer).as_str()),
                    (400, *code),
                    "case {}: expected a 400 {code}, got {status} with {answer}",
                    row.case
                );
                assert_eq!(
                    message_of(&answer),
                    *message,
                    "case {}: expected the refusal of an ABSENT member, got {answer}",
                    row.case
                );
            }
        }
    }
}

/// What a send with no group id leaves on the queue: a standard queue takes the message and
/// reports no `MessageGroupId` for it, because the request supplied none.
#[tokio::test]
async fn a_message_sent_with_no_group_id_carries_none() {
    let router = emulator();
    let url = create_ok(&router, "empty-group-roundtrip", &json!({})).await;
    ok(
        &router,
        "SendMessage",
        json!({ "QueueUrl": &url, "MessageBody": "payload", "MessageGroupId": "" }),
    )
    .await;

    let read = ok(
        &router,
        "ReceiveMessage",
        json!({
            "QueueUrl": &url,
            "MessageSystemAttributeNames": ["All"],
            "WaitTimeSeconds": 1,
        }),
    )
    .await;
    let message = messages(&read)
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case the round trip: the message must come back, got {read}"));
    assert_eq!(
        message["Body"].as_str(),
        Some("payload"),
        "case the round trip: the body must be the one sent, got {message}"
    );
    assert!(
        message["Attributes"]["MessageGroupId"].is_null(),
        "case the round trip: a message sent with no group id carries none, got {message}"
    );
}
