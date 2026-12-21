// SPDX-License-Identifier: CC0-1.0

//! How this service words a request the framework refused before any handler ran.
//!
//! The centralized walk enforces the modelled input constraints and hands [`Refusal`] to
//! [`crate::service`] STRUCTURALLY — one `Violation` per offending member, carrying the
//! dotted path it sits at, what it failed and what it held — because no model records the
//! sentence a service says. The one choice this service makes about that sentence is how a
//! `@pattern` requirement is quoted — the expression without the pair of whole-value anchors
//! the model wraps it in, which is the shared wording layer's default; the CHECK is unchanged,
//! it still runs the model's pattern as written, so only the rendering drops the pair.
//!
//! Every SCALAR class states the standard AWS clause IN FULL, the value half included:
//! `Value '<the value the request submitted>' at '<member path>' failed to satisfy constraint:
//! <requirement>`. That is the one form for every scalar requirement of this service's surface
//! — a string outside a `@length` or outside a `@pattern` quotes itself, a NUMBER outside its
//! member's declared `@range` quotes the number the request submitted at either end of the
//! range and for any magnitude or sign, and a member absent from the request states the `null`
//! it was.
//!
//! One class states NO value, and it is the shared layer's own rule rather than this
//! service's: a COLLECTION over its `@length` has no scalar rendering to quote, so its clause
//! names the member path and the bound alone.
//!
//! WHAT SETTLED the range class, recorded here because this one sentence has been flipped
//! between the two forms before: a CAPTURED page-size refusal of `ListDashboards` — the
//! transcript the release gate replays for this clause — agrees with the form above and only
//! with it; read against the value-withholding form it diverges, and against this one it
//! passes. So the account of the service and the hand-written checks beside it now say the
//! same thing, and a reader asked to withhold the value half for this class again should
//! replay that transcript first.
//!
//! The envelope, its error count, the clause, the member paths, the value half and every
//! constraint class's requirement sentence belong to
//! [`service_common::validation_message`] — the shared home for this wording — and to the
//! framework behind it. None of them is spelled here, so this service cannot word a
//! constraint differently from the services that state the same sentence, and there is
//! nothing left for this seam to choose.
//! `tests/all/range_refusal_wording.rs` pins the range clause over the wire, and
//! `tests/all/refused_value_echo.rs` pins it over the whole numeric domain a declared range
//! refuses.

use service_common::validation_message::aws_validation_refusal;
use smithy_server_runtime::{Refusal, Refused};

/// How this service states `refusal`, or `None` to keep the framework's own wording.
///
/// `None` for anything that is not an input-constraint refusal: an authentication refusal is
/// a different failure with its own status and code, and nothing about it is this service's
/// to word. The code travels with the message and stays the modelled `ValidationException`
/// (HTTP 400) a client branches on.
pub(crate) fn refused(refusal: &Refusal) -> Option<Refused> {
    aws_validation_refusal(refusal)
}

#[cfg(test)]
mod tests {
    use smithy_server_runtime::{Violation, ViolationKind};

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

    /// Either end of a declared range is stated with the number the request submitted, the
    /// member it sat at and the bound it broke — whatever the magnitude or sign of what was
    /// submitted and at whatever depth the member sits. The wire-level counterpart, over
    /// real operations and real members, is `tests/all/range_refusal_wording.rs`.
    #[test]
    fn a_range_clause_quotes_the_number_its_member_and_bound() {
        for (path, kind, submitted, requirement) in [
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
                "1 validation error detected: Value '{submitted}' at '{path}' failed to satisfy \
                 constraint: {requirement}"
            );
            assert_eq!(
                stated.message, expected,
                "case {path} {kind:?} of {submitted:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// Every other scalar class states its value the same way: what the request submitted, and
    /// an absent member the `null` it was.
    #[test]
    fn another_class_states_its_value() {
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

    /// A COLLECTION over its `@length` states no value, which is the shared layer's own rule:
    /// the walk's own summary of a list is not anything a caller submitted, and a list has no
    /// scalar rendering to quote.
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
    /// each quoting the value it was handed there.
    #[test]
    fn each_class_states_its_clause_under_one_envelope() {
        let stated = refused(&Refusal::Invalid(vec![
            violation("maxResults", ViolationKind::MaxValue("100".to_owned()), "101"),
            violation("nextToken", ViolationKind::MinLength(1), ""),
        ]))
        .expect("an input-constraint refusal is this service's to state");
        assert_eq!(
            stated.message,
            "2 validation errors detected: Value '101' at 'maxResults' failed to satisfy \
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
