// SPDX-License-Identifier: CC0-1.0

//! That the TWO readers which answer in the `ItemResponse` envelope answer on the SAME slot rule,
//! driven end to end over the wire.
//!
//! RULE under test: `smithy_query(query="shape", shape="ItemResponse")` is one OPTIONAL `Item`
//! member and nothing else, and WHICH reads answer with that member is each OPERATION's own rule: a
//! `TransactGetItems` get carries it whatever the slot's read came to, so an item whose projection
//! named no location of it and a key that retrieved no item alike report the map with nothing in it
//! — while a statement of a PartiQL read transaction carries it
//! wherever its key MATCHED a row, so a key that matched none is the object with no member in
//! it. The two therefore agree on the pairs and on the found-but-unprojected read, and part on the
//! key that holds nothing.
//!
//! Each reader's own axis is driven by a suite of its own — every reason a get comes to no
//! pair and the position of such a get among its neighbours by
//! `transactional_slot_is_empty_without_a_pair`, the PartiQL rows by `item_response_projected_pairs`
//! — and what a reader whose answer IS the projected map does instead (`GetItem`,
//! `BatchGetItem` and the list elements of `Query` and `Scan`) by
//! `projected_item_member_absence`. What is pinned HERE is only which object each envelope
//! reader answers with, over rows that differ in how many of the named attributes the item
//! holds (none, one of two, all) and in whether the key addressed holds an item at all.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{emulator, ok};
use crate::table_items::create_active_table;

/// The table both readers below address: one string partition key, named in lower case so a
/// PartiQL statement can address it unquoted.
const TABLE: &str = "envelopereaders";

/// The item the projections are applied to.
fn stored_item() -> Value {
    json!({"pk": {"S": "seed"}, "note": {"S": "hello"}, "tally": {"N": "3"}})
}

/// The emulator holding that table and that item.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": TABLE, "Item": stored_item()}),
    )
    .await;
    router
}

/// One row: the case, the attributes both readers are asked for, the partition they address, and
/// the whole `ItemResponse` object each must report — one per reader, so a reader that drifted onto
/// the other's rule would fail here.
struct Row {
    case: &'static str,
    attributes: &'static str,
    partition: &'static str,
    /// What `TransactGetItems` answers for this read.
    got: Value,
    /// What the PartiQL read transaction answers for the same read.
    selected: Value,
}

/// The rows, over how many of the named attributes the addressed item holds.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "none of the named attributes",
            attributes: "absent",
            partition: "seed",
            got: json!({"Item": {}}),
            selected: json!({"Item": {}}),
        },
        Row {
            case: "none of two named attributes",
            attributes: "absent, vanished",
            partition: "seed",
            got: json!({"Item": {}}),
            selected: json!({"Item": {}}),
        },
        Row {
            case: "an attribute of a key that holds no item",
            attributes: "note",
            partition: "nothing",
            got: json!({"Item": {}}),
            selected: json!({}),
        },
        Row {
            case: "one of two named attributes",
            attributes: "note, absent",
            partition: "seed",
            got: json!({"Item": {"note": {"S": "hello"}}}),
            selected: json!({"Item": {"note": {"S": "hello"}}}),
        },
        Row {
            case: "both named attributes",
            attributes: "note, tally",
            partition: "seed",
            got: json!({"Item": {"note": {"S": "hello"}, "tally": {"N": "3"}}}),
            selected: json!({"Item": {"note": {"S": "hello"}, "tally": {"N": "3"}}}),
        },
    ]
}

#[tokio::test]
async fn each_reader_of_the_item_response_envelope_reports_its_own_object() {
    let router = seeded().await;

    for row in rows() {
        let got = ok(
            &router,
            "TransactGetItems",
            json!({"TransactItems": [{"Get": {
                "TableName": TABLE,
                "Key": {"pk": {"S": row.partition}},
                "ProjectionExpression": row.attributes,
            }}]}),
        )
        .await;
        let selected = ok(
            &router,
            "ExecuteTransaction",
            json!({"TransactStatements": [{"Statement": format!(
                "SELECT {} FROM {TABLE} WHERE pk = '{}'",
                row.attributes, row.partition
            )}]}),
        )
        .await;
        for (reader, answered, expected) in [
            ("TransactGetItems", &got, row.got.clone()),
            ("ExecuteTransaction", &selected, row.selected.clone()),
        ] {
            assert_eq!(
                answered["Responses"],
                json!([expected.clone()]),
                "case {:?} ({reader}): expected the responses [{expected}], got {answered}",
                row.case,
            );
        }
    }

    // Neither reader narrows what the store holds, so the item the unprojected reads above were
    // read from is still whole.
    let whole = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "seed"}}}),
    )
    .await;
    assert_eq!(
        whole["Item"],
        stored_item(),
        "the projected reads must leave the stored item whole, got {whole}"
    );
}
