// SPDX-License-Identifier: CC0-1.0

//! What a request that SUPPLIES a message token member with no text means, driven over the
//! wire (`POST /` with `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness in
//! [`super::support`].
//!
//! The rule, in the order the send path applies it:
//!
//! 1. a member the addressed queue REQUIRES is judged first, and a member holding no
//!    character carries it no more than leaving it out did — so a FIFO send or batch entry
//!    whose `MessageGroupId` holds no character is refused for the parameter it did not
//!    carry ("if you do not provide a MessageGroupId when sending a message to a FIFO
//!    queue, the action fails") — as the absent parameter where the member is the REQUEST's
//!    own, and as a value the request's `Entries` does not carry acceptably where it is one
//!    batch ENTRY's (`batch_entry_refusal_class.rs` spans that class);
//! 2. everywhere else the empty string is a value the request SUPPLIED, judged by the form
//!    the member publishes ("the length of MessageGroupId is 128 characters. Valid values:
//!    alphanumeric characters and punctuation", and the same 1-to-128 rule for
//!    `MessageDeduplicationId`), which no empty value satisfies — so it draws the
//!    invalid-value refusal, naming the parameter and the value on a single send and stating
//!    the rule alone wherever the fault is one BATCH ENTRY's, not the branch an OMITTED
//!    member takes;
//! 3. only an OMITTED member reaches that absent branch: the token a queue derives under
//!    `ContentBasedDeduplication`, the complaint that the queue derives none, or the tag a
//!    standard queue simply does without.
//!
//! The rows span what the rule generalises over: the MEMBER (`MessageGroupId`,
//! `MessageDeduplicationId`, `ReceiveRequestAttemptId`), the OPERATION that carries it
//! (`SendMessage`, `SendMessageBatch`, `ReceiveMessage`), the queue the call addresses —
//! which is what decides whether the member is required, derived or ignored — and whether
//! the member is supplied empty or omitted outright.

use serde_json::{json, Value};
use service_com_amazonaws_sqs_amazonsqs::state::MAX_MESSAGE_TOKEN_LENGTH;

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
    /// HTTP 200 reporting the one offending ENTRY as failed, with this code and this whole
    /// explanation: a standard queue takes each entry on its own, so one entry's fault is
    /// reported under its own `Id`.
    EntryFailed {
        code: &'static str,
        message: String,
    },
}

/// One request supplying a member with no text, or omitting it.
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

/// How a refusal states that `value`, supplied for `parameter`, is outside the form that
/// member publishes — written out here for the same reason.
fn bad_token(value: &str, member: &str) -> String {
    format!(
        "Value {value} for parameter {member} is invalid. Reason: {member} can only include \
         alphanumeric and punctuation characters. 1 to {MAX_MESSAGE_TOKEN_LENGTH} in length."
    )
}

/// The same rule as ONE ENTRY of a batch states it: the rule alone, with no terminal period
/// and no clause naming the value.
fn bad_token_entry(member: &str) -> String {
    format!(
        "{member} can only include alphanumeric and punctuation characters. 1 to \
         {MAX_MESSAGE_TOKEN_LENGTH} in length"
    )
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
                code: "InvalidParameterValue",
                message: must_contain("MessageGroupId"),
            },
        },
        Row {
            // On a standard queue the member is optional — "in standard queues, using
            // MessageGroupId enables fair queues" — so it is not the required-parameter
            // refusal that applies, but the form the member publishes, which no empty value
            // satisfies.
            case: "a standard send whose MessageGroupId holds no character",
            queue: Addressed::Standard,
            operation: "SendMessage",
            request: json!({ "MessageBody": "payload", "MessageGroupId": "" }),
            expected: Expected::Refused {
                code: "InvalidParameterValue",
                message: bad_token("", "MessageGroupId"),
            },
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
            expected: Expected::EntryFailed {
                code: "InvalidParameterValue",
                message: bad_token_entry("MessageGroupId"),
            },
        },
        Row {
            // The member OMITTED on the same queue is the absent one, and a standard queue
            // does without the tag.
            case: "a standard send that omits MessageGroupId",
            queue: Addressed::Standard,
            operation: "SendMessage",
            request: json!({ "MessageBody": "payload" }),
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
                message: bad_token("", "MessageDeduplicationId"),
            },
        },
        Row {
            // The member OMITTED on the same queue is the request the
            // content-based-deduplication complaint belongs to.
            case: "a FIFO send that omits MessageDeduplicationId on a queue deriving none",
            queue: Addressed::Fifo,
            operation: "SendMessage",
            request: json!({ "MessageBody": "payload", "MessageGroupId": "g" }),
            expected: Expected::Refused {
                code: "InvalidParameterValue",
                message: NO_DEDUPLICATION_TOKEN.to_string(),
            },
        },
        Row {
            // The same empty token on a queue that DERIVES one: the queue derives a token
            // only for a request that supplied none, so the empty value is still a value
            // outside the member's form.
            case: "a content-deduplicating send whose MessageDeduplicationId holds no \
                   character",
            queue: Addressed::FifoContentBased,
            operation: "SendMessage",
            request: json!({
                "MessageBody": "payload",
                "MessageGroupId": "g",
                "MessageDeduplicationId": "",
            }),
            expected: Expected::Refused {
                code: "InvalidParameterValue",
                message: bad_token("", "MessageDeduplicationId"),
            },
        },
        Row {
            case: "a content-deduplicating send that omits MessageDeduplicationId",
            queue: Addressed::FifoContentBased,
            operation: "SendMessage",
            request: json!({ "MessageBody": "payload", "MessageGroupId": "g" }),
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
            expected: Expected::Refused {
                code: "InvalidParameterValue",
                // A FIFO batch refuses the whole request for one entry's fault, and that
                // refusal explains the ENTRY: the rule alone, as the entry's own result
                // would carry it. RECORDED behaviour for exactly this request.
                message: bad_token_entry("MessageDeduplicationId"),
            },
        },
        Row {
            case: "a FIFO batch entry that omits MessageDeduplicationId, on a queue that \
                   derives one",
            queue: Addressed::FifoContentBased,
            operation: "SendMessageBatch",
            request: json!({
                "Entries": [
                    { "Id": "tokenless", "MessageBody": "one", "MessageGroupId": "g" },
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

/// Every row: a member supplied with no text is a value outside the member's published
/// form, and only an omitted member takes the absent branch.
#[tokio::test]
async fn an_empty_token_member_is_a_supplied_value_and_an_omitted_one_is_absent() {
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
                    "case {}: expected the refusal AWS words for this member, got {answer}",
                    row.case
                );
            }
            Expected::EntryFailed { code, message } => {
                assert_eq!(
                    status, 200,
                    "case {}: a standard batch answers 200 and reports the entry, got \
                     {status} with {answer}",
                    row.case
                );
                let failed = answer["Failed"].as_array().cloned().unwrap_or_default();
                let reported: Vec<(String, String, bool, String)> = failed
                    .iter()
                    .map(|entry| {
                        (
                            entry["Id"].as_str().unwrap_or_default().to_string(),
                            entry["Code"].as_str().unwrap_or_default().to_string(),
                            entry["SenderFault"].as_bool().unwrap_or_default(),
                            entry["Message"].as_str().unwrap_or_default().to_string(),
                        )
                    })
                    .collect();
                assert_eq!(
                    reported,
                    vec![(
                        "ungrouped".to_string(),
                        (*code).to_string(),
                        true,
                        message.clone(),
                    )],
                    "case {}: only the offending entry may fail, with the rule as its \
                     explanation, got {answer}",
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
        json!({ "QueueUrl": &url, "MessageBody": "payload" }),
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
