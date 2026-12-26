// SPDX-License-Identifier: CC0-1.0

//! `LookupEvents`: what an `AttributeValue`'s LENGTH decides about a lookup.
//!
//! The rule under test: a lookup attribute value is held to the maximum its member
//! publishes, counted the way that member documents the count — every character one, except
//! `_`, a space, `,` and a newline, which count two. A value whose counted length is past the
//! maximum names no filter the service reads and the lookup is refused with
//! `InvalidLookupAttributesException` (HTTP 400), stating the maximum, and stating the
//! weighing as well exactly when the value would have fitted had those four characters
//! counted one each. A value at the counted maximum or under it is served the page its filter
//! selects, and the floor is refused in its own words: a value of no characters names nothing
//! to filter on.
//!
//! Every case goes over the wire through the shared [`super::emulator`] harness, so what is
//! asserted is what a client sees: the HTTP status, the error code and the body.

use serde_json::{json, Value};

use super::emulator::Emulator;

/// The operation under test.
const OPERATION: &str = "LookupEvents";

/// The HTTP status every refusal of this operation carries (the `@httpError` of each error
/// shape `LookupEvents` declares).
const REFUSED_STATUS: u16 = 400;

/// The error class a lookup attribute this service will not accept is refused with.
const REFUSED_CODE: &str = "InvalidLookupAttributesException";

/// CloudTrail's fixed sentence for a lookup attribute whose VALUE it cannot read.
const UNREADABLE_VALUE: &str = "Lookup attribute value cannot be null or empty.";

/// CloudTrail's fixed sentence for a value past the maximum, stating the maximum.
const VALUE_TOO_LONG: &str = "The maximum attribute value length is 2000 characters.";

/// The same sentence followed by CloudTrail's statement of the weighing, which the refusal
/// carries exactly when the weighing is what carried the value past the maximum. The newline
/// is named as the two-character escape, as the member's own doc names it.
const VALUE_TOO_LONG_WEIGHED: &str = concat!(
    "The maximum attribute value length is 2000 characters. ",
    r"The following characters ('_', ' ', ',', '\n') count as two characters ",
    "towards this limit.",
);

/// The maximum the member publishes: `LookupAttributeValue` is `@length` 1..2000 and the
/// member's own doc repeats it ("the maximum length for the `AttributeValue` is 2000
/// characters", `smithy_query(query="doc", shape="LookupAttribute",
/// member="AttributeValue")`).
const PUBLISHED_LIMIT: usize = 2_000;

/// The characters that same doc qualifies the maximum with ("The following characters ('_',
/// ' ', ',', '\n') count as two characters towards the 2000 character limit").
const DOUBLED: [char; 4] = ['_', ' ', ',', '\n'];

/// One value a lookup filters on: how it is built, under which key, and the sentence the
/// lookup is refused with (`None` for a value the service filters on).
struct Case {
    case: String,
    /// The key the value is carried under, so the rule is read over more than one key.
    key: &'static str,
    value: String,
    refused_with: Option<&'static str>,
}

/// `count` copies of `character`, as one value.
fn repeated(character: char, count: usize) -> String {
    std::iter::repeat_n(character, count).collect()
}

/// RULE: a lookup is refused exactly when its attribute value's counted length is past the
/// maximum the member publishes, and the refusal states the weighing exactly when the value
/// is inside the maximum in plain characters; every other value is served the page its filter
/// selects.
///
/// The rows differ along what the rule generalises over: whether the value is at the maximum,
/// one past it or far past it, whether the plain count or the documented weighing carries it
/// past, which of the four weighed characters does the carrying and where it stands in the
/// value, how wide the characters are in bytes, and which lookup key carries the value.
#[tokio::test]
async fn an_attribute_value_is_refused_exactly_when_its_counted_length_is_past_the_maximum() {
    let mut rows: Vec<Case> = vec![
        Case {
            case: "a value of exactly the published maximum in plain characters".to_string(),
            key: "EventName",
            value: repeated('q', PUBLISHED_LIMIT),
            refused_with: None,
        },
        Case {
            case: "a value one plain character past the published maximum".to_string(),
            key: "EventName",
            value: repeated('q', PUBLISHED_LIMIT + 1),
            refused_with: Some(VALUE_TOO_LONG),
        },
        Case {
            case: "a value far past the published maximum in plain characters".to_string(),
            key: "EventName",
            value: repeated('q', PUBLISHED_LIMIT * 2),
            refused_with: Some(VALUE_TOO_LONG),
        },
        Case {
            case: "plain characters and one weighed one, the maximum exactly".to_string(),
            key: "EventName",
            value: format!("{}{}", repeated('q', PUBLISHED_LIMIT - 2), ','),
            refused_with: None,
        },
        Case {
            case: "a value mixing plain and weighed characters past the maximum".to_string(),
            key: "ResourceName",
            value: format!("{}{}", repeated('q', PUBLISHED_LIMIT - 2), " ,"),
            refused_with: Some(VALUE_TOO_LONG_WEIGHED),
        },
        Case {
            case: "a value past the maximum in plain characters AND weighed".to_string(),
            key: "ResourceName",
            value: format!("{}_", repeated('q', PUBLISHED_LIMIT)),
            refused_with: Some(VALUE_TOO_LONG),
        },
        Case {
            // One character, three bytes: a count of characters and a count of bytes differ
            // here, and it is the characters the maximum is published of.
            case: "a value of exactly the published maximum in multi-byte characters"
                .to_string(),
            key: "Username",
            value: repeated('\u{4e2d}', PUBLISHED_LIMIT),
            refused_with: None,
        },
        Case {
            case: "a value one multi-byte character past the published maximum".to_string(),
            key: "Username",
            value: repeated('\u{4e2d}', PUBLISHED_LIMIT + 1),
            refused_with: Some(VALUE_TOO_LONG),
        },
    ];
    // Each of the four weighed characters alike: half the published maximum is the maximum
    // exactly under the documented weighing, and one more is past it with the plain count far
    // inside it.
    for weighed in DOUBLED {
        rows.push(Case {
            case: format!("a value of {weighed:?}, half the published maximum"),
            key: "EventSource",
            value: repeated(weighed, PUBLISHED_LIMIT / 2),
            refused_with: None,
        });
        rows.push(Case {
            case: format!("a value of {weighed:?}, one past half the published maximum"),
            key: "EventSource",
            value: repeated(weighed, PUBLISHED_LIMIT / 2 + 1),
            refused_with: Some(VALUE_TOO_LONG_WEIGHED),
        });
        // The published count exactly, one character of which weighs two: past the maximum
        // only under the weighing, whichever end of the value that character stands at.
        rows.push(Case {
            case: format!("the published count in plain characters ending in {weighed:?}"),
            key: "AccessKeyId",
            value: format!("{}{weighed}", repeated('q', PUBLISHED_LIMIT - 1)),
            refused_with: Some(VALUE_TOO_LONG_WEIGHED),
        });
        rows.push(Case {
            case: format!("the published count in plain characters led by {weighed:?}"),
            key: "AccessKeyId",
            value: format!("{weighed}{}", repeated('q', PUBLISHED_LIMIT - 1)),
            refused_with: Some(VALUE_TOO_LONG_WEIGHED),
        });
        // And one past the published count in that character alone: past the maximum both
        // ways, so the plain sentence.
        rows.push(Case {
            case: format!("a value of {weighed:?}, one past the published maximum"),
            key: "EventId",
            value: repeated(weighed, PUBLISHED_LIMIT + 1),
            refused_with: Some(VALUE_TOO_LONG),
        });
    }

    let emulator = Emulator::new();
    for row in &rows {
        let case = &row.case;
        let characters = row.value.chars().count();
        let request = json!({"LookupAttributes": [
            {"AttributeKey": row.key, "AttributeValue": row.value},
        ]});
        let reply = emulator.call(OPERATION, &request).await;
        match row.refused_with {
            Some(sentence) => {
                reply.expect_error(case, REFUSED_STATUS, REFUSED_CODE);
                assert_eq!(
                    reply.message(),
                    sentence,
                    "case {case:?} ({characters} characters): expected this class's sentence, \
                     got {:?}",
                    reply.message()
                );
            }
            None => {
                let answered = reply.expect_ok(case).clone();
                let events = answered.get("Events").and_then(Value::as_array);
                assert!(
                    events.is_some_and(Vec::is_empty),
                    "case {case:?} ({characters} characters): expected a served, empty page, \
                     got {answered:?}"
                );
                assert!(
                    answered.get("NextToken").is_none(),
                    "case {case:?} ({characters} characters): expected no NextToken on a page \
                     that ends the walk, got {answered:?}"
                );
            }
        }
    }
}

/// RULE: the floor is refused in its own words — a value of no characters names nothing to
/// filter on, whichever key carries it, and is refused with the sentence CloudTrail words
/// that class with rather than with the maximum's.
#[tokio::test]
async fn an_empty_attribute_value_is_refused_whatever_key_carries_it() {
    let emulator = Emulator::new();
    for key in ["EventName", "EventSource", "Username", "ResourceName"] {
        let case = format!("the empty value under {key:?}");
        let reply = emulator
            .call(
                OPERATION,
                &json!({"LookupAttributes": [{"AttributeKey": key, "AttributeValue": ""}]}),
            )
            .await;
        reply.expect_error(&case, REFUSED_STATUS, REFUSED_CODE);
        assert_eq!(
            reply.message(),
            UNREADABLE_VALUE,
            "case {case:?}: expected this class's sentence, got {:?}",
            reply.message()
        );
    }
}
