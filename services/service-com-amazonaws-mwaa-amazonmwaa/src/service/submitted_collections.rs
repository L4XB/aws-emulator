// SPDX-License-Identifier: CC0-1.0

//! What THIS service states about a constraint clause concerning a COLLECTION member or a
//! map's KEYS, and which of its operations are served through the layer that states it.
//!
//! # The rule
//!
//! A value outside a constraint the model declares is refused before any handler runs, over
//! one clause per violation naming the rejected VALUE, the member path it sat at and the
//! requirement it failed. The value is the only place the request's own input is reported
//! back, so a client comparing it against what it sent — or surfacing "which value was
//! rejected" to its own caller — has to see its own input.
//!
//! Two classes of that clause cannot be stated from the violations alone:
//!
//! * a `@length` on a COLLECTION is checked ON THE MEMBER, before the walk descends into the
//!   elements, so the only rendering the framework has for the rejected value is a SUMMARY of
//!   its size — `<n> items` — which is not a value any caller sent. AWS states the collection
//!   itself there: `Value '[<element>, <element>, …]' at '<member path>' failed to satisfy
//!   constraint: Member must have length greater than or equal to <min>`, an empty list as
//!   `[]`;
//! * a map's KEY is the one constrained leaf no walk ahead of a handler reports at all — that
//!   walk reads a key as a path SEGMENT rather than as a value — so neither the key shape's
//!   `@length` nor its `@pattern` reaches a request. AWS refuses a key outside that set at the
//!   MAP MEMBER, naming the whole set a key has to satisfy and quoting no value: `Value at
//!   '<member path>' failed to satisfy constraint: Map keys must satisfy constraint: [ … ]`.
//!
//! # Why a per-operation layer
//!
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is handed
//! the violations alone and never the request they were found in, so neither the submitted
//! collection nor the submitted map can be recovered there. The wrapper is where it can: a
//! per-operation layer, which has the request and can re-read it.
//!
//! Nothing is re-implemented and no check is repeated in other words: the rule, the wrapper,
//! the collecting walk (which runs the protocol's own deserializer and the framework's own
//! `constraints::validate` and owns every bound on what one clause may quote), the key check,
//! each clause's own sentence and the envelope over them are the tree's shared ones
//! ([`::service_common::submitted_collections`]). This file supplies only the facts that are
//! this service's own — the error code its constraint refusals carry, the expression it
//! advertises for a `@pattern` ([`super::advertised_pattern`]), the key sets its model
//! declares, and which of its operations are served through the pass. A refusal with no such
//! clause is left to the framework's own channel untouched, so a request this layer changes
//! nothing about is answered exactly as before — including this service's own wording of a
//! `@pattern` requirement and of an enum's value set ([`super::constraint_clause`]).
//!
//! # Which operations are served through it
//!
//! Every operation of this model whose input declares a BOUNDED COLLECTION or a map this
//! service holds the keys of, since those are the only requests whose refusals can carry such
//! a clause. The remaining operations — the two token operations, the three lookups and the
//! internal metrics publisher — resolve through the generated routing table and read their
//! body once.

use std::sync::Arc;

use ::service_common::submitted_collections::{StatedClause, StatedClauseTable};
use ::smithy_server_runtime::OperationRoutingTable;

/// What this service states about such a clause: the modeled `ValidationException` code every
/// refused request carries ([`super::VALIDATION_EXCEPTION`]), the key sets its maps are held
/// to ([`crate::state::map_key_constraints`]) — stated with the map quoted NOWHERE, which is
/// the form this service's refusals show and the only form a map of structures can be stated
/// in — the expression it advertises for the `@pattern` in such a set, and the two wordings
/// that keep a clause this layer restates reading exactly like the clause the SAME service
/// words where it restates nothing ([`super::stated_refusals`]): its own sentence per
/// violation, and its own choice of refusal, so a tagging request whose ARN member cannot be
/// an ARN is still answered by that surface.
fn stated_clause() -> StatedClause {
    StatedClause::under(super::VALIDATION_EXCEPTION)
        .checking_map_keys_stating(
            crate::state::map_key_constraints::MAP_KEYS,
            super::advertised_pattern,
        )
        .declaring(crate::state::map_key_constraints::DECLARING_SHAPES)
        .stating_clauses(super::stated_refusals::constraint_clause)
        .refused_as(super::stated_refusals::stated_over)
}

/// The same statement for an operation that ADDRESSES its subject and resolves it before the
/// body's map is measured: everything above less the key check.
///
/// A write to the `/tags/{ResourceArn}` surface names its environment in the URI and resolves
/// it first, so nothing the tag map holds is measured ahead of that lookup and a request
/// naming no environment of this Region is answered by the lookup whatever its keys spell.
/// The clause about a bounded COLLECTION is unaffected: that bound is the map MEMBER's own and
/// the framework's walk reports it, so such a request is still refused with the map the request
/// carried quoted.
fn stated_clause_resolving_the_subject_first() -> StatedClause {
    StatedClause::under(super::VALIDATION_EXCEPTION)
        .stating_clauses(super::stated_refusals::constraint_clause)
        .refused_as(super::stated_refusals::stated_over)
}

/// The operations served so that a constraint clause about a collection member states the
/// collection the request carried and one about a map's keys is stated at all, each built from
/// the SAME shared engine, so a wrapped operation reads and writes the one store.
///
/// Keyed by the routing key the protocol resolves — the operation's own modelled name — so a
/// wrapped operation cannot land under a key the protocol never resolves.
pub(super) fn quoting_submitted_collections<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
) -> OperationRoutingTable {
    let mut table = StatedClauseTable::new(stated_clause());
    // `NetworkConfiguration.SubnetIds` (`@length(2, 2)`) and `.SecurityGroupIds`
    // (`@length(1, 5)`), the `Tags` map (`@length(1, 50)`) and the `Teams` map
    // (`@length(1, 20)`), beside the keys of all three maps.
    table.quoting(crate::ops::create_environment::CreateEnvironment::new(
        Arc::clone(engine),
    ));
    // The same security-group list, the teams a patch adds or removes, and the configuration
    // options' keys.
    table.quoting(crate::ops::update_environment::UpdateEnvironment::new(
        Arc::clone(engine),
    ));
    // `tagKeys`, a `TagKeyList` bound at `@length(max 50)`.
    table.quoting(crate::ops::untag_resource::UntagResource::new(Arc::clone(
        engine,
    )));
    let mut table = table.finish();
    // The `Tags` map, whose bound is stated over the map the request carried — and whose KEYS
    // this surface measures nothing of, because the ARN it is addressed by is resolved first
    // ([`stated_clause_resolving_the_subject_first`]).
    table.add_operation(
        <crate::ops::tag_resource::TagResource<Eng> as ::smithy_server_runtime::Operation>::NAME,
        Box::new(
            ::service_common::submitted_collections::QuotingSubmittedCollections::new(
                crate::ops::tag_resource::TagResource::new(Arc::clone(engine)),
                stated_clause_resolving_the_subject_first(),
            ),
        ),
    );
    table
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::endpoints::OPERATION_ENDPOINTS;

    /// RULE: the operations served through this layer are the ones whose input declares a
    /// bounded collection or a map this service holds the keys of — and no other operation of
    /// the model is wrapped, so none of them reads its body twice for a clause it can never
    /// carry.
    #[test]
    fn the_operations_served_are_the_ones_whose_input_can_carry_such_a_clause() {
        let table = quoting_submitted_collections(&Arc::new(()));
        let served = [
            "CreateEnvironment",
            "UpdateEnvironment",
            "TagResource",
            "UntagResource",
        ];
        for (operation, _) in OPERATION_ENDPOINTS {
            let wrapped = table.get(operation).is_some();
            let expected = served.contains(&operation);
            assert_eq!(
                wrapped, expected,
                "case {operation:?}: expected served through this layer = {expected}, got \
                 {wrapped}"
            );
        }
        assert!(
            table.get("NoSuchOperation").is_none(),
            "a name this model binds no operation of must resolve to nothing"
        );
    }

    /// RULE: the key set stated for a map member is the one the MODEL declares for that
    /// member's key shape, and every map member of the model is stated once
    /// ([`crate::state::map_key_constraints`] holds the sets; its own suite pins what each
    /// admits).
    #[test]
    fn each_stated_key_set_is_the_one_the_model_declares() {
        for (case, member, min_length, max_length) in [
            ("the configuration options", "airflowConfigurationOptions", 1, 64),
            ("the tag map", "tags", 1, 128),
            ("the team map", "teams", 3, 50),
            ("the teams an update adds", "teams.addOrUpdate", 3, 50),
        ] {
            let stated = crate::state::map_key_constraints::MAP_KEYS
                .iter()
                .find(|keys| keys.member == member)
                .unwrap_or_else(|| panic!("case {case:?}: {member:?} must be stated"));
            assert_eq!(
                (stated.min_length, stated.max_length),
                (min_length, max_length),
                "case {case:?}: expected the model's bounds ({min_length}, {max_length}), got \
                 ({}, {})",
                stated.min_length,
                stated.max_length
            );
            let pattern = stated
                .pattern
                .unwrap_or_else(|| panic!("case {case:?}: {member:?} declares a @pattern"));
            assert!(
                pattern.starts_with('^') && pattern.ends_with('$'),
                "case {case:?}: expected the model's anchored expression, got {pattern:?}"
            );
        }
        assert_eq!(
            crate::state::map_key_constraints::MAP_KEYS.len(),
            4,
            "every map member of this model is stated once, got {}",
            crate::state::map_key_constraints::MAP_KEYS.len()
        );
    }
}
