// SPDX-License-Identifier: CC0-1.0

//! How this service STATES a request the boundary refused for breaking a modelled
//! constraint.
//!
//! The framework hands a refusal over structurally — one
//! [`Violation`](smithy_server_runtime::Violation) per constraint the request broke — and
//! leaves the words to the service. The envelope, the clauses, the member paths and every
//! requirement are the shared renderer's
//! ([`::service_common::validation_message::aws_validation_refusal`]), so nothing about them
//! can drift per crate. Five things about a message are this service's own, each a property
//! of the whole builder rather than of one operation or one member:
//!
//! 1. ORDER. Where one member broke a `@length` bound AND its `@pattern`, WHICH of the two
//!    clauses opens depends on the bound: a value past its CEILING is reported as the wrong
//!    size and then as the wrong shape — the ceiling is a measure of the value the expression
//!    is then read over — while a value under its FLOOR is reported as the wrong shape first
//!    and as too short behind it, there being no value for the expression to be read over
//!    until the floor is met
//!    ([`::service_common::validation_message::in_length_ceiling_first_order`]). The MEMBERS
//!    stay where the validating walk found them.
//! 2. MEMBER NAME. A clause names the offending input as this service PUBLISHES it, which
//!    for the package-name input is not the name the model gives that member
//!    ([`PUBLISHED_MEMBER_NAMES`]).
//! 3. COMPLETENESS. A requirement THIS SERVICE enforces on a member's value — one the model
//!    cannot express, so the validating walk never reported it — is stated as a clause of the
//!    same counted envelope, ahead of that member's modelled clauses: the requirement the
//!    service judges the value against itself opens that member's clauses, and the modelled
//!    ones follow behind it in rule 1's order.
//! 4. VALUE. A clause quotes the value the caller SUBMITTED, whole. The framework's walk
//!    stores a byte-bounded prefix of it followed by a count marker, which is wire text no
//!    AWS service emits, so a refusal worded from those violations alone echoes a value the
//!    caller never sent. That restoration needs the REQUEST, which this seam is not handed,
//!    so it happens where the request still is: every modelled operation of this service is
//!    served behind the shared pre-handler wrapper
//!    ([`::service_common::quoted_refusals::QuotedRefusals`]), which re-reads the request
//!    through the framework's OWN machinery and hands the violations it found back through
//!    this module. Nothing is re-checked and no constraint is enforced twice — the same walk
//!    decides — so that layer can neither refuse a request the framework would accept nor
//!    accept one it would refuse.
//! 5. VALUE SET. A clause refusing a value outside an enumerated type lists that type's
//!    admissible values in the order the set's own hash table is walked, not the order the
//!    model declares them in
//!    ([`::service_common::validation_message::in_hashed_enum_order`]). Derived from the
//!    declared values themselves, so it holds for EVERY enum of this model rather than for a
//!    table of them.
//!
//! [`stated`] is the one place those choices meet, for the pre-handler layer and for a
//! refusal that does not reach it alike, so one refusal cannot be worded two ways.

use smithy_server_runtime::{Refusal, Refused, Violation};

/// The inputs this service names in a refusal by a name of its own, as
/// `(the member the model declares, the name a clause states)`.
///
/// A clause names the input the caller has to fix, and for the package-name input that name
/// is not the member's: the model declares the member `package` (bound to the query parameter
/// `package`) while the service reports the offending input as `packageName`. Keyed by the
/// member path so the rule holds at EVERY operation that takes the input — the package
/// coordinate is an input of a dozen of them — rather than at the ones a recording happens to
/// cover.
const PUBLISHED_MEMBER_NAMES: &[(&str, &str)] = &[("package", "packageName")];

/// The member every operation of this service names a package group by, and the one input it
/// enforces a requirement of its own on
/// ([`crate::state::package_group_pattern_requirement`]).
const PACKAGE_GROUP_MEMBER: &str = "packageGroup";

/// The name a clause states for the input at the member path `path`: the one this service
/// publishes for it ([`PUBLISHED_MEMBER_NAMES`]), else the path the validating walk spelled.
fn published_member_path(path: &str) -> &str {
    PUBLISHED_MEMBER_NAMES
        .iter()
        .find(|(member, _)| *member == path)
        .map_or(path, |(_, published)| *published)
}

/// `violation` with its member named as this service publishes that input
/// ([`published_member_path`]). Everything else — the class, the value, whether the value is
/// withheld — is the walk's own.
fn published(violation: &Violation) -> Violation {
    Violation {
        path: published_member_path(&violation.path).to_string(),
        kind: violation.kind.clone(),
        value: violation.value.clone(),
        sensitive: violation.sensitive,
    }
}

/// The clause for a requirement THIS SERVICE enforces on the value `violation` is about, or
/// `None` when the value breaks none and for a member absent from the request (there is no
/// value to judge).
///
/// The value comes from the violation the walk already reported about that member, so this
/// states a requirement of this service's only where a modelled constraint of the SAME member
/// is also stated; a value the model admits whole is judged by the handler instead, from the
/// same place and in the same words
/// ([`crate::state::package_group_pattern_refusal`]).
fn own_requirement_clause(violation: &Violation) -> Option<String> {
    if violation.path != PACKAGE_GROUP_MEMBER {
        return None;
    }
    let value = violation.value.as_deref()?;
    let requirement = crate::state::package_group_pattern_requirement(value)?;
    Some(crate::state::constraint_clause(
        &violation.path,
        value,
        &requirement,
    ))
}

/// The `400 ValidationException` this service answers the constraint violations `violations`
/// with, or `None` when there is nothing to state.
///
/// The orderings and namings above applied in turn, then the shared renderer, which owns the
/// envelope, the clause, the `@pattern` quoting (the expression WITHOUT the anchors a model
/// wraps it in to demand a whole-value match) and the error code the message travels with.
/// This service's own requirements are then stated into that same envelope, each ahead of its
/// member's first modelled clause.
pub(super) fn stated_refusal(violations: &[Violation]) -> Option<Refused> {
    let stated: Vec<Violation> =
        ::service_common::validation_message::in_length_ceiling_first_order(violations)
            .into_iter()
            .map(published)
            .map(|violation| {
                ::service_common::validation_message::in_hashed_enum_order(&violation)
            })
            .collect();
    let refusal = Refusal::Invalid(stated.clone());
    // The code travels with the message from the shared renderer, so the two are never
    // chosen apart; only the clause list is this service's to extend.
    let mut refused = ::service_common::validation_message::aws_validation_refusal(&refusal)?;

    // The clauses that renderer states, one per violation and in the same order, so a
    // message carrying a requirement of this service's own is the same message plus that
    // clause rather than a second rendering of the rest.
    let modelled = ::service_common::validation_message::stated_clauses(
        &refusal,
        ::service_common::validation::unanchored,
        |_| false,
    );
    let mut clauses: Vec<String> = Vec::with_capacity(modelled.len());
    let mut opened: Vec<&str> = Vec::new();
    for (violation, clause) in stated.iter().zip(modelled.iter()) {
        // A member's own requirement is stated once, ahead of the first clause about it:
        // two modelled clauses of one member are one member's requirements, not two.
        if !opened.contains(&violation.path.as_str()) {
            opened.push(&violation.path);
            if let Some(own) = own_requirement_clause(violation) {
                clauses.push(own);
            }
        }
        clauses.push(clause.clone());
    }
    if clauses.len() > modelled.len() {
        refused.message = ::service_common::validation_message::envelope_over(&clauses)?;
    }
    Some(refused)
}

/// How this service words `refusal`: a constraint refusal through [`stated_refusal`],
/// everything else (an unauthenticated caller) left in the framework's own words.
///
/// This is the whole `Service::override_refusal` body, and it is also what the shared
/// pre-handler wrapper asks — that layer renders through this same seam — so a refusal reads
/// the same whichever of the two answered it.
pub(super) fn stated(refusal: &Refusal) -> Option<Refused> {
    match refusal {
        Refusal::Invalid(violations) => stated_refusal(violations),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    //! The three renderings this module owns, over violations built here rather than over a
    //! request: the wire behaviour of the whole builder is asserted end-to-end in
    //! `tests/all/constraint_message_rules.rs`.

    use super::*;
    use smithy_server_runtime::ViolationKind;

    /// One violation of `path`, of the class `kind`, echoing `value`.
    fn violation(path: &str, kind: ViolationKind, value: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    #[test]
    fn a_members_length_ceiling_is_stated_before_its_pattern_and_its_floor_behind_it() {
        // Whichever order the walk reported the two violations in, the CEILING opens the
        // member's clauses and the FLOOR follows the expression.
        let rows: &[(&str, ViolationKind, &str, bool, &str)] = &[
            (
                "domain",
                ViolationKind::MaxLength(50),
                "Member must have length less than or equal to 50",
                true,
                "the ceiling, reported before the expression",
            ),
            (
                "domain",
                ViolationKind::MinLength(2),
                "Member must have length greater than or equal to 2",
                false,
                "the floor, reported after the expression",
            ),
        ];
        for (member, bound, requirement, bound_opens, case) in rows {
            for walked in [false, true] {
                let pattern = violation(
                    member,
                    ViolationKind::Pattern("^[a-z]+$".to_string()),
                    "D",
                );
                let bound = violation(member, bound.clone(), "D");
                let violations = if walked {
                    vec![pattern, bound]
                } else {
                    vec![bound, pattern]
                };
                let refused =
                    stated_refusal(&violations).expect("two violations are stated");
                let pattern_clause = format!(
                    "Value 'D' at '{member}' failed to satisfy constraint: Member must \
                     satisfy regular expression pattern: [a-z]+"
                );
                let bound_clause = format!(
                    "Value 'D' at '{member}' failed to satisfy constraint: {requirement}"
                );
                let expected = if *bound_opens {
                    format!("2 validation errors detected: {bound_clause}; {pattern_clause}")
                } else {
                    format!("2 validation errors detected: {pattern_clause}; {bound_clause}")
                };
                assert_eq!(
                    refused.message, expected,
                    "case {case:?} (walked pattern first: {walked}): expected \
                     {expected:?}, got {:?}",
                    refused.message
                );
            }
        }
    }

    #[test]
    fn the_package_name_input_is_named_as_the_service_publishes_it() {
        let refused = stated_refusal(&[violation("package", ViolationKind::MaxLength(255), "p")])
            .expect("one violation is stated");
        assert_eq!(
            refused.message,
            "1 validation error detected: Value 'p' at 'packageName' failed to satisfy \
             constraint: Member must have length less than or equal to 255",
            "the package-name input is named 'packageName', got {:?}",
            refused.message
        );
        // Every other member keeps the name the walk spelled.
        let kept = stated_refusal(&[violation("namespace", ViolationKind::MaxLength(255), "n")])
            .expect("one violation is stated");
        assert!(
            kept.message.contains("at 'namespace'"),
            "an unpublished member keeps its own name, got {:?}",
            kept.message
        );
    }

    #[test]
    fn a_requirement_this_service_enforces_is_stated_ahead_of_the_modelled_clause() {
        let refused = stated_refusal(&[violation(
            PACKAGE_GROUP_MEMBER,
            ViolationKind::MinLength(2),
            "/",
        )])
        .expect("one violation is stated");
        assert_eq!(
            refused.message,
            "2 validation errors detected: Value '/' at 'packageGroup' failed to satisfy \
             constraint: Pattern must specify a package format or * to match all package \
             formats.; Value '/' at 'packageGroup' failed to satisfy constraint: Member must \
             have length greater than or equal to 2",
            "the service's own requirement is stated first, got {:?}",
            refused.message
        );

        // A value that satisfies every requirement of this service's own leaves the modelled
        // clause alone, and another member's clause is untouched either way.
        let modelled_only = stated_refusal(&[violation(
            PACKAGE_GROUP_MEMBER,
            ViolationKind::MaxLength(520),
            "/npm/*",
        )])
        .expect("one violation is stated");
        assert_eq!(
            modelled_only.message,
            "1 validation error detected: Value '/npm/*' at 'packageGroup' failed to satisfy \
             constraint: Member must have length less than or equal to 520",
            "a satisfied requirement adds no clause, got {:?}",
            modelled_only.message
        );
    }
}
