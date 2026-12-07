// SPDX-License-Identifier: CC0-1.0

//! How this service words a request the framework refused before any handler ran.
//!
//! The centralized walk enforces the modelled input constraints and hands [`Refusal`] to
//! [`crate::service`] STRUCTURALLY — one `Violation` per offending member, carrying the
//! dotted path it sits at, what it failed and what it held — because no model records the
//! sentence a service says. One choice this service makes about that sentence is how a
//! `@pattern` requirement is quoted: the expression without the pair of whole-value anchors
//! the model wraps it in, which is the shared wording layer's default. The CHECK is
//! unchanged — it still runs the model's pattern as written — so only the rendering drops
//! the pair. The other choice is which constraint class states a value at all.
//!
//! A STRING constraint class states the standard AWS clause IN FULL, the value half
//! included: `Value '<the value the request submitted>' at '<member path>' failed to satisfy
//! constraint: <requirement>` — a value outside a `@length` or outside a `@pattern` quotes
//! itself — and a member absent from the request states the `null` it was.
//!
//! A NUMBER outside a declared `@range` does NOT: its clause names the member path and the
//! bound that member's values have to respect and nothing else — `Value at '<member path>'
//! failed to satisfy constraint: Member must have value {less,greater} than or equal to
//! <bound>` — so the number the request wrote there is not echoed back. That is this module's
//! choice about the value half, and it is the CONSTRAINT CLASS's: it holds
//! at either end of a range, for any magnitude or sign of the number refused, and for every
//! `@range` member of this service's surface at whatever depth it sits.
//!
//! One further class states no value, and for its own reason: a COLLECTION over its
//! `@length`. A list or a map has no scalar rendering to quote, so its clause names the
//! member and the bound alone. That is the shared layer's own rule and nothing here asks for
//! it, which keeps the two kinds distinct.
//!
//! The envelope, its error count, the clause, the member paths, the value half and every
//! constraint class's requirement sentence belong to
//! [`service_common::validation_message`] — the shared home for this wording — and to the
//! framework behind it. None of them is spelled here, so this service cannot word a
//! constraint differently from the services that state the same sentence.
//! `tests/all/range_refusal_wording.rs` pins the range clause over the wire, and
//! `tests/all/refused_value_echo.rs` pins it over the whole numeric domain a declared range
//! refuses.

use service_common::validation_message::aws_validation_refusal_withholding_violations;
use smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// How this service states `refusal`, or `None` to keep the framework's own wording.
///
/// `None` for anything that is not an input-constraint refusal: an authentication refusal is
/// a different failure with its own status and code, and nothing about it is this service's
/// to word. The code travels with the message and stays the modelled `ValidationException`
/// (HTTP 400) a client branches on.
pub(crate) fn refused(refusal: &Refusal) -> Option<Refused> {
    aws_validation_refusal_withholding_violations(refusal, states_no_value)
}

/// Whether the clause for `violation` states no value: a NUMBER outside its member's declared
/// `@range`, and nothing else.
///
/// The requirement such a clause reports is the bound the member's values have to respect, so
/// the number that broke it is not part of the sentence. Every other scalar class keeps the
/// value it was handed, and a COLLECTION over its `@length` drops its own value half for the
/// shared layer's own reason (it has no scalar rendering to quote) rather than through here.
fn states_no_value(violation: &Violation) -> bool {
    matches!(
        violation.kind,
        ViolationKind::MinValue(_) | ViolationKind::MaxValue(_)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation of `kind` at `path`, for the value a request sent.
    fn violation(path: &str, kind: ViolationKind, value: &str) -> Violation {
        Violation {
            path: path.to_owned(),
            kind,
            value: Some(value.to_owned()),
            sensitive: false,
        }
    }

    /// Either end of a declared range is stated with the member it sat at and the bound it
    /// broke, and with NO value position: the number the request submitted is not echoed,
    /// whatever its magnitude or sign and at whatever depth the member sits. The wire-level
    /// counterpart, over real operations and real members, is
    /// `tests/all/range_refusal_wording.rs`.
    #[test]
    fn a_range_clause_states_the_bound_and_no_value() {
        for (path, kind, submitted, expected) in [
            (
                "maxResults",
                ViolationKind::MaxValue("100".to_owned()),
                "101",
                "Member must have value less than or equal to 100",
            ),
            (
                "maxResults",
                ViolationKind::MinValue("1".to_owned()),
                "0",
                "Member must have value greater than or equal to 1",
            ),
            (
                "widgets.1.member.width",
                ViolationKind::MaxValue("6".to_owned()),
                "7",
                "Member must have value less than or equal to 6",
            ),
            (
                "widgets.1.member.height",
                ViolationKind::MinValue("4".to_owned()),
                "-7",
                "Member must have value greater than or equal to 4",
            ),
            (
                "maxResults",
                ViolationKind::MaxValue("100".to_owned()),
                "2147483647",
                "Member must have value less than or equal to 100",
            ),
        ] {
            let stated = refused(&Refusal::Invalid(vec![violation(
                path,
                kind.clone(),
                submitted,
            )]))
            .expect("an input-constraint refusal is this service's to state");
            let expected = format!(
                "1 validation error detected: Value at '{path}' failed to satisfy \
                 constraint: {expected}"
            );
            assert_eq!(
                stated.message, expected,
                "case {path} {kind:?} of {submitted:?}: expected {expected:?}, got {:?}",
                stated.message
            );
            assert!(
                !stated.message.contains(submitted),
                "case {path} {kind:?} of {submitted:?}: the clause must not echo the number, \
                 got {:?}",
                stated.message
            );
        }
    }

    /// Every other scalar class states its value: a string what it submitted, an absent
    /// member the `null` it was. The value position belongs to those classes and is dropped
    /// for the range class alone.
    #[test]
    fn another_class_states_its_value_too() {
        for (kind, expected) in [
            (
                ViolationKind::MinLength(20),
                "Value '101' at 'arn' failed to satisfy constraint: Member must have length \
                 greater than or equal to 20",
            ),
            (
                ViolationKind::MaxLength(50),
                "Value '101' at 'arn' failed to satisfy constraint: Member must have length \
                 less than or equal to 50",
            ),
            (
                ViolationKind::Pattern("^[0-9a-f]{32}$".to_owned()),
                "Value '101' at 'arn' failed to satisfy constraint: Member must satisfy \
                 regular expression pattern: [0-9a-f]{32}",
            ),
        ] {
            let stated = refused(&Refusal::Invalid(vec![violation("arn", kind.clone(), "101")]))
                .expect("an input-constraint refusal is this service's to state");
            let expected = format!("1 validation error detected: {expected}");
            assert_eq!(
                stated.message, expected,
                "case {kind:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }

        let absent = Violation {
            path: "name".to_owned(),
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        };
        let stated = refused(&Refusal::Invalid(vec![absent]))
            .expect("an absent required member is a constraint refusal");
        assert_eq!(
            stated.message,
            "1 validation error detected: Value null at 'name' failed to satisfy constraint: \
             Member must not be null",
            "an absent member states the null it was, got {:?}",
            stated.message
        );
    }

    /// A COLLECTION over its `@length` is the one class that states no value: the walk's own
    /// summary of a list is not anything a caller submitted, and a list has no scalar
    /// rendering to quote.
    #[test]
    fn a_collection_length_clause_states_no_value() {
        let stated = refused(&Refusal::Invalid(vec![violation(
            "widgets",
            ViolationKind::MaxLength(20),
            "21 items",
        )]))
        .expect("an input-constraint refusal is this service's to state");
        assert_eq!(
            stated.message,
            "1 validation error detected: Value at 'widgets' failed to satisfy constraint: \
             Member must have length less than or equal to 20",
            "a collection states the member and the bound alone, got {:?}",
            stated.message
        );
    }

    /// One request breaking a range AND another class states each clause under one envelope,
    /// the range naming its bound alone and the other class quoting the value it was handed.
    #[test]
    fn each_class_states_its_clause_under_one_envelope() {
        let stated = refused(&Refusal::Invalid(vec![
            violation("maxResults", ViolationKind::MaxValue("100".to_owned()), "101"),
            violation("nextToken", ViolationKind::MinLength(1), ""),
        ]))
        .expect("an input-constraint refusal is this service's to state");
        assert_eq!(
            stated.message,
            "2 validation errors detected: Value at 'maxResults' failed to satisfy \
             constraint: Member must have value less than or equal to 100; Value '' at \
             'nextToken' failed to satisfy constraint: Member must have length greater than \
             or equal to 1",
            "each class states its own clause, got {:?}",
            stated.message
        );
    }

    /// An authentication refusal is not this service's to word, and the code a constraint
    /// refusal travels with stays the modelled one.
    #[test]
    fn only_an_input_constraint_refusal_is_reworded() {
        assert_eq!(
            refused(&Refusal::Unauthenticated),
            None,
            "an authentication refusal is not this service's to word"
        );
        let chosen = refused(&Refusal::Invalid(vec![violation(
            "maxResults",
            ViolationKind::MaxValue("100".to_owned()),
            "101",
        )]))
        .expect("an input-constraint refusal is reworded");
        assert_eq!(
            chosen.code, "ValidationException",
            "the code stays the modelled one, got {:?}",
            chosen.code
        );
    }
}
