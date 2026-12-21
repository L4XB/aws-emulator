// SPDX-License-Identifier: CC0-1.0

//! What a SINGLE-ITEM read reports: `GetItem`, and the per-element reads of
//! `BatchGetItem` and `TransactGetItems`.
//!
//! Those three differ from `Query` and `Scan` in having no page, no index and no filter:
//! one key addresses one item, so all that is left of what the read REPORTS is the
//! projection the request carried. The projection itself is read by the one reader every
//! read of this service reads it with ([`super::requested_projection`]) and applied by
//! the one that applies it ([`super::project_paths`]); this file is only where the two
//! meet for a single item, so the three handlers state that once rather than three times.
//!
//! What such a read reports of the item and whether the key held one at all are two
//! different facts: whether there is an item at the key decides whether anything is
//! reported, and the projection decides only the CONTENTS of what is reported — the map
//! with nothing in it, when it names no location of the item it was applied to.
//!
//! The `ItemResponse` a TRANSACTIONAL read hands each read back through states what it reports in
//! ONE optional member, and the two readers that answer in that envelope decide it on DIFFERENT
//! facts, because each operation's own output says what its slots mean:
//!
//! * a `TransactGetItems` get CARRIES the member on every slot it answers, holding the map its
//!   read came to — the map with nothing in it for a key that retrieved no item and for an item
//!   whose projection named no location of it alike ([`transact_get_slot_item`]);
//! * a statement of a PartiQL read transaction carries the member wherever its key MATCHED a row,
//!   holding the map its projection came to and the map with nothing in it where that projection
//!   named no location of the row, and leaves it out only where no row matched
//!   ([`statement_slot_item`]).
//!
//! Neither reader transforms the map itself on the way out.
//!
//! A file of its own beside the item store rather than inside it, for the reason the
//! other read modules are: this is about what one REQUEST reports, not about what the
//! store holds. It is re-exported up to `crate::state`, so every caller names it
//! `crate::state::…`.

use super::{project_paths, DocumentPath, Item};

/// The `Item` a single-item read reports: what `projection` names of the item the key
/// addressed, or the whole item when the request named no projection — "If no attribute
/// names are specified, then all attributes are returned"
/// (`Get$ProjectionExpression`).
///
/// Whether there is an item at the key is the ONLY thing that decides whether there is
/// anything to report: "If there is no matching item, GetItem does not return any data and
/// there will be no Item element in the response" (`GetItem`). What the projection names
/// decides only the CONTENTS of what is reported, so an item that was found but whose
/// projection names no location of it is reported as the map with nothing in it that it
/// projected to.
///
/// The same holds for a read that reports its items as a LIST — `Query`, `Scan` and the
/// per-table list of a batched read: an element that projected nothing is still an element.
///
/// What the `ItemResponse` of a TRANSACTIONAL read carries is this same map, under the slot rule
/// its own operation keeps ([`transact_get_slot_item`], [`statement_slot_item`]).
pub fn reported_item(item: Option<Item>, projection: Option<&[DocumentPath]>) -> Option<Item> {
    match (item, projection) {
        (Some(item), Some(paths)) => Some(project_paths(&item, paths)),
        (item, _) => item,
    }
}

/// The `Item` member of the `ItemResponse` a `TransactGetItems` GET reports for one slot, over the
/// item the slot's key addressed and the `projection` it was read under.
///
/// A transactional read answers "one `ItemResponse` per `TransactItems` entry, in the same
/// position" (`TransactGetItems$Responses`), and that envelope carries one `Item` and nothing else
/// (`smithy_query(query="shape", shape="ItemResponse")`) — so the MAP is what a slot reports and
/// the member is always there to hold it: the attributes the get's projection came to, and the map
/// with nothing in it where it came to none. A key that retrieved no item came to none ("if the
/// requested item has no projected attributes, the corresponding ItemResponse object is an empty
/// Map", `TransactGetItems$Responses`), and so did an item whose projection named no location of
/// it; either way the slot's map is empty rather than missing, which is what lets a client index
/// `Responses` positionally and read each slot's map without telling a retrieved-nothing slot from
/// a malformed response.
///
/// The map itself is the single-item read's own ([`reported_item`]), so no two readers narrow one
/// item differently; a statement of a PartiQL read transaction reports its slots on that reader's
/// member rule instead ([`statement_slot_item`]), because its own output documents the member as
/// the optional one the envelope declares.
pub fn transact_get_slot_item(
    item: Option<Item>,
    projection: Option<&[DocumentPath]>,
) -> Option<Item> {
    Some(reported_item(item, projection).unwrap_or_default())
}

/// The `Item` member of the `ItemResponse` one STATEMENT of a PartiQL read transaction reports,
/// over the row its key matched (`None` where it matched none) and the `projection` it selected
/// under.
///
/// `ItemResponse$Item` is optional, with no `@required` and no `@default`
/// (`smithy_query(query="shape", shape="ItemResponse")`), so a member holding the map with nothing
/// in it and no member at all are two different values on the wire — and
/// `ExecuteTransactionOutput$Responses` is documented as "The response to a PartiQL transaction"
/// and nothing more, so nothing makes those two values one answer here. A statement therefore
/// reports the member on the same fact every other reader of one addressed row of this service
/// reports it on ([`reported_item`]): whether its key matched a row. "If there is no matching item,
/// GetItem does not return any data and there will be no Item element in the response" (`GetItem`),
/// so
///
/// * a statement whose key matched a row carries the member, holding the map its projection came
///   to — the map with nothing in it where the projection named no location of that row, which is
///   how a client that projects one attribute reads a sparse row apart from a key holding nothing;
/// * a statement whose key matched no row carries no member at all.
///
/// The projection decides only the CONTENTS of the member, never whether it is there. This is the
/// general rule of the envelope; `TransactGetItems` departs from it on the strength of a clause of
/// its own ([`transact_get_slot_item`]), which is why the two are stated — and reached for — one
/// per operation.
pub fn statement_slot_item(
    item: Option<Item>,
    projection: Option<&[DocumentPath]>,
) -> Option<Item> {
    reported_item(item, projection)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::AttributeValue;

    /// A map of `count` name-value pairs, so a case states how many pairs a read came to rather
    /// than one fixed item.
    fn pairs(count: usize) -> Item {
        (0..count)
            .map(|at| (format!("attr{at}"), AttributeValue::S(format!("v{at}"))))
            .collect()
    }

    /// The names a reported map holds, sorted — what a case compares, because an
    /// `AttributeValue` is a union the model declares no equality on.
    fn names(reported: Option<&Item>) -> Option<Vec<String>> {
        reported.map(|pairs| {
            let mut names: Vec<String> = pairs.keys().cloned().collect();
            names.sort();
            names
        })
    }

    /// One case: what the key held (as the number of pairs the stored item has, `None` for a key
    /// that holds no item), what the read projected (`None` for a whole-item read), the names a
    /// `TransactGetItems` slot's `Item` member carries and the names a PartiQL statement's slot
    /// carries (`None` in either where that reader carries no member at all).
    type Case = (
        &'static str,
        Option<usize>,
        Option<Vec<DocumentPath>>,
        Option<Vec<&'static str>>,
        Option<Vec<&'static str>>,
    );

    /// RULE: each reader of the `ItemResponse` envelope decides its member on its OWN operation's
    /// output. A `TransactGetItems` slot carries it on every get it answers, holding the map that
    /// get came to — the map with nothing in it where it came to no name-value pair at all. A
    /// PartiQL read transaction's statement carries it wherever its key MATCHED a row, holding the
    /// map the projection came to and the map with nothing in it where that projection named no
    /// location of the row, and leaves it out only where no row matched. Where either carries the
    /// member, its CONTENTS are the single-item reader's own map.
    ///
    /// The cases span what the rules generalise over: what the key held (no item, an item of one
    /// pair, an item of several), and what the read projected (the whole item, a projection the
    /// item answers, a projection it answers nothing of, one that answers part of it).
    #[test]
    fn each_transactional_reader_carries_the_member_its_own_rule_calls_for() {
        let answered = DocumentPath::attribute_named("attr0");
        let unanswered = DocumentPath::attribute_named("nowhere");
        let cases: [Case; 7] = [
            (
                "a whole-item read of a key that held no item",
                None,
                None,
                Some(vec![]),
                None,
            ),
            (
                "a whole-item read of an item of one pair",
                Some(1),
                None,
                Some(vec!["attr0"]),
                Some(vec!["attr0"]),
            ),
            (
                "a whole-item read of an item of several pairs",
                Some(4),
                None,
                Some(vec!["attr0", "attr1", "attr2", "attr3"]),
                Some(vec!["attr0", "attr1", "attr2", "attr3"]),
            ),
            (
                "a projected read of a key that held no item",
                None,
                Some(vec![answered.clone()]),
                Some(vec![]),
                None,
            ),
            (
                "a projection naming no location of the item it found",
                Some(1),
                Some(vec![unanswered.clone()]),
                Some(vec![]),
                Some(vec![]),
            ),
            (
                "a projection naming one location of the item it found",
                Some(1),
                Some(vec![answered.clone()]),
                Some(vec!["attr0"]),
                Some(vec!["attr0"]),
            ),
            (
                "a projection naming a location beside one the item does not hold",
                Some(4),
                Some(vec![answered.clone(), unanswered.clone()]),
                Some(vec!["attr0"]),
                Some(vec!["attr0"]),
            ),
        ];
        for (case, held, projection, by_get, by_statement) in cases {
            let stored = held.map(pairs);
            let single = reported_item(stored.clone(), projection.as_deref());
            for (reader, slot, carries) in [
                (
                    "TransactGetItems",
                    transact_get_slot_item(stored.clone(), projection.as_deref()),
                    by_get,
                ),
                (
                    "ExecuteTransaction",
                    statement_slot_item(stored.clone(), projection.as_deref()),
                    by_statement,
                ),
            ] {
                let expected: Option<Vec<String>> =
                    carries.map(|names| names.into_iter().map(str::to_string).collect());
                assert_eq!(
                    names(slot.as_ref()),
                    expected,
                    "case {case:?} ({reader}): expected the slot to carry {expected:?}, got {:?}",
                    names(slot.as_ref())
                );
                // Wherever a reader carries the member over an item it FOUND, its map is the
                // single-item read's own: the readers narrow one item the one way, and differ only
                // in whether a read that found none reports a member at all.
                if slot.is_some() && single.is_some() {
                    assert_eq!(
                        names(slot.as_ref()),
                        names(single.as_ref()),
                        "case {case:?} ({reader}): the member holds the single-item read's own \
                         map, got the slot {:?} and the single-item read {:?}",
                        names(slot.as_ref()),
                        names(single.as_ref())
                    );
                }
            }
        }
    }
}
