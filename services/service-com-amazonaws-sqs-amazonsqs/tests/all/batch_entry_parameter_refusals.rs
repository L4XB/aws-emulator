// SPDX-License-Identifier: CC0-1.0

//! How `SendMessageBatch` reports a fault in ONE entry's parameter, driven over the wire
//! (`POST /` with `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness in
//! [`super::support`].
//!
//! The two rules asserted here, each over a TABLE of inputs rather than one example:
//!
//! * a per-entry parameter fault is reported in that entry's `BatchResultErrorEntry`,
//!   whose `Message` is "a message explaining why the action failed on this entry" — the
//!   RULE the value broke and nothing else, without the clause naming the value and the
//!   parameter that a single `SendMessage` refusal wraps the same rule in, and without
//!   that sentence's terminal period. So the entry hands the caller's own submitted value
//!   back no more than the request-level refusal omits it;
//! * on a STANDARD queue — which promises no order — such an entry fails ALONE: the call
//!   answers 200, every sibling entry is in `Successful` and enqueued, and only the
//!   offending entry is in `Failed`. That holds for a parameter the queue TYPE does not
//!   take (`MessageDeduplicationId`, which "applies only to FIFO queues") exactly as it
//!   holds for a value outside a member's published form, because `Successful` and
//!   `Failed` are what the operation answers with and the modelled request-level errors
//!   are the batch-level faults alone.
//!
//! A FIFO queue is the control: there the same entry refuses the WHOLE request, with
//! nothing enqueued, and that refusal carries the single-send sentence — the value and the
//! parameter included.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_sqs_amazonsqs::state::MAX_MESSAGE_TOKEN_LENGTH;

use super::support::{
    attribute_count, call, create_ok, emulator, error_code, fifo_attributes as fifo, message_of,
    ok, receive_until,
};

/// The reason a refusal gives for a parameter the addressed queue's TYPE does not take,
/// spelled out here rather than imported so a wrong sentence in the service cannot make a
/// row pass.
const WRONG_QUEUE_TYPE: &str = "The request include parameter that is not valid for this queue type.";

/// The rule a `MessageGroupId`-style token has to satisfy, as the refusal of `member`
/// states it: "the length of MessageGroupId is 128 characters" out of "alphanumeric
/// characters and punctuation" (the member's own documentation).
fn token_rule(member: &str) -> String {
    format!(
        "{member} can only include alphanumeric and punctuation characters. 1 to \
         {MAX_MESSAGE_TOKEN_LENGTH} in length."
    )
}

/// How a SINGLE send states that `value`, supplied for `parameter`, broke `reason`.
fn single_send_sentence(value: &str, parameter: &str, reason: &str) -> String {
    format!("Value {value} for parameter {parameter} is invalid. Reason: {reason}")
}

/// The same fault as ONE ENTRY of a batch states it: the rule alone, with no terminal
/// period.
fn entry_sentence(reason: &str) -> String {
    reason.strip_suffix('.').unwrap_or(reason).to_string()
}

/// The `Id`s of a batch answer's `Successful` entries, in the order they were reported.
fn successful_ids(answer: &Value) -> Vec<String> {
    answer["Successful"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| entry["Id"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The `(Id, Code, SenderFault, Message)` of every `Failed` entry of a batch answer.
fn failures(answer: &Value) -> Vec<(String, String, bool, String)> {
    answer["Failed"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            (
                entry["Id"].as_str().unwrap_or_default().to_string(),
                entry["Code"].as_str().unwrap_or_default().to_string(),
                entry["SenderFault"].as_bool().unwrap_or_default(),
                entry["Message"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// One entry the queue will not take, as the members it carries beside a well-formed body
/// and the refusal it must draw.
struct Row {
    case: &'static str,
    /// The members the offending entry carries beyond its `Id` and `MessageBody`.
    members: Value,
    /// The value the request supplied for the refused parameter, which only the
    /// request-level form of the refusal names.
    value: String,
    parameter: &'static str,
    /// The rule that value broke, as a whole sentence with its terminal period.
    reason: String,
}

/// The rows span what the rule generalises over: the MEMBER the fault sits in
/// (`MessageGroupId`, `MessageDeduplicationId`), the KIND of fault (a character outside
/// the published set, a length past the published bound, a parameter the queue type does
/// not take) and the SHAPE of the value (short, at the bound, punctuation-only).
fn rows() -> Vec<Row> {
    let over_bound = "t".repeat(MAX_MESSAGE_TOKEN_LENGTH + 1);
    vec![
        Row {
            case: "a MessageGroupId holding a space, which the token set does not list",
            members: json!({ "MessageGroupId": "shard 4" }),
            value: "shard 4".to_string(),
            parameter: "MessageGroupId",
            reason: token_rule("MessageGroupId"),
        },
        Row {
            case: "a MessageGroupId one character past the published bound",
            members: json!({ "MessageGroupId": over_bound.clone() }),
            value: over_bound.clone(),
            parameter: "MessageGroupId",
            reason: token_rule("MessageGroupId"),
        },
        Row {
            case: "a MessageGroupId holding a character outside ASCII",
            members: json!({ "MessageGroupId": "mandanten-7-grüße" }),
            value: "mandanten-7-grüße".to_string(),
            parameter: "MessageGroupId",
            reason: token_rule("MessageGroupId"),
        },
        Row {
            case: "a short MessageDeduplicationId, which only a FIFO queue takes",
            members: json!({ "MessageDeduplicationId": "tok7" }),
            value: "tok7".to_string(),
            parameter: "MessageDeduplicationId",
            reason: WRONG_QUEUE_TYPE.to_string(),
        },
        Row {
            case: "a MessageDeduplicationId at the published bound",
            members: json!({ "MessageDeduplicationId": "d".repeat(MAX_MESSAGE_TOKEN_LENGTH) }),
            value: "d".repeat(MAX_MESSAGE_TOKEN_LENGTH),
            parameter: "MessageDeduplicationId",
            reason: WRONG_QUEUE_TYPE.to_string(),
        },
        Row {
            case: "a MessageDeduplicationId of punctuation only",
            members: json!({ "MessageDeduplicationId": "!-_." }),
            value: "!-_.".to_string(),
            parameter: "MessageDeduplicationId",
            reason: WRONG_QUEUE_TYPE.to_string(),
        },
    ]
}

/// The entries one row sends: two well-formed siblings around the offending one, so a
/// partial success is visible in both directions.
fn entries(row: &Row) -> Value {
    let mut offending = json!({ "Id": "offending", "MessageBody": "the refused entry" });
    for (member, value) in row.members.as_object().expect("the members are an object") {
        offending[member] = value.clone();
    }
    json!([
        { "Id": "before", "MessageBody": "the first sibling" },
        offending,
        { "Id": "after", "MessageBody": "the second sibling" },
    ])
}

/// On a standard queue the offending entry fails ALONE, with the rule as its whole
/// explanation, and both siblings are taken and enqueued.
#[tokio::test]
async fn a_standard_queue_fails_the_offending_entry_alone_with_the_bare_rule() {
    let router = emulator();

    for (index, row) in rows().iter().enumerate() {
        let url = create_ok(&router, &format!("entry-alone-{index}"), &json!({})).await;
        let answer = ok(
            &router,
            "SendMessageBatch",
            json!({ "QueueUrl": &url, "Entries": entries(row) }),
        )
        .await;

        assert_eq!(
            successful_ids(&answer),
            vec!["before".to_string(), "after".to_string()],
            "case {}: every sibling entry must be taken, got {answer}",
            row.case
        );
        assert_eq!(
            failures(&answer),
            vec![(
                "offending".to_string(),
                "InvalidParameterValue".to_string(),
                true,
                entry_sentence(&row.reason),
            )],
            "case {}: the entry must be reported with the rule alone, got {answer}",
            row.case
        );
        let reported = failures(&answer)
            .first()
            .map(|failure| failure.3.clone())
            .unwrap_or_default();
        assert!(
            !reported.contains(&row.value) && !reported.contains("is invalid. Reason:"),
            "case {}: the entry explanation must carry neither the submitted value nor the \
             single-send clause, got {reported:?}",
            row.case
        );

        let held = attribute_count(&router, &url, "ApproximateNumberOfMessages").await;
        assert_eq!(
            held, 2,
            "case {}: only the two sibling entries may be enqueued, got {held}",
            row.case
        );
        let delivered: Vec<String> = receive_until(
            &router,
            &url,
            2,
            Instant::now() + Duration::from_secs(30),
        )
        .await
        .into_iter()
        .map(|(_, body)| body)
        .collect();
        assert_eq!(
            delivered.len(),
            2,
            "case {}: the taken entries must be readable back, got {delivered:?}",
            row.case
        );
        assert!(
            !delivered.contains(&"the refused entry".to_string()),
            "case {}: the refused entry must not be in the queue, got {delivered:?}",
            row.case
        );
    }
}

/// On a FIFO queue the same entry refuses the WHOLE request — enqueuing its siblings would
/// put the caller's retry of that entry after them — and that refusal is the one a single
/// `SendMessage` answers, naming the value and the parameter.
#[tokio::test]
async fn a_fifo_queue_refuses_the_whole_request_with_the_single_send_sentence() {
    let router = emulator();

    for (index, row) in rows().iter().enumerate() {
        let url = create_ok(
            &router,
            &format!("entry-whole-{index}.fifo"),
            &fifo(&[("ContentBasedDeduplication", "true")]),
        )
        .await;
        // On a FIFO queue every entry carries the group a FIFO send needs; the row's own
        // members then replace it where the row is about that member.
        let mut sent = entries(row);
        for entry in sent.as_array_mut().expect("the entries are a list") {
            if entry["MessageGroupId"].is_null() {
                entry["MessageGroupId"] = json!("group");
            }
        }
        // A deduplication token is a FIFO member, so the row about it is not a fault on
        // this queue at all: there the whole-request control is a per-message delay, which
        // is the parameter THIS queue type does not take.
        let fifo_fault = row.parameter != "MessageDeduplicationId";
        if !fifo_fault {
            sent[1]["MessageDeduplicationId"] = json!("fifo-takes-this");
            sent[1]["DelaySeconds"] = json!(7);
        }
        let (status, answer) = call(
            &router,
            "SendMessageBatch",
            &json!({ "QueueUrl": &url, "Entries": sent }),
        )
        .await;

        let (value, parameter, reason) = if fifo_fault {
            (row.value.clone(), row.parameter, row.reason.clone())
        } else {
            ("7".to_string(), "DelaySeconds", WRONG_QUEUE_TYPE.to_string())
        };
        assert_eq!(
            (status, error_code(&answer).as_str()),
            (400, "InvalidParameterValue"),
            "case {}: a FIFO batch is all or nothing, got {status} with {answer}",
            row.case
        );
        assert_eq!(
            message_of(&answer),
            single_send_sentence(&value, parameter, &reason),
            "case {}: the request-level refusal must carry the single-send sentence, got \
             {answer}",
            row.case
        );
        assert!(
            answer.get("Successful").is_none() && answer.get("Failed").is_none(),
            "case {}: a refused request reports no entry outcomes, got {answer}",
            row.case
        );
        let held = attribute_count(&router, &url, "ApproximateNumberOfMessages").await;
        assert_eq!(
            held, 0,
            "case {}: nothing may be enqueued by a refused request, got {held}",
            row.case
        );
    }
}
