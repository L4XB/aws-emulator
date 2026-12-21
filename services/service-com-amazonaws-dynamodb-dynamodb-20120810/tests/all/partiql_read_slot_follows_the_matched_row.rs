// SPDX-License-Identifier: CC0-1.0

//! WHICH fact decides that a slot of a PartiQL READ TRANSACTION carries its `Item` member, driven
//! end to end over the wire — and that the other reader of the same envelope keeps its own,
//! opposite answer.
//!
//! RULE under test: `ItemResponse` carries one optional `Item` member and nothing else, with no
//! `@required` and no `@default` (`smithy_query(query="shape", shape="ItemResponse")`), so the
//! member holding attributes, the member holding the map with nothing in it, and no member at all
//! are THREE different values on the wire; and `ExecuteTransactionOutput$Responses` is documented as
//! "The response to a PartiQL transaction" and nothing more
//! (`smithy_query(query="doc", shape="ExecuteTransactionOutput", member="Responses")`). So a
//! statement of a read transaction carries the member wherever its key MATCHED a row — holding the
//! map its `SELECT` projected to, the map with nothing in it where that projection named no
//! location of the row — and leaves it out only where the key matched no row at all. The
//! projection decides the CONTENTS of the member, never whether it is there, which is what lets a
//! client read an existing row apart from a key that holds nothing whatever it projects.
//!
//! `TransactGetItems` answers the same envelope on a clause of its OWN — "If a requested item could
//! not be retrieved, the corresponding ItemResponse object is Null, or if the requested item has no
//! projected attributes, the corresponding ItemResponse object is an empty Map"
//! (`TransactGetItems$Responses`) — so for THAT reader the found-but-unprojected read is the bare
//! object. Every row below is read through both, so neither reader can take the other's answer.
//!
//! The rows span what the rules generalise over: what the addressed key holds (a row carrying the
//! projected attribute, a row carrying none of it, no row at all), the FORM of the projection (one
//! attribute, one beside an attribute no row holds, only attributes no row holds, a path into a map
//! that holds nothing there, a path past the end of a stored list, a path through a scalar, a key
//! attribute every row holds, the whole row), the key SCHEMA the row is addressed by (a partition
//! key alone and a partition key with a sort key), how the key ARRIVES (spelled into the statement
//! and bound through `Parameters`), and the POSITION of each slot in the transaction. Every
//! expected member is read off the single-item reader rather than written out, so a row states the
//! rule and not one body.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{emulator, ok};
use crate::table_items::create_active_table;

/// The table keyed by a partition key alone, named in lower case so a statement can address it
/// unquoted.
const SOLO: &str = "slotmatchedrowsolo";

/// The table keyed by a partition key and a sort key.
const PAIRED: &str = "slotmatchedrowpaired";

/// The partition every row of these tables shares.
const PARTITION: &str = "p1";

/// What one addressed key holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Holds {
    /// A row carrying every attribute the projections name.
    Carrying,
    /// A row carrying none of them.
    Sparse,
    /// No row at all.
    Nothing,
}

impl Holds {
    const ALL: [Holds; 3] = [Holds::Carrying, Holds::Sparse, Holds::Nothing];

    /// The sort key — and, on the table keyed by a partition alone, the partition — a row of this
    /// kind is written under at `position`: one key per (kind, position) pair, because
    /// "Transaction requests cannot include multiple operations on one item".
    fn key(self, position: usize) -> String {
        let kind = match self {
            Holds::Carrying => "carrying",
            Holds::Sparse => "sparse",
            Holds::Nothing => "nothing",
        };
        format!("{kind}-{position}")
    }
}

/// How many slots a transaction carries here: enough for a slot to sit first, in the middle and
/// last.
const SLOTS: usize = 3;

/// The row a `Carrying` key holds: attributes of several shapes, so a path can come to nothing
/// inside a map, past the end of a list and through a scalar.
fn carrying_row(table: &str, key: &str) -> Value {
    let mut item = json!({
        "attr": {"S": "v1"},
        "doc": {"M": {"leaf": {"S": "deep"}}},
        "parts": {"L": [{"S": "zero"}, {"S": "one"}]},
        "other": {"N": "7"},
    });
    for (name, value) in key_members(table, key) {
        item[name] = value;
    }
    item
}

/// The row a `Sparse` key holds: its key attributes and one attribute no projection below names.
fn sparse_row(table: &str, key: &str) -> Value {
    let mut item = json!({"other": {"N": "7"}});
    for (name, value) in key_members(table, key) {
        item[name] = value;
    }
    item
}

/// The key attributes of `key` in `table`, as the item map spells them.
fn key_members(table: &str, key: &str) -> Vec<(&'static str, Value)> {
    if table == PAIRED {
        vec![
            ("pk", json!({"S": PARTITION})),
            ("sk", json!({"S": key.to_string()})),
        ]
    } else {
        vec![("pk", json!({"S": key.to_string()}))]
    }
}

/// The `Key` member a single-item or transactional read addresses `key` in `table` with.
fn key_of(table: &str, key: &str) -> Value {
    let mut addressed = json!({});
    for (name, value) in key_members(table, key) {
        addressed[name] = value;
    }
    addressed
}

/// The emulator holding both tables, with a row under every `Carrying` and `Sparse` key the rows
/// below address and nothing under the `Nothing` ones.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, SOLO, &[("pk", "HASH", "S")]).await;
    create_active_table(&router, PAIRED, &[("pk", "HASH", "S"), ("sk", "RANGE", "S")]).await;
    for table in [SOLO, PAIRED] {
        for position in 0..SLOTS {
            for (holds, row) in [
                (Holds::Carrying, carrying_row as fn(&str, &str) -> Value),
                (Holds::Sparse, sparse_row as fn(&str, &str) -> Value),
            ] {
                let key = holds.key(position);
                ok(
                    &router,
                    "PutItem",
                    json!({"TableName": table, "Item": row(table, &key)}),
                )
                .await;
            }
        }
    }
    router
}

/// The projections every row is read under, as a `SELECT` list and as a `ProjectionExpression`
/// (the same text: both surfaces name attributes and document paths the one way).
///
/// `None` is the read that projects nothing — `SELECT *` for a statement, a `Get` with no
/// `ProjectionExpression` at all.
fn projections() -> Vec<(&'static str, Option<&'static str>)> {
    vec![
        ("one attribute only the carrying row holds", Some("attr")),
        (
            "that attribute beside one no row holds",
            Some("attr, nowhere"),
        ),
        ("only attributes no row holds", Some("nowhere")),
        (
            "two attributes no row holds",
            Some("nowhere, alsonowhere"),
        ),
        (
            "a path into a map that holds nothing there",
            Some("doc.gap"),
        ),
        ("a path past the end of a stored list", Some("parts[9]")),
        ("a path through a scalar", Some("attr.gap")),
        ("a key attribute every row holds", Some("pk")),
        ("the whole row", None),
    ]
}

/// The `Item` member the SINGLE-ITEM reader reports for `key` under `projection`: the reference
/// every slot below is held to, rather than a body written out by hand.
async fn single_item_member(
    router: &MultiServiceRouter,
    table: &str,
    key: &str,
    projection: Option<&str>,
) -> Option<Value> {
    let mut request = json!({
        "TableName": table,
        "Key": key_of(table, key),
        "ConsistentRead": true,
    });
    if let Some(projection) = projection {
        request["ProjectionExpression"] = Value::String(projection.to_string());
    }
    ok(router, "GetItem", request).await.get("Item").cloned()
}

/// The `Responses` the PartiQL read transaction reports for `keys` under `projection`, with each
/// key spelled into its statement.
async fn selected(
    router: &MultiServiceRouter,
    table: &str,
    keys: &[String],
    projection: Option<&str>,
) -> Value {
    let statements: Vec<Value> = keys
        .iter()
        .map(|key| json!({"Statement": statement_text(table, key, projection)}))
        .collect();
    ok(
        router,
        "ExecuteTransaction",
        json!({"TransactStatements": statements}),
    )
    .await["Responses"]
        .clone()
}

/// The statement text addressing `key` in `table` under `projection`.
fn statement_text(table: &str, key: &str, projection: Option<&str>) -> String {
    let clause = if table == PAIRED {
        format!("WHERE pk = '{PARTITION}' AND sk = '{key}'")
    } else {
        format!("WHERE pk = '{key}'")
    };
    format!("SELECT {} FROM {table} {clause}", projection.unwrap_or("*"))
}

/// The `Responses` `TransactGetItems` reports for the same reads.
async fn transacted(
    router: &MultiServiceRouter,
    table: &str,
    keys: &[String],
    projection: Option<&str>,
) -> Value {
    let elements: Vec<Value> = keys
        .iter()
        .map(|key| {
            let mut get = json!({"TableName": table, "Key": key_of(table, key)});
            if let Some(projection) = projection {
                get["ProjectionExpression"] = Value::String(projection.to_string());
            }
            json!({"Get": get})
        })
        .collect();
    ok(router, "TransactGetItems", json!({"TransactItems": elements})).await["Responses"].clone()
}

/// The `Item` members of `responses`, one per slot (`None` where the slot carries no member), with
/// an assertion that no slot carries any other member — the whole of what `ItemResponse` declares.
fn members(case: &str, reader: &str, responses: &Value) -> Vec<Option<Value>> {
    let slots = responses.as_array().unwrap_or_else(|| {
        panic!("case {case:?} ({reader}): expected a Responses list, got {responses}")
    });
    slots
        .iter()
        .map(|slot| {
            let object = slot.as_object().unwrap_or_else(|| {
                panic!("case {case:?} ({reader}): each slot is an ItemResponse, got {slot}")
            });
            assert!(
                object.keys().all(|member| member == "Item"),
                "case {case:?} ({reader}): an ItemResponse carries only Item, got {slot}"
            );
            object.get("Item").cloned()
        })
        .collect()
}

/// What a `TransactGetItems` slot carries, given the single-item reader's member: that same map,
/// and the map with nothing in it wherever that reader reported no member at all — this
/// operation's own clause.
fn get_slot(reported: &Option<Value>) -> Option<Value> {
    Some(reported.clone().unwrap_or_else(|| json!({})))
}

#[tokio::test]
async fn a_statement_carries_its_item_member_exactly_where_its_key_matched_a_row() {
    let router = seeded().await;

    // Every slot of a three-slot transaction holds one of the three outcomes, over both key schemas
    // and every projection form: the slot a row sits in, and what its neighbours came to, change
    // nothing about the member it carries.
    let keys: Vec<String> = (0..SLOTS)
        .map(|position| Holds::ALL[position].key(position))
        .collect();
    let rotated: Vec<String> = (0..SLOTS)
        .map(|position| Holds::ALL[(position + 1) % SLOTS].key(position))
        .collect();
    for table in [SOLO, PAIRED] {
        for (projection_case, projection) in projections() {
            for (order, keys) in [("in order", &keys), ("rotated", &rotated)] {
                let case = format!("{table}, {projection_case}, {order}");

                // The reference per slot, read off the single-item reader of the same key and the
                // same projection.
                let mut reported: Vec<Option<Value>> = Vec::with_capacity(keys.len());
                for key in keys {
                    reported.push(single_item_member(&router, table, key, projection).await);
                }

                let answered = selected(&router, table, keys, projection).await;
                let slots = members(&case, "ExecuteTransaction", &answered);
                assert_eq!(
                    slots, reported,
                    "case {case:?} (ExecuteTransaction): a statement carries the member wherever \
                     its key matched a row, holding that read's own map, so the slots must be \
                     {reported:?}, got {answered}"
                );
                for (position, key) in keys.iter().enumerate() {
                    // Stated as the rule itself: the member is there exactly where the key matched
                    // a row, whatever the projection came to.
                    let matched = single_item_member(&router, table, key, None).await.is_some();
                    assert_eq!(
                        slots[position].is_some(),
                        matched,
                        "case {case:?} (ExecuteTransaction): slot {position} addresses {key:?}, \
                         which {} a row, so its Item member must be {}, got {answered}",
                        if matched { "matched" } else { "matched no" },
                        if matched { "present" } else { "absent" }
                    );
                }

                // The other reader of the envelope keeps its own clause over the same reads, so
                // the two rules stay apart.
                let got = transacted(&router, table, keys, projection).await;
                let expected: Vec<Option<Value>> = reported.iter().map(get_slot).collect();
                assert_eq!(
                    members(&case, "TransactGetItems", &got),
                    expected,
                    "case {case:?} (TransactGetItems): a get carries the member only where its \
                     read came to a pair, so the slots must be {expected:?}, got {got}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_bound_key_answers_the_same_member_as_one_spelled_out() {
    let router = seeded().await;

    // The key arrives through `Parameters` instead of being spelled into the statement: what a slot
    // carries follows the row the statement matched, not the form its key arrived in.
    for table in [SOLO, PAIRED] {
        for (projection_case, projection) in projections() {
            let keys: Vec<String> = (0..SLOTS)
                .map(|position| Holds::ALL[position].key(position))
                .collect();
            let case = format!("{table}, {projection_case}, bound through Parameters");
            let statements: Vec<Value> = keys
                .iter()
                .map(|key| {
                    let (clause, parameters) = if table == PAIRED {
                        (
                            "WHERE pk = ? AND sk = ?",
                            json!([{"S": PARTITION}, {"S": key}]),
                        )
                    } else {
                        ("WHERE pk = ?", json!([{"S": key}]))
                    };
                    json!({
                        "Statement": format!(
                            "SELECT {} FROM {table} {clause}",
                            projection.unwrap_or("*")
                        ),
                        "Parameters": parameters,
                    })
                })
                .collect();
            let bound = ok(
                &router,
                "ExecuteTransaction",
                json!({"TransactStatements": statements}),
            )
            .await["Responses"]
                .clone();
            let spelled = selected(&router, table, &keys, projection).await;
            assert_eq!(
                bound, spelled,
                "case {case:?}: a bound key answers what a spelled-out one does, which is \
                 {spelled}, got {bound}"
            );
        }
    }
}

#[tokio::test]
async fn the_read_transactions_leave_every_addressed_key_as_it_was() {
    let router = seeded().await;

    let keys: Vec<String> = (0..SLOTS)
        .map(|position| Holds::ALL[position].key(position))
        .collect();
    for table in [SOLO, PAIRED] {
        for (_, projection) in projections() {
            selected(&router, table, &keys, projection).await;
        }
        // A read reports what a projection came to: the sparse row is still whole, and the key that
        // matched no row was not minted one by being probed.
        let sparse = Holds::Sparse.key(1);
        let whole = ok(
            &router,
            "GetItem",
            json!({"TableName": table, "Key": key_of(table, &sparse), "ConsistentRead": true}),
        )
        .await;
        assert_eq!(
            whole["Item"],
            sparse_row(table, &sparse),
            "case {table:?}: the probing reads must leave the sparse row whole, got {whole}"
        );
        let nothing = Holds::Nothing.key(2);
        let absent = ok(
            &router,
            "GetItem",
            json!({"TableName": table, "Key": key_of(table, &nothing), "ConsistentRead": true}),
        )
        .await;
        assert_eq!(
            absent.get("Item"),
            None,
            "case {table:?}: the probing reads must not mint the row a slot reported absent, got \
             {absent}"
        );
    }
}
