// SPDX-License-Identifier: CC0-1.0

//! The bounds a memory-plane PAYLOAD is held to that the request boundary does not apply:
//! the constraints declared on a UNION's members, and how much DATA one payload may carry.
//!
//! ## The constraints a union member declares
//!
//! The framework's validating walk descends into a union's variant but applies no constraint
//! declared on the MEMBER that names it (`vendor/smithy-macros`'s codegen captures a member's
//! own `@length` / `@range` only outside a union), so a value outside what such a member
//! declares reaches a handler unchecked. Two members of this service's memory plane carry
//! such a declaration:
//!
//! * `Content$text` is `@length(min: 1, max: 100000)` — the bound applies PER conversational
//!   entry and counts CHARACTERS, as every `@length` on a string does (source: smithy_query
//!   query="shape" shape="Content");
//! * `RecordExpirySpecification$recordExpiryDurationDays` is `@range(min: 31)`, "The minimum
//!   is 31 days" (source: smithy_query query="shape" shape="RecordExpirySpecification").
//!
//! ## How much data one payload may carry
//!
//! A payload's JSON entries are bounded in BYTES, as the request submitted them: the recorded
//! service refuses a write whose json entries reach [`MAX_PAYLOAD_BYTES`] and writes nothing,
//! whether one entry reaches it alone or several reach it together. A conversational entry is
//! not counted among them — its own bound is the modelled character length above, and the
//! recorded service serves a payload of the hundred conversational entries the model admits,
//! each of the hundred thousand characters it admits, which is some ten megabytes of text —
//! and neither is a `blob` entry, which carries binary content the recorded service serves
//! past this bound. The model declares no size bound, so the limit is the recorded one and
//! the sentence is this service's own ([`payload_too_large`]) rather than a constraint clause,
//! which would advertise a bound the model does not carry.
//!
//! Each is applied here, before the container is resolved and before anything is persisted —
//! where the request boundary would have refused the call — and the WORDS of a modelled
//! constraint are not this module's: a refusal it finds is stated by the same builders the
//! boundary states one with ([`crate::service::validation`]), so a constraint enforced in a
//! handler is worded exactly as the same constraint reported one level up.
//!
//! How large the whole REQUEST may be is a bound of the endpoint's rather than of the payload,
//! so it is read from the request ([`crate::service::memory_write_size`]).
//!
//! The member paths are the framework's own spelling of a position
//! (`aws_smithy_schema_server::constraints::path`): a list element contributes its 1-based
//! index and the `member` step, so a clause worded here names the path the walk would have
//! named had it reached that leaf.

use ::aws_smithy_types::Document;
use smithy_server_runtime::{Violation, ViolationKind};

use crate::ops::types::{
    Content, Conversational, IngestPayloadType, MemoryJsonData, PayloadType,
    RecordExpirySpecification,
};

/// `Content$text`'s `@length` bounds, in characters.
const TEXT_LENGTH: (i64, i64) = (1, 100_000);

/// `RecordExpirySpecification$recordExpiryDurationDays`'s `@range` minimum, in days.
const RECORD_EXPIRY_MINIMUM_DAYS: i32 = 31;

/// The size one payload's DATA entries may reach, in bytes: 100 KiB.
///
/// A payload AT it is already refused — the recorded service refuses a payload of exactly
/// 102400 bytes, one payload item of 100 KiB, and several items reaching 100 KiB together —
/// so the bound is a ceiling the data must stay below.
pub(crate) const MAX_PAYLOAD_BYTES: usize = 102_400;

/// How this service states a payload whose data reaches [`MAX_PAYLOAD_BYTES`]: the member
/// the request carried it under, and the size it may not reach.
///
/// The form is the one this service's recordings show for a value past a size it admits — the
/// parameter as the request names it, then what it may not exceed (the payments surface states
/// the same sentence for the characters a parameter admits,
/// `crate::service::validation`) — so the variable parts are the member the request carried
/// and the limit that refused it, and nothing of the value is echoed: a payload has no
/// rendering a caller is told back, and what the caller has to change is its size.
///
/// `pub(crate)` because the submission cap the request is judged against before it is read
/// states the same sentence for the same bound ([`crate::service::memory_write_size`]).
pub(crate) fn payload_too_large(member_path: &str, limit: usize) -> String {
    format!("{member_path} must not exceed {limit} bytes.")
}

/// The whole message `CreateEvent`'s `payload` is refused with, or `None` when every entry
/// of it is inside what the model and the service accept.
///
/// The MODELLED bound is judged first: a conversational entry past its character length is
/// refused as that constraint, whatever else the payload carries, because that is the
/// constraint the value broke.
pub(crate) fn event_payload_refusal(member_path: &str, payload: &[PayloadType]) -> Option<String> {
    let violations = conversational_violations(
        member_path,
        payload.iter().map(|item| match item {
            PayloadType::Conversational(turn) => Some(turn),
            PayloadType::Blob(_) | PayloadType::Json(_) => None,
        }),
    );
    if let Some(message) = refusal(&violations) {
        return Some(message);
    }
    let submitted = submitted_data_bytes(payload.iter().filter_map(|item| match item {
        // A `blob` entry carries BINARY content rather than a json document, and the recorded
        // service serves one past this bound, so only the json entries are counted.
        PayloadType::Conversational(_) | PayloadType::Blob(_) => None,
        PayloadType::Json(data) => Some(json_entry(data)),
    }));
    (submitted >= MAX_PAYLOAD_BYTES).then(|| payload_too_large(member_path, MAX_PAYLOAD_BYTES))
}

/// The whole message `IngestData`'s inline `payload` is refused with, or `None` when every
/// entry of it is inside what the model and the service accept.
///
/// The same two bounds `CreateEvent`'s payload is held to, in the same order, because they
/// are bounds on the CONTENT a memory container is given rather than on one operation's
/// input: the ingest surface carries the same conversational turn and the same json document
/// under its own member.
pub(crate) fn ingest_payload_refusal(
    member_path: &str,
    payload: &[IngestPayloadType],
) -> Option<String> {
    let violations = conversational_violations(
        member_path,
        payload.iter().map(|item| match item {
            IngestPayloadType::Conversational(turn) => Some(turn),
            IngestPayloadType::Json(_) => None,
        }),
    );
    if let Some(message) = refusal(&violations) {
        return Some(message);
    }
    let submitted = submitted_data_bytes(payload.iter().filter_map(|item| match item {
        IngestPayloadType::Conversational(_) => None,
        IngestPayloadType::Json(data) => Some(json_entry(data)),
    }));
    (submitted >= MAX_PAYLOAD_BYTES).then(|| payload_too_large(member_path, MAX_PAYLOAD_BYTES))
}

/// How many bytes a payload's data carries: the length of the JSON text those entries were
/// submitted in — each as the union member naming it, inside the list's own brackets and
/// separators — written by the maintained serializer rather than measured by a spelling
/// stated here.
fn submitted_data_bytes(entries: impl Iterator<Item = ::serde_json::Value>) -> usize {
    ::serde_json::Value::Array(entries.collect())
        .to_string()
        .len()
}

/// One payload entry as the request carried it: `{"<member>": <value>}`.
fn entry(member: &str, value: ::serde_json::Value) -> ::serde_json::Value {
    ::serde_json::json!({ member: value })
}

/// One `json` entry as the request carried it: the union member naming it, the `content`
/// member inside, and the document itself.
fn json_entry(data: &MemoryJsonData) -> ::serde_json::Value {
    entry(
        JSON_MEMBER,
        ::serde_json::json!({ JSON_CONTENT_MEMBER: json_of(&data.content) }),
    )
}

/// The union member a payload's JSON entries arrive under, as the wire names it (source:
/// smithy_query query="shape" shape="PayloadType,IngestPayloadType").
const JSON_MEMBER: &str = "json";
/// The member a json entry carries its document under (source: smithy_query query="shape"
/// shape="MemoryJsonData").
const JSON_CONTENT_MEMBER: &str = "content";

/// One `aws_smithy_types::Document` as the JSON value it is, so the maintained serializer
/// writes its text.
///
/// Bounded by the nesting one request may carry: past that depth the rest of the branch counts
/// as the null it is written as, so a deeply nested document cannot recurse this walk off the
/// stack.
fn json_of(document: &Document) -> ::serde_json::Value {
    /// The deepest nesting measured; a value past it is written as `null`.
    const MAX_DEPTH: usize = 64;

    fn walk(document: &Document, depth: usize) -> ::serde_json::Value {
        use ::aws_smithy_types::Number;

        if depth >= MAX_DEPTH {
            return ::serde_json::Value::Null;
        }
        match document {
            Document::Null => ::serde_json::Value::Null,
            Document::Bool(value) => ::serde_json::Value::Bool(*value),
            Document::Number(Number::PosInt(value)) => ::serde_json::Value::from(*value),
            Document::Number(Number::NegInt(value)) => ::serde_json::Value::from(*value),
            Document::Number(Number::Float(value)) => ::serde_json::Number::from_f64(*value)
                .map_or(::serde_json::Value::Null, ::serde_json::Value::Number),
            Document::String(value) => ::serde_json::Value::String(value.clone()),
            Document::Array(items) => {
                ::serde_json::Value::Array(items.iter().map(|item| walk(item, depth + 1)).collect())
            }
            Document::Object(members) => ::serde_json::Value::Object(
                members
                    .iter()
                    .map(|(name, value)| (name.clone(), walk(value, depth + 1)))
                    .collect(),
            ),
        }
    }

    walk(document, 0)
}

/// The whole message a `recordExpirySpecification` outside what its member declares is
/// refused with, or `None` for one inside it.
///
/// A specification that asks for the expiry to be REMOVED carries no duration, so there is no
/// bound for it to be outside of.
pub(crate) fn record_expiry_refusal(
    member_path: &str,
    specification: &RecordExpirySpecification,
) -> Option<String> {
    let RecordExpirySpecification::recordExpiryDurationDays(days) = specification else {
        return None;
    };
    if *days >= RECORD_EXPIRY_MINIMUM_DAYS {
        return None;
    }
    refusal(&[Violation {
        path: format!("{member_path}.recordExpiryDurationDays"),
        kind: ViolationKind::MinValue(RECORD_EXPIRY_MINIMUM_DAYS.to_string()),
        value: Some(days.to_string()),
        sensitive: false,
    }])
}

/// Every `Content$text` bound the conversational entries of one payload break, at the path
/// the framework spells for each entry's own position.
///
/// `entries` is the payload in order, with `None` for an entry that is not a conversational
/// turn: the POSITION a clause names is the entry's position in the payload the request
/// carried, so the items that are not turns are counted and skipped rather than dropped.
///
/// Collecting stops at the ceiling one message may carry
/// ([`service_common::validation::MAX_VIOLATIONS`]), so a payload the boundary bounded only
/// by its element count cannot size the sentence this produces.
fn conversational_violations<'turn>(
    member_path: &str,
    entries: impl Iterator<Item = Option<&'turn Conversational>>,
) -> Vec<Violation> {
    let mut found: Vec<Violation> = Vec::new();
    for (at, turn) in entries.enumerate() {
        if found.len() >= service_common::validation::MAX_VIOLATIONS {
            break;
        }
        let Some(turn) = turn else {
            continue;
        };
        let Content::Text(said) = &turn.content;
        let (min, max) = TEXT_LENGTH;
        // `@length` on a string counts CHARACTERS, which is the count the framework's own
        // walk checks.
        let length = i64::try_from(said.chars().count()).unwrap_or(i64::MAX);
        let broken = if length < min {
            ViolationKind::MinLength(min)
        } else if length > max {
            ViolationKind::MaxLength(max)
        } else {
            continue;
        };
        found.push(Violation {
            path: format!("{member_path}.{}.member.conversational.content.text", at + 1),
            kind: broken,
            // `SensitiveString` is what the member targets, so what it held is never stated
            // back.
            value: None,
            sensitive: true,
        });
    }
    found
}

/// The one envelope over `violations`, or `None` for no violation at all — the same words the
/// request boundary states a constraint in.
fn refusal(violations: &[Violation]) -> Option<String> {
    (!violations.is_empty())
        .then(|| crate::service::validation::stated_envelope(violations))
        .filter(|message| !message.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A conversational entry carrying `said`.
    fn turn(said: &str) -> PayloadType {
        PayloadType::Conversational(Conversational {
            content: Content::Text(said.to_string()),
            role: "USER".to_string(),
        })
    }

    /// A `json` entry whose content is one string of `characters` characters.
    fn json_entry_of(characters: usize) -> PayloadType {
        PayloadType::Json(MemoryJsonData {
            content: Document::String("x".repeat(characters)),
        })
    }

    /// How many bytes a payload of one json entry of `characters` characters carries.
    fn one_json_entry_size(characters: usize) -> usize {
        submitted_data_bytes(
            [json_entry_of(characters)]
                .iter()
                .map(|item| match item {
                    PayloadType::Json(data) => json_entry(data),
                    PayloadType::Blob(_) | PayloadType::Conversational(_) => {
                        unreachable!("json_entry_of builds a json entry")
                    }
                })
                .collect::<Vec<_>>()
                .into_iter(),
        )
    }

    /// RULE: a payload's DATA entries are bounded in bytes as the request submitted them, so
    /// one entry reaching the bound and several reaching it together are refused alike, while
    /// conversational text is bounded in characters instead and is not counted among them.
    #[test]
    fn the_payload_data_is_bounded_in_bytes_as_submitted() {
        // `[{"json":{"content":"…"}}]` around the string's own characters, which is what one
        // json entry costs on the wire beyond its content.
        let wrapper = one_json_entry_size(0);
        let at_the_bound = MAX_PAYLOAD_BYTES - wrapper;
        assert_eq!(
            one_json_entry_size(at_the_bound),
            MAX_PAYLOAD_BYTES,
            "the row below is built to sit exactly at the bound"
        );
        // (case, the payload, whether it is refused)
        let rows: [(&str, Vec<PayloadType>, bool); 4] = [
            (
                "one entry just below the bound",
                vec![json_entry_of(at_the_bound - 1)],
                false,
            ),
            (
                "one entry at the bound",
                vec![json_entry_of(at_the_bound)],
                true,
            ),
            (
                "two entries reaching it together",
                vec![
                    json_entry_of(at_the_bound / 2),
                    json_entry_of(at_the_bound / 2 + 1),
                ],
                true,
            ),
            (
                "conversational entries whose characters pass it, which it does not count",
                vec![turn(&"a".repeat(100_000)), turn(&"a".repeat(100_000))],
                false,
            ),
        ];
        for (case, payload, refused) in rows {
            let answer = event_payload_refusal("payload", &payload);
            assert_eq!(
                answer.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {answer:?}"
            );
        }
        assert_eq!(
            event_payload_refusal("payload", &[json_entry_of(at_the_bound)]),
            Some("payload must not exceed 102400 bytes.".to_string()),
            "a payload at the bound names the member the request carried it under and the \
             size its data may not reach"
        );
    }

    /// RULE: a conversational entry's text is held to the modelled character bound PER entry,
    /// and the clause names that entry's own position.
    #[test]
    fn a_conversational_entry_is_held_to_the_modelled_character_bound() {
        // (case, the payload, whether it is refused)
        let at_the_bound = "a".repeat(100_000);
        let past_the_bound = "a".repeat(100_001);
        let rows: [(&str, Vec<PayloadType>, bool); 5] = [
            ("one turn inside the bound", vec![turn("hello")], false),
            (
                "a turn AT the modelled maximum",
                vec![turn(&at_the_bound)],
                false,
            ),
            (
                "a turn one character past it",
                vec![turn(&past_the_bound)],
                true,
            ),
            (
                "two turns each inside it, which is not one value past it",
                vec![turn(&at_the_bound), turn("and a short one")],
                false,
            ),
            ("an empty turn, below the minimum", vec![turn("")], true),
        ];
        for (case, payload, refused) in rows {
            let answer = event_payload_refusal("payload", &payload);
            assert_eq!(
                answer.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {answer:?}"
            );
        }

        // The clause names the offending ENTRY's position and the requirement, and states no
        // value of the caller's.
        let message = event_payload_refusal("payload", &[turn("ok"), turn(&past_the_bound)])
            .expect("the second entry is past the bound");
        assert_eq!(
            message,
            "1 validation error detected: Value at \
             'payload.2.member.conversational.content.text' failed to satisfy constraint: \
             Member must have length less than or equal to 100000",
            "expected the second entry's own clause, got {message:?}"
        );
    }

    /// RULE: a record expiry below the modelled floor is refused, and the clause states the
    /// member and the bound.
    #[test]
    fn a_record_expiry_below_the_modelled_floor_is_refused() {
        // (case, the duration the request asked for, whether it is refused)
        let rows: [(&str, i32, bool); 4] = [
            ("one day below the floor", 30, true),
            ("the floor itself", 31, false),
            ("well above the floor", 365, false),
            ("a day", 1, true),
        ];
        for (case, days, refused) in rows {
            let answer = record_expiry_refusal(
                "recordExpirySpecification",
                &RecordExpirySpecification::recordExpiryDurationDays(days),
            );
            assert_eq!(
                answer.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {answer:?}"
            );
        }
        let message = record_expiry_refusal(
            "recordExpirySpecification",
            &RecordExpirySpecification::recordExpiryDurationDays(30),
        )
        .expect("30 days is below the floor");
        assert_eq!(
            message,
            "1 validation error detected: Value at \
             'recordExpirySpecification.recordExpiryDurationDays' failed to satisfy \
             constraint: Member must have value greater than or equal to 31",
            "expected the member and the modelled floor, got {message:?}"
        );
        assert_eq!(
            record_expiry_refusal(
                "recordExpirySpecification",
                &RecordExpirySpecification::Action("REMOVE".to_string())
            ),
            None,
            "a specification that removes the expiry carries no duration to bound"
        );
    }
}
