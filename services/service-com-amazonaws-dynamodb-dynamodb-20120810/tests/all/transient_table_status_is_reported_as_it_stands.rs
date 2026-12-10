// SPDX-License-Identifier: CC0-1.0

//! That a table's status is DERIVED from the clock, and reported by the call that starts
//! each transition.
//!
//! The rule pinned here:
//!
//! > the status a table reports is read off the instants its lifecycle calls stored, so the
//! > call that starts a transition reports the transient status it opens — "DynamoDB
//! > immediately returns a response with a TableStatus of CREATING" (the `CreateTable` doc),
//! > and a `DeleteTable` answers `DELETING` — and the clock alone settles it: once the span
//! > has elapsed the table is reported `ACTIVE`, or, for a delete, is gone. Nothing is
//! > written to make a transition due and no request has to ask for one: the span is owed
//! > from the call that opened it whether or not anybody looks.
//!
//! What the transient span is FOR is the subject of the two suites beside this one:
//! `tests/all/transient_table_status_gates_the_control_plane.rs` pins the control-plane
//! calls refused while it holds, and `tests/all/transitional_status_span.rs` that it
//! outlasts a caller's own sequence of requests.
//!
//! Rules are asserted over a SET of inputs: both lifecycle transitions, crossed with the
//! shape of the table (on-demand with one partition key, provisioned with a sort key and a
//! global secondary index). Every wait is the shared bounded poll for the condition it waits
//! on, so nothing here depends on how fast the host runs. Every request goes over the wire
//! through the same `MultiServiceRouter` the emulator's front doors use.

use serde_json::{json, Value};

use crate::emulator::{call, describe_when_active, emulator, error_code, ok, table_when, REGION};

/// One row: the shape of the table whose lifecycle is driven.
struct Shape {
    case: &'static str,
    create: Value,
}

/// The shapes: the capacity modes and the secondary indexes a table can carry, since the
/// rule is about the table's own lifecycle and not about what the table holds.
fn shapes() -> Vec<Shape> {
    vec![
        Shape {
            case: "an on-demand table with one partition key",
            create: json!({
                "KeySchema": [{"AttributeName": "Part", "KeyType": "HASH"}],
                "AttributeDefinitions": [{"AttributeName": "Part", "AttributeType": "S"}],
                "BillingMode": "PAY_PER_REQUEST",
            }),
        },
        Shape {
            case: "a provisioned table with a sort key and a global secondary index",
            create: json!({
                "KeySchema": [
                    {"AttributeName": "Part", "KeyType": "HASH"},
                    {"AttributeName": "Sort", "KeyType": "RANGE"},
                ],
                "AttributeDefinitions": [
                    {"AttributeName": "Part", "AttributeType": "S"},
                    {"AttributeName": "Sort", "AttributeType": "N"},
                    {"AttributeName": "Colour", "AttributeType": "S"},
                ],
                "BillingMode": "PROVISIONED",
                "ProvisionedThroughput": {"ReadCapacityUnits": 3, "WriteCapacityUnits": 3},
                "GlobalSecondaryIndexes": [{
                    "IndexName": "ByColour",
                    "KeySchema": [{"AttributeName": "Colour", "KeyType": "HASH"}],
                    "Projection": {"ProjectionType": "ALL"},
                    "ProvisionedThroughput": {"ReadCapacityUnits": 1, "WriteCapacityUnits": 1},
                }],
            }),
        },
    ]
}

/// The body a `CreateTable` of `shape` named `table` is sent with.
fn create_body(shape: &Shape, table: &str) -> Value {
    let mut body = shape.create.clone();
    body["TableName"] = json!(table);
    body
}

#[tokio::test]
async fn the_call_that_starts_a_transition_reports_the_status_it_opens() {
    for (position, shape) in shapes().into_iter().enumerate() {
        let case = shape.case;
        let router = emulator();
        let table = format!("Lifecycle{position}");

        // The create reports the transient status it opens, with every index it declares
        // reported beside the table.
        let created = ok(&router, "CreateTable", create_body(&shape, &table)).await
            ["TableDescription"]
            .clone();
        let index_statuses: Vec<Value> = created["GlobalSecondaryIndexes"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|index| index["IndexStatus"].clone())
            .collect();
        let declared = shape.create["GlobalSecondaryIndexes"]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default();
        assert_eq!(
            (created["TableStatus"].clone(), index_statuses),
            (
                json!("CREATING"),
                (0..declared).map(|_| json!("CREATING")).collect::<Vec<Value>>(),
            ),
            "case {case}: the create must report the table and its indexes CREATING, got \
             {created}"
        );

        // ...and the clock alone settles it: the table is reported ACTIVE once the span the
        // create opened has elapsed, which the shared waiter polls for.
        let settled = describe_when_active(&router, case, &table).await;
        assert_eq!(
            settled["TableStatus"],
            json!("ACTIVE"),
            "case {case}: the clock settles the creation, got {settled}"
        );

        // The delete reports the status IT opens, on the same table...
        let deleting = ok(&router, "DeleteTable", json!({"TableName": &table})).await
            ["TableDescription"]
            .clone();
        assert_eq!(
            deleting["TableStatus"],
            json!("DELETING"),
            "case {case}: the delete must report the table DELETING, got {deleting}"
        );

        // ...and the clock settles that one too: past the span the table is gone, so the
        // read is a not-found rather than a description.
        let started = std::time::Instant::now();
        let mut last = Value::Null;
        while started.elapsed() < crate::emulator::ACTIVE_DEADLINE {
            let (status, body) = call(&router, "DescribeTable", json!({"TableName": &table})).await;
            if status == 400 && error_code(&body) == "ResourceNotFoundException" {
                last = Value::Null;
                break;
            }
            last = body;
            tokio::time::sleep(crate::emulator::POLL_INTERVAL).await;
        }
        assert_eq!(
            last,
            Value::Null,
            "case {case}: the clock settles the deletion, so the removed table answers a \
             not-found; last answer {last}"
        );
    }
}

#[tokio::test]
async fn an_index_added_to_an_empty_table_keeps_building_past_the_update_that_added_it() {
    // The same rule over a transition a LATER call asks for: an `UpdateTable` reports the
    // table `UPDATING` with the index it was given `CREATING`, and the clock settles each of
    // them on its own span — the table's update first, and the index's own build after it,
    // because building an index is work on the index rather than on the table and this table
    // held no items, which decides only whether the index reports a `Backfilling` of its own.
    // What the settled index then reports is pinned by
    // `tests/all/secondary_index_settles_with_its_table.rs` and
    // `tests/all/vector_index_backfill.rs`.
    let case = "an index added to a settled, empty table";
    let router = emulator();
    let table = "LifecycleAdded";
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": table,
            "KeySchema": [{"AttributeName": "Part", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "Part", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(&router, case, table).await;

    let updated = ok(
        &router,
        "UpdateTable",
        json!({
            "TableName": table,
            "AttributeDefinitions": [
                {"AttributeName": "Part", "AttributeType": "S"},
                {"AttributeName": "Colour", "AttributeType": "S"},
            ],
            "GlobalSecondaryIndexUpdates": [{"Create": {
                "IndexName": "ByColour",
                "KeySchema": [{"AttributeName": "Colour", "KeyType": "HASH"}],
                "Projection": {"ProjectionType": "ALL"},
            }}],
        }),
    )
    .await["TableDescription"]
        .clone();
    assert_eq!(
        (
            updated["TableStatus"].clone(),
            updated["GlobalSecondaryIndexes"][0]["IndexStatus"].clone(),
        ),
        (json!("UPDATING"), json!("CREATING")),
        "case {case}: the update must report the table UPDATING with the index it was given \
         CREATING, got {updated}"
    );

    let settled = table_when(&router, case, REGION, table, |described| {
        described["TableStatus"] == json!("ACTIVE")
    })
    .await;
    assert_eq!(
        settled["GlobalSecondaryIndexes"][0]["IndexStatus"],
        json!("CREATING"),
        "case {case}: the table's own update settles while the index it was given is still \
         being built, got {settled}"
    );

    // ...and the index's own build is settled by the clock too, one span of its own later: a
    // client polling the INDEX is answered `ACTIVE` within the bounded wait.
    let built = table_when(&router, case, REGION, table, |described| {
        described["GlobalSecondaryIndexes"][0]["IndexStatus"] == json!("ACTIVE")
    })
    .await;
    assert_eq!(
        built["TableStatus"],
        json!("ACTIVE"),
        "case {case}: the table the built index belongs to is settled too, got {built}"
    );
}
