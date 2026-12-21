// SPDX-License-Identifier: CC0-1.0

//! The clause form the capacity-provider backend of this endpoint states a constraint
//! refusal in, as rule 6 of [`super`] states it.
//!
//! [`super`] owns the walk over the violations — which clauses a refusal states, in what
//! order, and the requirement every other backend of this endpoint words them with — and
//! this module owns the one thing that differs: the ENVELOPE, the SPELLING of the member
//! path, the absence of a value echo, and the way a `@range` or `@length` violation states
//! the WINDOW the model declares rather than the single bound the value fell outside.
//!
//! WHY A SEPARATE FORM: `bedrock-agentcore-control` is one endpoint in front of several
//! AgentCore services, one per resource family (see [`super::VALUE_LESS_FAMILIES`]), and the
//! `/capacity-providers` backend does not word a refusal the way the others do. Its recorded
//! refusal of an out-of-range `idleInstanceTimeout` states no violation count, addresses the
//! offending member as a JSON pointer rather than a dotted path, quotes no value, and names
//! BOTH modelled bounds — none of which the counted clause the other families state can
//! produce.
//!
//! The WINDOW half of the requirement is read off the MODEL, because a violation carries only
//! the bound that failed, and that reading is [`super::windows`]'s: the policy backend states
//! the same window ([`super::policy_form`]), so neither form holds a catalog builder of its
//! own. [`WINDOWS`] is this family's catalog, built once from the generated schemas of the
//! shapes its inputs reach.
//!
//! The sentences themselves are the Smithy framework's, so other services of this tree whose
//! backends state this form render the same ones; they are spelled in [`super::windows`]
//! rather than shared across services because the WINDOW half of them is this service's
//! model, read off this family's own schemas, and lifting the renderer into `services/common`
//! would edit another service's refusal path, which this change does not own.

use std::sync::LazyLock;

use aws_smithy_schema::Schema;
use aws_smithy_schema_server::constraints::ViolationKind;

use super::windows::{At, Catalog};
use super::{windows, CLAUSE_MARKER};

/// The first URI segment of every resource family whose backend states a constraint refusal
/// in this form.
///
/// Read off the operation's own modelled `@http` URI the way [`super::echo_of`] reads the
/// echo policy, so every operation of a listed family is worded alike and an operation added
/// to one later needs no change here.
///
/// Attested by the recorded refusal of a `CreateCapacityProvider` whose
/// `computeConfiguration.ec2Configuration.lifecycleConfiguration.idleInstanceTimeout` was
/// past its modelled maximum: `validation error detected. Value at
/// '/computeConfiguration/ec2Configuration/lifecycleConfiguration/idleInstanceTimeout'
/// failed to satisfy constraint: Member must be between 60 and 1209600, inclusive`.
pub(super) const FAMILIES: &[&str] = &["capacity-providers"];

/// The whole of the envelope this form states: no violation count, and a full stop rather
/// than the colon the counted envelope separates its clauses with.
const ENVELOPE: &str = "validation error detected. ";

/// This form's envelope over the clauses of one refusal, or `None` when there are none.
///
/// Several clauses are joined the way the counted envelope joins them
/// ([`super::envelope`]), which is the only part of a many-clause refusal this form's one
/// recorded sentence does not fix.
pub(super) fn envelope(clauses: &[String]) -> Option<String> {
    (!clauses.is_empty()).then(|| format!("{ENVELOPE}{}", clauses.join("; ")))
}

/// One clause of this form: the offending member as the JSON pointer that names it in the
/// request, and the requirement it failed — with no value of the caller's between them.
///
/// `path` is the dotted path the framework's walk reports the violation at, and the pointer
/// is the tree's one spelling of one ([`service_common::json_pointer`]) rather than a second
/// copy of that rule.
pub(super) fn clause(path: &str, requirement: &str) -> String {
    format!(
        "Value at '{}' {CLAUSE_MARKER}{requirement}",
        service_common::json_pointer::json_pointer(path)
    )
}

/// The requirement this form states for one violation at `path`, or `None` for a class
/// [`super`] has no wording for — the window this family's model declares at that member,
/// through the reading both window forms share ([`super::windows::requirement`]).
pub(super) fn requirement(path: &str, kind: &ViolationKind) -> Option<String> {
    windows::requirement(path, WINDOWS.at(path), kind)
}

/// Every bounded member of the shapes a [`FAMILIES`] operation's input reaches, under the
/// member path the framework's walk reports it at.
///
/// Built once off the generated schemas, so a bound that changes in the model changes here
/// with it rather than being restated, and
/// [`tests::every_bounded_member_of_the_family_keeps_its_window`] pins that every bounded
/// member of the shapes listed below reaches it.
static WINDOWS: LazyLock<Catalog> = LazyLock::new(|| Catalog::of(&shapes()));

/// Every shape a [`FAMILIES`] operation's input reaches, as the generated schema statics:
/// the operations' own input shapes, and the structures nested under them.
///
/// All of them rather than the ones a report happened to cite — a window is a property of
/// the model, not of the request that tripped it. A shape missing from this list is not a
/// wrong clause, only a clause that states the bound that failed rather than the whole
/// window.
///
/// Every one is listed [`At::Member`]: this family's nested shapes declare no member name
/// another of them bounds differently, so a violation inside one is reached by the member's
/// own name, which is all its path's leaf carries.
///
/// Source: `smithy_query(query="closure",
/// operation="CreateCapacityProvider,UpdateCapacityProvider,GetCapacityProvider,\
/// DeleteCapacityProvider,ListCapacityProviders,\
/// ListAgentRuntimeVersionsByCapacityProvider")`, whose structure shapes these are.
fn shapes() -> Vec<(At, &'static Schema)> {
    use crate::ops::types as t;
    [
        t::CREATE_CAPACITY_PROVIDER_INPUT_SCHEMA,
        t::UPDATE_CAPACITY_PROVIDER_INPUT_SCHEMA,
        t::GET_CAPACITY_PROVIDER_INPUT_SCHEMA,
        t::DELETE_CAPACITY_PROVIDER_INPUT_SCHEMA,
        t::LIST_CAPACITY_PROVIDERS_INPUT_SCHEMA,
        t::LIST_AGENT_RUNTIME_VERSIONS_BY_CAPACITY_PROVIDER_INPUT_SCHEMA,
        t::PERMISSIONS_CONFIGURATION_SCHEMA,
        t::EC2_CONFIGURATION_SCHEMA,
        t::VPC_CONFIGURATION_SCHEMA,
        t::INSTANCE_LIFECYCLE_CONFIGURATION_SCHEMA,
        t::ROOT_VOLUME_CONFIGURATION_SCHEMA,
        t::LAUNCH_PARAMETERS_SCHEMA,
        t::INSTANCE_REQUIREMENTS_SCHEMA,
        t::EPHEMERAL_BLOCK_DEVICE_MAPPING_SCHEMA,
        t::EPHEMERAL_EBS_VOLUME_CONFIGURATION_SCHEMA,
        t::EBS_VOLUME_CONFIGURATION_SCHEMA,
        t::LICENSE_SPECIFICATION_SCHEMA,
        t::CAPACITY_RESERVATION_SPECIFICATION_SCHEMA,
        t::CAPACITY_RESERVATION_TARGET_SCHEMA,
        t::UPDATED_DESCRIPTION_SCHEMA,
    ]
    .into_iter()
    .map(|schema| (At::Member, schema))
    .collect()
}

#[cfg(test)]
mod tests {
    //! The parts of this form that need no request: the window catalog this model declares,
    //! and the sentence each class of violation states. The end-to-end half — which
    //! operation is worded this way — is `tests/all/capacity_provider_refusal_wording.rs`.

    use super::*;

    /// The window a member declares is read off the model, both bounds of it, whether the
    /// value fell below the minimum or above the maximum.
    #[test]
    fn a_bounded_member_states_the_window_the_model_declares() {
        // (case, member path, the violation the walk found, the requirement stated)
        // Sources: `smithy_query(query="closure", operation="CreateCapacityProvider")` for
        // the `@range`s, `smithy_query(query="operation",
        // operation="ListCapacityProviders")` for `maxResults` and `nextToken`.
        let rows: [(&str, &str, ViolationKind, &str); 7] = [
            (
                "a nested member past its maximum",
                "computeConfiguration.ec2Configuration.lifecycleConfiguration.idleInstanceTimeout",
                ViolationKind::MaxValue("1209600".to_string()),
                "Member must be between 60 and 1209600, inclusive",
            ),
            (
                "the same member below its minimum: the same window",
                "computeConfiguration.ec2Configuration.lifecycleConfiguration.idleInstanceTimeout",
                ViolationKind::MinValue("60".to_string()),
                "Member must be between 60 and 1209600, inclusive",
            ),
            (
                "another member of the same shape",
                "computeConfiguration.ec2Configuration.lifecycleConfiguration.maxLifetime",
                ViolationKind::MaxValue("1209600".to_string()),
                "Member must be between 60 and 1209600, inclusive",
            ),
            (
                "a member whose window its target shape declares",
                "computeConfiguration.ec2Configuration.rootVolume.iops",
                ViolationKind::MaxValue("256000".to_string()),
                "Member must be between 100 and 256000, inclusive",
            ),
            (
                "a member the model bounds on one side only",
                "computeConfiguration.ec2Configuration.launchTemplateSource.launchParameters.\
                 ephemeralVolumes.1.member.ebs.ebsCardIndex",
                ViolationKind::MinValue("0".to_string()),
                "Member must be greater than or equal to 0",
            ),
            (
                "a top-level @range member of another operation of the family",
                "maxResults",
                ViolationKind::MinValue("1".to_string()),
                "Member must be between 1 and 100, inclusive",
            ),
            (
                "a @length window, stated the same way",
                "nextToken",
                ViolationKind::MaxLength(2048),
                "Member must have length between 1 and 2048, inclusive",
            ),
        ];

        for (case, path, kind, expected) in rows {
            let actual = requirement(path, &kind);
            assert_eq!(
                actual.as_deref(),
                Some(expected),
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// Every other class of violation states the sentence every backend of this endpoint
    /// states: only a bounded member's window is this form's own.
    #[test]
    fn every_other_class_states_the_shared_requirement() {
        let rows: [(&str, ViolationKind); 3] = [
            ("an absent required member", ViolationKind::MissingRequiredMember),
            (
                "a @pattern violation",
                ViolationKind::Pattern("[a-z]+".to_string()),
            ),
            ("a repeated element", ViolationKind::UniqueItems),
        ];

        for (case, kind) in rows {
            let actual = requirement("name", &kind);
            let shared = super::super::requirement_of(&kind);
            assert_eq!(
                actual, shared,
                "case {case:?}: expected the shared requirement {shared:?}, got {actual:?}"
            );
        }
    }

    /// The clause names the member as the pointer into the request body, and carries no
    /// value of the caller's.
    #[test]
    fn a_clause_addresses_the_member_as_a_json_pointer() {
        // (case, the dotted path the walk reports, the pointer the clause states)
        let rows: [(&str, &str, &str); 3] = [
            ("a top-level member", "maxResults", "/maxResults"),
            (
                "a nested member",
                "computeConfiguration.ec2Configuration.lifecycleConfiguration.idleInstanceTimeout",
                "/computeConfiguration/ec2Configuration/lifecycleConfiguration/\
                 idleInstanceTimeout",
            ),
            (
                "a member of a list element",
                "volumes.1.member.ebsConfiguration.iops",
                "/volumes/0/ebsConfiguration/iops",
            ),
        ];

        for (case, dotted, pointer) in rows {
            let actual = clause(dotted, "Member must not be null");
            let expected =
                format!("Value at '{pointer}' failed to satisfy constraint: Member must not be null");
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// Every bounded member of the family's shapes keeps its window: no two of them declare
    /// one member name with DIFFERENT bounds, which [`WINDOWS`] would drop as ambiguous.
    ///
    /// The check itself is [`windows::unlisted`], shared with the other form that states a
    /// window, so neither form holds its own copy of the walk over its shape list.
    #[test]
    fn every_bounded_member_of_the_family_keeps_its_window() {
        let shapes = shapes();
        let unlisted = windows::unlisted(&shapes, &WINDOWS);
        assert!(
            unlisted.is_empty(),
            "case \"an ambiguous member name\": every bounded member of the family's shapes \
             keeps its window, yet {unlisted:?} declare one name with different bounds"
        );
    }

    /// The envelope states no count, whichever of this form's refusals it closes over.
    #[test]
    fn the_envelope_states_no_count() {
        assert_eq!(envelope(&[]), None, "case \"no clause\": nothing to word");
        let one = envelope(&["first".to_string()]).expect("one clause words a refusal");
        assert_eq!(
            one, "validation error detected. first",
            "case \"one clause\": got {one:?}"
        );
        let two = envelope(&["first".to_string(), "second".to_string()])
            .expect("two clauses word a refusal");
        assert_eq!(
            two, "validation error detected. first; second",
            "case \"two clauses\": got {two:?}"
        );
        for (case, message) in [("one clause", &one), ("two clauses", &two)] {
            assert!(
                !message.contains("validation error detected:")
                    && !message.starts_with(char::is_numeric),
                "case {case:?}: this form prefixes no count, got {message:?}"
            );
        }
    }
}
