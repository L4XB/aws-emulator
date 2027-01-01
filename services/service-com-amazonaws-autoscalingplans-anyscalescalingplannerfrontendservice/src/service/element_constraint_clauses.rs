// SPDX-License-Identifier: CC0-1.0

//! Where this front door states a constraint one ELEMENT of a list broke, and what that
//! clause says.
//!
//! The framework's validating walk checks a list's element shape on each element and reports
//! the violation AT that element — `<list>.<1-based position>.member` — naming the one
//! requirement that failed. This service's recorded refusals state such a violation at the
//! LIST the element belongs to: the member path carries no position and no collection step,
//! the value is the whole collection the request carried rendered in brackets, and the
//! requirement is EVERY constraint the element shape declares, nested inside
//! `Member must satisfy constraint: [ … ]`. So one offending element and two are one
//! validation error about one member, and a caller reading the path is pointed at the member
//! it sent. A violation on the collection ITSELF, and one on a member inside a structure
//! element — the enum-typed members of a scaling instruction, which keep their indexed path —
//! is untouched.
//!
//! Nothing of the sentence is spelled here. The grouping, the element sets, each clause and
//! the envelope come from the shared home for boundary-refusal wording
//! ([`::service_common::validation_message`]); the collection a grouped clause quotes is read
//! off the request by the wrapper that holds it
//! ([`::service_common::quoted_refusals::QuotedRefusals`], through
//! [`super::submitted_values`]), because no violation carries it and the framework's wording
//! seam is handed the violations alone. This module answers only what is this service's own:
//! WHICH constraint set a collection of this model declares ([`stated_element_set`]), the
//! order an enumerated type's admissible values are listed in wherever one appears
//! ([`super::enum_value_sets`], applied to a grouped clause's nested set as well, because that
//! order belongs to the enumerated TYPE and not to a member, an operation or a depth), and the
//! rendering of a `@pattern` — the expression the model declares WITHOUT the anchors it wraps
//! it in, which is how this service's refusals quote one.

use ::aws_smithy_schema::Schema;
use ::service_common::validation::{rendered_list, unanchored};
use ::service_common::validation_message::{
    aws_validation_refusal_over_elements_stating_quoting_withholding_violations,
    collection_clause, element_constraint_set, element_set_requirement, envelope_over,
};
use ::smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// Every operation input shape of this service, which the element constraint sets of its
/// TOP-LEVEL collection members are read off: codegen attaches a collection member's element
/// constraints to that member's own schema, and a refusal carries only the constraints that
/// FAILED, so a set read off the violations would be missing the ones the value satisfied.
///
/// Every input, rather than the one whose refusals a recording covers, because the rule is the
/// service's and not one operation's: a member path no shape here declares a collection of
/// constrained scalars at keeps the framework's own clause.
const INPUT_SCHEMAS: &[&Schema] = &[
    crate::ops::types::CREATE_SCALING_PLAN_INPUT_SCHEMA,
    crate::ops::types::DELETE_SCALING_PLAN_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_SCALING_PLAN_RESOURCES_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_SCALING_PLANS_INPUT_SCHEMA,
    crate::ops::types::GET_SCALING_PLAN_RESOURCE_FORECAST_DATA_INPUT_SCHEMA,
    crate::ops::types::UPDATE_SCALING_PLAN_INPUT_SCHEMA,
];

/// `refusal` as this front door states it, asking `quoted_collection` for the collection a
/// grouped clause quotes — or `None` for anything that is not a constraint refusal (an
/// unauthenticated caller keeps the framework's own code and wording) and for one with no
/// clause to state.
pub(super) fn as_stated(
    refusal: &Refusal,
    quoted_collection: &dyn Fn(&str) -> Option<String>,
) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    // The one expression this model declares is one the boundary walk cannot apply, so the
    // clause a value outside it earns is added here, beside the clauses that walk did write
    // and ahead of the bounds it wrote them for (`super::unapplied_name_pattern`).
    let violations = super::unapplied_name_pattern::also_stating_the_unapplied_pattern(violations);
    // The one thing restated on a clause that is NOT grouped, applied before the grouping so
    // the two cannot disagree: the order an enumerated type's values are listed in.
    let listed: Vec<Violation> = violations
        .iter()
        .map(super::enum_value_sets::listing_the_value_set)
        .collect();
    aws_validation_refusal_over_elements_stating_quoting_withholding_violations(
        &Refusal::Invalid(listed),
        INPUT_SCHEMAS,
        unanchored,
        quoted_collection,
        // No member's value is withheld beyond the ones the validating walk itself withholds,
        // whose clause the framework already states without a value.
        |_| false,
        stated_element_set,
    )
}

/// The refusal an ENTRY of the collection member `collection` earns for a constraint this
/// service applies in a handler rather than at the boundary — the same sentence [`as_stated`]
/// states for an entry the boundary walk judged: the whole collection quoted at the collection
/// member, with the element shape's declared set nested in it.
///
/// `elements` is the collection the request carried, in position order, and `broken` the
/// constraint the offending entry failed — stated alone, in the framework's own words, only
/// where no operation input declares an element set for `collection`, which is the fail-safe
/// direction.
///
/// `pub` because the only `@pattern` of this model is one the boundary walk cannot apply (its
/// character-class intersection is not an expression the walk's engine compiles), so the
/// operation carrying a LIST of that shape applies it itself and has to state the one sentence
/// rather than a second spelling of it.
#[must_use]
pub fn collection_refusal(collection: &str, elements: &[&str], broken: ViolationKind) -> String {
    let requirement = stated_element_set(collection)
        .unwrap_or_else(|| super::enum_value_sets::stated_requirement(broken));
    let clause = collection_clause(collection, Some(&rendered_list(elements)), &requirement);
    // One clause always envelopes; keeping the clause itself is the fail-safe direction.
    envelope_over(::std::slice::from_ref(&clause)).unwrap_or(clause)
}

/// The requirement a grouped clause nests for the collection member `collection`: every
/// constraint its ELEMENT shape declares, in the order AWS's element-constraint clauses state
/// them, with any enumerated value set listed in the order this front door lists one.
///
/// `None` for a member no shape of this model declares a collection of constrained scalars at,
/// which keeps the framework's own clause — the fail-safe direction.
fn stated_element_set(collection: &str) -> Option<String> {
    let requirements: Vec<String> = element_constraint_set(INPUT_SCHEMAS, collection)?
        .into_iter()
        .map(|kind| match kind {
            // The CHECK uses the model's expression as written; only the quoting is this
            // service's, which drops the anchors the model wraps the whole value in.
            ViolationKind::Pattern(expression) => super::enum_value_sets::stated_requirement(
                ViolationKind::Pattern(unanchored(&expression)),
            ),
            other => super::enum_value_sets::stated_requirement(other),
        })
        .collect();
    Some(element_set_requirement(&requirements))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The clause the element set of `ScalingPlanNames` is stated with: the member's own
    /// modelled constraints — `@length` 1..128 and the `@pattern`
    /// (`smithy_query(query="shape",shape="ScalingPlanNames")`) — in the order AWS's
    /// element-constraint clauses state them, the ceiling before the floor before the
    /// expression.
    const PLAN_NAME_ELEMENT_SET: &str =
        "Member must satisfy constraint: [Member must have length less than or equal to 128, \
         Member must have length greater than or equal to 1, Member must satisfy regular \
         expression pattern: [\\p{Print}&&[^|:/]]+]";

    /// The member path the list of plan names is reported at.
    fn collection() -> String {
        crate::state::scaling_plan_names_path()
    }

    /// The violation the framework's walk hands over for an entry at `path` whose length broke
    /// the element shape's `@length` maximum.
    fn too_long(path: &str, value: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::MaxLength(128),
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    /// RULE: a constraint broken by a scalar ELEMENT of a list is stated at the LIST, quoting
    /// the whole collection the request carried and nesting every requirement the element
    /// shape declares — however many elements broke it and whichever position they sit at.
    ///
    /// The rows span what the rule generalises over: which POSITION of the list broke the
    /// constraint, HOW MANY entries the collection holds, and how many of them are at fault.
    #[test]
    fn an_element_constraint_is_stated_at_its_own_collection() {
        let member = collection();
        let rows: Vec<(&str, Vec<Violation>, Vec<&str>, &str)> = vec![
            (
                "the only entry of a one-entry list",
                vec![too_long(&format!("{member}.1.member"), "over")],
                vec!["over"],
                "[over]",
            ),
            (
                "the first entry of a three-entry list",
                vec![too_long(&format!("{member}.1.member"), "over")],
                vec!["over", "kept", "also kept"],
                "[over, kept, also kept]",
            ),
            (
                "a later entry of that list",
                vec![too_long(&format!("{member}.3.member"), "over")],
                vec!["kept", "also kept", "over"],
                "[kept, also kept, over]",
            ),
            (
                "two offending entries of one list",
                vec![
                    too_long(&format!("{member}.1.member"), "first"),
                    too_long(&format!("{member}.2.member"), "second"),
                ],
                vec!["first", "second"],
                "[first, second]",
            ),
        ];

        for (case, violations, elements, quoted) in rows {
            let expected = format!(
                "1 validation error detected: Value '{quoted}' at '{member}' failed to satisfy \
                 constraint: {PLAN_NAME_ELEMENT_SET}"
            );
            let stated = as_stated(&Refusal::Invalid(violations), &|named| {
                (named == member).then(|| quoted.to_string())
            })
            .unwrap_or_else(|| panic!("case {case:?}: a constraint refusal must be stated"));
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
            // The same sentence for the same collection, stated by a handler applying the
            // element shape's own expression rather than by the boundary walk.
            let handler_stated =
                collection_refusal(&member, &elements, ViolationKind::MaxLength(128));
            assert_eq!(
                handler_stated, expected,
                "case {case:?}: a handler states the one sentence, got {handler_stated:?}"
            );
        }
    }

    /// RULE: a violation that is not a scalar element's keeps the framework's own clause, and
    /// a refusal that is not a constraint refusal keeps the framework's own answer.
    #[test]
    fn only_a_collection_element_is_restated() {
        let reported = too_long("scalingPlanName", "a-name");
        let stated = as_stated(&Refusal::Invalid(vec![reported.clone()]), &|_| None)
            .expect("a constraint refusal must be stated");
        assert_eq!(
            stated.message,
            format!("1 validation error detected: {}", reported.message()),
            "a top-level member keeps the framework's clause, got {:?}",
            stated.message
        );
        assert!(
            as_stated(&Refusal::Unauthenticated, &|_| None).is_none(),
            "an unauthenticated caller keeps the framework's own refusal"
        );
    }

    /// RULE: a member no input shape declares a collection of constrained scalars at states
    /// the one constraint known to have failed, so a clause is never invented for a set this
    /// model does not declare.
    #[test]
    fn an_undeclared_collection_states_the_broken_constraint_alone() {
        let stated = collection_refusal(
            "noSuchMember",
            &["a", "b"],
            ViolationKind::MaxLength(8),
        );
        assert_eq!(
            stated,
            "1 validation error detected: Value '[a, b]' at 'noSuchMember' failed to satisfy \
             constraint: Member must have length less than or equal to 8",
            "an undeclared collection states the broken constraint alone, got {stated:?}"
        );
    }
}
