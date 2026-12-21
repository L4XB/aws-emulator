// SPDX-License-Identifier: CC0-1.0

//! The MAP a clause of this service quotes when a map member's OWN `@length` was broken.
//!
//! # The rule
//!
//! A constraint clause names the value it refused, and the value of a MAP member is the map
//! the request carried — rendered from its entries, `{<key>=<value>, …}`, exactly as the
//! clause about a constraint one of that map's VALUES broke quotes it
//! ([`super::map_value_clauses`]). The validating walk cannot state it: it reaches the map's
//! `@length` on the member before it descends, and renders the built input's own unordered map
//! as a summary of its SIZE (`<n> entries`), which is text no caller ever sent and which a
//! caller cannot read its rejected input back out of.
//!
//! A member the model marks `@sensitive` is the exception, and the reason this module exists
//! rather than the shared restating being called directly: such a value is one this service
//! never reads back into a clause, so a clause about one keeps whatever the walk stored and
//! the map's entries are quoted NOWHERE. That is the same reading the walk applies to a
//! `@sensitive` LEAF and the one [`super::map_value_clauses`] applies to a marked map's
//! grouped clause.
//!
//! # Where the facts come from
//!
//! Nothing here is re-derived. The restating — the guards on which clause is a map's, the
//! reading of the request body, the rendering and the bound on how many paths one refusal
//! parses — is the shared module's
//! (`service_common::submitted_collections::quoting_submitted_maps`), called with the ENTRY
//! ORDER this service already states for a map's grouped clause, so one refusal cannot word
//! one map two ways. WHICH members are undisclosed is read off the operation's own input
//! schema rather than listed here, so the rule holds for every `@sensitive` map of every
//! operation.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_schema::traits::SensitiveTrait;
use ::aws_smithy_schema::{Schema, TraitMap};
use ::aws_smithy_schema_server::constraints::{path, ElementConstraintsTrait};
use ::aws_smithy_schema_server::Violation;

/// `violations` with every clause about a MAP member quoting the map `req` carried, except at
/// a member whose value this service does not disclose ([`undisclosed`]), whose clause is
/// handed back exactly as the validating walk built it.
///
/// `input_schema` is the called operation's own `Operation::INPUT_SCHEMA`, which is where the
/// `@sensitive` mark is read from.
pub(super) fn quoting_submitted_maps(
    violations: Vec<Violation>,
    req: &RtRequest,
    input_schema: &'static Schema,
) -> Vec<Violation> {
    // The undisclosed clauses are held in the positions they occupy, so restating cannot
    // reorder what the walk collected: the envelope's clause order is decided by
    // [`super::path_label_order`] alone.
    let mut held: Vec<Option<Violation>> = Vec::with_capacity(violations.len());
    let mut quotable: Vec<Violation> = Vec::new();
    for violation in violations {
        if undisclosed(input_schema, &violation.path) {
            held.push(Some(violation));
        } else {
            held.push(None);
            quotable.push(violation);
        }
    }
    // The shared restating states one violation per violation, in order, so the quoted ones
    // fill the positions left open for them.
    let mut quoted = ::service_common::submitted_collections::quoting_submitted_maps(
        quotable,
        req,
        ::service_common::submitted_collections::in_submitted_order,
    )
    .into_iter();
    held.into_iter()
        .filter_map(|violation| violation.or_else(|| quoted.next()))
        .collect()
}

/// Whether a clause about `member_path` is one this service states no map in: the model marks
/// the member it names, or a member the path names it UNDER, `@sensitive`.
///
/// Read off `input_schema` by walking the path's segments through the members they name — a
/// segment that names no member (a collection step, or a caller's own map key) ends the walk,
/// since what sits under a marked member was already answered by the member itself.
///
/// At most [`MAX_PATH_STEPS`] segments are walked: a clause's path is not always the model's —
/// a constraint one of a map's VALUES broke is reported at `<map member>.<key>`, and the key
/// is the caller's own text, which may itself carry a `.` — so the steps a path PRESENTS are
/// request-shaped while the ones a member path can really have are the model's. A path past
/// that bound is answered as one naming no marked member, exactly as an unresolvable segment
/// is.
fn undisclosed(input_schema: &'static Schema, member_path: &str) -> bool {
    let mut schema = input_schema;
    for segment in member_path.split('.').take(MAX_PATH_STEPS) {
        let Some(member) = member_named(schema, segment) else {
            return false;
        };
        if marked_sensitive(member) {
            return true;
        }
        schema = member;
    }
    false
}

/// How many STEPS of one member path [`undisclosed`] walks, at most — well above the deepest
/// member path this service's inputs declare, and a constant, so one refusal does a fixed
/// amount of work whatever a request chooses.
const MAX_PATH_STEPS: usize = 8;

/// The member of `schema` a clause names `segment`, or `None` when no member of it is spelled
/// that way — the one spelling of a member path is
/// `aws_smithy_schema_server::constraints::path::member`, which is called rather than
/// restated.
fn member_named(schema: &'static Schema, segment: &str) -> Option<&'static Schema> {
    schema
        .members()
        .iter()
        .copied()
        .find(|member| member.member_name().map(path::member).as_deref() == Some(segment))
}

/// Whether the model marks `member`, or the elements of the collection it targets, as one
/// whose value is not disclosed.
///
/// Both halves, because a collection holds its elements' values: a map whose VALUE shape is
/// marked carries nothing a clause may quote any more than a marked map does, which is the
/// reading the validating walk applies to a collection too.
fn marked_sensitive(member: &'static Schema) -> bool {
    let own = member.traits();
    own.is_some_and(is_sensitive) || element_constraints(member).is_some_and(is_sensitive)
}

/// The element (or map value) shape's own traits, which a collection member carries in an
/// `ElementConstraintsTrait` wrapper.
fn element_constraints(member: &'static Schema) -> Option<&'static TraitMap> {
    let wrapper = member.traits()?.get(&ElementConstraintsTrait::TRAIT_ID)?;
    Some(
        wrapper
            .as_any()
            .downcast_ref::<ElementConstraintsTrait>()?
            .inner(),
    )
}

/// Whether a trait map carries the mark.
fn is_sensitive(traits: &TraitMap) -> bool {
    traits.get(&SensitiveTrait::TRAIT_ID).is_some()
}

#[cfg(test)]
mod tests {
    use super::undisclosed;

    /// RULE: a clause about a member the model marks `@sensitive` states no map; every other
    /// map member's does.
    ///
    /// The rows are every map member this service's input shapes declare
    /// (`smithy_query(query="shape",
    /// shape="DynamicParameterMap,TagMap,ParameterValueMap,ParameterMap")` — only the dynamic
    /// extension parameters' map is marked), plus a leaf member and a member path no member of
    /// the operation is spelled with.
    #[test]
    fn only_a_marked_members_clause_states_no_map() {
        // (case, the operation's input schema, the member path a clause names, undisclosed)
        let rows: Vec<(&str, &'static ::aws_smithy_schema::Schema, &str, bool)> = vec![
            (
                "a deployment's dynamic extension parameters, which the model marks",
                crate::ops::types::START_DEPLOYMENT_INPUT_SCHEMA,
                "dynamicExtensionParameters",
                true,
            ),
            (
                "the tags of the same request, which it does not",
                crate::ops::types::START_DEPLOYMENT_INPUT_SCHEMA,
                "tags",
                false,
            ),
            (
                "an extension association's parameters",
                crate::ops::types::UPDATE_EXTENSION_ASSOCIATION_INPUT_SCHEMA,
                "parameters",
                false,
            ),
            (
                "an application's tags",
                crate::ops::types::CREATE_APPLICATION_INPUT_SCHEMA,
                "tags",
                false,
            ),
            (
                "an extension's declared parameters",
                crate::ops::types::CREATE_EXTENSION_INPUT_SCHEMA,
                "parameters",
                false,
            ),
            (
                "a leaf member of the same request",
                crate::ops::types::CREATE_APPLICATION_INPUT_SCHEMA,
                "name",
                false,
            ),
            (
                "a path naming no member of the operation at all",
                crate::ops::types::CREATE_APPLICATION_INPUT_SCHEMA,
                "nothingDeclaredHere",
                false,
            ),
            (
                "an entry of the marked map, reported under the map's own member",
                crate::ops::types::START_DEPLOYMENT_INPUT_SCHEMA,
                "dynamicExtensionParameters.ext#limit",
                true,
            ),
        ];

        for (case, input_schema, member_path, expected) in &rows {
            let actual = undisclosed(input_schema, member_path);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected undisclosed({member_path:?}) == {expected}, got {actual}"
            );
        }
    }
}
