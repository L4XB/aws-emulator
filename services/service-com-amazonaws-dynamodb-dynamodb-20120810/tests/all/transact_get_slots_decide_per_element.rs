// SPDX-License-Identifier: CC0-1.0

//! That a `TransactGetItems` decides the `Item` member of EVERY slot on that slot's own read,
//! driven end to end over the wire.
//!
//! RULE under test: an `ItemResponse` carries one optional `Item` member and nothing else
//! (`smithy_query(query="shape", shape="ItemResponse")`), and a `TransactGetItems` get carries it
//! whatever its own read came to, holding the map with nothing in it where that read came to no
//! name-value pair — "if the requested item has no
//! projected attributes, the corresponding ItemResponse object is an empty Map"
//! (`TransactGetItems$Responses`).
//! The map is a fact of the ONE element, so it holds in every position and at every element
//! count, a transaction whose elements ALL came to no pair included: there is no position whose
//! slot is decided by its neighbours.
//!
//! What `transactional_slot_is_empty_without_a_pair` pins beside this file is WHY a single read
//! comes to no pair; what this suite adds is that the answer is per element — the rows differ
//! along the element count (one slot up to the five below) and along which positions came to a
//! pair (none of them, all of them, and either alternation), with each pairless position written
//! through a different reason so one transaction carries several at once.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{emulator, ok};
use crate::table_items::create_active_table;

/// The table every read below addresses.
const TABLE: &str = "pereelementslots";

/// How many elements the widest row submits, which is how many keys the table is seeded for.
const WIDEST: usize = 5;

/// The partition key of the item held at position `at`.
fn held_key(at: usize) -> String {
    format!("held{at}")
}

/// A partition key the table holds NO item under, one per position, so a slot that retrieved
/// nothing can sit beside any other.
fn absent_key(at: usize) -> String {
    format!("gone{at}")
}

/// The item stored under [`held_key`]: attributes of several shapes, so a path can come to nothing
/// inside a map, past the end of a list and through a scalar.
fn stored_item(at: usize) -> Value {
    json!({
        "pk": {"S": held_key(at)},
        "note": {"S": "hello"},
        "doc": {"M": {"leaf": {"S": "deep"}}},
        "parts": {"L": [{"S": "zero"}, {"S": "one"}]},
    })
}

/// The emulator holding that table with one item under each [`held_key`].
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    for at in 0..WIDEST {
        ok(
            &router,
            "PutItem",
            json!({"TableName": TABLE, "Item": stored_item(at)}),
        )
        .await;
    }
    router
}

/// The reasons a get comes to no name-value pair, one per position so a transaction carries
/// several reasons at once. Each is a `(key, ProjectionExpression)` pair over position `at`.
fn pairless_read(at: usize) -> (String, String) {
    match at % 5 {
        // An attribute the retrieved item does not hold.
        0 => (held_key(at), "absent".to_string()),
        // A path into a map that holds nothing there.
        1 => (held_key(at), "doc.gap".to_string()),
        // A path past the end of the stored list.
        2 => (held_key(at), "parts[9]".to_string()),
        // A path through a scalar, which holds no member at all.
        3 => (held_key(at), "note.gap".to_string()),
        // A key that retrieved no item: the first clause of the same sentence.
        _ => (absent_key(at), "note".to_string()),
    }
}

/// One `Get` element.
fn element(key: &str, projection: &str) -> Value {
    json!({"Get": {
        "TableName": TABLE,
        "Key": {"pk": {"S": key}},
        "ProjectionExpression": projection,
    }})
}

/// The element at position `at`, and the whole `ItemResponse` it earns: the member holding the map
/// with nothing in it where its read came to no pair, and the member holding the pairs where it
/// came to some.
fn slot(at: usize, comes_to_a_pair: bool) -> (Value, Value) {
    if comes_to_a_pair {
        (
            element(&held_key(at), "note"),
            json!({"Item": {"note": {"S": "hello"}}}),
        )
    } else {
        let (key, projection) = pairless_read(at);
        (element(&key, &projection), json!({"Item": {}}))
    }
}

/// Which positions of a `count`-element transaction come to a pair, by name.
fn comes_to_a_pair(pattern: &str, at: usize) -> bool {
    match pattern {
        "no element comes to a pair" => false,
        "every element comes to a pair" => true,
        "alternating, the first element pairless" => !at.is_multiple_of(2),
        _ => at.is_multiple_of(2),
    }
}

#[tokio::test]
async fn every_slot_reports_the_member_its_own_read_decides() {
    let router = seeded().await;

    for pattern in [
        "no element comes to a pair",
        "every element comes to a pair",
        "alternating, the first element pairless",
        "alternating, the first element paired",
    ] {
        for count in 1..=WIDEST {
            let case = format!("{pattern}, {count} element(s)");
            let (elements, expected): (Vec<Value>, Vec<Value>) = (0..count)
                .map(|at| slot(at, comes_to_a_pair(pattern, at)))
                .unzip();
            let answered = ok(
                &router,
                "TransactGetItems",
                json!({"TransactItems": elements}),
            )
            .await;
            assert_eq!(
                answered["Responses"],
                Value::Array(expected.clone()),
                "case {case:?}: expected the responses {}, got {answered}",
                Value::Array(expected)
            );
        }
    }
}

#[tokio::test]
async fn the_slots_leave_every_stored_item_whole() {
    let router = seeded().await;

    // The reads above report what each projection came to; they neither narrow a stored item nor
    // mint one at a key that held none.
    let elements: Vec<Value> = (0..WIDEST).map(|at| slot(at, false).0).collect();
    ok(
        &router,
        "TransactGetItems",
        json!({"TransactItems": elements}),
    )
    .await;
    for at in 0..WIDEST {
        let whole = ok(
            &router,
            "GetItem",
            json!({
                "TableName": TABLE,
                "Key": {"pk": {"S": held_key(at)}},
                "ConsistentRead": true,
            }),
        )
        .await;
        assert_eq!(
            whole["Item"],
            stored_item(at),
            "case position {at}: the projected read must leave the stored item whole, got {whole}"
        );
        let absent = ok(
            &router,
            "GetItem",
            json!({
                "TableName": TABLE,
                "Key": {"pk": {"S": absent_key(at)}},
                "ConsistentRead": true,
            }),
        )
        .await;
        assert_eq!(
            absent.get("Item"),
            None,
            "case position {at}: the read must not mint the item its slot reported nothing for, \
             got {absent}"
        );
    }
}
