// SPDX-License-Identifier: CC0-1.0

//! Which parameter-fault CLASS a send is refused under, driven over the wire (`POST /` with
//! `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness in [`super::support`].
//!
//! The rule: a `SendMessageBatch` entry carries no member the entry shape requires past `Id`
//! and `MessageBody`
//! (`smithy_query(query="shape",shape="SendMessageBatchRequestEntry")`), so a whole-request
//! refusal earned by an ENTRY — a member the addressed queue needed and the entry did not
//! carry, a member carrying no text, a value outside the member's published form — is a
//! refusal of a VALUE the request's `Entries` carried: HTTP 400 under the
//! invalid-parameter-value class, in the body's `__type` discriminator and in the legacy
//! query report beside it. The absent-parameter class belongs to a parameter of the REQUEST
//! ITSELF that the call requires and did not get, which is what the single-message
//! `SendMessage` of the very same member is refused under.
//!
//! The rows span what the rule generalises over: the MEMBER the entry faulted on
//! (`MessageGroupId`, `MessageBody`, `MessageDeduplicationId`), the KIND of fault (omitted,
//! carrying no text, outside the member's form, a token the queue derives none of), the
//! entry's PLACE in the batch and how many entries it sits among — and, for the contrast,
//! the same two members as the request's own parameters on `SendMessage`. Every row is also
//! driven with and without the legacy opt-in a query-compatible SDK sends, because nothing
//! about a refusal's class keys on it.

use serde_json::{json, Value};
use service_com_amazonaws_sqs_amazonsqs::state::MAX_MESSAGE_TOKEN_LENGTH;

use super::support::{
    call_with_query_mode, create_ok, emulator, error_shape, fifo_attributes as fifo, header_of,
    message_counts, message_of, QUERY_ERROR_HEADER, QUERY_MODE_ON,
};

/// The class a refusal of a VALUE the request supplied names: the shape id the body's
/// `__type` carries and the legacy query report beside it, whose code is followed by the
/// fault side of a refusal the caller caused. Spelled out here rather than imported, so a
/// wrong constant in the service cannot make a row pass.
const VALUE_CLASS: (&str, &str) = (
    "com.amazon.coral.service#InvalidParameterValueException",
    "InvalidParameterValue;Sender",
);

/// The class a refusal of a parameter the call REQUIRED and did not get names, in the same
/// two fields.
const ABSENT_CLASS: (&str, &str) = (
    "com.amazon.coral.service#MissingRequiredParameterException",
    "MissingParameter;Sender",
);

/// Every way a client spells the legacy opt-in, which decides nothing about a refusal's
/// class: a native JSON client sends none, a query-compatible SDK sends it.
const OPT_INS: &[(&str, Option<&str>)] = &[
    ("a native JSON client", None),
    ("a query-compatible SDK", Some(QUERY_MODE_ON)),
];

/// How a refusal states that `parameter` was not supplied.
fn must_contain(parameter: &str) -> String {
    format!("The request must contain the parameter {parameter}.")
}

/// How a batch refusal names a member of one entry that carried no value: the member by its
/// path in the request, the entry's one-based place in `Entries` included.
fn no_value_found(position: usize, member: &str) -> String {
    format!("No Value Found for SendMessageBatchRequestEntry.{position}.{member}.")
}

/// The form a message token member publishes, as ONE ENTRY's refusal states it: the rule
/// alone, with no clause naming the value and no terminal period.
fn token_rule(member: &str) -> String {
    format!(
        "{member} can only include alphanumeric and punctuation characters. 1 to \
         {MAX_MESSAGE_TOKEN_LENGTH} in length"
    )
}

/// How a FIFO send is refused when it names no deduplication token and the queue derives
/// none.
const NO_DEDUPLICATION_TOKEN: &str = "The queue should either have ContentBasedDeduplication \
                                      enabled or MessageDeduplicationId provided explicitly";

/// One refused send: the request it was made with and the class and sentence it owes.
struct Row {
    case: &'static str,
    operation: &'static str,
    /// The request, bar the `QueueUrl` the row's own FIFO queue supplies.
    request: Value,
    class: (&'static str, &'static str),
    message: String,
}

/// A well-formed entry, which every row's batch carries beside the one bad entry.
fn entry(id: &str) -> Value {
    json!({
        "Id": id,
        "MessageBody": format!("body-{id}"),
        "MessageGroupId": "group",
        "MessageDeduplicationId": format!("token-{id}"),
    })
}

fn rows() -> Vec<Row> {
    let over_bound = "g".repeat(MAX_MESSAGE_TOKEN_LENGTH + 1);
    vec![
        Row {
            case: "a batch entry that omits MessageGroupId on a FIFO queue",
            operation: "SendMessageBatch",
            request: json!({
                "Entries": [
                    entry("first"),
                    { "Id": "ungrouped", "MessageBody": "two", "MessageDeduplicationId": "d2" },
                ],
            }),
            class: VALUE_CLASS,
            message: must_contain("MessageGroupId"),
        },
        Row {
            case: "a batch entry whose MessageGroupId holds no character",
            operation: "SendMessageBatch",
            request: json!({
                "Entries": [
                    entry("first"),
                    {
                        "Id": "ungrouped",
                        "MessageBody": "two",
                        "MessageGroupId": "",
                        "MessageDeduplicationId": "d2",
                    },
                ],
            }),
            class: VALUE_CLASS,
            message: must_contain("MessageGroupId"),
        },
        Row {
            case: "a lone entry that omits MessageGroupId, with no sibling at all",
            operation: "SendMessageBatch",
            request: json!({
                "Entries": [
                    { "Id": "only", "MessageBody": "one", "MessageDeduplicationId": "d1" },
                ],
            }),
            class: VALUE_CLASS,
            message: must_contain("MessageGroupId"),
        },
        Row {
            case: "the LAST of four entries omitting MessageGroupId",
            operation: "SendMessageBatch",
            request: json!({
                "Entries": [
                    entry("a"),
                    entry("b"),
                    entry("c"),
                    { "Id": "ungrouped", "MessageBody": "four", "MessageDeduplicationId": "d4" },
                ],
            }),
            class: VALUE_CLASS,
            message: must_contain("MessageGroupId"),
        },
        Row {
            case: "a batch entry whose MessageBody holds no character",
            operation: "SendMessageBatch",
            request: json!({
                "Entries": [
                    entry("first"),
                    {
                        "Id": "bodiless",
                        "MessageBody": "",
                        "MessageGroupId": "group",
                        "MessageDeduplicationId": "d2",
                    },
                ],
            }),
            class: VALUE_CLASS,
            message: no_value_found(2, "MessageBody"),
        },
        Row {
            case: "a batch entry whose MessageGroupId is one character past its bound",
            operation: "SendMessageBatch",
            request: json!({
                "Entries": [
                    {
                        "Id": "overlong",
                        "MessageBody": "one",
                        "MessageGroupId": over_bound.clone(),
                        "MessageDeduplicationId": "d1",
                    },
                    entry("second"),
                ],
            }),
            class: VALUE_CLASS,
            message: token_rule("MessageGroupId"),
        },
        Row {
            case: "a batch entry whose MessageDeduplicationId is one character past its bound",
            operation: "SendMessageBatch",
            request: json!({
                "Entries": [
                    entry("first"),
                    {
                        "Id": "overlong",
                        "MessageBody": "two",
                        "MessageGroupId": "group",
                        "MessageDeduplicationId": over_bound,
                    },
                ],
            }),
            class: VALUE_CLASS,
            message: token_rule("MessageDeduplicationId"),
        },
        Row {
            case: "a batch entry omitting MessageDeduplicationId on a queue deriving none",
            operation: "SendMessageBatch",
            request: json!({
                "Entries": [
                    entry("first"),
                    { "Id": "untokened", "MessageBody": "two", "MessageGroupId": "group" },
                ],
            }),
            class: VALUE_CLASS,
            message: NO_DEDUPLICATION_TOKEN.to_string(),
        },
        // The contrast: on the single-message form the very same members are the REQUEST's
        // own parameters, and one the call requires and did not get is the absent class.
        Row {
            case: "a send that omits MessageGroupId on a FIFO queue",
            operation: "SendMessage",
            request: json!({ "MessageBody": "payload", "MessageDeduplicationId": "d" }),
            class: ABSENT_CLASS,
            message: must_contain("MessageGroupId"),
        },
        Row {
            case: "a send whose MessageGroupId holds no character",
            operation: "SendMessage",
            request: json!({
                "MessageBody": "payload",
                "MessageGroupId": "",
                "MessageDeduplicationId": "d",
            }),
            class: ABSENT_CLASS,
            message: must_contain("MessageGroupId"),
        },
        Row {
            case: "a send whose MessageBody holds no character",
            operation: "SendMessage",
            request: json!({
                "MessageBody": "",
                "MessageGroupId": "group",
                "MessageDeduplicationId": "d",
            }),
            class: ABSENT_CLASS,
            message: must_contain("MessageBody"),
        },
    ]
}

/// The rule, over the table: a refusal earned by a batch ENTRY's member states the
/// value class in both fields and enqueues nothing, where the single send of the same
/// member states the absent-parameter class.
#[tokio::test]
async fn a_refusal_names_the_class_of_the_parameter_it_is_about() {
    let router = emulator();
    for (index, row) in rows().iter().enumerate() {
        // One FIFO queue per row, deriving no deduplication token of its own, so the member
        // each row faults on is the one the refusal is about.
        let url = create_ok(
            &router,
            &format!("entry-class-{index}.fifo"),
            &fifo(&[("ContentBasedDeduplication", "false")]),
        )
        .await;

        for (client, opt_in) in OPT_INS {
            let mut request = row.request.clone();
            request["QueueUrl"] = json!(url);
            let (status, headers, body) =
                call_with_query_mode(&router, row.operation, &request, *opt_in).await;

            let (shape, report) = row.class;
            assert_eq!(
                (
                    status,
                    error_shape(&body),
                    header_of(&headers, QUERY_ERROR_HEADER),
                ),
                (400, shape.to_string(), Some(report.to_string())),
                "case {}, {client}: expected HTTP 400 {shape} with {QUERY_ERROR_HEADER} \
                 {report}, got {status} with {body} and {:?}",
                row.case,
                header_of(&headers, QUERY_ERROR_HEADER)
            );
            assert_eq!(
                message_of(&body),
                row.message,
                "case {}, {client}: expected the refusal to say why, got {body}",
                row.case
            );
            assert!(
                body.get("Successful").is_none() && body.get("Failed").is_none(),
                "case {}, {client}: a refused request reports no entry outcomes, got {body}",
                row.case
            );
        }

        assert_eq!(
            message_counts(&router, &url).await,
            (0, 0, 0),
            "case {}: a refused send enqueues nothing",
            row.case
        );
    }
}
