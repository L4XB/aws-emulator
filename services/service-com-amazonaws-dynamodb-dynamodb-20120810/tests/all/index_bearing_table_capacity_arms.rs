// SPDX-License-Identifier: CC0-1.0

//! What a client that creates a table WITH its secondary indexes in one call observes, and
//! what the writes it then sends report about those indexes.
//!
//! Three rules are pinned here, each over a set of inputs rather than one example:
//!
//! 1. a `CreateTable` that declares secondary indexes answers the table `CREATING` with
//!    every global secondary index `IndexStatus` `CREATING` — and with no `Backfilling`
//!    member at all, because "for indexes that were created during a `CreateTable`
//!    operation, the `Backfilling` attribute does not appear in the `DescribeTable`
//!    output" — and a client polling `DescribeTable` then finds the table `ACTIVE` with
//!    every one of those indexes `ACTIVE`, whatever the shape of the table it created;
//! 2. from then on the table and its indexes serve requests: an item written to it reads
//!    back through `GetItem` and through a `Query` on the global secondary index;
//! 3. and with `ReturnConsumedCapacity=INDEXES` every write reports the capacity it took
//!    on the table and on each index whose stored entry it CHANGED — which follows the
//!    item the write carries and not how many items the table already holds, and which
//!    for an `UpdateItem` follows what the update changes IN that index: moving an index
//!    key costs at least what rewriting a projected attribute costs, and an attribute an
//!    index neither keys nor projects costs that index nothing at all.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's
//! front doors use, and every wait is a poll for the condition rather than a sleep.

use serde_json::{json, Value};

use crate::emulator::{emulator, index_named, ok, table_when, REGION};

/// The attribute every row's item carries a kilobyte of, so a write's cost is the item's
/// and not the attribute name's.
const FILLER: usize = 1024;

/// One row of the table shapes: a `CreateTable` body that declares secondary indexes,
/// with the names of the indexes it declares.
struct Shape {
    case: &'static str,
    create: Value,
    global: &'static [&'static str],
    local: &'static [&'static str],
}

/// The key schema and attribute definitions every shape below shares: a partition and a
/// sort key, a global index key, and a local index sort key.
fn declarations() -> Value {
    json!({
        "KeySchema": [
            {"AttributeName": "pk", "KeyType": "HASH"},
            {"AttributeName": "sk", "KeyType": "RANGE"},
        ],
        "AttributeDefinitions": [
            {"AttributeName": "pk", "AttributeType": "S"},
            {"AttributeName": "sk", "AttributeType": "S"},
            {"AttributeName": "gpk", "AttributeType": "S"},
            {"AttributeName": "lsk", "AttributeType": "N"},
        ],
    })
}

/// A `CreateTable` body from the shared declarations plus `extra`.
fn create_body(extra: Value) -> Value {
    let mut body = declarations();
    let map = body.as_object_mut().expect("the declarations are an object");
    for (name, value) in extra.as_object().expect("the extra members are an object") {
        map.insert(name.clone(), value.clone());
    }
    body
}

/// A global secondary index on `gpk` with the given projection.
fn global_index(name: &str, projection: Value) -> Value {
    json!({
        "IndexName": name,
        "KeySchema": [{"AttributeName": "gpk", "KeyType": "HASH"}],
        "Projection": projection,
    })
}

/// A local secondary index on the table's partition key and `lsk`, with the given
/// projection.
fn local_index(name: &str, projection: Value) -> Value {
    json!({
        "IndexName": name,
        "KeySchema": [
            {"AttributeName": "pk", "KeyType": "HASH"},
            {"AttributeName": "lsk", "KeyType": "RANGE"},
        ],
        "Projection": projection,
    })
}

/// The projection naming one non-key attribute, the form a client uses to keep an index
/// narrow.
fn include_proj() -> Value {
    json!({"ProjectionType": "INCLUDE", "NonKeyAttributes": ["proj"]})
}

/// The rows: table shapes that declare their secondary indexes in the create itself,
/// spanning the capacity mode, the projection of each index, the kind of index declared
/// and how many of them there are.
fn shapes() -> Vec<Shape> {
    vec![
        Shape {
            case: "on demand, one global INCLUDE index beside one local INCLUDE index",
            create: create_body(json!({
                "BillingMode": "PAY_PER_REQUEST",
                "GlobalSecondaryIndexes": [global_index("gsi1", include_proj())],
                "LocalSecondaryIndexes": [local_index("lsi1", include_proj())],
            })),
            global: &["gsi1"],
            local: &["lsi1"],
        },
        Shape {
            case: "on demand, one global ALL index beside one local ALL index",
            create: create_body(json!({
                "BillingMode": "PAY_PER_REQUEST",
                "GlobalSecondaryIndexes": [global_index("gsi1", json!({"ProjectionType": "ALL"}))],
                "LocalSecondaryIndexes": [local_index("lsi1", json!({"ProjectionType": "ALL"}))],
            })),
            global: &["gsi1"],
            local: &["lsi1"],
        },
        Shape {
            case: "provisioned, one global KEYS_ONLY index beside one local INCLUDE index",
            create: create_body(json!({
                "BillingMode": "PROVISIONED",
                "ProvisionedThroughput": {"ReadCapacityUnits": 5, "WriteCapacityUnits": 5},
                "GlobalSecondaryIndexes": [{
                    "IndexName": "gsi1",
                    "KeySchema": [{"AttributeName": "gpk", "KeyType": "HASH"}],
                    "Projection": {"ProjectionType": "KEYS_ONLY"},
                    "ProvisionedThroughput": {"ReadCapacityUnits": 2, "WriteCapacityUnits": 2},
                }],
                "LocalSecondaryIndexes": [local_index("lsi1", include_proj())],
            })),
            global: &["gsi1"],
            local: &["lsi1"],
        },
        Shape {
            case: "provisioned, two global indexes and no local one",
            create: create_body(json!({
                "BillingMode": "PROVISIONED",
                "ProvisionedThroughput": {"ReadCapacityUnits": 4, "WriteCapacityUnits": 4},
                "GlobalSecondaryIndexes": [
                    {
                        "IndexName": "gsi1",
                        "KeySchema": [{"AttributeName": "gpk", "KeyType": "HASH"}],
                        "Projection": {"ProjectionType": "ALL"},
                        "ProvisionedThroughput": {
                            "ReadCapacityUnits": 1,
                            "WriteCapacityUnits": 1,
                        },
                    },
                    {
                        "IndexName": "gsi2",
                        "KeySchema": [
                            {"AttributeName": "gpk", "KeyType": "HASH"},
                            {"AttributeName": "lsk", "KeyType": "RANGE"},
                        ],
                        "Projection": {"ProjectionType": "INCLUDE", "NonKeyAttributes": ["proj"]},
                        "ProvisionedThroughput": {
                            "ReadCapacityUnits": 1,
                            "WriteCapacityUnits": 1,
                        },
                    },
                ],
            })),
            global: &["gsi1", "gsi2"],
            local: &[],
        },
    ]
}

/// The item one row writes, keyed by `pk`/`sk` and carrying every index key, the
/// projected attribute and one attribute no index keeps.
fn item(pk: &str, sk: &str) -> Value {
    json!({
        "pk": {"S": pk},
        "sk": {"S": sk},
        "gpk": {"S": format!("g-{pk}")},
        "lsk": {"N": "1"},
        "proj": {"S": "projected"},
        "spare": {"S": "x".repeat(FILLER)},
    })
}

/// The `{index name -> CapacityUnits}` pairs a `ConsumedCapacity` member carries, in name
/// order, and an empty vector when the member is absent.
fn index_units(consumed: &Value, member: &str) -> Vec<(String, f64)> {
    let mut entries: Vec<(String, f64)> = consumed
        .get(member)
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .map(|(name, capacity)| {
                    (
                        name.clone(),
                        capacity["CapacityUnits"].as_f64().unwrap_or(f64::NAN),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    entries
}

/// What one index was charged by a write, or `None` when that write charged it nothing.
fn charged(consumed: &Value, member: &str, index: &str) -> Option<f64> {
    index_units(consumed, member)
        .into_iter()
        .find(|(name, _)| name == index)
        .map(|(_, units)| units)
}

#[tokio::test]
async fn a_table_created_with_its_indexes_settles_with_every_index_active() {
    for (position, shape) in shapes().into_iter().enumerate() {
        let router = emulator();
        let case = shape.case;
        let name = format!("Indexed{position}");
        let mut body = shape.create.clone();
        body["TableName"] = json!(&name);

        // The create answers the transient state: the table CREATING, each global index
        // CREATING, and each local index described without a status of its own, which the
        // model gives only to the global ones.
        let created = ok(&router, "CreateTable", body).await["TableDescription"].clone();
        assert_eq!(
            created["TableStatus"],
            json!("CREATING"),
            "case {case:?}: the create must report the table CREATING, got {created}"
        );
        for index in shape.global {
            let described = index_named(&created, index);
            assert_eq!(
                described["IndexStatus"],
                json!("CREATING"),
                "case {case:?}: index {index} must be reported CREATING by the create, got \
                 {described}"
            );
            assert!(
                described.get("Backfilling").is_none(),
                "case {case:?}: an index created with the table carries no Backfilling \
                 member, got {described}"
            );
        }
        let locals = created["LocalSecondaryIndexes"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            locals.len(),
            shape.local.len(),
            "case {case:?}: the create must describe every local index it declared, got \
             {created}"
        );

        // The poll a client runs after the create: DescribeTable until the table is ACTIVE
        // with every one of its global indexes ACTIVE.
        let wanted: Vec<String> = shape.global.iter().map(|name| (*name).to_string()).collect();
        let settled = table_when(&router, case, REGION, &name, |table| {
            table["TableStatus"] == json!("ACTIVE")
                && wanted.iter().all(|index| {
                    index_named(table, index)["IndexStatus"] == json!("ACTIVE")
                })
        })
        .await;
        for index in shape.global {
            let described = index_named(&settled, index);
            assert_eq!(
                described["IndexStatus"],
                json!("ACTIVE"),
                "case {case:?}: index {index} must be ACTIVE once the table has settled, got \
                 {described}"
            );
            assert!(
                described.get("Backfilling").is_none(),
                "case {case:?}: a settled index created with the table carries no Backfilling \
                 member, got {described}"
            );
            assert!(
                described["IndexArn"]
                    .as_str()
                    .unwrap_or_default()
                    .ends_with(&format!("table/{name}/index/{index}")),
                "case {case:?}: index {index} must report its own ARN, got {described}"
            );
        }
        assert_eq!(
            settled["LocalSecondaryIndexes"]
                .as_array()
                .map(Vec::len)
                .unwrap_or_default(),
            shape.local.len(),
            "case {case:?}: the settled table must still describe every local index, got \
             {settled}"
        );

        // ...and the table the poll reported settled serves the data plane, through its
        // own key and through the global index the client waited for.
        let written = item("p1", "s1");
        ok(
            &router,
            "PutItem",
            json!({"TableName": &name, "Item": written.clone()}),
        )
        .await;
        let fetched = ok(
            &router,
            "GetItem",
            json!({
                "TableName": &name,
                "Key": {"pk": {"S": "p1"}, "sk": {"S": "s1"}},
                "ConsistentRead": true,
            }),
        )
        .await;
        assert_eq!(
            fetched["Item"], written,
            "case {case:?}: the settled table must serve the item written into it, got \
             {fetched}"
        );
        let queried = ok(
            &router,
            "Query",
            json!({
                "TableName": &name,
                "IndexName": shape.global[0],
                "KeyConditionExpression": "gpk = :g",
                "ExpressionAttributeValues": {":g": {"S": "g-p1"}},
            }),
        )
        .await;
        assert_eq!(
            queried["Count"],
            json!(1),
            "case {case:?}: the index the client waited for must answer a query over the \
             item, got {queried}"
        );
    }
}

#[tokio::test]
async fn the_index_arms_of_a_write_follow_the_item_and_not_the_item_estate() {
    let router = emulator();
    let shape = shapes().remove(0);
    let name = "EstateIndexed";
    let mut body = shape.create.clone();
    body["TableName"] = json!(name);
    ok(&router, "CreateTable", body).await;
    table_when(&router, shape.case, REGION, name, |table| {
        table["TableStatus"] == json!("ACTIVE")
            && index_named(table, "gsi1")["IndexStatus"] == json!("ACTIVE")
    })
    .await;

    // The rows: the same write measured against an item estate of growing size. Each row
    // seeds the estate up to its size with items of the same shape, then measures one
    // insert and the delete that takes it back out.
    let mut measured: Vec<(usize, Value, Value)> = Vec::new();
    let mut seeded = 0usize;
    for estate in [0usize, 25, 100] {
        while seeded < estate {
            let batch: Vec<Value> = (0..5)
                .map(|offset| {
                    json!({"PutRequest": {"Item": item(
                        &format!("seed{:04}", seeded + offset),
                        "s0",
                    )}})
                })
                .collect();
            seeded += 5;
            ok(
                &router,
                "BatchWriteItem",
                json!({"RequestItems": {name: batch}}),
            )
            .await;
        }

        let key = format!("probe{estate:04}");
        let put = ok(
            &router,
            "BatchWriteItem",
            json!({
                "RequestItems": {name: [{"PutRequest": {"Item": item(&key, "s0")}}]},
                "ReturnConsumedCapacity": "INDEXES",
            }),
        )
        .await["ConsumedCapacity"][0]
            .clone();
        let removed = ok(
            &router,
            "DeleteItem",
            json!({
                "TableName": name,
                "Key": {"pk": {"S": &key}, "sk": {"S": "s0"}},
                "ReturnConsumedCapacity": "INDEXES",
            }),
        )
        .await["ConsumedCapacity"]
            .clone();
        measured.push((estate, put, removed));
    }

    let (first_estate, first_put, first_delete) = measured[0].clone();
    for (estate, put, removed) in &measured {
        // Both indexes gain an entry for a new item, and lose it when the item goes.
        for (what, consumed) in [("a put", put), ("a delete", removed)] {
            assert!(
                charged(consumed, "GlobalSecondaryIndexes", "gsi1").unwrap_or_default() > 0.0,
                "case {what} with {estate} items stored: the global index whose entry the \
                 write changes must be charged, got {consumed}"
            );
            assert!(
                charged(consumed, "LocalSecondaryIndexes", "lsi1").unwrap_or_default() > 0.0,
                "case {what} with {estate} items stored: the local index whose entry the \
                 write changes must be charged, got {consumed}"
            );
            assert_eq!(
                consumed["CapacityUnits"].as_f64(),
                Some(
                    consumed["Table"]["CapacityUnits"].as_f64().unwrap_or_default()
                        + index_units(consumed, "GlobalSecondaryIndexes")
                            .iter()
                            .map(|(_, units)| units)
                            .sum::<f64>()
                        + index_units(consumed, "LocalSecondaryIndexes")
                            .iter()
                            .map(|(_, units)| units)
                            .sum::<f64>()
                ),
                "case {what} with {estate} items stored: the aggregate is the table's units \
                 plus every charged index's, got {consumed}"
            );
        }
        // ...and what the write cost does not depend on how much the table already holds.
        assert_eq!(
            (
                put["Table"]["CapacityUnits"].as_f64(),
                index_units(put, "GlobalSecondaryIndexes"),
                index_units(put, "LocalSecondaryIndexes"),
            ),
            (
                first_put["Table"]["CapacityUnits"].as_f64(),
                index_units(&first_put, "GlobalSecondaryIndexes"),
                index_units(&first_put, "LocalSecondaryIndexes"),
            ),
            "case a put with {estate} items stored: the arms must be what they were with \
             {first_estate} items stored, got {put} against {first_put}"
        );
        assert_eq!(
            (
                removed["Table"]["CapacityUnits"].as_f64(),
                index_units(removed, "GlobalSecondaryIndexes"),
                index_units(removed, "LocalSecondaryIndexes"),
            ),
            (
                first_delete["Table"]["CapacityUnits"].as_f64(),
                index_units(&first_delete, "GlobalSecondaryIndexes"),
                index_units(&first_delete, "LocalSecondaryIndexes"),
            ),
            "case a delete with {estate} items stored: the arms must be what they were with \
             {first_estate} items stored, got {removed} against {first_delete}"
        );
    }
}

#[tokio::test]
async fn an_update_charges_each_index_by_what_it_changes_in_that_index() {
    let router = emulator();
    let shape = shapes().remove(0);
    let name = "LadderIndexed";
    let mut body = shape.create.clone();
    body["TableName"] = json!(name);
    ok(&router, "CreateTable", body).await;
    table_when(&router, shape.case, REGION, name, |table| {
        table["TableStatus"] == json!("ACTIVE")
            && index_named(table, "gsi1")["IndexStatus"] == json!("ACTIVE")
    })
    .await;

    // The rows: one update per kind of change, each on its own item so no row depends on
    // the one before it. `global`/`local` say whether that index's stored entry changes.
    let rows: [(&str, &str, Value, bool, bool); 4] = [
        (
            "moving the global index key",
            "SET gpk = :v",
            json!({":v": {"S": "g-moved"}}),
            true,
            false,
        ),
        (
            "moving the local index sort key",
            "SET lsk = :v",
            json!({":v": {"N": "2"}}),
            false,
            true,
        ),
        (
            "rewriting the attribute both indexes project",
            "SET proj = :v",
            json!({":v": {"S": "rewritten"}}),
            true,
            true,
        ),
        (
            "rewriting an attribute neither index keeps",
            "SET spare = :v",
            json!({":v": {"S": "rewritten"}}),
            false,
            false,
        ),
    ];

    let mut global_arms: Vec<(&str, f64)> = Vec::new();
    for (position, (case, expression, values, global, local)) in rows.into_iter().enumerate() {
        let key = format!("upd{position}");
        ok(
            &router,
            "PutItem",
            json!({"TableName": name, "Item": item(&key, "s0")}),
        )
        .await;
        let consumed = ok(
            &router,
            "UpdateItem",
            json!({
                "TableName": name,
                "Key": {"pk": {"S": &key}, "sk": {"S": "s0"}},
                "UpdateExpression": expression,
                "ExpressionAttributeValues": values,
                "ReturnConsumedCapacity": "INDEXES",
            }),
        )
        .await["ConsumedCapacity"]
            .clone();

        let on_global = charged(&consumed, "GlobalSecondaryIndexes", "gsi1");
        let on_local = charged(&consumed, "LocalSecondaryIndexes", "lsi1");
        assert_eq!(
            on_global.is_some_and(|units| units > 0.0),
            global,
            "case {case:?}: the global index must be charged exactly when the update \
             changes what it stores, got {consumed}"
        );
        assert_eq!(
            on_local.is_some_and(|units| units > 0.0),
            local,
            "case {case:?}: the local index must be charged exactly when the update \
             changes what it stores, got {consumed}"
        );
        assert!(
            consumed["Table"]["CapacityUnits"].as_f64().unwrap_or_default() > 0.0,
            "case {case:?}: the table itself is charged for the write whatever the indexes \
             took, got {consumed}"
        );
        if let Some(units) = on_global {
            global_arms.push((case, units));
        }
    }

    // The ladder: moving the index's own key is at least as dear as rewriting an
    // attribute it merely projects, which in turn is dearer than nothing.
    let moved = global_arms
        .iter()
        .find(|(case, _)| case.contains("global index key"))
        .map(|(_, units)| *units)
        .expect("the update that moves the index key charges that index");
    let rewritten = global_arms
        .iter()
        .find(|(case, _)| case.contains("project"))
        .map(|(_, units)| *units)
        .expect("the update that rewrites a projected attribute charges that index");
    assert!(
        moved >= rewritten && rewritten > 0.0,
        "case the global index ladder: moving the index key must cost at least what \
         rewriting a projected attribute costs, got {moved} against {rewritten}"
    );
}
