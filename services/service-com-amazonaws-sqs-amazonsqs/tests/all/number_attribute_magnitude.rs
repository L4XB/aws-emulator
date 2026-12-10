// SPDX-License-Identifier: CC0-1.0

//! The MAGNITUDES a `Number` message attribute may carry, driven over the wire (`POST /`
//! with `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness in
//! [`super::support`].
//!
//! The rule: a `Number` attribute carries a number whose magnitude is at least 10^-128 and
//! below 10^126 — "a number can have up to 38 digits of precision, and it must be within
//! the range -10^128 to 10^126" (Amazon SQS Developer Guide, message attribute data types,
//! the entry `MessageAttributeValue$DataType` points at) — and a value outside that is
//! refused with nothing enqueued, whichever notation the request wrote it in. A refused
//! value's own text and its attribute's name are what the refusal names, because they are
//! what the caller has to change.
//!
//! The rows span what the rule generalises over: each bound and the value one step past
//! it, both signs, the exponent and the plain notations of the same magnitude, zero (which
//! stands under no magnitude at all, however far its exponent reaches) and the attribute's
//! name. An accepted value is read back off the queue as the number it names, written out
//! plainly.

use std::time::{Duration, Instant};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use super::support::{attribute_count, call, create_ok, emulator, error_code, message_of, messages, ok};

/// One value a `Number` attribute carries, and what the queue does with it.
struct Row {
    case: &'static str,
    /// The attribute the value is supplied for; it varies by row because the refusal names
    /// the attribute the request named.
    name: &'static str,
    /// The value as the request writes it.
    value: &'static str,
    /// The value as a receive reports it back, or `None` where the send is refused.
    plain: Option<String>,
}

/// How a refusal states that a `Number` attribute's magnitude is not one the type carries:
/// the attribute, the value as the request wrote it, and the two bounds the magnitude has
/// to lie between. Spelled out here rather than imported, so a wrong sentence in the
/// service cannot make a row pass.
fn out_of_range(name: &str, value: &str) -> String {
    format!(
        "Message (user) attribute '{name}' number value [{value}] must be between 10^-128 \
         and 10^126."
    )
}

/// Every row, in one table: both ends of the range, the values at and past each bound, and
/// the notations the same magnitude can be written in.
fn rows() -> Vec<Row> {
    vec![
        // The top bound: below 10^126 is carried, 10^126 itself is not. 9.9E125 is
        // ninety-nine followed by the 124 zeros that take it to that magnitude.
        Row {
            case: "just under the upper bound",
            name: "amount",
            value: "9.9E125",
            plain: Some(format!("99{}", "0".repeat(124))),
        },
        Row {
            case: "just under the upper bound, negative",
            name: "amount",
            value: "-9.9E125",
            plain: Some(format!("-99{}", "0".repeat(124))),
        },
        Row {
            case: "the upper bound itself",
            name: "amount",
            value: "1E126",
            plain: None,
        },
        Row {
            case: "the upper bound itself, negative",
            name: "amount",
            value: "-1E126",
            plain: None,
        },
        Row {
            case: "past the upper bound in another notation",
            name: "balance",
            value: "99E125",
            plain: None,
        },
        // The bottom bound: 10^-128 is carried, anything smaller is not. 1E-128 is the one
        // digit 128 places behind the point.
        Row {
            case: "the lower bound itself",
            name: "amount",
            value: "1E-128",
            plain: Some(format!("0.{}1", "0".repeat(127))),
        },
        Row {
            case: "the lower bound itself, negative",
            name: "amount",
            value: "-1E-128",
            plain: Some(format!("-0.{}1", "0".repeat(127))),
        },
        Row {
            case: "one power of ten under the lower bound",
            name: "amount",
            value: "1E-129",
            plain: None,
        },
        Row {
            case: "one power of ten under the lower bound, negative",
            name: "amount",
            value: "-1E-129",
            plain: None,
        },
        Row {
            case: "under the lower bound in another notation",
            name: "reading.micro",
            value: "0.1E-128",
            plain: None,
        },
        // Values well inside the range, in each notation, and zero.
        Row {
            case: "a plain integer",
            name: "count",
            value: "42",
            plain: Some("42".to_string()),
        },
        Row {
            case: "an exponent inside the range",
            name: "count",
            value: "1e3",
            plain: Some("1000".to_string()),
        },
        Row {
            case: "zero, which stands under no magnitude",
            name: "count",
            value: "0",
            plain: Some("0".to_string()),
        },
        Row {
            case: "zero written with an exponent past the bound",
            name: "count",
            value: "0E200",
            plain: Some("0".to_string()),
        },
        // Zero stands under no magnitude however far an exponent moves a point no digit
        // stands at, so these name the one number zero and are written out as it: the
        // written form follows the rule, not the exponent the request supplied.
        Row {
            case: "zero written with an exponent far past the bound",
            name: "count",
            value: "0E1000000000",
            plain: Some("0".to_string()),
        },
        Row {
            case: "zero written with the largest exponent its own form takes",
            name: "count",
            value: "-0E9000000000000000000",
            plain: Some("0".to_string()),
        },
        Row {
            case: "zero written with the smallest exponent its own form takes",
            name: "count",
            value: "0.000E-9000000000000000000",
            plain: Some("0".to_string()),
        },
    ]
}

/// The value the queue at `url` reports for message attribute `name`, polled for until the
/// queue hands a message over or a generous deadline passes.
async fn reported_attribute(
    router: &MultiServiceRouter,
    url: &str,
    name: &str,
) -> Option<String> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let read = ok(
            router,
            "ReceiveMessage",
            json!({
                "QueueUrl": url,
                "MessageAttributeNames": ["All"],
                "WaitTimeSeconds": 1,
            }),
        )
        .await;
        if let Some(message) = messages(&read).first() {
            return message["MessageAttributes"][name]["StringValue"]
                .as_str()
                .map(str::to_string);
        }
        if Instant::now() >= deadline {
            return None;
        }
    }
}

/// A single send takes exactly the magnitudes the type carries, refuses the rest naming
/// the attribute and the value, and enqueues nothing for a refused one.
#[tokio::test]
async fn a_send_takes_only_the_magnitudes_the_number_type_carries() {
    let router = emulator();

    for (index, row) in rows().iter().enumerate() {
        let url = create_ok(&router, &format!("number-range-{index}"), &json!({})).await;
        let (status, answer) = call(
            &router,
            "SendMessage",
            &json!({
                "QueueUrl": &url,
                "MessageBody": "payload",
                "MessageAttributes": {
                    row.name: { "DataType": "Number", "StringValue": row.value },
                },
            }),
        )
        .await;

        let Some(plain) = row.plain.as_deref() else {
            assert_eq!(
                (status, error_code(&answer).as_str()),
                (400, "InvalidParameterValue"),
                "case {}: {} must be refused, got {status} with {answer}",
                row.case,
                row.value
            );
            assert_eq!(
                message_of(&answer),
                out_of_range(row.name, row.value),
                "case {}: the refusal must name the attribute, the value and the bounds, \
                 got {answer}",
                row.case
            );
            let held = attribute_count(&router, &url, "ApproximateNumberOfMessages").await;
            assert_eq!(
                held, 0,
                "case {}: a refused send enqueues nothing, got {held}",
                row.case
            );
            continue;
        };

        assert_eq!(
            status, 200,
            "case {}: {} must be accepted, got {status} with {answer}",
            row.case, row.value
        );
        // The accepted value is read back off the queue as the number it names, written
        // out plainly: a `Number` attribute carries a number, not the text of one.
        let reported = reported_attribute(&router, &url, row.name).await;
        assert_eq!(
            reported.as_deref(),
            Some(plain),
            "case {}: the attribute must come back as the number it names",
            row.case
        );
    }
}

/// One entry of a batch is judged by the same rule: the entry carrying a magnitude the
/// type does not hold fails alone, with the same explanation, and its sibling is taken.
#[tokio::test]
async fn a_batch_entry_is_judged_by_the_same_magnitude_rule() {
    let router = emulator();
    let url = create_ok(&router, "number-range-batched", &json!({})).await;

    let answer = ok(
        &router,
        "SendMessageBatch",
        json!({
            "QueueUrl": &url,
            "Entries": [
                {
                    "Id": "inside",
                    "MessageBody": "payload",
                    "MessageAttributes": {
                        "amount": { "DataType": "Number", "StringValue": "9.9E125" },
                    },
                },
                {
                    "Id": "over",
                    "MessageBody": "payload",
                    "MessageAttributes": {
                        "amount": { "DataType": "Number", "StringValue": "1E126" },
                    },
                },
                {
                    "Id": "under",
                    "MessageBody": "payload",
                    "MessageAttributes": {
                        "amount": { "DataType": "Number", "StringValue": "1E-129" },
                    },
                },
            ],
        }),
    )
    .await;

    let taken: Vec<String> = answer["Successful"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| entry["Id"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        taken,
        vec!["inside".to_string()],
        "case a batch spanning the bound: only the entry inside the range is taken, got \
         {answer}"
    );
    let failed: Vec<(String, String, String)> = answer["Failed"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            (
                entry["Id"].as_str().unwrap_or_default().to_string(),
                entry["Code"].as_str().unwrap_or_default().to_string(),
                entry["Message"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    assert_eq!(
        failed,
        vec![
            (
                "over".to_string(),
                "InvalidParameterValue".to_string(),
                out_of_range("amount", "1E126"),
            ),
            (
                "under".to_string(),
                "InvalidParameterValue".to_string(),
                out_of_range("amount", "1E-129"),
            ),
        ],
        "case a batch spanning the bound: each entry outside it fails on its own, got \
         {answer}"
    );
    let held = attribute_count(&router, &url, "ApproximateNumberOfMessages").await;
    assert_eq!(
        held, 1,
        "case a batch spanning the bound: only the taken entry is enqueued, got {held}"
    );
}
