// SPDX-License-Identifier: CC0-1.0

//! The length the TEXT of a WRITTEN field value is held to.
//!
//! # The gap
//!
//! Every constraint the model declares on this service's request bodies is measured before
//! a handler runs: the framework's validating walk reads the traits codegen attaches to
//! each member's schema, and the layer ahead of the handlers measures the ones a UNION
//! member carries, which that walk cannot see ([`crate::service::union_member_bounds`]).
//! What neither can measure is a bound the model does not state at all — and the text a
//! field value carries has one: `FieldValueUnion$stringValue` is `@length(max: 4100)`
//! (`smithy_query(query="shape", shape="FieldValueUnion")`), while the service accepts at
//! most [`MAX_FIELD_VALUE_TEXT_CHARS`] characters in the value written against a field. A
//! value between the two passes every modelled check and has to be refused here.
//!
//! # How it is stated
//!
//! As this service's own modelled `ValidationException`, whose message is the REQUIREMENT
//! half of the clause the framework states for a `@length` maximum
//! ([`::service_common::validation_message::requirement`]) rather than a sentence of this
//! module's own: the refusal states the bound that was broken and names neither the member
//! that carried the value nor the value itself.
//!
//! # Where it is applied
//!
//! To the values a request WRITES against a field — a case's own `fields`, and the `fields`
//! of a custom related item ([`super::related_item_content_bounds`]) — before anything is
//! resolved or stored, so a refused write leaves the case exactly as it was. NOT to the
//! value a search COMPARES with: the recorded traffic shows a comparison answered for a term
//! far longer than this bound, so a filter's operand is held to the modelled ceiling and to
//! the tighter bound a containment term carries ([`super::field_filters`]).

use super::*;

use ::service_common::validation_message::requirement;
use ::smithy_server_runtime::ViolationKind;

/// Most characters the text of one WRITTEN field value may carry. Not a bound the model
/// states: it is the service's own limit on what a write may store against a field, and it
/// is well inside the `@length` ceiling the model declares at the union member that text
/// rides in.
pub const MAX_FIELD_VALUE_TEXT_CHARS: usize = 500;

/// The modelled 400 for the first of `values` whose text is longer than the service
/// accepts, or `None` when every one of them is a value the service accepts.
///
/// A value that carries no text — a number, a boolean, the union's own empty member — has
/// no length to measure and is never refused here.
pub fn written_field_value_refusal<'a, I>(values: I) -> Option<ValidationException>
where
    I: IntoIterator<Item = &'a FieldValueUnion>,
{
    values
        .into_iter()
        .filter_map(field_value_text)
        .find(|text| text.chars().count() > MAX_FIELD_VALUE_TEXT_CHARS)
        .map(|_| ValidationException {
            message: requirement(ViolationKind::MaxLength(MAX_FIELD_VALUE_TEXT_CHARS as i64)),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ops::types::EmptyFieldValue;

    /// One string value of `length` characters.
    fn text(length: usize) -> FieldValueUnion {
        FieldValueUnion::stringValue("v".repeat(length))
    }

    /// RULE: the text a written field value carries is held to the bound the service
    /// accepts, measured on the value as the request carried it.
    #[test]
    fn both_sides_of_the_bound_are_measured_on_the_text_that_was_written() {
        let rows: Vec<(&str, Vec<FieldValueUnion>, bool)> = vec![
            (
                "one character under the bound",
                vec![text(MAX_FIELD_VALUE_TEXT_CHARS - 1)],
                true,
            ),
            (
                "exactly at the bound",
                vec![text(MAX_FIELD_VALUE_TEXT_CHARS)],
                true,
            ),
            (
                "one character over the bound",
                vec![text(MAX_FIELD_VALUE_TEXT_CHARS + 1)],
                false,
            ),
            ("far over the bound", vec![text(4_000)], false),
            (
                "the second of two values over the bound",
                vec![text(8), text(MAX_FIELD_VALUE_TEXT_CHARS + 1)],
                false,
            ),
            (
                "a user arn value over the bound",
                vec![FieldValueUnion::userArnValue(
                    "u".repeat(MAX_FIELD_VALUE_TEXT_CHARS + 1),
                )],
                false,
            ),
            (
                "values carrying no text at all",
                vec![
                    FieldValueUnion::doubleValue(42.5),
                    FieldValueUnion::booleanValue(true),
                    FieldValueUnion::emptyValue(EmptyFieldValue {}),
                ],
                true,
            ),
            ("no value at all", Vec::new(), true),
        ];
        for (case, values, admitted) in rows {
            let found = written_field_value_refusal(values.iter());
            assert_eq!(
                found.is_none(),
                admitted,
                "case {case:?}: expected admitted={admitted}, got {:?}",
                found.map(|refusal| refusal.message)
            );
        }
    }

    /// RULE: the refusal states the bound that was broken and nothing of the value.
    #[test]
    fn the_refusal_states_the_bound_and_nothing_of_the_value() {
        let values = [text(MAX_FIELD_VALUE_TEXT_CHARS + 1)];
        let refused = written_field_value_refusal(values.iter())
            .map(|refusal| refusal.message)
            .unwrap_or_default();
        assert_eq!(
            refused,
            format!("Member must have length less than or equal to {MAX_FIELD_VALUE_TEXT_CHARS}"),
            "case \"one character over the bound\": expected the bound to be stated, got \
             {refused:?}"
        );
    }
}
