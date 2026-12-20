// SPDX-License-Identifier: CC0-1.0

//! The clause a constraint broken by one of this service's MAP VALUES is stated
//! as, and the one fact that clause needs from this service: how deep below an
//! operation's input its constrained-value map is declared.
//!
//! The framework's walk checks a map's value shape on each ENTRY and reports it
//! at that entry (`<map member>.<key>`), quoting that entry's value and naming
//! only the bound it broke. AWS states ONE clause at the MAP MEMBER instead,
//! quoting the whole map the request carried and listing every requirement the
//! VALUE shape declares, satisfied ones included — so two offending entries of
//! one map, and two constraints broken by one value, are ONE validation error
//! about one member.
//!
//! The clause, the sentence, the requirement set read off the model, the
//! `@sensitive` withholding and every bound on what one refusal may quote or
//! parse are `service_common`'s
//! ([`service_common::submitted_collections::stated_map_value_clauses_below`]),
//! called rather than restated, so this service and one served through the shared
//! wrapper cannot word one map differently. The map this service declares with
//! constrained values is NESTED — `Attributes` is a member of the sampling rule
//! and of the update document rather than of an operation's input — which is the
//! one thing a violation path cannot say for itself, so it is stated here.

use std::collections::HashMap;

use aws_smithy_runtime_api::http::Request as RtRequest;
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::Violation;
use service_common::submitted_collections::{stated_map_value_clauses_below, MapEntryOrder};
use service_common::validation::unanchored;

/// How deep below an operation's input a map member of this service is declared:
/// `Attributes` is a member of the sampling rule or of the update document, which
/// is itself a member of the input, so two steps.
///
/// Read off the MODEL — the only maps this service's inputs declare with
/// constrained values are `SamplingRule$Attributes` and
/// `SamplingRuleUpdate$Attributes`
/// (`smithy_query(query="shape",shape="SamplingRule,SamplingRuleUpdate")`) — so
/// the steps of a path that may be the MEMBER are bounded by this crate rather
/// than by a path the caller chose.
const DEEPEST_MAP_MEMBER: usize = 2;

/// The clause each of `violations` earns as one of a MAP's VALUES, keyed by the
/// member path that earned it; a violation that is not a map value's contributes
/// no entry and so keeps the framework's own per-entry clause.
///
/// `shapes` are the shapes of this service whose own members the requirement set
/// is read off: the operation's input, and the structures its inputs nest.
/// `order` is the order this service states a map's entries in.
pub(super) fn clauses(
    violations: &[Violation],
    req: &RtRequest,
    shapes: &[&'static Schema],
    order: MapEntryOrder,
) -> HashMap<String, String> {
    stated_map_value_clauses_below(
        violations,
        req,
        shapes,
        // The `@pattern` rendering both of this service's refusal seams already
        // delegate to, so a requirement nested into a map clause reads exactly
        // like one a reported member gets.
        unanchored,
        order,
        DEEPEST_MAP_MEMBER,
    )
}
