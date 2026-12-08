// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a value outside the PATTERN its model states for the member
//! that carried it.
//!
//! # The rule this module implements
//!
//! Amazon Managed Grafana words a pattern violation from the member's OWN constraint: the
//! sentence names the member and the pattern, and does not echo the rejected value back
//! ([`pattern_sentence`]). That wording belongs to the SERVICE rather than to one layer of
//! it, so both places a pattern decides an answer state the same sentence: the door that
//! reads a value out of the request URI (`crate::service::body_door`) states it alone, and
//! a handler enforcing a form the model states in a member's DOCUMENTATION rather than as
//! a `@pattern` trait — where the request walk has no constraint to check and so admits
//! every value within the member's length — raises it as the modelled `ValidationException`
//! ([`value_outside_pattern`]).
//!
//! Nothing here reads the clock, the request or the store: a pattern refusal is decided by
//! the value's member and the pattern alone.

use crate::ops::types::{ValidationException, ValidationExceptionField};

/// The sentence this service states for a value outside the pattern its member is
/// constrained to: `The <member> should satisfy the pattern <pattern>.`
///
/// `member` is the member as the request names it, which for an element of a list is the
/// nested path the request walk spells — each element contributing a
/// `<1-based index>.member` segment — so a refusal names WHICH element carried the value.
/// The rejected value is no part of the sentence.
pub fn pattern_sentence(member: &str, pattern: &str) -> String {
    format!("The {member} should satisfy the pattern {pattern}.")
}

/// The modelled `ValidationException` (HTTP 400) for a value of `member` outside
/// `pattern`.
///
/// `reason` is `FIELD_VALIDATION_FAILED`, the `ValidationExceptionReason` value this
/// service states for a member whose value it could not honour, as every other refusal of
/// a member value does, and the field list names the member at fault so a caller can find
/// it without reading the sentence. Neither carries the rejected value.
pub fn value_outside_pattern(member: &str, pattern: &str) -> ValidationException {
    ValidationException {
        message: pattern_sentence(member, pattern),
        reason: "FIELD_VALIDATION_FAILED".to_string(),
        field_list: Some(vec![ValidationExceptionField {
            name: member.to_string(),
            message: format!("must satisfy the pattern {pattern}"),
        }]),
    }
}
