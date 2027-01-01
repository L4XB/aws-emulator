// SPDX-License-Identifier: CC0-1.0

//! The EXPRESSION a constraint report quotes for a member whose `@pattern` opens with a
//! negative look-ahead, over the `awsJson1_1` wire.
//!
//! The rule under test: a clause about a NAMED member whose `@pattern` opens with a negative
//! look-ahead quotes the expression the model spells for it, look-around and anchors
//! included — a look-around is positioned by the anchor it stands behind, so an expression
//! without it describes another language than the constraint enforces. The constraint SET a
//! list's ELEMENT is stated by says what the list ADMITS rather than which clause one value
//! failed, and quotes the expression with exactly the look-around clauses the offending
//! element BROKE: an element refused for its characters or its length satisfied the
//! look-ahead, so the set states the expression's character description alone, while an
//! element in the namespace the look-ahead excludes broke that very clause and is stated by
//! the expression in full.
//!
//! `TagKey` (`smithy_query(query="shape", shape="TagKey")`:
//! `^(?!aws:)[\p{L}\p{Z}\p{N}_.:\/=+\-@%]*$`) is the one shape of this service whose
//! expression opens with such a look-ahead, and it is reached through every member that
//! takes a tag key — as a named member (`TagDeliveryStream`'s `Tags[].Key`,
//! `ListTagsForDeliveryStream`'s `ExclusiveStartTagKey`) and as the element of a list
//! (`UntagDeliveryStream`'s `TagKeys[]`) — so the rows below span those members and the
//! ways a key can break the constraint: a character the class leaves out, a length past the
//! bound, and the reserved prefix itself. `HttpEndpointName`'s `^(?!\s*$).+$` is the
//! contrast for the normalisation that DOES apply to a look-around expression: its end
//! anchor stands behind a run of any character, which reaches a value's last character on
//! its own.
//!
//! The harness (`Emulator`, `error_code`, `error_message`) is the lifecycle suite's, and
//! the tag helpers are the listing suite's, so every request goes through the same real
//! router.

use serde_json::{json, Value};

use crate::delivery_stream_lifecycle::{error_code, error_message, s3_configuration, Emulator};
use crate::delivery_stream_tags::{create_tagged, owned};
// The clause one `@pattern` constraint states is the `refusal_messages` suite's wording, so
// both suites state one constraint in one sentence.
use crate::refusal_messages::must_match;

/// `TagKey`'s expression as a clause about a NAMED member quotes it: the model's own text.
const SPELLED: &str = r"^(?!aws:)[\p{L}\p{Z}\p{N}_.:\/=+\-@%]*$";

/// The same expression as the constraint SET of a list's ELEMENT quotes it for an element
/// that did not break the look-ahead's clause: the look-ahead's clause left out, and the rest
/// of the expression — anchors included — as the model spells it. An element that broke that
/// clause is stated by [`SPELLED`].
const IN_AN_ELEMENT_SET: &str = r"^[\p{L}\p{Z}\p{N}_.:\/=+\-@%]*$";

/// A tag key the constraint does not admit, one way per row.
struct KeyCase {
    reason: &'static str,
    key: String,
    /// Whether the way the key breaks the constraint is the `@pattern` — its character
    /// class or the prefix its look-ahead excludes — rather than the `@length` bound. A
    /// NAMED member quotes the expression only for a value that broke it; a list ELEMENT
    /// has no member name of its own, so its clause states the element's whole constraint
    /// set either way.
    breaks_the_pattern: bool,
    /// Whether the way it breaks it is the reserved PREFIX, which a paging cursor is not
    /// judged by at all, because a cursor writes no key.
    reserved_prefix: bool,
}

fn keys_outside_the_constraint() -> Vec<KeyCase> {
    vec![
        KeyCase {
            reason: "a character the class leaves out",
            key: "ke!y".to_string(),
            breaks_the_pattern: true,
            reserved_prefix: false,
        },
        KeyCase {
            reason: "a bracket the class leaves out",
            key: "ke[y".to_string(),
            breaks_the_pattern: true,
            reserved_prefix: false,
        },
        // `TagKey` is `@length(1..128)`: one past the ceiling breaks the bound and not the
        // expression, which the element clause states alongside the bound regardless.
        KeyCase {
            reason: "one character past the length ceiling",
            key: "k".repeat(129),
            breaks_the_pattern: false,
            reserved_prefix: false,
        },
        KeyCase {
            reason: "the reserved prefix the look-ahead excludes",
            key: "aws:owner".to_string(),
            breaks_the_pattern: true,
            reserved_prefix: true,
        },
    ]
}

/// One request a row sends: the operation, its body, whether its clause quotes the
/// expression at all, and the text it quotes it as.
struct Request {
    operation: &'static str,
    body: Value,
    quotes_the_expression: bool,
    quoted_as: &'static str,
}

#[tokio::test]
async fn every_clause_quotes_the_expression_its_kind_of_clause_states() {
    let emulator = Emulator::new();
    create_tagged(&emulator, "quoted-pattern", &owned(&[("env", "prod")])).await;

    for case_row in keys_outside_the_constraint() {
        let key = case_row.key.as_str();
        // Every member that takes a tag key, as a list ELEMENT and as a NAMED member: the
        // quoted expression is the SHAPE's, so the member it was submitted at does not
        // change which expression is quoted — only whether the clause is a set about what
        // the list admits does.
        let mut requests: Vec<Request> = vec![
            Request {
                operation: "UntagDeliveryStream",
                body: json!({ "DeliveryStreamName": "quoted-pattern", "TagKeys": [key] }),
                quotes_the_expression: true,
                quoted_as: if case_row.reserved_prefix {
                    SPELLED
                } else {
                    IN_AN_ELEMENT_SET
                },
            },
            Request {
                operation: "TagDeliveryStream",
                body: json!({
                    "DeliveryStreamName": "quoted-pattern",
                    "Tags": [{ "Key": key, "Value": "v" }],
                }),
                quotes_the_expression: case_row.breaks_the_pattern,
                quoted_as: SPELLED,
            },
        ];
        if !case_row.reserved_prefix {
            // The paging cursor writes no key, so only the CHARACTER clause of the
            // expression is applied to it and a cursor inside the reserved namespace is
            // answered with the tags behind it.
            requests.push(Request {
                operation: "ListTagsForDeliveryStream",
                body: json!({
                    "DeliveryStreamName": "quoted-pattern",
                    "ExclusiveStartTagKey": key,
                }),
                quotes_the_expression: case_row.breaks_the_pattern,
                quoted_as: SPELLED,
            });
        }
        for request in requests {
            let case = format!("{} with {} ({key:?})", request.operation, case_row.reason);
            let (status, refused) = emulator.call(request.operation, request.body).await;
            assert_eq!(status, 400, "case {case:?}: got {status} {refused:?}");
            let message = error_message(&refused);
            let expected = must_match(request.quoted_as);
            assert_eq!(
                message.contains(&expected),
                request.quotes_the_expression,
                "case {case:?}: expected the clause {expected:?} to be {}, got {message:?}",
                request.quotes_the_expression
            );
        }
    }
}

/// RULE, as the WHOLE sentence a client reads: the constraint set a list element is stated
/// by quotes the modelled expression with exactly the look-ahead clause the offending element
/// BROKE — an element refused for its characters or its length satisfied the look-ahead, so
/// the set describes the characters the list's elements may be written with, while an element
/// in the namespace the look-ahead excludes broke that clause and is stated by the expression
/// the model spells.
///
/// The rows differ along the way the element breaks the element shape's constraints: a
/// character the class leaves out, the reserved prefix the look-ahead excludes, and a length
/// past the bound — the bound clauses of the set are the same for every one of them.
#[tokio::test]
async fn the_element_set_sentence_states_the_expression_its_element_broke() {
    let emulator = Emulator::new();
    create_tagged(&emulator, "element-set-sentence", &owned(&[("env", "prod")])).await;

    // The sentence as AWS words it for this refusal class, spelled out here in full rather
    // than built from the code under test: the count, the list member the element was
    // submitted at, and `TagKey`'s whole constraint set — its `@length` bounds
    // (`smithy_query(query="shape", shape="TagKey")`) and its `@pattern`, quoted with the
    // look-ahead's clause where the element broke that clause and without it where it did not.
    let sentence = |expression: &str| {
        format!(
            "1 validation error detected: Value at 'tagKeys' failed to satisfy \
             constraint: Member must satisfy constraint: [Member must have length \
             less than or equal to 128, Member must have length greater than or \
             equal to 1, Member must satisfy regular expression pattern: {expression}]"
        )
    };

    for (case, key, expected) in [
        (
            "a character the class leaves out",
            "bad*key".to_string(),
            sentence(r"^[\p{L}\p{Z}\p{N}_.:\/=+\-@%]*$"),
        ),
        (
            "the reserved prefix the look-ahead excludes",
            "aws:owner".to_string(),
            sentence(r"^(?!aws:)[\p{L}\p{Z}\p{N}_.:\/=+\-@%]*$"),
        ),
        (
            "one character past the length ceiling",
            "k".repeat(129),
            sentence(r"^[\p{L}\p{Z}\p{N}_.:\/=+\-@%]*$"),
        ),
    ] {
        let (status, refused) = emulator
            .call(
                "UntagDeliveryStream",
                json!({ "DeliveryStreamName": "element-set-sentence", "TagKeys": [key] }),
            )
            .await;
        assert_eq!(status, 400, "case {case:?}: got {status} {refused:?}");
        let code = error_code(&refused);
        assert_eq!(
            code, "ValidationException",
            "case {case:?}: expected the request-shape code, got {code:?} in {refused:?}"
        );
        let message = error_message(&refused);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

#[tokio::test]
async fn a_look_ahead_about_the_value_itself_is_quoted_as_the_model_spells_it() {
    let emulator = Emulator::new();

    // `HttpEndpointName` admits any value except a blank one
    // (`smithy_query(query="shape", shape="HttpEndpointName")`: `^(?!\s*$).+$`): the
    // look-ahead is a clause about the value, so the quoted expression keeps it — less the
    // end anchor the trailing run of any character already reaches.
    let (status, refused) = emulator
        .call(
            "CreateDeliveryStream",
            json!({
                "DeliveryStreamName": "blank-endpoint-name",
                "HttpEndpointDestinationConfiguration": {
                    "EndpointConfiguration": {
                        "Url": "https://example.com/firehose",
                        "Name": "   ",
                    },
                    "S3Configuration": s3_configuration(),
                },
            }),
        )
        .await;
    assert_eq!(status, 400, "got {status} {refused:?}");
    let code = error_code(&refused);
    assert_eq!(
        code, "ValidationException",
        "expected the request-shape code, got {code:?} in {refused:?}"
    );
    let message = error_message(&refused);
    let expected = must_match(r"^(?!\s*$).+");
    assert!(
        message.contains(&expected),
        "expected the clause {expected:?}, got {message:?}"
    );
}
