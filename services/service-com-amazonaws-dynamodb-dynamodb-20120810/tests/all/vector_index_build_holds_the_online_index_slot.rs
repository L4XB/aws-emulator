// SPDX-License-Identifier: CC0-1.0

//! That a vector index being BUILT holds the table's single online-index slot for every phase
//! of that build, and gives it back only once the build has settled. Driven over the wire
//! (`POST /` with `X-Amz-Target: DynamoDB_20120810.<Operation>`).
//!
//! RULE: while any index of a table is still being created, a further `UpdateTable` that
//! creates or deletes ANOTHER index of that table is past the limit on how many of a table's
//! indexes may be created or deleted at once, so it is refused with the modelled client error
//! `LimitExceededException` — HTTP 400
//! (`smithy_query(query="operation",operation="UpdateTable")` lists it beside
//! `ResourceInUseException` and `ResourceNotFoundException`) — carrying that limit's own fixed
//! sentence, and the refusal writes nothing: the table's index set is exactly the one it had.
//! The limit is held by the index's whole BUILD, so it is in force while the index's resources
//! are being allocated (`IndexStatus` `CREATING` with no `Backfilling`) and while it is reading
//! the items the table already held (`Backfilling` true), whatever phase the table's own update
//! is in; once the build has settled (`IndexStatus` `ACTIVE`) the very same call is SERVED.
//!
//! The rows span what the rule generalises over: the PHASE of the build the second call
//! arrives in, crossed with WHAT that call asks for — the create of another vector index and
//! the delete of a settled sibling, each of them a second online-index action on a table that
//! already has one running.
//!
//! What this adds to the suites beside it: `vector_index_lifecycle_refusals` pins the refusal
//! CLASS for a second change and `index_build_outlasts_the_table_update` pins that the build
//! outlasts the table's own update; here the subject is the slot itself — the limit over every
//! phase of one build, and that the refused call becomes a served one once that build ends.
//! The delete of the index BEING built, which cancels the build rather than asking for a
//! second one, is `vector_index_build_phases`'.
//!
//! Every wait is the harness's bounded poll for the CONDITION it waits on, so nothing here
//! depends on how fast the host runs.

use serde_json::{json, Value};

use crate::emulator::{
    call, describe_when_active, emulator, error_code, message, ok, table_when, REGION,
};

/// AWS's fixed sentence for the limit on how many of a table's indexes may be created or
/// deleted at once: it states the limit and nothing of the table, the index or the request, so
/// it is reproduced verbatim.
const ONLINE_INDEX_LIMIT_MESSAGE: &str =
    "Subscriber limit exceeded: Only 1 online index can be created or deleted simultaneously \
     per table";

/// The index declared WITH the table, so every row has a SETTLED sibling to try to delete.
const SIBLING: &str = "vidx-settled";

/// The index whose build holds the table's online-index slot throughout.
const BUILDING: &str = "vidx-a";

/// The index the second call tries to add, refused for as long as `BUILDING` is being built and
/// served once it has settled.
const SECOND: &str = "vidx-b";

/// One vector index declaration over the `emb` attribute. Every vector index over one attribute
/// shares that attribute's dimension count, so each states four.
fn vector_index(name: &str, distance: &str) -> Value {
    json!({
        "IndexName": name,
        "VectorAttribute": {"AttributeName": "emb"},
        "Dimensions": 4,
        "DistanceFunction": distance,
        "Projection": {"ProjectionType": "ALL"},
    })
}

/// The `UpdateTable` body that adds `index` as a vector index of `table`.
fn add(table: &str, index: &str, distance: &str) -> Value {
    json!({"TableName": table, "VectorIndexUpdates": [{"Create": vector_index(index, distance)}]})
}

/// The `UpdateTable` body that asks for the vector index `index` of `table` to be deleted.
fn remove(table: &str, index: &str) -> Value {
    json!({"TableName": table, "VectorIndexUpdates": [{"Delete": {"IndexName": index}}]})
}

/// The description a table reports for one of its vector indexes, or `Value::Null` where it
/// carries no index by that name.
fn entry(description: &Value, index: &str) -> Value {
    description["VectorIndexes"]
        .as_array()
        .and_then(|indexes| {
            indexes
                .iter()
                .find(|reported| reported["IndexName"] == json!(index))
                .cloned()
        })
        .unwrap_or(Value::Null)
}

/// Every vector index name a table description lists, sorted — what a refusal must leave
/// untouched.
fn index_names(description: &Value) -> Vec<String> {
    let mut names: Vec<String> = description["VectorIndexes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|index| index["IndexName"].as_str().map(ToString::to_string))
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn a_building_vector_index_holds_the_tables_one_online_index_slot() {
    let router = emulator();
    let table = "VectorOnlineIndexSlot";
    // An on-demand table — the capacity mode a vector index needs — carrying one SETTLED vector
    // index and holding items, so the index added next has something to read and therefore a
    // backfilling phase of its own to be observed in.
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": table,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "VectorIndexes": [vector_index(SIBLING, "COSINE")],
        }),
    )
    .await;
    describe_when_active(&router, "the table the slot belongs to", table).await;
    for item in 0..3 {
        ok(
            &router,
            "PutItem",
            json!({
                "TableName": table,
                "Item": {
                    "pk": {"S": format!("k{item}")},
                    "emb": {"L": [{"N": "1"}, {"N": "0"}, {"N": "0"}, {"N": "0"}]},
                },
            }),
        )
        .await;
    }

    // The call that takes the slot: the index it adds is reported CREATING, with nothing of the
    // table read yet, so this is the resource-allocation phase.
    let accepted = ok(&router, "UpdateTable", add(table, BUILDING, "EUCLIDEAN")).await;
    let building = entry(&accepted["TableDescription"], BUILDING);
    assert_eq!(
        (
            accepted["TableDescription"]["TableStatus"].clone(),
            building["IndexStatus"].clone(),
            building["Backfilling"].clone(),
        ),
        (json!("UPDATING"), json!("CREATING"), Value::Null),
        "case \"the call that takes the slot\": expected the added index reported as being \
         built with nothing read yet, got {accepted}"
    );

    // The index set every refusal below must leave exactly as it is.
    let untouched = vec![BUILDING.to_string(), SIBLING.to_string()];

    // Rows: the PHASE of the build, crossed with WHAT the second call asks for. The phases are
    // driven in the order one build passes through them, and each is reached by polling for the
    // CONDITION that names it.
    for (phase, reach) in [
        ("while its resources are being allocated", false),
        ("while it is reading the items the table held", true),
    ] {
        if reach {
            let described = table_when(&router, phase, REGION, table, |table| {
                entry(table, BUILDING)["Backfilling"] == json!(true)
            })
            .await;
            assert_eq!(
                entry(&described, BUILDING)["IndexStatus"],
                json!("CREATING"),
                "case {phase:?}: an index reading the table's items is still being built, got \
                 {described}"
            );
        }

        for (change, request) in [
            ("the create of another vector index", add(table, SECOND, "COSINE")),
            ("the delete of the settled sibling", remove(table, SIBLING)),
        ] {
            let (status, body) = call(&router, "UpdateTable", request).await;
            assert_eq!(
                (status, error_code(&body), message(&body)),
                (
                    400,
                    "LimitExceededException".to_string(),
                    ONLINE_INDEX_LIMIT_MESSAGE.to_string(),
                ),
                "case {phase:?}, change {change:?}: expected the per-table online-index limit \
                 and its own sentence, got {status} with {body}"
            );

            // ...and the refused call wrote nothing: the table carries the index it was
            // building and its settled sibling, and neither more nor fewer.
            let described = ok(&router, "DescribeTable", json!({"TableName": table})).await;
            assert_eq!(
                index_names(&described["Table"]),
                untouched,
                "case {phase:?}, change {change:?}: the refusal must leave the index set \
                 unchanged, got {described}"
            );
            assert_eq!(
                entry(&described["Table"], SIBLING)["IndexStatus"],
                json!("ACTIVE"),
                "case {phase:?}, change {change:?}: the refused delete must leave the sibling \
                 serving, got {described}"
            );
        }
    }

    // The slot is given back when the BUILD ends, not when the table's own update settles: the
    // very create refused above is served once the index reports itself ACTIVE.
    let settled = table_when(&router, "the settled build", REGION, table, |table| {
        entry(table, BUILDING)["IndexStatus"] == json!("ACTIVE")
    })
    .await;
    assert_eq!(
        index_names(&settled),
        untouched,
        "case \"the settled build\": the refusals left the index set as it was, got {settled}"
    );
    let served = ok(&router, "UpdateTable", add(table, SECOND, "COSINE")).await;
    assert_eq!(
        (
            served["TableDescription"]["TableStatus"].clone(),
            entry(&served["TableDescription"], SECOND)["IndexStatus"].clone(),
        ),
        (json!("UPDATING"), json!("CREATING")),
        "case \"the settled build\": the same create must be served once the slot is free, got \
         {served}"
    );

    // ...and it is the STORED table that says so: a read of it carries all three indexes, the
    // new one being built.
    let described = ok(&router, "DescribeTable", json!({"TableName": table})).await["Table"].clone();
    assert_eq!(
        (
            index_names(&described),
            entry(&described, SECOND)["IndexStatus"].clone(),
            entry(&described, BUILDING)["IndexStatus"].clone(),
            entry(&described, SIBLING)["IndexStatus"].clone(),
        ),
        (
            vec![
                BUILDING.to_string(),
                SECOND.to_string(),
                SIBLING.to_string()
            ],
            json!("CREATING"),
            json!("ACTIVE"),
            json!("ACTIVE"),
        ),
        "case \"the settled build\": the served create must be read back from the table, got \
         {described}"
    );
}
