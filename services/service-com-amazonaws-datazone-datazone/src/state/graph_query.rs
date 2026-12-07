// SPDX-License-Identifier: CC0-1.0

//! The GRAPH QUERY over a domain's data lineage: the traversal a match states, the entity a
//! reached node is reported as, and the attributes a filter clause addresses on it.
//!
//! A graph query names a ROOT entity ("The identifier of the root entity to start traversal
//! from during the graph query", smithy_query query="doc" shape="EntityPattern"
//! member="identifier") and the RELATION to follow from it ("The pattern describing the
//! query's relational traversal", smithy_query shape="RelationPattern"), so the entities it
//! answers are the ones reachable from that root by following that relation — the root
//! itself is where the walk starts, not something the walk reached.
//!
//! The relation is the LINEAGE one, which is the graph a processed lineage event builds
//! ([`super::record_lineage_nodes`]): an edge runs from a node to the nodes DOWNSTREAM of
//! it, so following the edges INTO an entity reaches what is upstream of it and following
//! the ones out of it reaches what is downstream — the two members of `RelationDirection`
//! ("The direction to query", smithy_query shape="RelationPattern"
//! member="relationDirection"). A node's edges are the ones its LATEST version states, which
//! is what the graph store holds about it now; the versions behind it are its history
//! ([`super::LineageNode::version_summary`]).
//!
//! Everything here READS the graph the clock has already built. A query records no node of
//! its own: the nodes are materialised by the processing of the event that named them.

use std::collections::BTreeMap;

use super::{date_time, lineage_node, Domain, LineageNode, LineageNodeVersion};
use crate::ops::types::LineageNodeItem;

/// The `RelationDirection` member that follows the edges INTO the entity, reaching the nodes
/// UPSTREAM of it (model enum `com.amazonaws.datazone#RelationDirection`: IN | OUT).
pub const RELATION_DIRECTION_IN: &str = "IN";
/// The other member of that same enum: the edges OUT of the entity, reaching the nodes
/// DOWNSTREAM of it.
pub const RELATION_DIRECTION_OUT: &str = "OUT";

/// The fewest hops a traversal may be asked for, and the most: the `@range` the model
/// declares on `RelationPattern`'s `maxPathLength` ("The number of hops to query", min 1,
/// max 5 — smithy_query query="closure" operation="QueryGraph").
pub const MIN_GRAPH_PATH_LENGTH: usize = 1;
pub const MAX_GRAPH_PATH_LENGTH: usize = 5;

/// The hops a traversal runs for when the relation pattern states none: ONE, the fewest the
/// model admits, so a query that asks for no depth is answered with the entity's own
/// relations rather than with a walk it never asked for.
pub const DEFAULT_GRAPH_PATH_LENGTH: usize = MIN_GRAPH_PATH_LENGTH;

/// One entity a traversal reached: how many hops from the root it was first reached in, the
/// node, and the version of it whose edges the walk followed.
#[derive(Debug, Clone, Copy)]
pub struct GraphHit<'a> {
    /// 1 for a node the root names directly, 2 for one of ITS neighbours, and so on — never
    /// 0, because the root is not something the traversal reached.
    pub distance: usize,
    pub node: &'a LineageNode,
    pub version: &'a LineageNodeVersion,
}

/// The nodes of `domain` reachable from the entity `root_identifier` addresses by following
/// the lineage relation in `direction` for at most `max_path_length` hops.
///
/// A breadth-first walk, so every node is reported once, at the SHORTEST number of hops it
/// is reachable in, and a graph with a cycle in it terminates. The root is excluded: it is
/// where the walk starts. An identifier the domain holds no node for reaches nothing, so the
/// query matches nothing — the graph store answers what it holds, and this operation models
/// no not-found of its own.
///
/// The order is the walk's: the nearer entities first, and within one hop the nodes in id
/// order, which is the order the store keys them under. A TOTAL order, so a page of the
/// answer can resume exactly after the entity the one before it ended on
/// ([`graph_page_key`]).
#[must_use]
pub fn graph_traversal<'a>(
    domain: &'a Domain,
    root_identifier: &str,
    direction: &str,
    max_path_length: usize,
) -> Vec<GraphHit<'a>> {
    let Some(root) = lineage_node(domain, root_identifier) else {
        return Vec::new();
    };
    // The root counts as reached at hop 0, so a walk that comes back round to it does not
    // report it and does not walk it twice.
    let mut reached: BTreeMap<&str, usize> = BTreeMap::new();
    reached.insert(root.id.as_str(), 0);
    let mut frontier: Vec<&LineageNode> = vec![root];
    let mut hits: Vec<GraphHit<'a>> = Vec::new();

    for distance in 1..=max_path_length {
        let mut next: Vec<&LineageNode> = Vec::new();
        for node in &frontier {
            let Some(version) = node.latest_version() else {
                continue;
            };
            for neighbor in relation_neighbors(version, direction) {
                if reached.contains_key(neighbor.as_str()) {
                    continue;
                }
                // An edge names a node by its id, so the node it names is the one the
                // domain holds under that id; an id the domain holds nothing under names no
                // entity to report.
                let Some(node) = domain.lineage_nodes.get(neighbor) else {
                    continue;
                };
                reached.insert(node.id.as_str(), distance);
                next.push(node);
            }
        }
        if next.is_empty() {
            break;
        }
        next.sort_by(|left, right| left.id.cmp(&right.id));
        hits.extend(next.iter().filter_map(|node| {
            node.latest_version().map(|version| GraphHit {
                distance,
                node,
                version,
            })
        }));
        frontier = next;
    }
    hits
}

/// The neighbours one version states on the side `direction` asks about, and none at all for
/// a direction outside the modelled member set — which the handler refuses before it
/// traverses anything.
fn relation_neighbors<'a>(version: &'a LineageNodeVersion, direction: &str) -> &'a [String] {
    match direction {
        RELATION_DIRECTION_IN => &version.upstream_node_ids,
        RELATION_DIRECTION_OUT => &version.downstream_node_ids,
        _ => &[],
    }
}

/// The key one reached entity is ordered and paged by: the hops it was reached in and its
/// node id, which together are the order [`graph_traversal`] answers in.
///
/// The hop count is a single decimal digit ([`MAX_GRAPH_PATH_LENGTH`] is 5), so the TEXT
/// order of this key is the order of the pair, and a page can resume after it by comparison.
/// The separator is a NUL, which no identifier this service mints admits, so the key cannot
/// be ambiguous between its two parts.
#[must_use]
pub fn graph_page_key(hit: &GraphHit<'_>) -> String {
    format!("{}\u{0}{}", hit.distance, hit.node.id)
}

/// The (hops, node id) pair a page key names, or `None` when it is not one of these keys —
/// which is what lets a `nextToken` this service never issued be refused rather than resumed
/// from somewhere arbitrary.
#[must_use]
pub fn graph_page_key_parts(key: &str) -> Option<(usize, String)> {
    let (hops, id) = key.split_once('\u{0}')?;
    let hops: usize = hops.parse().ok()?;
    ((MIN_GRAPH_PATH_LENGTH..=MAX_GRAPH_PATH_LENGTH).contains(&hops) && !id.is_empty())
        .then(|| (hops, id.to_string()))
}

/// The reached entity `node` at `version`, as the `LineageNodeItem` a graph query reports a
/// lineage node with.
///
/// Every member is read off the stored node and the stored version, so the entity a graph
/// query reports and the version a history reports ([`LineageNode::version_summary`]) cannot
/// describe one node differently. The edges are the ones that version states, which is what
/// the traversal itself followed.
///
/// `description` and `formsOutput` are absent: an OpenLineage run event states neither a
/// description nor a metadata form for the things it names, so a node built from one holds
/// none — and a query asking for forms by name ("Names of forms on the query entity that can
/// be requested in the response", smithy_query query="doc" shape="AdditionalAttributes"
/// member="formNames") is answered with the forms the entity holds under those names, of
/// which there are none.
#[must_use]
pub fn lineage_node_item(node: &LineageNode, version: &LineageNodeVersion) -> LineageNodeItem {
    LineageNodeItem {
        domain_id: node.domain_id.clone(),
        id: node.id.clone(),
        name: node.name.clone(),
        description: None,
        type_name: node.type_name.clone(),
        type_revision: Some(super::LINEAGE_NODE_TYPE_REVISION.to_string()),
        source_identifier: Some(node.source_identifier.clone()),
        event_timestamp: Some(date_time(version.event_timestamp_ms)),
        created_at: Some(date_time(node.created_at_ms)),
        created_by: Some(node.created_by.clone()),
        updated_at: Some(date_time(version.recorded_at_ms)),
        updated_by: Some(version.recorded_by.clone()),
        forms_output: None,
        upstream_lineage_node_ids: Some(version.upstream_node_ids.clone()),
        downstream_lineage_node_ids: Some(version.downstream_node_ids.clone()),
    }
}

/// The attributes a `filters` clause of a graph query addresses on one reached entity: its
/// text members keyed by the name the model gives them, and its instants as numbers.
///
/// Read off the members the entity is REPORTED with ([`lineage_node_item`], the shape
/// `LineageNodeItem`), so a filter addresses exactly what the answer shows and no second
/// catalogue has to be kept in step. The instants are in epoch milliseconds, the scale this
/// store keeps every instant on, so an `intValue` filter compares against the stored value
/// itself. An attribute the entity holds no value for keeps nothing, which is the one rule
/// this service's filters already follow
/// ([`super::clause_matches_attributes`]).
#[must_use]
pub fn graph_entity_attributes(
    node: &LineageNode,
    version: &LineageNodeVersion,
) -> (
    BTreeMap<&'static str, Vec<String>>,
    BTreeMap<&'static str, i64>,
) {
    let mut text: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
    let mut numbers: BTreeMap<&'static str, i64> = BTreeMap::new();
    text.insert("id", vec![node.id.clone()]);
    text.insert("domainId", vec![node.domain_id.clone()]);
    text.insert("typeName", vec![node.type_name.clone()]);
    text.insert(
        "typeRevision",
        vec![super::LINEAGE_NODE_TYPE_REVISION.to_string()],
    );
    text.insert(
        "sourceIdentifier",
        vec![node.source_identifier.clone()],
    );
    if let Some(name) = node.name.clone() {
        text.insert(super::ATTRIBUTE_NAME, vec![name]);
    }
    text.insert("createdBy", vec![node.created_by.clone()]);
    text.insert("updatedBy", vec![version.recorded_by.clone()]);
    numbers.insert("eventTimestamp", version.event_timestamp_ms);
    numbers.insert("createdAt", node.created_at_ms);
    numbers.insert("updatedAt", version.recorded_at_ms);
    (text, numbers)
}
