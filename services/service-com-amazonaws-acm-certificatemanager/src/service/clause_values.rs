// SPDX-License-Identifier: CC0-1.0

//! What a constraint clause STATES in place of the value at the position it names.
//!
//! A constraint clause reports the value that broke the constraint as the request carried
//! it — `Value '<the submitted text>' at '<member path>' failed to satisfy constraint:
//! <requirement>`. That quoted text is the only report a caller gets of WHICH of its
//! values was rejected: the code is one and the same for every input-constraint refusal
//! ([`super::VALIDATION_EXCEPTION`]), so a client that echoes the offending value back, or
//! corrects the parameter and resends, has nothing else to read it from. An empty value is
//! quoted as the empty text (`Value '' at …`), which is what distinguishes a member sent
//! empty from one that was never sent at all ([`super::ABSENT_SUBJECT`]). Which member
//! carries the value decides NOTHING here: an identifier, a token, a tag, a value outside
//! an enum's set — each is text the request carried, so each is quoted at the position it
//! arrived at.
//!
//! The one thing that decides otherwise is whether there IS submitted text to state, which
//! is a property of the member's TYPE rather than of its name:
//!
//! * a BLOB has no text rendering at all — the member declares itself one
//!   ([`names_a_blob`]), and the validating walk records its byte count in place of a value
//!   ([`::service_common::validation_message::blob_byte_count`]), which is the size of what
//!   arrived and no part of it — so its clause states the position with NOTHING
//!   standing in for the value ([`super::VALUELESS_SUBJECT`]), which is also the form a
//!   `@sensitive` member's clause takes (the walk withholds that value before this is
//!   asked, so the two reach the same subject for the same reason: no submitted text).
//! * the remaining positions the walk recorded no submitted TEXT for, because what it
//!   keeps there is a bounded rendering of its own: a collection, rendered as its element
//!   count, a document, rendered as the word `<document>`, and a value past the walk's echo
//!   ceiling, kept as a prefix plus the count of what was dropped
//!   (`vendor/smithy-schema-server/src/constraints.rs`). None of those is anything a caller
//!   sent, so none of them may be quoted as one, and a clause about one states the position
//!   alone ([`super::SUBJECT`]).
//!
//! The readings of those renderings are the tree's shared ones — the collection summaries
//! and the blob's byte count
//! ([`::service_common::validation_message::list_item_count`] and its siblings) and the
//! elision marker ([`::service_common::validation::named_byte_count`]) — so what counts as
//! the walk's own rendering here is what counts as one everywhere. A value past that ceiling
//! is the one position where this seam cannot state what the caller sent: `override_refusal`
//! is handed the violations alone, and the whole value is restorable only from the request
//! ([`::service_common::quoted_refusals`] wraps an operation to do it), which no recording of
//! this service's refusals needs today — every member whose text a clause quotes is bounded
//! by its own `@length` maximum far below that ceiling.

/// How the validating walk renders a document member it length-checked: the word, not the
/// document.
const DOCUMENT_RENDERING: &str = "<document>";

/// What a clause states where the request DID carry a value at the position it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StatedValue {
    /// The text the request carried, quoted in front of the position
    /// ([`super::quoted_subject`]).
    Submitted,
    /// Nothing at all: the position, with no token standing in for the value
    /// ([`super::valueless_subject`]) — a blob member, which has no text rendering.
    Valueless,
    /// The position alone ([`super::withheld_subject`]) — the walk kept a bounded
    /// rendering of its own here rather than the caller's bytes.
    PositionOnly,
}

/// What a clause about a position the request carried `stored` at states there — `stored`
/// being the text the validating walk recorded for that position.
pub(super) fn stated_value(path: &str, stored: &str) -> StatedValue {
    // A blob: it has no text rendering, so neither the walk's `<n> bytes` nor anything
    // else stands in for what arrived. The member's own declaration says so wherever it
    // can be resolved, and the walk's rendering says so for the rest.
    if names_a_blob(path)
        || ::service_common::validation_message::blob_byte_count(stored).is_some()
    {
        return StatedValue::Valueless;
    }
    if is_submitted_text(stored) {
        StatedValue::Submitted
    } else {
        StatedValue::PositionOnly
    }
}

/// Whether the member at `path` targets a BLOB, read off the model-derived input schemas
/// codegen produced ([`super::input_schemas`]) — the same source the element constraint
/// set is read from, and the only runtime source for what a member declares.
///
/// Resolved by member NAME across every operation input, because `override_refusal` is
/// handed the violations and not the operation they came from: a violation carries the
/// member path and the constraint that was broken, not the shape that declared it. A name
/// one input declares as a blob and another as something else is declined, so no clause
/// can withhold a value the member being called does carry.
///
/// Only a TOP-LEVEL member resolves: a member schema carries its own traits and not the
/// members of the shape it targets, so a blob nested inside a structure is not reachable
/// here and is read off the walk's own rendering of it instead
/// ([`::service_common::validation_message::blob_byte_count`]).
fn names_a_blob(path: &str) -> bool {
    if path.contains('.') {
        return false;
    }
    let mut blob = false;
    for input in super::input_schemas() {
        for member in input.members() {
            if member
                .member_name()
                .is_some_and(|declared| super::lower_camel(declared) == path)
            {
                if matches!(member.shape_type(), ::aws_smithy_schema::ShapeType::Blob) {
                    blob = true;
                } else {
                    return false;
                }
            }
        }
    }
    blob
}

/// Whether `stored` is TEXT THE CALLER SENT, rather than one of the bounded renderings the
/// validating walk keeps in place of a value it has none for (see the module docs).
fn is_submitted_text(stored: &str) -> bool {
    ::service_common::validation_message::list_item_count(stored).is_none()
        && ::service_common::validation_message::map_entry_count(stored).is_none()
        && ::service_common::validation_message::blob_byte_count(stored).is_none()
        && stored != DOCUMENT_RENDERING
        // The walk's ELISION of a longer value: a prefix plus the marker naming what was
        // dropped, read through the tree's one reading of that marker — which is also what
        // keeps a caller's own string that merely ends that way from being read as one.
        && ::service_common::validation::named_byte_count(stored).is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a clause quotes the text the request carried at the position it names,
    /// whichever member that is, and states no value where the walk kept a rendering of
    /// its own there — nothing for a blob, the position alone for the rest.
    ///
    /// The rows span the member classes that used to be withheld by NAME (an ARN member, a
    /// token member, a tag key list, a tag value inside a list element, a qualified tag
    /// member) and by constraint kind (a value outside an enum's set), the walk's own
    /// renderings (a list, a map, a blob, a document, an elision), the blob members this
    /// service declares (the `@sensitive` one and the two that are not) and the plain
    /// positions (a top-level string, a string under a union member, a number, a member of
    /// a list element, the empty string, and a string that merely ENDS like one of the
    /// walk's renderings).
    #[test]
    fn a_clause_quotes_the_submitted_text_unless_the_walk_kept_none() {
        let cases: Vec<(&str, &str, &str, StatedValue)> = vec![
            ("a top-level string member", "domainName", "nope_1", StatedValue::Submitted),
            (
                "a string under a union member",
                "prevalidationOptions.dnsPrevalidation.hostedZoneId",
                "",
                StatedValue::Submitted,
            ),
            ("a number", "maxItems", "0", StatedValue::Submitted),
            (
                "a string member of a list element",
                "domainValidationOptions.1.member.domainName",
                "nope_2",
                StatedValue::Submitted,
            ),
            ("a resource identifier", "resourceArn", "not-an-arn", StatedValue::Submitted),
            (
                "an identifier reached through a structure",
                "options.certificateAuthorityArn",
                "arn:aws:acm:x",
                StatedValue::Submitted,
            ),
            (
                "a request token member",
                "idempotencyToken",
                "has-dashes",
                StatedValue::Submitted,
            ),
            ("a tag key", "tags.1.member.key", "{nope}", StatedValue::Submitted),
            ("a tag value", "tags.1.member.value", "x", StatedValue::Submitted),
            (
                "a value outside an enum's set",
                "certificateType",
                "NOT_A_TYPE",
                StatedValue::Submitted,
            ),
            // A caller's own string that reads like one of the walk's summaries but states
            // a count no longer than itself is still the caller's text.
            (
                "a string that merely ends like a byte count",
                "domainName",
                "5 bytes",
                StatedValue::Submitted,
            ),
            (
                "a string that merely ends like an elision",
                "domainName",
                "a-very-long-prefix-here... [3 bytes]",
                StatedValue::Submitted,
            ),
            // The three blob members this service declares, by name: the two that are not
            // `@sensitive` read exactly like the one that is.
            ("a non-sensitive blob member", "certificateChain", "2097153 bytes", StatedValue::Valueless),
            ("the other non-sensitive blob member", "certificate", "32769 bytes", StatedValue::Valueless),
            ("the @sensitive blob member", "privateKey", "8193 bytes", StatedValue::Valueless),
            // An EMPTY blob, whose rendering states a count no longer than itself: the
            // member's own declaration is what says it is a blob.
            ("an empty blob member", "certificate", "0 bytes", StatedValue::Valueless),
            // A blob this service does not declare at a resolvable position, read off the
            // walk's rendering alone.
            (
                "a blob reached through a structure",
                "material.body",
                "4096 bytes",
                StatedValue::Valueless,
            ),
            ("a list, rendered as its element count", "tagKeys", "51 items", StatedValue::PositionOnly),
            (
                "a map, rendered as its entry count",
                "expiryEvents",
                "7 entries",
                StatedValue::PositionOnly,
            ),
            ("a document, rendered as a word", "policy", "<document>", StatedValue::PositionOnly),
            (
                "a value past the walk's echo ceiling",
                "domainName",
                "aaaa... [1012 bytes]",
                StatedValue::PositionOnly,
            ),
        ];

        for (what, path, stored, expected) in cases {
            let actual = stated_value(path, stored);
            assert_eq!(
                actual, expected,
                "case {what:?} ({path} = {stored:?}): expected stated_value == {expected:?}, \
                 got {actual:?}"
            );
        }
    }
}
