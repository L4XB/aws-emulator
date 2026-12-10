// SPDX-License-Identifier: CC0-1.0

//! The PHASES a secondary index passes through before it is `ACTIVE`, and what it reports in
//! each of them.
//!
//! The rule pinned here:
//!
//! > an index declared WITH its table is `ACTIVE` in the same answer that reports that table
//! > `ACTIVE`: there was no table data to read, so its build is the table's own creation. An
//! > index ADDED to a table that already exists is built AFTER that table's update has
//! > settled — "After the index begins backfilling, you can use `UpdateTable` to perform
//! > other operations" (the `UpdateTable` doc), which is a phase that exists only because the
//! > table is `ACTIVE` again while the index it was given is still `CREATING` — and it
//! > REACHES `ACTIVE` one backfill span later, whatever it was given to read. How many items
//! > the table already held decides only whether that phase reports `Backfilling` true.
//! > Either way the index reports the warm throughput in force for it
//! > (`GlobalSecondaryIndexDescription$WarmThroughput`): the pair the request named, or the
//! > capacity the index is provisioned for, or the documented default pair for an index with
//! > no provisioned capacity at all.
//!
//! What this adds to the suites beside it: `tests/all/vector_index_backfill.rs` pins the
//! `Backfilling` member itself and `tests/all/vector_index_build_phases.rs` what a delete
//! does in each phase; here the subject is that the build ENDS — a client that polls
//! `IndexStatus` is answered `ACTIVE` within a bounded wait, whichever way the index came to
//! be on the table — and what the settled index reports beside its status.
//!
//! Rules are asserted over a SET of inputs: how the index came to be on the table (declared
//! with it, added to an empty table, added over items), crossed with the capacity mode of the
//! table and whether the request named a `WarmThroughput` of its own. Every wait is a bounded
//! poll for the condition it waits on, so nothing here depends on how fast the host runs, and
//! every request goes over the wire through the same `MultiServiceRouter` the emulator's
//! front doors use.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_dynamodb_dynamodb_20120810::state::{
    DEFAULT_WARM_READ_UNITS_PER_SECOND, DEFAULT_WARM_WRITE_UNITS_PER_SECOND,
};

use crate::emulator::{emulator, ok, table_when, ACTIVE_DEADLINE, POLL_INTERVAL, REGION};

/// The index every row adds or declares.
const INDEX: &str = "WorkflowIndex";

/// How the index came to be on the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Given {
    /// Declared in the `CreateTable` that made the table.
    WithTheTable,
    /// Added by an `UpdateTable` to a table that holds no items.
    AddedToAnEmptyTable,
    /// Added by an `UpdateTable` to a table that already holds items for the index to read.
    AddedOverItems,
}

/// One row: how the index was given to the table, the table's capacity mode, the index's own
/// provisioned pair (`None` on demand), and the `WarmThroughput` the request names for it.
struct Row {
    case: &'static str,
    given: Given,
    billing_mode: &'static str,
    index_capacity: Option<(i64, i64)>,
    named_warm: Option<(i64, i64)>,
}

/// The rows: every way an index is given to a table, crossed with the capacity it carries
/// and whether the request names a warm throughput for it.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an index declared with an on-demand table, default warm throughput",
            given: Given::WithTheTable,
            billing_mode: "PAY_PER_REQUEST",
            index_capacity: None,
            named_warm: None,
        },
        Row {
            case: "an index declared with a provisioned table, default warm throughput",
            given: Given::WithTheTable,
            billing_mode: "PROVISIONED",
            index_capacity: Some((4, 6)),
            named_warm: None,
        },
        Row {
            case: "an index added to an empty on-demand table, default warm throughput",
            given: Given::AddedToAnEmptyTable,
            billing_mode: "PAY_PER_REQUEST",
            index_capacity: None,
            named_warm: None,
        },
        Row {
            case: "an index added over the items an on-demand table already held",
            given: Given::AddedOverItems,
            billing_mode: "PAY_PER_REQUEST",
            index_capacity: None,
            named_warm: None,
        },
        Row {
            case: "an index added over the items a provisioned table already held",
            given: Given::AddedOverItems,
            billing_mode: "PROVISIONED",
            index_capacity: Some((2, 2)),
            named_warm: None,
        },
        Row {
            case: "an index declared with a table, warm throughput named for it",
            given: Given::WithTheTable,
            billing_mode: "PAY_PER_REQUEST",
            index_capacity: None,
            named_warm: Some((15_000, 5_000)),
        },
    ]
}

impl Row {
    /// The index declaration this row sends, in the shape both `CreateTable` and the
    /// `Create` action of `UpdateTable$GlobalSecondaryIndexUpdates` take.
    fn declaration(&self) -> Value {
        let mut declared = json!({
            "IndexName": INDEX,
            "KeySchema": [{"AttributeName": "Colour", "KeyType": "HASH"}],
            "Projection": {"ProjectionType": "ALL"},
        });
        if let Some((read, write)) = self.index_capacity {
            declared["ProvisionedThroughput"] =
                json!({"ReadCapacityUnits": read, "WriteCapacityUnits": write});
        }
        if let Some((read, write)) = self.named_warm {
            declared["WarmThroughput"] =
                json!({"ReadUnitsPerSecond": read, "WriteUnitsPerSecond": write});
        }
        declared
    }

    /// The `CreateTable` body this row's table is made with — carrying the index itself for
    /// the row that declares it with the table.
    fn create_body(&self, table: &str) -> Value {
        let mut body = json!({
            "TableName": table,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": self.billing_mode,
        });
        if self.billing_mode == "PROVISIONED" {
            body["ProvisionedThroughput"] =
                json!({"ReadCapacityUnits": 5, "WriteCapacityUnits": 5});
        }
        if self.given == Given::WithTheTable {
            // "AttributeDefinitions must include the key element(s) of the new index", and
            // an attribute no key schema uses is refused — so the indexed attribute is
            // declared by whichever call declares the index.
            body["AttributeDefinitions"] = json!([
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "Colour", "AttributeType": "S"},
            ]);
            body["GlobalSecondaryIndexes"] = json!([self.declaration()]);
        }
        body
    }

    /// The `UpdateTable` body that ADDS the index to a table that already exists.
    fn add_body(&self, table: &str) -> Value {
        json!({
            "TableName": table,
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "Colour", "AttributeType": "S"},
            ],
            "GlobalSecondaryIndexUpdates": [{"Create": self.declaration()}],
        })
    }

    /// The warm throughput pair the index is expected to report: the pair the request named,
    /// else the capacity the index is provisioned for, else the documented default pair for
    /// an index with no provisioned capacity at all.
    fn expected_warm(&self) -> (i64, i64) {
        self.named_warm.or(self.index_capacity).unwrap_or((
            DEFAULT_WARM_READ_UNITS_PER_SECOND,
            DEFAULT_WARM_WRITE_UNITS_PER_SECOND,
        ))
    }
}

/// The index named [`INDEX`] in one table description, or `Value::Null` when it carries no
/// such index.
fn index_of(table: &Value) -> Value {
    table["GlobalSecondaryIndexes"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|index| index["IndexName"] == json!(INDEX))
        .cloned()
        .unwrap_or(Value::Null)
}

/// Poll `DescribeTable` until the table itself reports `ACTIVE`, and answer the WHOLE
/// description it answered with then — the waiter a client runs for the TABLE.
async fn described_when_the_table_settles(
    router: &MultiServiceRouter,
    case: &str,
    table: &str,
) -> Value {
    table_when(router, case, REGION, table, |described| {
        described["TableStatus"] == json!("ACTIVE")
    })
    .await
}

/// Poll `DescribeTable` until the index named [`INDEX`] reports `ACTIVE`, and answer the
/// index description it answered with then — the waiter a client runs for the INDEX, which
/// is the one that ends on an added index's own build.
///
/// Bounded by the shared deadline: an index that never settles panics naming the last
/// description rather than hanging.
async fn index_when_settled(router: &MultiServiceRouter, case: &str, table: &str) -> Value {
    let started = Instant::now();
    let mut last = Value::Null;
    while started.elapsed() < ACTIVE_DEADLINE {
        let described = ok(router, "DescribeTable", json!({"TableName": table})).await["Table"]
            .clone();
        let index = index_of(&described);
        if index["IndexStatus"] == json!("ACTIVE") {
            return index;
        }
        last = described;
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!(
        "case {case:?}: the index never reached ACTIVE within {ACTIVE_DEADLINE:?}, last {last}"
    )
}

#[tokio::test]
async fn every_index_reaches_active_and_reports_the_warm_throughput_in_force() {
    for (position, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let router = emulator();
        let table = format!("IndexSettles{position}");

        ok(&router, "CreateTable", row.create_body(&table)).await;
        let declared_with_the_table = row.given == Given::WithTheTable;
        if !declared_with_the_table {
            // The table has to be settled before an `UpdateTable` is accepted at all
            // ("While it's UPDATING, you can't issue another UpdateTable request").
            described_when_the_table_settles(&router, case, &table).await;
            if row.given == Given::AddedOverItems {
                for slot in 0..4 {
                    ok(
                        &router,
                        "PutItem",
                        json!({
                            "TableName": &table,
                            "Item": {
                                "pk": {"S": format!("item-{slot}")},
                                "Colour": {"S": "red"},
                            },
                        }),
                    )
                    .await;
                }
            }
            let accepted = ok(&router, "UpdateTable", row.add_body(&table)).await;
            assert_eq!(
                index_of(&accepted["TableDescription"])["IndexStatus"],
                json!("CREATING"),
                "case {case}: the accepted add reports the index being built, got {accepted}"
            );
        }

        // The answer a client's waiter for the TABLE stops on. An index declared WITH the
        // table is settled in it — there was no table data to read and the index was built as
        // the table was created. An index ADDED to a table that already exists is still
        // building in it, which is the phase the operation documents: "After the index begins
        // backfilling, you can use UpdateTable to perform other operations" — and it carries
        // `Backfilling` true only where the table held items for it to read.
        let table_settled = described_when_the_table_settles(&router, case, &table).await;
        let while_the_table_is_active = index_of(&table_settled);
        let expected_phase = match row.given {
            Given::WithTheTable => (json!("ACTIVE"), Value::Null),
            Given::AddedToAnEmptyTable => (json!("CREATING"), Value::Null),
            Given::AddedOverItems => (json!("CREATING"), json!(true)),
        };
        assert_eq!(
            (
                while_the_table_is_active["IndexStatus"].clone(),
                while_the_table_is_active
                    .get("Backfilling")
                    .cloned()
                    .unwrap_or(Value::Null),
            ),
            expected_phase,
            "case {case}: the answer that reports the table ACTIVE must report the phase the \
             index is in, got {table_settled}"
        );

        // ...and the build ENDS: a client that polls the index's own status is answered
        // ACTIVE within the bounded wait, with no `Backfilling` member from then on.
        let settled = index_when_settled(&router, case, &table).await;
        assert!(
            settled.get("Backfilling").is_none(),
            "case {case}: a settled index reports no Backfilling, got {settled}"
        );
        let (read, write) = row.expected_warm();
        assert_eq!(
            (
                settled["WarmThroughput"]["ReadUnitsPerSecond"].clone(),
                settled["WarmThroughput"]["WriteUnitsPerSecond"].clone(),
                settled["WarmThroughput"]["Status"].clone(),
            ),
            (json!(read), json!(write), json!("ACTIVE")),
            "case {case}: the settled index reports the warm throughput in force for it, got \
             {settled}"
        );
    }
}

#[tokio::test]
async fn the_index_a_waiter_found_active_serves_a_read_of_it() {
    // The other half of what "ACTIVE" promises: the index a client found settled answers a
    // query of it, over the items the table held when the index was given to it and the ones
    // written after. Rows: the index declared with the table, and the index added over items
    // the table already held — the two ways an index comes to hold data.
    for (position, given) in [Given::WithTheTable, Given::AddedOverItems]
        .into_iter()
        .enumerate()
    {
        let case = format!("a read of an index given {given:?}");
        let router = emulator();
        let table = format!("IndexServes{position}");
        let row = Row {
            case: "served",
            given,
            billing_mode: "PAY_PER_REQUEST",
            index_capacity: None,
            named_warm: None,
        };
        ok(&router, "CreateTable", row.create_body(&table)).await;
        described_when_the_table_settles(&router, &case, &table).await;
        ok(
            &router,
            "PutItem",
            json!({
                "TableName": &table,
                "Item": {"pk": {"S": "before"}, "Colour": {"S": "red"}},
            }),
        )
        .await;
        if given == Given::AddedOverItems {
            ok(&router, "UpdateTable", row.add_body(&table)).await;
        }
        index_when_settled(&router, &case, &table).await;
        ok(
            &router,
            "PutItem",
            json!({
                "TableName": &table,
                "Item": {"pk": {"S": "after"}, "Colour": {"S": "red"}},
            }),
        )
        .await;

        let queried = ok(
            &router,
            "Query",
            json!({
                "TableName": &table,
                "IndexName": INDEX,
                "KeyConditionExpression": "Colour = :colour",
                "ExpressionAttributeValues": {":colour": {"S": "red"}},
            }),
        )
        .await;
        let mut keys: Vec<String> = queried["Items"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|item| item["pk"]["S"].as_str().unwrap_or("<no pk>").to_string())
            .collect();
        keys.sort();
        assert_eq!(
            keys,
            vec!["after".to_string(), "before".to_string()],
            "case {case}: the settled index serves both the item the table already held and \
             the one written after it settled, got {queried}"
        );
    }
}
