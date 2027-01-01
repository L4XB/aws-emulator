// SPDX-License-Identifier: CC0-1.0

//! The facts THIS service states about a boundary constraint clause concerning a COLLECTION
//! member, and which of its operations are served through the layer that states it.
//!
//! # The rules
//!
//! Three classes of clause cannot be stated from the violations alone:
//!
//! * a `@length` on a COLLECTION is checked ON THE MEMBER, before the validating walk
//!   descends into the elements, so the only rendering that walk has for the rejected value
//!   is a SUMMARY of the collection's size — `<n> items` for a list, `<n> entries` for a map
//!   — which is text no caller ever sent. Device Farm states the collection ITSELF there:
//!   `Value '[<element>, <element>, …]' at '<member path>' failed to satisfy constraint:
//!   Member must have length less than or equal to <max>`;
//! * a constraint broken by one of a collection's ELEMENTS is stated at the COLLECTION
//!   member — no position and no `member` step — quoting that same collection and listing the
//!   ELEMENT shape's whole declared set, so two offending elements of one collection are ONE
//!   validation error;
//! * a value longer than the walk's own echo bound reaches a clause ELIDED, as a prefix plus
//!   a byte count. Device Farm quotes the value whole: that marker is wire text AWS never
//!   emits, and the echo is the one place a refusal reports the request's own input back.
//!
//! # Why a per-operation layer
//!
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is handed
//! the violations alone and never the request they were found in, so neither the collection
//! nor the elided value can be recovered there — only an EMPTY collection, which its own
//! summary determines completely ([`super::request_validation`] states that one). The
//! wrapper is where the rest can be stated: a per-operation layer, which has the request and
//! can re-read it.
//!
//! Nothing is re-implemented and no check is repeated in other words: the rules, the wrapper,
//! the collecting walk (which runs the protocol's own deserializer and the framework's own
//! `constraints::validate` and owns every bound on what one clause may quote), each clause's
//! own sentence and the envelope over them are the tree's shared ones
//! ([`::service_common::submitted_collections`]). This file supplies only what is this
//! service's own: the wordings that keep a clause this layer restates reading exactly like
//! the clause the SAME service words where it restates nothing
//! ([`super::request_validation`]), the shapes each served operation declares its collections
//! on, and which operations are served at all. A refusal with no such clause is left to the
//! framework's own channel untouched, so a request this layer changes nothing about is
//! answered exactly as before.
//!
//! # Which operations are served through it
//!
//! Every operation of this model whose input declares a BOUNDED collection — on the input
//! itself or on a structure it nests — since those are the only requests whose refusals can
//! carry such a clause. The remaining operations resolve through the generated routing table
//! and read their body once.

use std::sync::Arc;

use ::service_common::submitted_collections::{
    DeclaringShapes, QuotingSubmittedCollections, StatedClause,
};
use ::smithy_server_runtime::{ErasedOperation, Operation, OperationRoutingTable};

/// The VPC configuration a PROJECT carries its two bounded collections on
/// (`smithy_query(query="shape", shape="VpcConfig")`).
const PROJECT_VPC_CONFIG: DeclaringShapes = &[crate::ops::types::VPC_CONFIG_SCHEMA];

/// The VPC configuration a TEST GRID project carries its two on
/// (`smithy_query(query="shape", shape="TestGridVpcConfig")`).
///
/// Held apart from [`PROJECT_VPC_CONFIG`] because the two structures declare the SAME member
/// names over DIFFERENT element shapes — a project's `securityGroupIds` holds a
/// `SecurityGroupId` (`^sg-[0-9a-fA-F]{8,}$`), a test grid project's a `NonEmptyString`
/// (`\S`) — and a clause states the set of the shape the REQUEST's own member was declared
/// with.
const TEST_GRID_VPC_CONFIG: DeclaringShapes = &[crate::ops::types::TEST_GRID_VPC_CONFIG_SCHEMA];

/// The run configuration `ScheduleRun` and `GetDevicePoolCompatibility` carry their bounded
/// collections on (`smithy_query(query="shape", shape="ScheduleRunConfiguration")`).
const RUN_CONFIGURATION: DeclaringShapes = &[crate::ops::types::SCHEDULE_RUN_CONFIGURATION_SCHEMA];

/// The session configuration `CreateRemoteAccessSession` carries its bounded collection and
/// its bounded map on
/// (`smithy_query(query="shape", shape="CreateRemoteAccessSessionConfiguration")`).
const SESSION_CONFIGURATION: DeclaringShapes =
    &[crate::ops::types::CREATE_REMOTE_ACCESS_SESSION_CONFIGURATION_SCHEMA];

/// The operation's own input is the only shape its collections are declared on.
const THE_INPUT_ITSELF: DeclaringShapes = &[];

/// What this service states about such a clause: the code its boundary refusals carry, its
/// own sentence per violation, its own rendering of a `@pattern` inside a stated set, and its
/// own choice of refusal — so a request whose ARN member could not be an ARN is still
/// answered by that surface even when this layer restated a clause beside it
/// ([`super::request_validation`] holds all four) — plus the three forms of clause above that
/// only the layer holding the request can state.
///
/// `declaring` is where the served operation declares its collections, which decides the
/// element set a grouped clause states.
fn stated_clause(declaring: DeclaringShapes) -> StatedClause {
    StatedClause::under(super::request_validation::VALIDATION_EXCEPTION)
        .stating_clauses(super::request_validation::clause)
        .refused_as(super::request_validation::stated_over)
        .grouping_list_elements(super::request_validation::whole_value_pattern)
        .restoring_elided_values()
        .declaring(declaring)
}

/// Serve `operation` through the pass, under the routing key the protocol resolves for it —
/// the operation's own modelled name — so a wrapped operation cannot land under a key the
/// protocol never resolves.
fn quoting<O: Operation + ErasedOperation>(
    table: &mut OperationRoutingTable,
    operation: O,
    declaring: DeclaringShapes,
) {
    table.add_operation(
        O::NAME,
        Box::new(QuotingSubmittedCollections::new(
            operation,
            stated_clause(declaring),
        )),
    );
}

/// The operations served so that a constraint clause about a collection member states the
/// collection the request carried, each built from the SAME shared engine, so a wrapped
/// operation reads and writes the one store.
pub(super) fn quoting_submitted_collections<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    // `environmentVariables` (`@length(1, 32)`) and, on the `VpcConfig` they nest,
    // `securityGroupIds` (`@length(1, 5)`) and `subnetIds` (`@length(1, 8)`).
    quoting(
        &mut table,
        crate::ops::create_project::CreateProject::new(Arc::clone(engine)),
        PROJECT_VPC_CONFIG,
    );
    quoting(
        &mut table,
        crate::ops::update_project::UpdateProject::new(Arc::clone(engine)),
        PROJECT_VPC_CONFIG,
    );
    // The same two list members, on the `TestGridVpcConfig` these nest.
    quoting(
        &mut table,
        crate::ops::create_test_grid_project::CreateTestGridProject::new(Arc::clone(engine)),
        TEST_GRID_VPC_CONFIG,
    );
    quoting(
        &mut table,
        crate::ops::update_test_grid_project::UpdateTestGridProject::new(Arc::clone(engine)),
        TEST_GRID_VPC_CONFIG,
    );
    // `Tags` and `TagKeys`, both `@length(0, 150)` on the input itself.
    quoting(
        &mut table,
        crate::ops::tag_resource::TagResource::new(Arc::clone(engine)),
        THE_INPUT_ITSELF,
    );
    quoting(
        &mut table,
        crate::ops::untag_resource::UntagResource::new(Arc::clone(engine)),
        THE_INPUT_ITSELF,
    );
    // The run configuration's `environmentVariables` (`@length(1, 32)`) and `insightsTypes`
    // (`@length(1, 5)`).
    quoting(
        &mut table,
        crate::ops::schedule_run::ScheduleRun::new(Arc::clone(engine)),
        RUN_CONFIGURATION,
    );
    quoting(
        &mut table,
        crate::ops::get_device_pool_compatibility::GetDevicePoolCompatibility::new(Arc::clone(
            engine,
        )),
        RUN_CONFIGURATION,
    );
    // The session configuration's `auxiliaryApps` (`@length(0, 3)`) and its `parameters` map
    // (`@length(1, 3)`).
    quoting(
        &mut table,
        crate::ops::create_remote_access_session::CreateRemoteAccessSession::new(Arc::clone(
            engine,
        )),
        SESSION_CONFIGURATION,
    );
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The operations whose input declares a bounded collection, on the input itself or on a
    /// structure it nests
    /// (`smithy_query(query="shape", shape="VpcConfig,TestGridVpcConfig,\
    /// ScheduleRunConfiguration,CreateRemoteAccessSessionConfiguration")` for the nested
    /// ones, and this crate's `OPERATIONS.md` for the members each operation declares).
    const SERVED: [&str; 9] = [
        "CreateProject",
        "UpdateProject",
        "CreateTestGridProject",
        "UpdateTestGridProject",
        "TagResource",
        "UntagResource",
        "ScheduleRun",
        "GetDevicePoolCompatibility",
        "CreateRemoteAccessSession",
    ];

    /// RULE: the operations served through this layer are the ones whose input can carry such
    /// a clause, and no other operation of the model is wrapped — so none of them reads its
    /// body twice for a clause it could never carry.
    #[test]
    fn the_operations_served_are_the_ones_whose_input_can_carry_such_a_clause() {
        let table = quoting_submitted_collections(&Arc::new(()));
        for operation in SERVED {
            assert!(
                table.get(operation).is_some(),
                "case {operation:?}: expected it to be served through this layer"
            );
        }
        for operation in [
            "GetProject",
            "ListProjects",
            "DeleteProject",
            "CreateUpload",
            "CreateNetworkProfile",
            "ListTestGridSessionArtifacts",
            "NoSuchOperation",
        ] {
            assert!(
                table.get(operation).is_none(),
                "case {operation:?}: expected it to resolve through the generated table"
            );
        }
    }

    /// RULE: the element set a grouped clause states is the one the shape the REQUEST's own
    /// member was declared with — the two VPC configurations of this model declare the same
    /// member names over different element shapes, so each served operation states its own.
    #[test]
    fn each_vpc_configuration_states_its_own_element_set() {
        for (case, declaring, expected) in [
            (
                "a project's security groups",
                PROJECT_VPC_CONFIG,
                r"^sg-[0-9a-fA-F]{8,}$",
            ),
            ("a test grid project's", TEST_GRID_VPC_CONFIG, r"\S"),
        ] {
            let set = ::service_common::validation_message::element_constraint_set(
                declaring,
                "securityGroupIds",
            )
            .unwrap_or_else(|| panic!("case {case:?}: the element set must be read off the model"));
            assert!(
                set.contains(&::smithy_server_runtime::ViolationKind::Pattern(
                    expected.to_string()
                )),
                "case {case:?}: expected the element shape's own expression {expected:?}, got \
                 {set:?}"
            );
        }
    }
}
