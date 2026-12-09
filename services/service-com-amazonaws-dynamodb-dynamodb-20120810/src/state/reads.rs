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
//! ONE optional member, and the two readers that answer in that envelope state it differently.
//! `TransactGetItems` reports the member only where the get came to at least one pair, so a key
//! that held no item and an item its projection named no location of are alike the slot with no
//! member at all ([`transact_get_item_response_item`]); the PartiQL read transaction reports the
//! member wherever its statement MATCHED a row, even for a row that projected to no pair
//! ([`item_response_item`]). Each reader therefore has its own slot rule, named for the reader that
//! keeps it, and neither function transforms the map it is handed.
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
/// What the `ItemResponse` of a TRANSACTIONAL read carries is this same map; which SLOT SHAPE
/// states it is that reader's own rule ([`transact_get_item_response_item`],
/// [`item_response_item`]).
pub fn reported_item(item: Option<Item>, projection: Option<&[DocumentPath]>) -> Option<Item> {
    match (item, projection) {
        (Some(item), Some(paths)) => Some(project_paths(&item, paths)),
        (item, _) => item,
    }
}

/// The `Item` member of the `ItemResponse` the PartiQL read transaction reports for one slot, over
/// the map `projected` holds: the map itself wherever the slot's statement MATCHED a row — the one
/// with nothing in it included — and `None` where it matched none.
///
/// `ItemResponse` carries one optional `Item` and nothing else
/// (`smithy_query(query="shape", shape="ItemResponse")`), so whether that member is THERE is all a
/// slot has to say which of two conditions it is in, and on THIS reader the two are different
/// answers: a statement that matched no row is the object with nothing in it — no member — while
/// one that matched a row and projected to no attribute carries the member holding the empty map,
/// so a client reading the slots positionally can still tell the key that holds nothing from the
/// row its projection said nothing about.
///
/// `projected` already states which condition a slot is in, because a single-item read reports
/// nothing at all for a key that held no item and the map it projected to for one that did
/// ([`reported_item`]): the ABSENT map is the key that held nothing, the EMPTY map is the
/// projection that named nothing. So the member is that map as it stands — which is also what a
/// read that reports an `Item` member of its own (`GetItem`) or its items as a LIST (`Query`,
/// `Scan`, a batched read's per-table list) reports.
///
/// `TransactGetItems` answers the SAME envelope under its own rule, which collapses the two
/// conditions into one slot with NO member at all
/// ([`transact_get_item_response_item`]): the two readers are stated apart on purpose, so neither
/// reading can be applied to the other reader's wire.
pub fn item_response_item(projected: Option<Item>) -> Option<Item> {
    projected
}

/// The `Item` member of the `ItemResponse` `TransactGetItems` reports for one slot, over the map
/// `projected` holds ([`reported_item`]): the member only where the get came to AT LEAST ONE pair,
/// and no member at all wherever it came to none — the key that held no item and the item whose
/// projection named no location of it alike.
///
/// Every slot of this reader is positional — an `ItemResponse` "corresponds to the TransactGetItem
/// object in the same position" — and the slot a get retrieved nothing for is the `ItemResponse`
/// with nothing in it: "If a requested item could not be retrieved, the corresponding ItemResponse
/// object is Null, or if the requested item has no projected attributes, the corresponding
/// ItemResponse object is an empty Map" (`TransactGetItems$Responses`) — the EMPTY OBJECT is the
/// `ItemResponse` itself, whose only member is optional
/// (`smithy_query(query="shape", shape="ItemResponse")`), so there is no member to carry an empty
/// map in. Absence, not an empty map, is therefore how this reader reports a get that retrieved no
/// pair, and a client pairing `Responses` with its `TransactItems` positionally can tell the slots
/// that retrieved something from the slots that did not by that member alone.
///
/// The PartiQL read transaction answers the same envelope under its own, different rule, where a
/// statement that MATCHED a row carries the member even when the row projected to no pair
/// ([`item_response_item`]): the two readers are stated apart on purpose, so neither reading can be
/// applied to the other reader's wire.
pub fn transact_get_item_response_item(projected: Option<Item>) -> Option<Item> {
    projected.filter(|item| !item.is_empty())
}
