// SPDX-License-Identifier: CC0-1.0

//! WHERE a constraint broken by one of the TAGS a create of the newer families carries is
//! stated, and what it states.
//!
//! The tags of such a request are not read as a member of it the way its own parameters are:
//! they are the ENTRIES of the resource's tag set, carried inside the request's content, and a
//! recorded refusal of one states exactly that position —
//! `content.<the map member>.<the entry's 1-based position>.member.value` — quoting the value it
//! rejected and naming the ONE constraint that value broke. So a caller is pointed at the entry
//! it has to fix rather than at the whole map, and reads back what it submitted there.
//!
//! That is the OTHER rendering of a map-value violation this service states, and which of the
//! two a refusal carries is a property of the OPERATION: the older operations that answer
//! `InvalidParameterException` state one clause at the MAP MEMBER with the value shape's whole
//! declared set ([`super::element_constraints`] owns that form), and the newer delivery and
//! scheduled-query families state the entry form above ([`TAG_ENTRY_INPUTS`] names them, and a
//! request of any other operation is offered no entries at all so it keeps that form).
//! Their other members are untouched by this: a nested scalar of the same create keeps the
//! position the validating walk reported it at.
//!
//! The entries come from the REQUEST, because neither half of such a clause is on a violation:
//! the walk reports a map entry under the key the caller chose and stores the value already
//! elided past its own echo ceiling, while the clause names the entry's POSITION and quotes the
//! value WHOLE. They are read through the shared collecting walk
//! (`service_common::validation::submitted_leaves`, which spells a member path the way the
//! constraint walk spells it) over the request deserialized against the served operation's own
//! input schema, under every bound that walk states — so this is never a second copy of a
//! request's strings, and a body no codec can read yields no entries and leaves the clause the
//! map-member form.
//!
//! The entries are ordered by the path each is reported at, which within one map is its key:
//! the built input holds a map in no order of its own, so the position a clause states is the
//! entry's place in that one order rather than in the order the bytes happened to arrive.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_schema::Schema;
use ::smithy_server_runtime::{DeserializableStruct, ServerHttpProtocol};

/// The member a request carries the TAGS of the resource it is about on, as a violation's path
/// spells it. Source: the model — every input of this service that takes a tag map declares it
/// under this name, whether at the top level or inside a structure it nests.
const TAG_MAP_MEMBER: &str = "tags";

/// What a clause of this class names the request's own content: the tag entries are read out of
/// the request's content rather than off a parameter of the operation, which is the position the
/// recorded refusal states them inside.
const REQUEST_CONTENT: &str = "content";

/// The tag ENTRIES one request carried: each the member path the validating walk reports that
/// entry's VALUE at (`<the map member>.<the key the caller chose>`) and the value itself, in
/// ascending path order.
pub(super) type TagEntries = Vec<(String, String)>;

/// Reads the tag entries of one operation's own input out of a request.
type EntryReader = fn(&dyn ServerHttpProtocol, &RtRequest, &'static Schema) -> TagEntries;

/// The operations whose refusals state a tag value at the ENTRY, each with its own input schema
/// and the reader for that input's type.
///
/// They are the operations of the DELIVERY and SCHEDULED-QUERY families — the ones whose refusal
/// error is the modelled `ValidationException` ([`super::VALIDATION_EXCEPTION_OPERATIONS`]) —
/// that carry a tag map at all: the delivery create, the two delivery puts, and the two
/// scheduled-query writes, whose `destinationConfiguration` nests the tag map of the lookup
/// table a scheduled query's destination would create. Every other operation is absent, which is
/// what leaves its map-value clause stated at the map member: the older tag-taking creates
/// (`CreateLogGroup`, `CreateLogAnomalyDetector`, `CreateLookupTable`, `PutDestination`) and the
/// generic tagging surface answer this service's own parameter error, whose recorded refusals
/// state that form.
///
/// Sorted by operation, which [`submitted_tag_entries`] relies on for `binary_search`.
const TAG_ENTRY_INPUTS: &[(&str, &Schema, EntryReader)] = &[
    (
        "CreateDelivery",
        crate::ops::types::CREATE_DELIVERY_INPUT_SCHEMA,
        read_entries::<crate::ops::types::CreateDeliveryInput>,
    ),
    (
        "CreateScheduledQuery",
        crate::ops::types::CREATE_SCHEDULED_QUERY_INPUT_SCHEMA,
        read_entries::<crate::ops::types::CreateScheduledQueryInput>,
    ),
    (
        "PutDeliveryDestination",
        crate::ops::types::PUT_DELIVERY_DESTINATION_INPUT_SCHEMA,
        read_entries::<crate::ops::types::PutDeliveryDestinationInput>,
    ),
    (
        "PutDeliverySource",
        crate::ops::types::PUT_DELIVERY_SOURCE_INPUT_SCHEMA,
        read_entries::<crate::ops::types::PutDeliverySourceInput>,
    ),
    (
        "UpdateScheduledQuery",
        crate::ops::types::UPDATE_SCHEDULED_QUERY_INPUT_SCHEMA,
        read_entries::<crate::ops::types::UpdateScheduledQueryInput>,
    ),
];

/// The tag entries `req` carries, read as the input of `operation` — and NONE for an operation
/// whose refusals state a map-value clause at the map member ([`TAG_ENTRY_INPUTS`]).
pub(super) fn submitted_tag_entries(
    operation: &str,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> TagEntries {
    TAG_ENTRY_INPUTS
        .binary_search_by_key(&operation, |(served, _schema, _reader)| *served)
        .ok()
        .and_then(|found| TAG_ENTRY_INPUTS.get(found))
        .map_or_else(TagEntries::new, |(_served, schema, reader)| {
            reader(protocol, req, schema)
        })
}

/// Read `req` as the input `I` and keep the leaves that are TAG entries' values.
///
/// The same deserializer the violations came from, so the entries read here are the entries they
/// were found in; a body the codec cannot read, and an input it cannot build, yield none.
fn read_entries<I: DeserializableStruct + ::aws_smithy_schema::serde::SerializableStruct>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    schema: &'static Schema,
) -> TagEntries {
    let Ok(mut deserializer) = protocol.deserialize_input(req, schema) else {
        return TagEntries::new();
    };
    let read = I::deserialize(&mut *deserializer);
    drop(deserializer);
    let Ok(input) = read else {
        return TagEntries::new();
    };
    let mut entries: TagEntries = ::service_common::validation::submitted_leaves(&input, schema)
        .into_iter()
        .filter(|(path, _value)| is_tag_entry(Some(schema), path))
        .collect();
    entries.sort();
    entries
}

/// Whether `path` is the position of one TAG entry's value: a path stepping into a map member
/// this service carries tags on.
///
/// WHICH member a path steps into is the model's answer and not the path's shape
/// ([`super::element_constraints::map_of_entry`]), because a key the caller chose can be spelled
/// like anything — a list element's position included.
fn is_tag_entry(input_schema: Option<&'static Schema>, path: &str) -> bool {
    super::element_constraints::map_of_entry(input_schema, path).is_some_and(is_tag_map)
}

/// Whether the map member at `path` is one a request carries TAGS in: the name the shape
/// declaring it gives it, so a tag map nested inside a structure counts like a top-level one.
pub(super) fn is_tag_map(path: &str) -> bool {
    path.rsplit_once('.')
        .map_or(path, |(_outer, member)| member)
        == TAG_MAP_MEMBER
}

/// The clause a tag value outside its constraints is refused with: the entry's position inside
/// the request's content, the value the request submitted there, and `requirement` — the one
/// constraint that value broke.
///
/// `None` when the entries do not hold the position the violation names, which is every request
/// whose entries this service did not read: the clause then keeps the map-member form
/// ([`super::element_constraints`]).
pub(super) fn entry_clause(
    entries: &TagEntries,
    map: &str,
    path: &str,
    requirement: &str,
) -> Option<String> {
    let value = entries
        .iter()
        .find(|(at, _value)| at == path)
        .map(|(_at, value)| value)?;
    // The entry's place among the entries of the SAME map, in the one order they are held in,
    // counted from one: a sibling map's entries, and the entries of a map nested elsewhere, are
    // not entries of this one.
    let prefix = format!("{map}.");
    let before = entries
        .iter()
        .filter(|(at, _value)| at.starts_with(&prefix) && at.as_str() < path)
        .count();
    let position = before.saturating_add(1);
    Some(super::quoted_clause_at(
        &format!("{REQUEST_CONTENT}.{map}.{position}.member.value"),
        value,
        requirement,
    ))
}

#[cfg(test)]
mod tests {
    use super::{entry_clause, is_tag_map, TagEntries, TAG_ENTRY_INPUTS};

    /// The table is searched with `binary_search`, so it must be sorted and hold no duplicate
    /// operation — and every operation in it must be one whose refusal error is the modelled
    /// `ValidationException`, which is what makes the entry form theirs.
    #[test]
    fn the_entry_input_table_is_sorted_and_names_only_the_newer_families() {
        assert!(
            TAG_ENTRY_INPUTS
                .windows(2)
                .all(|pair| pair[0].0 < pair[1].0),
            "the tag-entry input table must be sorted and hold no duplicate"
        );
        for (operation, _schema, _reader) in TAG_ENTRY_INPUTS {
            assert!(
                super::super::VALIDATION_EXCEPTION_OPERATIONS
                    .binary_search(operation)
                    .is_ok(),
                "case {operation:?}: the entry form belongs to the operations that answer the \
                 modelled validation error"
            );
        }
    }

    /// A tag map is recognised by the name the shape declaring it gives it, so a nested one
    /// counts like a top-level one — and a map of anything else does not.
    #[test]
    fn a_tag_map_is_recognised_wherever_it_is_declared() {
        for (case, member, expected) in [
            ("the top-level map", "tags", true),
            (
                "a map nested in two structures",
                "destinationConfiguration.lookupTableConfiguration.tags",
                true,
            ),
            ("another map of the same surface", "deliverySourceConfiguration", false),
            ("a member whose name merely ends in it", "resourceTags", false),
        ] {
            let stated = is_tag_map(member);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected}, got {stated}"
            );
        }
    }

    /// The clause states the entry's position inside the request content, quotes the value the
    /// request submitted — WHOLE, however long it is — and names the one constraint it broke;
    /// the key the caller chose reaches the message nowhere.
    #[test]
    fn an_entry_clause_states_the_position_and_quotes_the_value() {
        let long = "v".repeat(300);
        let mut entries: TagEntries = vec![
            ("tags.alpha".to_string(), "no*pe".to_string()),
            ("tags.omega".to_string(), long.clone()),
            (
                "destinationConfiguration.lookupTableConfiguration.tags.only".to_string(),
                "no*pe".to_string(),
            ),
        ];
        entries.sort();
        let requirement = "Member must have length less than or equal to 256";
        // (case, the map, the entry's path, the position expected)
        let rows = [
            ("the first entry of the map", "tags", "tags.alpha", 1),
            ("the second entry of the map", "tags", "tags.omega", 2),
            (
                "the only entry of a nested map",
                "destinationConfiguration.lookupTableConfiguration.tags",
                "destinationConfiguration.lookupTableConfiguration.tags.only",
                1,
            ),
        ];
        for (case, map, path, position) in rows {
            let stated = entry_clause(&entries, map, path, requirement);
            let value = entries
                .iter()
                .find(|(at, _value)| at == path)
                .map(|(_at, value)| value.clone())
                .expect("the row names an entry the table holds");
            let expected = format!(
                "Value '{value}' at 'content.{map}.{position}.member.value' failed to satisfy \
                 constraint: {requirement}"
            );
            assert_eq!(
                stated.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
            let key = path.rsplit_once('.').expect("an entry path carries a key").1;
            assert!(
                !stated.is_some_and(|clause| clause.contains(&format!("'{key}'"))),
                "case {case:?}: the key must not be the position the clause names"
            );
        }

        // An entry the request did not carry has no clause of this class, so such a refusal
        // keeps the map-member form.
        assert_eq!(
            entry_clause(&entries, "tags", "tags.absent", requirement),
            None,
            "case \"an entry no request carried\": expected no clause"
        );
        assert_eq!(
            entry_clause(&TagEntries::new(), "tags", "tags.alpha", requirement),
            None,
            "case \"no entries read at all\": expected no clause"
        );
    }
}
