// SPDX-License-Identifier: CC0-1.0

//! The `EXISTS` check a PartiQL transaction states, and the two outcomes it decides.
//!
//! The rule pinned here:
//!
//! > `ExecuteTransaction` accepts a parameterized statement carrying an existence condition —
//! > the language's `EXISTS(<select>)` check, whose values may be bound through the `?`
//! > marker like any other statement's — and either COMMITS the writes beside it, when the
//! > one item the check names is stored and satisfies what the clause states besides its key,
//! > or CANCELS the whole transaction with HTTP 400 `TransactionCanceledException` carrying
//! > one `CancellationReasons` entry per statement, in request order: the check's own entry
//! > reports `ConditionalCheckFailed` and every statement nothing was wrong with reports
//! > `None`.
//!
//! The check writes nothing either way: it is the condition the writes beside it are applied
//! under, which is what makes it the PartiQL equivalent of a conditional write.
//!
//! Rules are asserted over a SET of inputs: whether the check holds, how its values arrive
//! (written into the statement text and bound through `?` markers), which write it guards
//! (an `INSERT`, an `UPDATE` and a `DELETE`), and where the check stands in the statement
//! list. Every request goes over the wire through the same `MultiServiceRouter` the emulator's
//! front doors use.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, ok};

/// The table every row drives.
const TABLE: &str = "PartiqlChecked";

/// The item that stands at the guarded key before a row runs.
fn held_item() -> Value {
    json!({"pk": {"S": "held"}, "status": {"S": "OPEN"}, "note": {"S": "before"}})
}

/// The item the guarded WRITE lands on: a different item from the one the check names,
/// because "Transaction request cannot include multiple operations on one item".
fn target_item() -> Value {
    json!({"pk": {"S": "target"}, "note": {"S": "before"}})
}

/// Create the table and seed the item every check is about, beside the item the guarded
/// writes land on.
async fn seeded(router: &MultiServiceRouter) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(router, TABLE, TABLE).await;
    for item in [held_item(), target_item()] {
        ok(router, "PutItem", json!({"TableName": TABLE, "Item": item})).await;
    }
}

/// The item stored at `key`, or `Value::Null` when the key holds none.
async fn stored(router: &MultiServiceRouter, key: &str) -> Value {
    ok(
        router,
        "GetItem",
        json!({
            "TableName": TABLE,
            "Key": {"pk": {"S": key}},
            "ConsistentRead": true,
        }),
    )
    .await
    .get("Item")
    .cloned()
    .unwrap_or(Value::Null)
}

/// How the values of a row's check arrive: written into the statement text, or bound through
/// the `?` marker every `Parameters` entry fills.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Values {
    Written,
    Bound,
}

/// The check statement a row sends, over the status it tests for.
fn check(values: Values, status: &str) -> Value {
    match values {
        Values::Written => json!({
            "Statement": format!(
                "EXISTS(SELECT * FROM \"{TABLE}\" WHERE \"pk\" = 'held' AND \"status\" = '{status}')"
            ),
        }),
        Values::Bound => json!({
            "Statement":
                format!("EXISTS(SELECT * FROM \"{TABLE}\" WHERE \"pk\" = ? AND \"status\" = ?)"),
            "Parameters": [{"S": "held"}, {"S": status}],
        }),
    }
}

/// One row: the write the check guards, and the statement that makes it.
struct Guarded {
    case: &'static str,
    /// The statement the transaction carries beside the check.
    statement: Value,
    /// The key the write lands on, read back to decide whether it was applied.
    key: &'static str,
}

/// The rows: the three write verbs a transaction's statements can state.
fn guarded() -> Vec<Guarded> {
    vec![
        Guarded {
            case: "an INSERT guarded by the check",
            statement: json!({
                "Statement": format!("INSERT INTO \"{TABLE}\" VALUE {{'pk': ?, 'note': ?}}"),
                "Parameters": [{"S": "inserted"}, {"S": "after"}],
            }),
            key: "inserted",
        },
        Guarded {
            case: "an UPDATE guarded by the check",
            statement: json!({
                "Statement":
                    format!("UPDATE \"{TABLE}\" SET \"note\" = ? WHERE \"pk\" = ?"),
                "Parameters": [{"S": "after"}, {"S": "target"}],
            }),
            key: "target",
        },
        Guarded {
            case: "a DELETE guarded by the check",
            statement: json!({
                "Statement": format!("DELETE FROM \"{TABLE}\" WHERE \"pk\" = ?"),
                "Parameters": [{"S": "target"}],
            }),
            key: "target",
        },
    ]
}

#[tokio::test]
async fn a_check_that_holds_commits_the_writes_beside_it() {
    for values in [Values::Written, Values::Bound] {
        for row in guarded() {
            let case = format!("{} with values {values:?}", row.case);
            let router = emulator();
            seeded(&router).await;

            // The check names the item that IS stored and the status it carries, so it
            // holds and the write beside it is applied.
            let answered = ok(
                &router,
                "ExecuteTransaction",
                json!({"TransactStatements": [check(values, "OPEN"), row.statement.clone()]}),
            )
            .await;
            assert!(
                answered["CancellationReasons"].is_null(),
                "case {case}: a transaction that committed reports no cancellation, got \
                 {answered}"
            );

            let after = stored(&router, row.key).await;
            let applied = if row.case.starts_with("a DELETE") {
                after == Value::Null
            } else {
                after["note"] == json!({"S": "after"})
            };
            assert!(
                applied,
                "case {case}: the write the check guarded must be applied, got {after}"
            );
        }
    }
}

#[tokio::test]
async fn a_check_that_does_not_hold_cancels_the_whole_transaction() {
    // Rows differ in WHY the check does not hold — the stored item does not satisfy the
    // condition beside its key, and the key holds no item at all — crossed with where the
    // check stands in the statement list, since the reasons are reported in request order.
    let misses: [(&str, Value); 2] = [
        (
            "the stored item does not satisfy the condition",
            check(Values::Bound, "CLOSED"),
        ),
        (
            "the key the check names holds no item",
            json!({
                "Statement":
                    format!("EXISTS(SELECT * FROM \"{TABLE}\" WHERE \"pk\" = ? AND \"status\" = ?)"),
                "Parameters": [{"S": "absent"}, {"S": "OPEN"}],
            }),
        ),
    ];

    for (case, failing) in misses {
        for (position, check_first) in [true, false].into_iter().enumerate() {
            let router = emulator();
            seeded(&router).await;
            let write = json!({
                "Statement": format!("UPDATE \"{TABLE}\" SET \"note\" = ? WHERE \"pk\" = ?"),
                "Parameters": [{"S": "after"}, {"S": "target"}],
            });
            let statements = if check_first {
                json!([failing.clone(), write])
            } else {
                json!([write, failing.clone()])
            };

            let (status, answered) = call(
                &router,
                "ExecuteTransaction",
                json!({"TransactStatements": statements}),
            )
            .await;
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, "TransactionCanceledException"),
                "case {case} (check at slot {position}): the transaction must be cancelled, \
                 got {status} with {answered}"
            );
            let codes: Vec<String> = answered["CancellationReasons"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|reason| {
                    reason["Code"]
                        .as_str()
                        .unwrap_or("<no Code>")
                        .to_string()
                })
                .collect();
            let expected = if check_first {
                vec!["ConditionalCheckFailed".to_string(), "None".to_string()]
            } else {
                vec!["None".to_string(), "ConditionalCheckFailed".to_string()]
            };
            assert_eq!(
                codes, expected,
                "case {case} (check at slot {position}): the reasons report each statement's \
                 own outcome in request order, got {answered}"
            );

            // Nothing was applied: the write the check guarded left the stored item exactly
            // as it was.
            let after = stored(&router, "target").await;
            assert_eq!(
                after,
                target_item(),
                "case {case} (check at slot {position}): a cancelled transaction writes \
                 nothing, got {after}"
            );
        }
    }
}
