// SPDX-License-Identifier: CC0-1.0

//! The requirement a refusal states at a COLLECTION member when one of its ELEMENTS broke a
//! constraint: the element shape's WHOLE declared set, read off this service's own model.
//!
//! THE RULE this module serves: a constraint broken by the elements of a collection is one
//! validation error about the COLLECTION member — no element position and no `member` step —
//! and the requirement it states is every constraint the ELEMENT shape declares, not just the
//! one the submitted value happened to break. So a caller is told what every element of that
//! member has to satisfy, and two offending elements of one collection are still one error.
//! The clause, the nesting and the envelope around it are the tree's shared ones
//! (`service_common::validation_message`), so this module answers only WHICH requirements the
//! set holds.
//!
//! WHY THE MODEL AND NOT THE REFUSAL: a structured refusal carries only the constraints that
//! FAILED, so a set read off the violations would be missing the ones the value satisfied.
//! The constraints are therefore read from the model document this crate is generated from,
//! by resolving the reported element path against its shape graph
//! (`service_common::member_path`, the tree's one reading of a member path against a model) —
//! which is a traversal through structures, unions, lists and map entries alike, so the set is
//! found at whatever depth the offending collection sits and for every collection of every
//! operation rather than for the members one report happened to cite.
//!
//! The reading is made for the path a clause is stated at, and `None` — a member the model
//! places no constrained element shape at, or places several whose declarations disagree —
//! leaves the refusal exactly as the framework worded it, which is the fail-safe direction.

use std::sync::LazyLock;

use ::aws_smithy_schema_server::constraints::path;
use ::serde_json::Value;
use service_common::member_path::ModelledPaths;
use service_common::validation::unanchored;
use service_common::validation_message::{element_set_requirement, requirement};
use smithy_server_runtime::ViolationKind;

/// This service's Smithy model: the one source for the constraints an element shape
/// declares.
///
/// Embedded from the copy this crate's build script writes out of that file: the model's
/// WIRE FACTS, without the entries nothing here reads, carried as one DEFLATE stream and
/// inflated on the first read rather than held expanded in this binary's read-only data.
static MODEL_JSON: smithy_model_embed::CompressedModel =
    smithy_model_embed::CompressedModel::new(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/com-amazonaws-bedrockagentcore-amazonbedrockagentcore.json.deflate"
    )));

/// The shape graph of [`MODEL_JSON`], which every element path is read against. Built once:
/// the model is a compile-time constant, so the answer cannot change while the process runs.
static MODELLED_PATHS: LazyLock<ModelledPaths> =
    LazyLock::new(|| ModelledPaths::from_model(MODEL_JSON.as_str()));

/// The Smithy traits an element shape's constraint set is read from.
const LENGTH_TRAIT: &str = "smithy.api#length";
/// See [`LENGTH_TRAIT`].
const RANGE_TRAIT: &str = "smithy.api#range";
/// See [`LENGTH_TRAIT`].
const PATTERN_TRAIT: &str = "smithy.api#pattern";

/// The smallest length a Smithy `@length` can bound, which a declaration stating only a
/// maximum states as its minimum.
const SMALLEST_LENGTH: i64 = 0;

/// The collection members whose nested set CLOSES with the requirement that the element be
/// present at all, named by the member a clause is stated at.
///
/// WHY A TABLE AND NOT A READING OF THE MODEL: everything else in this module is read off the
/// shape graph, and this distinction cannot be. The model carries no fact that separates the
/// two collections whose recorded clauses differ: neither `ProxyBypass$domainPatterns` /
/// `ExternalProxy$domainPatterns` nor `MemoryRecordMetadataValue$stringListValue` is
/// `@required`, neither `DomainPatterns` nor `StringValueList` is `@sparse`, and both element
/// shapes declare the same kinds of trait (`@length` and `@pattern`) — so neither the member's
/// declaration, the list's sparseness nor the element shape's traits can produce one clause for
/// the first and another for the second (the sibling rule that CAN be read off a model is
/// `@required`, which `directoryservice-directoryservice-20150416`'s
/// `service/stated_element_sets.rs` reads for exactly this requirement; this model declares it
/// on neither). What differs is the SURFACE that answered: this service's recorded refusals
/// show the BROWSER surface's domain-pattern lists stating that requirement after the element
/// shape's own constraints, while the memory-record surface's metadata value lists state the
/// element shape's constraints alone. The surface is not what this seam can key on —
/// `Service::override_refusal` is handed violations and nothing else, with no operation and no
/// route (`vendor/smithy-server-runtime`'s `Refusal`), exactly as the parameter tables in
/// [`super::validation`] are keyed — so the member the clause is stated at carries the
/// distinction, matched by its own NAME.
///
/// SCOPE: the domain-pattern lists of the browser surface, and nothing else. Every other
/// collection of this service states the element shape's set alone, which is what the entry
/// below is bounded to; a collection whose own recordings show the requirement is added here
/// beside it, and one whose surface is read off a route at a seam that carries one is read
/// there instead.
const PRESENCE_IS_STATED_FOR: [&str; 1] = ["domainPatterns"];

/// The requirement a clause states at the collection member `collection` for a constraint
/// its ELEMENTS broke, or `None` when this model declares no constrained element shape
/// there.
///
/// `collection` is the dotted member path the validating walk reports a collection at, which
/// is the offending element's path without its position and `member` step
/// (`service_common::validation::list_of_element`).
#[must_use]
pub(crate) fn element_set(collection: &str) -> Option<String> {
    let mut requirements = element_requirements(collection)?;
    if states_the_presence_requirement(collection) {
        requirements.push(requirement(ViolationKind::MissingRequiredMember));
    }
    Some(element_set_requirement(&requirements))
}

/// Every requirement the ELEMENT shape of `collection` declares, in the order a clause
/// states them — the `@length` maximum, then its minimum, then the numeric bounds the same
/// way, then the `@pattern` — or `None` when it declares none.
///
/// The order is the one this service's recorded element-constraint clauses state, and the
/// same one the tree's shared reading of a schema states (`service_common::
/// validation_message::element_constraint_set`), so a set read here and one read there
/// cannot drift.
fn element_requirements(collection: &str) -> Option<Vec<String>> {
    let element = format!("{collection}.{}", path::element(1));
    let mut requirements: Vec<String> = Vec::new();
    if let Some(length) = declared(&element, LENGTH_TRAIT) {
        if let Some(max) = bound(length, "max") {
            requirements.push(requirement(ViolationKind::MaxLength(max)));
        }
        requirements.push(requirement(ViolationKind::MinLength(
            bound(length, "min").unwrap_or(SMALLEST_LENGTH),
        )));
    }
    if let Some(range) = declared(&element, RANGE_TRAIT) {
        if let Some(max) = bound(range, "max") {
            requirements.push(requirement(ViolationKind::MaxValue(max.to_string())));
        }
        if let Some(min) = bound(range, "min") {
            requirements.push(requirement(ViolationKind::MinValue(min.to_string())));
        }
    }
    if let Some(pattern) = declared(&element, PATTERN_TRAIT).and_then(Value::as_str) {
        // The CHECK ran the model's expression as written; a clause of this service quotes it
        // without the anchors a whole-value match wraps it in, exactly as every other clause
        // of this service quotes one.
        requirements.push(requirement(ViolationKind::Pattern(unanchored(pattern))));
    }
    (!requirements.is_empty()).then_some(requirements)
}

/// The trait `trait_id` names, as this model declares it at the member the path `element`
/// names — on the member itself, else on the shape it targets.
///
/// The graph is built once for the process, so a node read out of it outlives this call.
fn declared(element: &str, trait_id: &str) -> Option<&'static Value> {
    MODELLED_PATHS.declared_trait(element, trait_id)
}

/// One bound of a `@length` or `@range` declaration, as the whole number a requirement
/// states it by, or `None` when the declaration states no such bound.
///
/// A bound past `i64`'s magnitude is left unstated rather than reported saturated: a
/// requirement naming a bound the model does not declare would be worse than one naming
/// fewer.
fn bound(declaration: &Value, side: &str) -> Option<i64> {
    declaration.get(side)?.as_i64()
}

/// Whether the nested set stated at `collection` closes with the presence requirement
/// ([`PRESENCE_IS_STATED_FOR`]), read off the member the clause names.
fn states_the_presence_requirement(collection: &str) -> bool {
    let member = collection.rsplit('.').next().unwrap_or(collection);
    PRESENCE_IS_STATED_FOR.contains(&member)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the set is the ELEMENT shape's whole declared set, read off this service's own
    /// model at whatever depth the collection sits, and closes with the presence requirement
    /// exactly for the members whose recordings state it.
    ///
    /// One row per shape of collection the model declares: a list nested under a map entry's
    /// union value, one nested under a structure, one nested under a list of unions, a list
    /// whose elements declare nothing, and a member the model does not place at all. Each
    /// row's declaration is named beside it, from
    /// `smithy_query(query="shape", shape="<Shape>")`.
    #[test]
    fn the_set_is_the_element_shapes_whole_declared_set() {
        // `StringValueList$member` targets `StringListMemberValue`: `@length(1, 64)` and the
        // text expression.
        let metadata_list = "records.1.member.metadata.labels.member.stringListValue";
        // `DomainPatterns$member` targets `DomainPattern`: `@length(1, 253)` and the
        // hostname expression.
        let bypass_patterns = "proxyConfiguration.bypass.domainPatterns";
        let proxy_patterns =
            "proxyConfiguration.proxies.1.member.externalProxy.domainPatterns";

        let stated = element_set(metadata_list).expect("the model declares the element shape");
        assert_eq!(
            stated,
            "Member must satisfy constraint: [Member must have length less than or equal to \
             64, Member must have length greater than or equal to 1, Member must satisfy \
             regular expression pattern: [a-zA-Z0-9\\s._:/=+@-]*]",
            "case a metadata value list: expected the element shape's whole set, got {stated:?}"
        );

        for (case, collection) in [
            ("a bypass domain pattern list", bypass_patterns),
            ("a proxy's own domain pattern list", proxy_patterns),
        ] {
            let stated = element_set(collection).expect("the model declares the element shape");
            assert_eq!(
                stated,
                "Member must satisfy constraint: [Member must have length less than or equal \
                 to 253, Member must have length greater than or equal to 1, Member must \
                 satisfy regular expression pattern: (\\.)?[a-zA-Z0-9]([a-zA-Z0-9\\-]{0,61}\
                 [a-zA-Z0-9])?(\\.[a-zA-Z0-9]([a-zA-Z0-9\\-]{0,61}[a-zA-Z0-9])?)*, Member \
                 must not be null]",
                "case {case}: expected the element set closing with the presence requirement, \
                 got {stated:?}"
            );
        }

        for (case, collection) in [
            // `Proxies$member` targets the `Proxy` union, which declares no constraint of
            // its own.
            ("a list whose elements declare nothing", "proxyConfiguration.proxies"),
            ("a member this model does not place", "notAMemberOfThisModel"),
            ("a member path the model places no element shape at", "records"),
        ] {
            assert_eq!(
                element_set(collection),
                None,
                "case {case}: expected no stated set for {collection:?}"
            );
        }
    }
}
