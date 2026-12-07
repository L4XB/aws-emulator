// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS a request it refuses because one member's VALUE is wrong, and
//! the modelled `ValidationException` that wording travels in.
//!
//! Every sentence here is built from the request — the operation it named, the member it
//! sent, the bound or pattern that member declares and the value it carried — by ONE
//! construction: the operation, a dot, the dotted member path, then the requirement. The
//! `@range` and `@pattern` forms are the recorded ones; the remaining constraint classes
//! are stated by the same construction, as the sibling Amazon IVS endpoints were recorded
//! stating them (`<Operation>.<member> is required to have a maximum length of 128, found
//! 129`), because one validation layer words them all.
//!
//! The modelled shape is what carries them: `ValidationException` requires `message` and
//! `reason` and carries a `fieldList` (`smithy_query(query="shape",
//! shape="com.amazonaws.ivschat#ValidationException")`), so a refusal of a member states
//! the sentence as its `message`, the reason as the modelled token for a field that failed
//! validation, and one `fieldList` entry per member — each naming that member under the
//! SAME path the sentence names it by, which is what a client binding a form error to a
//! field reads.
//!
//! Nothing modelled is restated: a bound, a pattern or a value set a clause prints comes
//! off the [`Violation`] the framework's own constraint walk produced, and the amount the
//! request sent comes off the value it sent ([`super::supplied_lengths`]) rather than off
//! the rendering a refusal echoes it in.
//!
//! A bound the model documents in PROSE instead of declaring as a trait — the ceiling on an
//! `attributes` map's whole payload — is no part of that walk, so the operation checks it
//! and this module words it too, in the form AWS words a request member whose constraints
//! the request failed. See the section on it below.

use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};

use super::supplied_lengths::SuppliedSizes;
use crate::ops::types::{ValidationException, ValidationExceptionField};

/// The modelled `ValidationExceptionReason` a refusal of one member's value carries: a
/// field failed validation, rather than the enum's `UNKNOWN_OPERATION` or `OTHER`.
///
/// `VALIDATION_EXCEPTION_REASON_VALUES` is the generated catalog of that enum, and the
/// test below pins this token as one of its values, so the constant cannot drift from the
/// model.
pub const FIELD_VALIDATION_FAILED: &str = "FIELD_VALIDATION_FAILED";

/// The path a refusal names a member by: the operation, then the dotted path to the member
/// within that operation's input.
///
/// One spelling for the sentence and for the `fieldList` entry, so the two cannot name one
/// member two ways.
pub fn member_path(operation: &str, member: &str) -> String {
    format!("{operation}.{member}")
}

/// A numeric bound or submitted value as this service's validation layer renders it: the
/// decimal form, so an integral value carries a `.0` (`50` reads as `50.0`).
///
/// The bound arrives as the text its constraint trait displays with and the submitted value
/// as the text the request carried, so a value that already shows a fraction is left
/// exactly as it is.
pub fn as_decimal(value: &str) -> String {
    if value.contains('.') {
        value.to_string()
    } else {
        format!("{value}.0")
    }
}

/// The length the request actually sent, for a `@length` violation.
///
/// Measured on the VALUE the request supplied, at the member the violation names
/// ([`SuppliedSizes`]): the characters of a string, the entries of a map, the elements of a
/// list. A [`Violation`] carries only what the framework RENDERS of that value for a
/// message — a count for a collection, the string itself for a short string, a bounded
/// prefix for a long one, and nothing at all for a `@sensitive` member — so a count read
/// back off the rendering is the size of the rendering, not of the value.
///
/// The rendering is the fallback, for a path nothing was measured at: a violation the
/// framework's walk reports for a value this service did not measure still states a number
/// rather than none.
fn found_length(violation: &Violation, supplied: &SuppliedSizes) -> usize {
    if let Some(measured) = supplied.at(&violation.path) {
        return measured;
    }
    let Some(value) = violation.value.as_deref() else {
        return 0;
    };
    value
        .strip_suffix(" items")
        .and_then(|count| count.parse().ok())
        .unwrap_or_else(|| value.chars().count())
}

/// One violation as this service states it: the operation, the dotted member path and the
/// requirement the request violated.
///
/// `supplied` is what the request carried at each of its members, which is where a `@length`
/// clause's "found" count comes from.
pub fn violation_clause(
    operation: &str,
    violation: &Violation,
    supplied: &SuppliedSizes,
) -> String {
    let path = member_path(operation, &violation.path);
    let found = violation.value.as_deref().unwrap_or_default();
    match &violation.kind {
        ViolationKind::MinValue(minimum) => format!(
            "{path} is required to have a minimum value of {}, found {}",
            as_decimal(minimum),
            as_decimal(found),
        ),
        ViolationKind::MaxValue(maximum) => format!(
            "{path} is required to have a maximum value of {}, found {}",
            as_decimal(maximum),
            as_decimal(found),
        ),
        ViolationKind::Pattern(pattern) => {
            format!("{path} does not match the required pattern {pattern}")
        }
        ViolationKind::MinLength(minimum) => format!(
            "{path} is required to have a minimum length of {minimum}, found {}",
            found_length(violation, supplied),
        ),
        ViolationKind::MaxLength(maximum) => format!(
            "{path} is required to have a maximum length of {maximum}, found {}",
            found_length(violation, supplied),
        ),
        ViolationKind::MissingRequiredMember => format!("{path} is required"),
        ViolationKind::EnumValue(allowed) => {
            format!("{path} is required to be one of [{}]", allowed.join(", "))
        }
        ViolationKind::UniqueItems => format!("{path} is required to have unique values"),
        // `ViolationKind` is `#[non_exhaustive]`: a constraint class the framework gains
        // later keeps the framework's OWN clause for it, rather than a sentence this module
        // would have to invent for a requirement it cannot state.
        _ => violation.message(),
    }
}

/// The modelled `ValidationException` for a request member this service refuses, with the
/// member named in `fieldList` the way a field-level refusal reports it.
///
/// `message` is the sentence the caller has to fix the request from, and the one
/// `fieldList` entry carries it again under the member path it is about — which is how a
/// client binds the refusal to the field it names.
pub fn field_validation_failed(
    operation: &str,
    member: &str,
    message: impl Into<String>,
) -> ValidationException {
    let message = message.into();
    ValidationException {
        message: message.clone(),
        reason: FIELD_VALIDATION_FAILED.to_string(),
        field_list: Some(vec![ValidationExceptionField {
            name: member_path(operation, member),
            message,
        }]),
    }
}

// =============================================================================
// A constraint the model documents in PROSE rather than in a trait
// =============================================================================
//
// Not every bound AWS applies before an operation does any work is a constraint trait. The
// `attributes` map both `SendEvent` and `CreateChatToken` take carries no `@length` at all
// (`smithy_query(query="operation", operation="SendEvent,CreateChatToken")`), and the model
// documents a ceiling on the member as a WHOLE instead:
// `smithy_query(query="doc", shape="SendEventRequest", member="attributes")` reads
// "Application-defined metadata to attach to the event sent to clients. The maximum length
// of the metadata is 1 KB total.", and the same query on `CreateChatTokenRequest` reads
// "Application-provided attributes to encode into the token and attach to a chat session.
// Map keys and values can contain UTF-8 encoded text. The maximum length of this field is 1
// KB total."
//
// A bound the model does not declare as a trait is one the framework's constraint walk
// cannot see, so the operations that take such a member check it themselves before their
// handler body does any work — and state it the way AWS states a request member whose
// constraints the request failed: the member it was about, then what that member failed.
// That sentence names the member alone, not the operation-qualified path a violation of a
// MODELLED constraint names ([`violation_clause`]), and the single `fieldList` entry names
// it the same way, so the two cannot name one member two ways.

/// The ceiling on an `attributes` map's payload: 4 KB of the document the map travels in.
///
/// The documented prose above says "1 KB total" for both attributes members, and that is NOT
/// the size the service refuses at: the recorded answers accept a payload of exactly this
/// many bytes and refuse one byte more, so this is the ceiling AWS applies and the one the
/// emulator applies. Measured on the payload as it is SENT ([`attributes_payload_bytes`]),
/// which is what "payload size" in the refusal is about.
pub const MAX_ATTRIBUTES_PAYLOAD_BYTES: usize = 4096;

/// The modelled `ValidationException` for a request member that failed a constraint the
/// model documents in prose rather than declaring as a trait.
///
/// `constraint` is what the member failed, as the one `fieldList` entry carries it too, so a
/// client that binds a refusal to the field it names reads the same words the sentence does.
pub fn request_member_constraint_failed(member: &str, constraint: &str) -> ValidationException {
    ValidationException {
        message: format!("Request member: {member} failed to satisfy the constraints: {constraint}"),
        reason: FIELD_VALIDATION_FAILED.to_string(),
        field_list: Some(vec![ValidationExceptionField {
            name: member.to_string(),
            message: constraint.to_string(),
        }]),
    }
}

/// A sink that counts the bytes written to it and keeps none of them, so a payload can be
/// measured in the form it travels in without a second copy of it being held.
#[derive(Debug, Default)]
struct PayloadBytes {
    bytes: usize,
}

impl ::std::io::Write for PayloadBytes {
    fn write(&mut self, buf: &[u8]) -> ::std::io::Result<usize> {
        self.bytes = self.bytes.saturating_add(buf.len());
        Ok(buf.len())
    }

    fn flush(&mut self) -> ::std::io::Result<()> {
        Ok(())
    }
}

/// The size of an attributes map's payload: the bytes the map itself takes on the wire, as
/// the document the protocol sends it in — every key and value, with the framing one entry
/// contributes around them.
///
/// Written through the protocol's own JSON encoder, which is what decides how a key or a
/// value with a character needing an escape is spelled, rather than through a second
/// rendering of that form. The entries are borrowed and the bytes are counted as they are
/// produced, so measuring a payload does not copy it.
fn attributes_payload_bytes<'a>(
    attributes: impl IntoIterator<Item = (&'a String, &'a String)>,
) -> usize {
    let document: ::std::collections::BTreeMap<&str, &str> = attributes
        .into_iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    let mut measured = PayloadBytes::default();
    // Writing a map of strings into a sink that cannot fail has no failure mode of its own;
    // an encoder that reported one anyway leaves the bytes it did count, which is no more
    // than the payload has.
    let _ = ::serde_json::to_writer(&mut measured, &document);
    measured.bytes
}

/// Refuse `attributes` when its payload is larger than the ceiling, or pass it through.
///
/// A payload ON the ceiling is accepted: the ceiling is the largest payload the member may
/// carry, not the first size it may not. The refusal states the member the request has to fix
/// and what that member failed, and no value out of the map is echoed — one of the two
/// attributes members this service takes is `@sensitive`.
pub fn check_attributes_payload<'a>(
    member: &str,
    attributes: impl IntoIterator<Item = (&'a String, &'a String)>,
) -> Result<(), ValidationException> {
    if attributes_payload_bytes(attributes) <= MAX_ATTRIBUTES_PAYLOAD_BYTES {
        return Ok(());
    }
    Err(request_member_constraint_failed(
        member,
        &format!("{member} payload size exceeded"),
    ))
}

/// The modelled `ValidationException` for `violations` of `operation`, or `None` when there
/// is nothing to refuse.
///
/// The recorded refusal carries ONE violation and states its sentence alone — no count
/// prefix, unlike the framework's own envelope — so one violation is its clause; several
/// are joined in the order the walk collected them, and each gets its own `fieldList`
/// entry so a client reads every member it must fix.
pub fn stated_validation_exception(
    operation: &str,
    violations: &[Violation],
    supplied: &SuppliedSizes,
) -> Option<ValidationException> {
    if violations.is_empty() {
        return None;
    }
    let clauses: Vec<String> = violations
        .iter()
        .map(|violation| violation_clause(operation, violation, supplied))
        .collect();
    Some(ValidationException {
        message: clauses.join("; "),
        reason: FIELD_VALIDATION_FAILED.to_string(),
        field_list: Some(
            violations
                .iter()
                .zip(clauses)
                .map(|(violation, clause)| ValidationExceptionField {
                    name: member_path(operation, &violation.path),
                    message: clause,
                })
                .collect(),
        ),
    })
}

/// The violation for a `@required` member the request did not send.
///
/// Absence is found while READING the request, so it arrives as a codec error rather than
/// from the constraint walk; this is the same [`Violation`] the framework's own
/// `refusal_of` builds for it, so one refusal is not stated two ways.
pub fn missing_member_violation(member_name: String) -> Violation {
    Violation {
        path: member_name,
        kind: ViolationKind::MissingRequiredMember,
        value: None,
        sensitive: false,
    }
}

/// Refuse `value` when it sits outside `range`, the way this service's validation layer
/// states a range violation, or pass it through.
///
/// The one checker for the range-constrained members whose modelled constraint the HANDLER
/// owns (`skip_validation` in `src/ops/types/`), so a violation found there is stated
/// exactly as [`violation_clause`] states one the framework's walk found. A value ON
/// either bound is accepted.
pub fn check_range(
    operation: &str,
    member: &str,
    value: i32,
    range: super::ModelledRange,
) -> Result<(), ValidationException> {
    let kind = if value < range.min {
        Some(ViolationKind::MinValue(range.min.to_string()))
    } else if value > range.max {
        Some(ViolationKind::MaxValue(range.max.to_string()))
    } else {
        None
    };
    match kind {
        None => Ok(()),
        Some(kind) => {
            let violation = Violation {
                path: member.to_string(),
                kind,
                value: Some(value.to_string()),
                sensitive: false,
            };
            Err(field_validation_failed(
                operation,
                member,
                // A range violation states the value itself, which the violation carries;
                // nothing of a numeric member is measured by length.
                violation_clause(operation, &violation, &SuppliedSizes::default()),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::VALIDATION_EXCEPTION_REASON_VALUES;

    /// The reason token this module carries is one the modelled enum declares.
    #[test]
    fn the_field_validation_reason_is_a_modelled_enum_value() {
        assert!(
            VALIDATION_EXCEPTION_REASON_VALUES.contains(&FIELD_VALIDATION_FAILED),
            "expected {FIELD_VALIDATION_FAILED:?} among the modelled reasons, got {:?}",
            VALIDATION_EXCEPTION_REASON_VALUES
        );
    }

    /// Every constraint class is stated by the one construction: the operation-qualified
    /// member path, then the requirement.
    #[test]
    fn each_constraint_class_is_stated_from_the_operation_and_the_member() {
        let rows: Vec<(&str, ViolationKind, Option<&str>, &str)> = vec![
            (
                "a maximum value",
                ViolationKind::MaxValue("50".to_string()),
                Some("100"),
                "ListRooms.maxResults is required to have a maximum value of 50.0, found 100.0",
            ),
            (
                "a minimum value",
                ViolationKind::MinValue("1".to_string()),
                Some("0"),
                "ListRooms.maxResults is required to have a minimum value of 1.0, found 0.0",
            ),
            (
                "a pattern",
                ViolationKind::Pattern("^[a-zA-Z0-9-_]*$".to_string()),
                Some("bad name"),
                "ListRooms.maxResults does not match the required pattern ^[a-zA-Z0-9-_]*$",
            ),
            (
                "a maximum length",
                ViolationKind::MaxLength(3),
                Some("abcd"),
                "ListRooms.maxResults is required to have a maximum length of 3, found 4",
            ),
            (
                "a minimum length of a collection",
                ViolationKind::MinLength(1),
                Some("0 items"),
                "ListRooms.maxResults is required to have a minimum length of 1, found 0",
            ),
            (
                "an absent required member",
                ViolationKind::MissingRequiredMember,
                None,
                "ListRooms.maxResults is required",
            ),
        ];
        for (case, kind, value, expected) in rows {
            let violation = Violation {
                path: "maxResults".to_string(),
                kind,
                value: value.map(str::to_string),
                sensitive: false,
            };
            let actual = violation_clause("ListRooms", &violation, &SuppliedSizes::default());
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// A range refusal the handler owns is worded, reasoned and field-listed exactly as one
    /// the framework's walk finds.
    #[test]
    fn a_handler_range_refusal_names_the_operation_qualified_member() {
        let refused = check_range("ListRooms", "maxResults", 100, super::super::MAX_ROOM_RESULTS_RANGE)
            .expect_err("100 is outside the modelled range");
        assert_eq!(
            refused.message,
            "ListRooms.maxResults is required to have a maximum value of 50.0, found 100.0",
            "got {:?}",
            refused.message
        );
        assert_eq!(
            refused.reason, FIELD_VALIDATION_FAILED,
            "got {:?}",
            refused.reason
        );
        assert_eq!(
            refused
                .field_list
                .as_ref()
                .and_then(|fields| fields.first())
                .map(|field| field.name.as_str()),
            Some("ListRooms.maxResults"),
            "got {:?}",
            refused.field_list
        );
    }

    /// A value ON either modelled bound is accepted.
    #[test]
    fn a_value_on_a_bound_is_accepted() {
        for value in [
            super::super::MAX_ROOM_RESULTS_RANGE.min,
            super::super::MAX_ROOM_RESULTS_RANGE.max,
        ] {
            assert!(
                check_range("ListRooms", "maxResults", value, super::super::MAX_ROOM_RESULTS_RANGE)
                    .is_ok(),
                "case {value}: a value on a modelled bound must be accepted"
            );
        }
    }

    /// A `@length` clause states the amount the REQUEST sent, measured on the value itself:
    /// a string in characters, whatever those characters encode to.
    #[test]
    fn a_length_clause_states_the_characters_the_request_sent() {
        // Rows differ in how wide the value's characters are, so the characters it holds and
        // the bytes they encode to come apart.
        for (case, reason) in [
            ("ascii", "r".repeat(257)),
            ("one multi-byte character", format!("{}\u{00e9}", "r".repeat(256))),
            (
                "many multi-byte characters",
                format!("{}{}", "r".repeat(243), "\u{00e9}".repeat(14)),
            ),
            ("four-byte characters", "\u{1f600}".repeat(300)),
        ] {
            let expected = reason.chars().count();
            let input = crate::ops::types::DeleteMessageInput {
                room_identifier: "arn:aws:ivschat:us-west-2:000000000000:room/abc".to_string(),
                id: "aaaaaaaaaaaa".to_string(),
                reason: Some(reason.clone()),
            };
            let supplied = SuppliedSizes::of(
                &input,
                crate::ops::types::DELETE_MESSAGE_INPUT_SCHEMA,
            );
            // The violation the framework's walk reports for that value: the bound it broke
            // is the modelled one, and the value it carries is the RENDERING of what was
            // sent, which for a value this long the framework abbreviates.
            let violation = Violation {
                path: "reason".to_string(),
                kind: ViolationKind::MaxLength(256),
                value: Some(format!("{}... [{} bytes]", &reason[..16], reason.len())),
                sensitive: false,
            };
            let actual = violation_clause("DeleteMessage", &violation, &supplied);
            assert_eq!(
                actual,
                format!(
                    "DeleteMessage.reason is required to have a maximum length of 256, found \
                     {expected}"
                ),
                "case {case:?}: a {} byte value of {expected} characters, got {actual:?}",
                reason.len()
            );
        }
    }

    /// A member whose value a refusal never echoes still reports the amount it carried.
    #[test]
    fn a_sensitive_member_reports_the_amount_it_carried_without_its_value() {
        let user_id = "u".repeat(300);
        let input = crate::ops::types::CreateChatTokenInput {
            room_identifier: "arn:aws:ivschat:us-west-2:000000000000:room/abc".to_string(),
            user_id: user_id.clone(),
            capabilities: None,
            session_duration_in_minutes: None,
            attributes: None,
        };
        let supplied =
            SuppliedSizes::of(&input, crate::ops::types::CREATE_CHAT_TOKEN_INPUT_SCHEMA);
        // What the framework's walk reports for a `@sensitive` member: the path and the
        // bound, and no value at all.
        let violation = Violation {
            path: "userId".to_string(),
            kind: ViolationKind::MaxLength(128),
            value: None,
            sensitive: true,
        };
        let actual = violation_clause("CreateChatToken", &violation, &supplied);
        assert_eq!(
            actual,
            "CreateChatToken.userId is required to have a maximum length of 128, found 300",
            "got {actual:?}"
        );
        assert!(
            !actual.contains(&user_id),
            "a sensitive member's value is never echoed, got {actual:?}"
        );
    }

    /// A member that failed a constraint the model documents in prose is stated by the
    /// member it was about and what that member failed, in both the sentence and the
    /// `fieldList` entry.
    #[test]
    fn a_documented_constraint_refusal_names_the_request_member() {
        let oversized: std::collections::HashMap<String, String> =
            [("k".to_string(), "v".repeat(MAX_ATTRIBUTES_PAYLOAD_BYTES))]
                .into_iter()
                .collect();
        let refused = check_attributes_payload("attributes", oversized.iter())
            .expect_err("a payload over the documented ceiling is refused");
        assert_eq!(
            refused.message,
            "Request member: attributes failed to satisfy the constraints: attributes payload \
             size exceeded",
            "got {:?}",
            refused.message
        );
        assert_eq!(
            refused.reason, FIELD_VALIDATION_FAILED,
            "got {:?}",
            refused.reason
        );
        assert_eq!(
            refused
                .field_list
                .as_ref()
                .and_then(|fields| fields.first())
                .map(|field| (field.name.as_str(), field.message.as_str())),
            Some(("attributes", "attributes payload size exceeded")),
            "got {:?}",
            refused.field_list
        );
    }

    /// One attributes payload this check is run over, and whether it may be carried.
    struct PayloadCase {
        case: &'static str,
        entries: Vec<(String, String)>,
        accepted: bool,
    }

    /// The bytes a one-entry map adds around a one-character key and its value: `{"k":""}`.
    const ONE_ENTRY_FRAMING: usize = 8;

    /// The ceiling is on the payload as SENT, so a payload exactly on it is carried and one
    /// byte more is refused, however the bytes are spread over entries, keys and values.
    #[test]
    fn the_attributes_ceiling_is_on_the_payload_as_it_is_sent() {
        // Rows differ in how the payload is spread over entries, keys and values, in whether
        // the text is one byte per character or more, and in which side of the ceiling they
        // land on — including both sides of the ceiling itself.
        let rows: Vec<PayloadCase> = vec![
            PayloadCase {
                case: "one entry exactly on the ceiling",
                entries: vec![(
                    "k".to_string(),
                    "v".repeat(MAX_ATTRIBUTES_PAYLOAD_BYTES - ONE_ENTRY_FRAMING),
                )],
                accepted: true,
            },
            PayloadCase {
                case: "one entry one byte past the ceiling",
                entries: vec![(
                    "k".to_string(),
                    "v".repeat(MAX_ATTRIBUTES_PAYLOAD_BYTES - ONE_ENTRY_FRAMING + 1),
                )],
                accepted: false,
            },
            PayloadCase {
                case: "an empty map",
                entries: Vec::new(),
                accepted: true,
            },
            PayloadCase {
                case: "many entries within the ceiling",
                entries: (0..60)
                    .map(|index| (format!("key{index:02}"), "v".repeat(55)))
                    .collect(),
                accepted: true,
            },
            PayloadCase {
                case: "many entries past the ceiling",
                entries: (0..64)
                    .map(|index| (format!("key{index:02}"), "v".repeat(55)))
                    .collect(),
                accepted: false,
            },
            PayloadCase {
                case: "multi-byte text within the ceiling",
                entries: vec![("k".to_string(), "\u{00e9}".repeat(2000))],
                accepted: true,
            },
            PayloadCase {
                case: "multi-byte text past the ceiling in bytes",
                entries: vec![("k".to_string(), "\u{00e9}".repeat(2100))],
                accepted: false,
            },
            PayloadCase {
                case: "the keys alone past the ceiling",
                entries: (0..40)
                    .map(|index| (format!("{index:03}{}", "k".repeat(125)), String::new()))
                    .collect(),
                accepted: false,
            },
        ];
        for PayloadCase {
            case,
            entries,
            accepted,
        } in rows
        {
            let payload: std::collections::HashMap<String, String> =
                entries.into_iter().collect();
            let measured = attributes_payload_bytes(payload.iter());
            assert_eq!(
                check_attributes_payload("attributes", payload.iter()).is_ok(),
                accepted,
                "case {case:?}: a payload of {measured} bytes against a ceiling of \
                 {MAX_ATTRIBUTES_PAYLOAD_BYTES} must be {}",
                if accepted { "carried" } else { "refused" }
            );
        }
    }
}
