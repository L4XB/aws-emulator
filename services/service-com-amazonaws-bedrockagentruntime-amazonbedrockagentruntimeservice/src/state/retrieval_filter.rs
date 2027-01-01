// SPDX-License-Identifier: CC0-1.0

//! Which chunks a retrieval's `filter` admits.
//!
//! A `Retrieve` request may narrow the chunks it ranks with a `RetrievalFilter` over the
//! METADATA each chunk carries (`smithy_query(query="shape",shape="RetrievalFilter")`).
//! The filter is evaluated here, against the fields the ingestion really recorded for
//! the chunk ([`crate::state::knowledge_base_retrieval::RetrievedChunk::metadata`]): a
//! chunk the filter excludes is not reported, and a chunk carrying no attribute of the
//! name the filter tests satisfies no comparison over it — "no such attribute" is not a
//! match, except for the ONE comparison the model documents it as a match for
//! (`notEquals`, which returns a data source when the attribute does not match "or the key
//! is not present in the document").
//!
//! The filter a caller may send is BOUNDED in both directions it can grow. `andAll` and
//! `orAll` hold filters of their own, so a request could nest them arbitrarily deep, and
//! the modelled `RetrievalFilterList` states a minimum of two elements and NO maximum, so
//! one `andAll` at depth two could hold any number of comparisons. A handler asks
//! [`within_bounds`] ONCE, before it ranks anything, and refuses a filter past
//! [`MAX_FILTER_DEPTH`] or [`MAX_FILTER_NODES`] with the modelled `ValidationException`
//! naming the bound — never a silent "nothing matched". Both bounds together are what
//! caps the work of a retrieval, because the filter is evaluated once per chunk the index
//! holds: the PRODUCT of the two factors is bounded, not each of them alone. Every walk
//! here stops at the depth bound as well, so none can recurse without end whatever a
//! request carries.

use std::cmp::Ordering::{Equal, Greater, Less};
use std::collections::BTreeMap;

use ::aws_smithy_schema_server::constraints::path;
use ::aws_smithy_types::{Document, Number};

use crate::ops::types::{FilterAttribute, RetrievalFilter};

/// How deeply a request's `filter` may nest `andAll` / `orAll` before it is refused.
///
/// This crate's own bound, so a filter cannot drive unbounded recursion here, and chosen
/// BELOW the nesting the deserializer itself admits so that the service's own refusal —
/// which names the member and the bound — is the one a caller past it sees, rather than
/// the framework's generic depth refusal. Far deeper than any filter a caller writes: the
/// modelled `andAll`/`orAll` hold two filters at least, so 32 levels is a filter over
/// billions of comparisons.
pub const MAX_FILTER_DEPTH: usize = 32;

/// How many nodes a request's `filter` may hold in total — every comparison and every
/// `andAll`/`orAll` that holds them — before it is refused.
///
/// DEPTH alone is not a bound on the work: the modelled `RetrievalFilterList` has no
/// maximum length, so one `andAll` at depth two can hold as many comparisons as a request
/// body carries, and the filter is evaluated once per chunk the index holds. The same
/// bound, for the same reason, as the one the vector store this retrieval reads applies to
/// its own query filter (`vectors_state::MAX_FILTER_NODES`), so a caller meets one number
/// whichever plane it filters through.
pub const MAX_FILTER_NODES: usize = 4096;

/// Why a `filter` is refused before anything is ranked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterTooBig {
    /// It nests `andAll`/`orAll` past [`MAX_FILTER_DEPTH`].
    Depth,
    /// It holds more than [`MAX_FILTER_NODES`] nodes.
    Nodes,
}

/// Whether `filter` is inside both bounds, and which one it passed when it is not.
///
/// Asked once per request, before anything is ranked: a filter past either bound is
/// refused rather than evaluated, so [`admits`] is only ever asked about one whose whole
/// evaluation is bounded. The walk itself stops at [`MAX_FILTER_DEPTH`] and counts at most
/// [`MAX_FILTER_NODES`] nodes, so deciding this costs no more than the bounds it states.
pub fn within_bounds(filter: &RetrievalFilter) -> Result<(), FilterTooBig> {
    fn walk(filter: &RetrievalFilter, depth: usize, nodes: &mut usize) -> Result<(), FilterTooBig> {
        if depth > MAX_FILTER_DEPTH {
            return Err(FilterTooBig::Depth);
        }
        *nodes += 1;
        if *nodes > MAX_FILTER_NODES {
            return Err(FilterTooBig::Nodes);
        }
        match filter {
            RetrievalFilter::andAll(filters) | RetrievalFilter::orAll(filters) => {
                for inner in filters {
                    walk(inner, depth + 1, nodes)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    let mut nodes = 0;
    walk(filter, 0, &mut nodes)
}

/// How many filters an `andAll` / `orAll` holds at least: the `@length` minimum the model
/// puts on `RetrievalFilterList`
/// (`smithy_query(query="shape",shape="RetrievalFilter")` -> `andAll`/`orAll`
/// `@length min 2`).
///
/// A composition is a comparison ACROSS filters, so the model admits none holding fewer: the
/// bound sits on a member of a union, which the generated runtime schema of a union carries
/// no trait into, so it is checked here ([`too_few_filters`]) rather than by the boundary
/// walk.
pub const MIN_FILTERS_IN_A_LIST: usize = 2;

/// The path of the first `andAll` / `orAll` of `filter` that holds fewer than
/// [`MIN_FILTERS_IN_A_LIST`] filters, relative to the member the filter itself travelled in,
/// and `None` for a filter whose every composition holds enough.
///
/// The path is spelled the way the framework's own validating walk spells one — a member by
/// its lowerCamel name and a list element by its 1-based position followed by the collection
/// step — so a clause stated from it names the position a boundary refusal would have named.
/// The walk stops at [`MAX_FILTER_DEPTH`], which a served request never reaches because
/// [`within_bounds`] is asked first.
pub fn too_few_filters(filter: &RetrievalFilter) -> Option<String> {
    fn walk(filter: &RetrievalFilter, depth: usize) -> Option<String> {
        if depth > MAX_FILTER_DEPTH {
            return None;
        }
        let (member, filters) = match filter {
            RetrievalFilter::andAll(filters) => (AND_ALL_MEMBER, filters),
            RetrievalFilter::orAll(filters) => (OR_ALL_MEMBER, filters),
            _ => return None,
        };
        let member = path::member(member);
        if filters.len() < MIN_FILTERS_IN_A_LIST {
            return Some(member);
        }
        filters.iter().enumerate().find_map(|(position, inner)| {
            walk(inner, depth + 1).map(|inside| {
                path::join(&[member.clone(), path::element(position + 1), inside])
            })
        })
    }

    walk(filter, 0)
}

/// The members a `RetrievalFilter` composes other filters in, as the model names them.
const AND_ALL_MEMBER: &str = "andAll";
/// See [`AND_ALL_MEMBER`].
const OR_ALL_MEMBER: &str = "orAll";

/// Whether `filter` holds a `startsWith` comparison anywhere inside it.
///
/// The one comparison whose support depends on WHERE the knowledge base keeps its vectors:
/// it "is currently only supported for Amazon OpenSearch Serverless vector stores"
/// (`smithy_query(query="doc",shape="RetrievalFilter",member="startsWith")`), so a retrieval
/// of a knowledge base backed by any other store is refused rather than answered from a
/// comparison that store does not make
/// ([`crate::state::knowledge_base_retrieval::nearest_chunks`]).
///
/// The walk stops at [`MAX_FILTER_DEPTH`], as every walk here does.
pub fn holds_starts_with(filter: &RetrievalFilter) -> bool {
    fn walk(filter: &RetrievalFilter, depth: usize) -> bool {
        if depth > MAX_FILTER_DEPTH {
            return false;
        }
        match filter {
            RetrievalFilter::startsWith(_) => true,
            RetrievalFilter::andAll(filters) | RetrievalFilter::orAll(filters) => {
                filters.iter().any(|inner| walk(inner, depth + 1))
            }
            _ => false,
        }
    }

    walk(filter, 0)
}

/// Whether `metadata` satisfies `filter`.
///
/// Total: a sub-filter deeper than [`MAX_FILTER_DEPTH`] is treated as not satisfied, which
/// a served request never reaches because [`within_bounds`] refused it first.
pub fn admits(metadata: &BTreeMap<String, Document>, filter: &RetrievalFilter) -> bool {
    admits_at(metadata, filter, 0)
}

/// [`admits`], carrying how deep into `andAll`/`orAll` the walk already is.
fn admits_at(
    metadata: &BTreeMap<String, Document>,
    filter: &RetrievalFilter,
    depth: usize,
) -> bool {
    if depth > MAX_FILTER_DEPTH {
        return false;
    }
    match filter {
        RetrievalFilter::Equals(attribute) => compares(metadata, attribute, |held, value| {
            same_value(held, value)
        }),
        RetrievalFilter::notEquals(attribute) => {
            // The one comparison a chunk carrying NO such attribute satisfies: data sources
            // are returned when the attribute's value does not match the one given "or the
            // key is not present in the document"
            // (`smithy_query(query="doc",shape="RetrievalFilter",member="notEquals")`).
            absent_or(metadata, attribute, |held, value| !same_value(held, value))
        }
        RetrievalFilter::greaterThan(attribute) => {
            compares(metadata, attribute, |held, value| ordering(held, value) == Some(Greater))
        }
        RetrievalFilter::greaterThanOrEquals(attribute) => {
            compares(metadata, attribute, |held, value| {
                matches!(ordering(held, value), Some(Greater | Equal))
            })
        }
        RetrievalFilter::lessThan(attribute) => {
            compares(metadata, attribute, |held, value| ordering(held, value) == Some(Less))
        }
        RetrievalFilter::lessThanOrEquals(attribute) => {
            compares(metadata, attribute, |held, value| {
                matches!(ordering(held, value), Some(Less | Equal))
            })
        }
        RetrievalFilter::In(attribute) => compares(metadata, attribute, |held, value| {
            items(value).is_some_and(|list| list.iter().any(|item| same_value(held, item)))
        }),
        RetrievalFilter::notIn(attribute) => compares(metadata, attribute, |held, value| {
            items(value).is_some_and(|list| !list.iter().any(|item| same_value(held, item)))
        }),
        RetrievalFilter::startsWith(attribute) => compares(metadata, attribute, |held, value| {
            match (text(held), text(value)) {
                (Some(held), Some(value)) => held.starts_with(value),
                _ => false,
            }
        }),
        RetrievalFilter::stringContains(attribute) => {
            compares(metadata, attribute, |held, value| {
                match (text(held), text(value)) {
                    (Some(held), Some(value)) => held.contains(value),
                    _ => false,
                }
            })
        }
        RetrievalFilter::listContains(attribute) => compares(metadata, attribute, |held, value| {
            items(held).is_some_and(|list| list.iter().any(|item| same_value(item, value)))
        }),
        RetrievalFilter::andAll(filters) => filters
            .iter()
            .all(|inner| admits_at(metadata, inner, depth + 1)),
        RetrievalFilter::orAll(filters) => filters
            .iter()
            .any(|inner| admits_at(metadata, inner, depth + 1)),
    }
}

/// Apply one comparison to the attribute `attribute.key` names, which the chunk has to
/// carry: a chunk with no such attribute satisfies no comparison over it.
fn compares(
    metadata: &BTreeMap<String, Document>,
    attribute: &FilterAttribute,
    verdict: impl Fn(&Document, &Document) -> bool,
) -> bool {
    metadata
        .get(&attribute.key)
        .is_some_and(|held| verdict(held, &attribute.value))
}

/// [`compares`], for the one comparison a chunk carrying NO attribute of that name satisfies:
/// the absence of the key is itself a match, so the comparison is applied only where the
/// chunk does carry it.
fn absent_or(
    metadata: &BTreeMap<String, Document>,
    attribute: &FilterAttribute,
    verdict: impl Fn(&Document, &Document) -> bool,
) -> bool {
    metadata
        .get(&attribute.key)
        .is_none_or(|held| verdict(held, &attribute.value))
}

/// Whether two attribute values are the same value: compared as text, as a number or as
/// a flag, and otherwise not the same.
fn same_value(held: &Document, value: &Document) -> bool {
    match (held, value) {
        (Document::String(held), Document::String(value)) => held == value,
        (Document::Bool(held), Document::Bool(value)) => held == value,
        _ => match (number(held), number(value)) {
            (Some(held), Some(value)) => held == value,
            _ => false,
        },
    }
}

/// How two attribute values order, for the four range comparisons: numerically when both
/// are numbers, lexicographically when both are text, and `None` when they cannot be
/// compared at all.
fn ordering(held: &Document, value: &Document) -> Option<::std::cmp::Ordering> {
    if let (Some(held), Some(value)) = (number(held), number(value)) {
        return held.partial_cmp(&value);
    }
    match (text(held), text(value)) {
        (Some(held), Some(value)) => Some(held.cmp(value)),
        _ => None,
    }
}

/// The text one attribute value carries, or `None` for a value that is not text.
fn text(value: &Document) -> Option<&str> {
    match value {
        Document::String(text) => Some(text.as_str()),
        _ => None,
    }
}

/// The number one attribute value carries, or `None` for a value that is not a number.
fn number(value: &Document) -> Option<f64> {
    match value {
        Document::Number(Number::PosInt(unsigned)) => Some(*unsigned as f64),
        Document::Number(Number::NegInt(signed)) => Some(*signed as f64),
        Document::Number(Number::Float(float)) => Some(*float),
        _ => None,
    }
}

/// The items one attribute value carries, or `None` for a value that is not a list.
fn items(value: &Document) -> Option<&[Document]> {
    match value {
        Document::Array(items) => Some(items.as_slice()),
        _ => None,
    }
}
