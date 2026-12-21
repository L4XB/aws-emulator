// SPDX-License-Identifier: CC0-1.0

//! What a dead-letter record says about the payload it carries: end to end over the wire
//! through the real `MultiServiceRouter`, with Amazon SQS and IAM mounted beside
//! EventBridge Scheduler on ONE engine — so the record is asserted where a consumer of
//! the dead-letter queue reads it.
//!
//! RULE: a dead-letter record is ONE message of the queue `Target.DeadLetterConfig` names
//! ("EventBridge Scheduler delivers failed events that could not be successfully
//! delivered to a target to the queue", `smithy_query(query="shape",
//! shape="com.amazonaws.scheduler#DeadLetterConfig")`), so the failed event it carries has
//! to fit the bound that queue puts on one message — "the limit of how many bytes a
//! message can contain before Amazon SQS rejects it" (`MaximumMessageSize`, Amazon SQS's
//! `SetQueueAttributes`). A payload past that bound is written as much of itself as fits,
//! and EVERY record states which of the two it carries under the `IS_PAYLOAD_TRUNCATED`
//! message attribute, because nothing about a cut payload tells its reader that it was
//! cut.
//!
//! Each row writes the SAME failing occurrence twice — once to a dead-letter queue whose
//! bound is small and once to one carrying the bound a queue has unless it was set another
//! — so the twin says what the whole record is and the bounded one is read against it:
//! what the bounded queue holds is the leading part of that record, and never a document
//! of its own.
//!
//! The rows differ along how the payload stands to the bound (well inside it and far past
//! it) and along whether its characters are single bytes, so the cut is asserted over the
//! class rather than on one size.
//!
//! Nothing here waits a fixed span: each row waits for the record its occurrence owes
//! until a generous deadline, and nothing is asserted about how long anything took.

use serde_json::json;

use crate::dead_letter_delivery::{messages_once, PATIENCE, QUEUE_ACCESS_DENIED};
use crate::schedule_invocation::{
    at_expression_body, emulator, given_execution_role_for, given_queue, scheduler,
    seconds_from_now, sqs,
};

/// How far ahead of the clock every schedule below states its one occurrence: room for
/// the writes that arm it, so none of them is written after its own instant.
const OCCURRENCE_IN: u64 = 10;

/// The bound the row's SMALL dead-letter queue carries, in bytes. The least Amazon SQS
/// admits is 1,024 ("valid values: an integer from 1,024 bytes (1 KiB) to 1,048,576 bytes
/// (1 MiB)", `SetQueueAttributes$Attributes`); this is comfortably above it, so the
/// record's own attributes still leave room for a payload and the cut is the payload's.
const SMALL_BOUND: usize = 2_048;

/// The message attribute every record states the answer under.
const IS_PAYLOAD_TRUNCATED: &str = "IS_PAYLOAD_TRUNCATED";

/// One row: the payload the schedule hands its queue target, and whether the small
/// dead-letter queue's bound holds the record that payload makes whole.
struct Row {
    case: &'static str,
    input: String,
    truncated: bool,
}

/// The rows, built here because each payload is a run of characters rather than a
/// literal.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a payload the bound holds whole",
            input: "x".repeat(64),
            truncated: false,
        },
        Row {
            case: "a payload far past the bound",
            input: "y".repeat(8_192),
            truncated: true,
        },
        Row {
            // Three bytes a character, so a cut that ignored character boundaries would
            // leave text of neither the payload nor the document around it.
            case: "a multibyte payload far past the bound",
            input: "\u{2014}".repeat(4_096),
            truncated: true,
        },
    ]
}

/// A dead-letter queue called `name` whose `MaximumMessageSize` is `bound`, or the bound a
/// queue carries unless it was set another when `bound` is `None`: its url and ARN.
async fn given_bounded_queue(
    router: &::smithy_server_runtime::MultiServiceRouter,
    case: &str,
    name: &str,
    bound: Option<usize>,
) -> (String, String) {
    let (url, arn) = given_queue(router, case, name).await;
    if let Some(bound) = bound {
        let (status, set) = sqs(
            router,
            "SetQueueAttributes",
            &json!({
                "QueueUrl": url,
                "Attributes": { "MaximumMessageSize": bound.to_string() },
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: SetQueueAttributes answered {status} {set}"
        );
    }
    (url, arn)
}

/// What one record's message attributes weigh against the queue's bound: Amazon SQS counts
/// "all parts of the message attribute, including Name, Type, and Value" toward the size
/// of the message carrying them, so the three together are what they cost.
fn attributes_weight(message: &serde_json::Value) -> usize {
    message["MessageAttributes"]
        .as_object()
        .map(|attributes| {
            attributes
                .iter()
                .map(|(name, value)| {
                    name.len()
                        + value["DataType"].as_str().unwrap_or_default().len()
                        + value["StringValue"].as_str().unwrap_or_default().len()
                })
                .sum()
        })
        .unwrap_or_default()
}

/// The `StringValue` the message carries under `name`.
fn attribute(message: &serde_json::Value, name: &str) -> Option<String> {
    message["MessageAttributes"][name]["StringValue"]
        .as_str()
        .map(ToString::to_string)
}

/// What one of a row's two dead-letter queues holds: the record's body, its truncation
/// flag, the code the failure was reported under and what its attributes weigh.
struct Record {
    body: String,
    flag: Option<String>,
    code: Option<String>,
    weight: usize,
}

/// The one record the queue at `url` holds, waited for until a generous deadline.
async fn record_held(
    router: &::smithy_server_runtime::MultiServiceRouter,
    case: &str,
    url: &str,
) -> Record {
    let held = messages_once(router, url, 1, PATIENCE).await;
    let message = held
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: nothing was dead-lettered to {url}"));
    Record {
        body: message["Body"].as_str().unwrap_or_default().to_string(),
        flag: attribute(message, IS_PAYLOAD_TRUNCATED),
        code: attribute(message, "ERROR_CODE"),
        weight: attributes_weight(message),
    }
}

/// Every row: the record the small dead-letter queue holds carries as much of the failed
/// event as that queue's bound leaves, states `IS_PAYLOAD_TRUNCATED` accordingly, and is
/// the leading part of the record its unbounded twin holds — which states the same
/// attribute as `false`, whatever the payload.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_dead_letter_record_states_whether_its_payload_was_cut_to_fit_the_queue() {
    let emulator = emulator();
    let occurrence = seconds_from_now(OCCURRENCE_IN);

    // Every row's schedules are written on ONE emulator, so the suite waits for one
    // occurrence rather than one per row.
    let rows = rows();
    let mut prepared: Vec<(&Row, String, String)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let (bounded_url, bounded_arn) = given_bounded_queue(
            &emulator,
            case,
            &format!("cut-dlq-small-{index}"),
            Some(SMALL_BOUND),
        )
        .await;
        let (whole_url, whole_arn) =
            given_bounded_queue(&emulator, case, &format!("cut-dlq-whole-{index}"), None).await;
        // The target queue EXISTS and the role may not write to it, so every occurrence
        // below fails on the send and is dead-lettered; the role may write to both
        // dead-letter queues, so both records are delivered.
        let (_, target_arn) = given_queue(&emulator, case, &format!("cut-target-{index}")).await;
        let role = given_execution_role_for(
            &emulator,
            case,
            &format!("cut-role-{index}"),
            &[bounded_arn.as_str(), whole_arn.as_str()],
        )
        .await;

        for (half, dead_letter_arn) in [("small", &bounded_arn), ("whole", &whole_arn)] {
            let name = format!("cut-{half}-{index}");
            let (status, created) = scheduler(
                &emulator,
                "POST",
                &format!("/schedules/{name}"),
                Some(json!({
                    "ScheduleExpression": format!("at({})", at_expression_body(occurrence)),
                    "ScheduleExpressionTimezone": "UTC",
                    "FlexibleTimeWindow": { "Mode": "OFF" },
                    "State": "ENABLED",
                    "Target": {
                        "Arn": target_arn,
                        "RoleArn": role,
                        "Input": row.input,
                        // A withheld call is refused however often it is repeated, so the
                        // record is of an invocation that retried nothing.
                        "RetryPolicy": { "MaximumRetryAttempts": 0 },
                        "DeadLetterConfig": { "Arn": dead_letter_arn },
                    },
                })),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: CreateSchedule {name} answered {status} {created}"
            );
        }
        prepared.push((row, bounded_url, whole_url));
    }

    for (row, bounded_url, whole_url) in &prepared {
        let case = row.case;
        let bounded = record_held(&emulator, case, bounded_url).await;
        let whole = record_held(&emulator, case, whole_url).await;

        // Both records are of the send the execution role withheld, which is what made
        // every occurrence below fail in the first place.
        for (half, record) in [("bounded", &bounded), ("whole", &whole)] {
            assert_eq!(
                record.code.as_deref(),
                Some(QUEUE_ACCESS_DENIED),
                "case {case:?}: expected the {half} record to report the withheld send, got \
                 {:?}",
                record.code
            );
        }

        // The twin is the whole record: its payload was never cut, whatever the row's
        // payload weighs, because the bound its queue carries holds it.
        assert_eq!(
            whole.flag.as_deref(),
            Some("false"),
            "case {case:?}: expected the unbounded queue's record to state a whole payload, \
             got {:?}",
            whole.flag
        );
        assert!(
            whole.body.contains(&row.input),
            "case {case:?}: expected the whole record to carry the payload it could not \
             deliver, got a body of {} bytes",
            whole.body.len()
        );
        // ...and it is a document, so a consumer replays the failed send from it.
        assert!(
            ::serde_json::from_str::<::serde_json::Value>(&whole.body).is_ok(),
            "case {case:?}: expected the whole record to be the request the attempt made, \
             got a body of {} bytes",
            whole.body.len()
        );

        let expected_flag = match row.truncated {
            true => "true",
            false => "false",
        };
        assert_eq!(
            bounded.flag.as_deref(),
            Some(expected_flag),
            "case {case:?}: expected the bounded queue's record to state \
             {IS_PAYLOAD_TRUNCATED} {expected_flag:?}, got {:?}",
            bounded.flag
        );
        // What the bounded queue holds is the LEADING part of the whole record: nothing
        // was rewritten to fit, and nothing was invented in place of what was left out.
        assert!(
            whole.body.starts_with(&bounded.body),
            "case {case:?}: expected the bounded record to be the first {} bytes of the \
             whole one, got {:?}",
            bounded.body.len(),
            bounded.body.chars().take(40).collect::<String>()
        );
        // The record FITS the queue it was written to: the body and the attributes beside
        // it together are inside the bound that queue carries.
        assert!(
            bounded.body.len() + bounded.weight <= SMALL_BOUND,
            "case {case:?}: expected a record inside the queue's bound of {SMALL_BOUND}, got \
             {} bytes of body and {} of attributes",
            bounded.body.len(),
            bounded.weight
        );
        if row.truncated {
            assert!(
                bounded.body.len() < whole.body.len(),
                "case {case:?}: expected the payload past the bound to be cut, got the whole \
                 {} bytes",
                bounded.body.len()
            );
        } else {
            assert_eq!(
                bounded.body, whole.body,
                "case {case:?}: expected a payload the bound holds to be written whole"
            );
        }
    }
}
