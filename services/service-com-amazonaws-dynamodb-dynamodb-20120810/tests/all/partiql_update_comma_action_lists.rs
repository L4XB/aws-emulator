// SPDX-License-Identifier: CC0-1.0

//! What a PartiQL `UPDATE` whose action clause states a COMMA LIST applies, driven end to end
//! over every surface that runs a statement.
//!
//! RULE under test: an action clause states a LIST of actions, its members separated by
//! commas — `SET x = 1, y = 2` and `REMOVE a, b` — and a statement states a further list by
//! writing the clause keyword again. How a statement JOINS its actions is a form of the
//! statement and not a rule about what it may do: a statement applies every action it states,
//! in the order it states them, whichever separator stands between them and whichever surface
//! runs it.
//!
//! The rows differ along what the rule generalises over: the SEPARATOR (a comma, a repeated
//! clause keyword, and both in one statement), how many actions the list holds (two and
//! three), the kinds that stand beside each other (assignments, removals, and both), what
//! stands on an assignment's right-hand side (a scalar, a list literal, a map literal, a bag
//! literal and a call), the document an action names (an attribute and a member of a map),
//! the order the statement states its source in, and the surface running it
//! (`ExecuteStatement`, `BatchExecuteStatement`, `ExecuteTransaction`).
//!
//! The text that states NO action where the next member of a list belongs is the boundary of
//! this rule, and `tests/all/partiql_update_action_clauses.rs` pins it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, message, ok};

/// The table every statement addresses, keyed by one string attribute.
const TABLE: &str = "commalists";

/// The key of the item the statements address.
const KEY: &str = "p1";

/// The item the fixture seeds: the attributes the removals take away, the numbers the
/// arithmetic reads, and a list a call appends to.
fn seeded_item() -> Value {
    json!({
        "pk": {"S": KEY},
        "a": {"N": "1"},
        "b": {"N": "2"},
        "note": {"S": "kept"},
        "l": {"L": [{"N": "1"}]},
        "m": {"M": {"keep": {"N": "7"}}},
    })
}

/// An emulator holding that table, with the fixture item stored. The table is waited for by
/// POLLING the reader for the status the clock owes it.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(&router, "seed the comma-list table", TABLE).await;
    reseed(&router).await;
    router
}

/// Put the fixture item back as it was seeded, so each row starts from one state.
async fn reseed(router: &MultiServiceRouter) {
    ok(
        router,
        "PutItem",
        json!({"TableName": TABLE, "Item": seeded_item()}),
    )
    .await;
}

/// The item stored under [`KEY`].
async fn stored(router: &MultiServiceRouter) -> Value {
    ok(
        router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": KEY}}, "ConsistentRead": true}),
    )
    .await["Item"]
        .clone()
}

/// A set's members in one order, so a stored `SS` can be compared whatever order the store
/// reports it in.
fn sorted_members(value: &Value) -> Value {
    match value.get("SS").and_then(Value::as_array) {
        Some(members) => {
            let mut sorted: Vec<Value> = members.clone();
            sorted.sort_by_key(ToString::to_string);
            json!({"SS": sorted})
        }
        None => value.clone(),
    }
}

/// Run `statement` on one surface, and answer the HTTP status and body it came back with.
async fn on_surface(router: &MultiServiceRouter, surface: &str, statement: &str) -> (u16, Value) {
    let request = match surface {
        "ExecuteStatement" => json!({"Statement": statement}),
        "BatchExecuteStatement" => json!({"Statements": [{"Statement": statement}]}),
        "ExecuteTransaction" => json!({"TransactStatements": [{"Statement": statement}]}),
        other => panic!("no surface named {other}"),
    };
    call(router, surface, request).await
}

/// One statement form: the case, the statement, and what the addressed item must carry
/// afterwards (`Null` asserting the attribute is gone).
struct Row {
    case: &'static str,
    statement: String,
    expected: Vec<(&'static str, Value)>,
}

/// The statement forms the rule is driven over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "two assignments in one comma list",
            statement: format!("UPDATE \"{TABLE}\" SET x = 1, y = 2 WHERE pk = '{KEY}'"),
            expected: vec![("x", json!({"N": "1"})), ("y", json!({"N": "2"}))],
        },
        Row {
            case: "three assignments in one comma list",
            statement: format!(
                "UPDATE \"{TABLE}\" SET x = 'one', y = 2, z = true WHERE pk = '{KEY}'"
            ),
            expected: vec![
                ("x", json!({"S": "one"})),
                ("y", json!({"N": "2"})),
                ("z", json!({"BOOL": true})),
            ],
        },
        Row {
            case: "a comma list of every value form the grammar reads",
            statement: format!(
                "UPDATE \"{TABLE}\" SET mixedlist = [1, 'a', true], mixedmap = {{'a':1,'b':'x'}}, \
                 fresh = <<'p', 'q'>>, l = list_append(l, [3]), x = a + 1 WHERE pk = '{KEY}'"
            ),
            expected: vec![
                (
                    "mixedlist",
                    json!({"L": [{"N": "1"}, {"S": "a"}, {"BOOL": true}]}),
                ),
                ("mixedmap", json!({"M": {"a": {"N": "1"}, "b": {"S": "x"}}})),
                ("fresh", json!({"SS": ["p", "q"]})),
                ("l", json!({"L": [{"N": "1"}, {"N": "3"}]})),
                ("x", json!({"N": "2"})),
            ],
        },
        Row {
            case: "two removals in one comma list",
            statement: format!("UPDATE \"{TABLE}\" REMOVE a, note WHERE pk = '{KEY}'"),
            expected: vec![("a", Value::Null), ("note", Value::Null)],
        },
        Row {
            case: "a comma list naming a map member beside an attribute",
            statement: format!(
                "UPDATE \"{TABLE}\" SET m.deep = 'in', x = 1 WHERE pk = '{KEY}'"
            ),
            expected: vec![
                ("m", json!({"M": {"keep": {"N": "7"}, "deep": {"S": "in"}}})),
                ("x", json!({"N": "1"})),
            ],
        },
        Row {
            case: "a comma list of assignments beside a comma list of removals",
            statement: format!(
                "UPDATE \"{TABLE}\" SET x = 1, y = 2 REMOVE a, note WHERE pk = '{KEY}'"
            ),
            expected: vec![
                ("x", json!({"N": "1"})),
                ("y", json!({"N": "2"})),
                ("a", Value::Null),
                ("note", Value::Null),
            ],
        },
        Row {
            case: "a comma list beside a repeated clause keyword",
            statement: format!(
                "UPDATE \"{TABLE}\" SET x = 1, y = 2 SET z = 3 WHERE pk = '{KEY}'"
            ),
            expected: vec![
                ("x", json!({"N": "1"})),
                ("y", json!({"N": "2"})),
                ("z", json!({"N": "3"})),
            ],
        },
        Row {
            case: "the same actions under one clause keyword each",
            statement: format!(
                "UPDATE \"{TABLE}\" SET x = 1 SET y = 2 SET z = 3 WHERE pk = '{KEY}'"
            ),
            expected: vec![
                ("x", json!({"N": "1"})),
                ("y", json!({"N": "2"})),
                ("z", json!({"N": "3"})),
            ],
        },
        Row {
            case: "the source stated first, with a comma list",
            statement: format!("FROM \"{TABLE}\" WHERE pk = '{KEY}' SET x = 1, y = 2"),
            expected: vec![("x", json!({"N": "1"})), ("y", json!({"N": "2"}))],
        },
        Row {
            case: "keywords in lower case, with a comma list",
            statement: format!("update \"{TABLE}\" set x = 1, y = 2 where pk = '{KEY}'"),
            expected: vec![("x", json!({"N": "1"})), ("y", json!({"N": "2"}))],
        },
    ]
}

#[tokio::test]
async fn every_action_a_comma_list_states_is_applied() {
    let router = seeded().await;

    for row in rows() {
        reseed(&router).await;
        let (status, answered) = on_surface(&router, "ExecuteStatement", &row.statement).await;
        assert_eq!(
            status,
            200,
            "case {:?} ({:?}): expected HTTP 200, got {status} with {answered}",
            row.case,
            row.statement
        );
        let held = stored(&router).await;
        for (attribute, expected) in &row.expected {
            let actual = match held.get(*attribute) {
                Some(value) => sorted_members(value),
                None => Value::Null,
            };
            assert_eq!(
                &actual,
                expected,
                "case {:?} ({:?}): expected {attribute} {expected:?}, got {held}",
                row.case,
                row.statement
            );
        }
    }
}

#[tokio::test]
async fn one_comma_list_writes_the_same_item_on_every_surface() {
    let router = seeded().await;
    let statement =
        format!("UPDATE \"{TABLE}\" SET x = 1, y = 2 REMOVE a, note WHERE pk = '{KEY}'");

    for surface in [
        "ExecuteStatement",
        "BatchExecuteStatement",
        "ExecuteTransaction",
    ] {
        reseed(&router).await;
        let (status, answered) = on_surface(&router, surface, &statement).await;
        assert_eq!(
            status, 200,
            "case {surface} running {statement:?}: expected HTTP 200, got {status} with \
             {answered}"
        );
        assert_eq!(
            answered["Responses"][0].get("Error"),
            None,
            "case {surface} running {statement:?}: expected no per-slot error, got {answered}"
        );
        let held = stored(&router).await;
        assert_eq!(
            held,
            json!({"pk": {"S": KEY}, "b": {"N": "2"}, "l": {"L": [{"N": "1"}]},
                   "m": {"M": {"keep": {"N": "7"}}}, "x": {"N": "1"}, "y": {"N": "2"}}),
            "case {surface} running {statement:?}: expected every action applied, got {held}"
        );
    }
}

#[tokio::test]
async fn a_comma_list_naming_one_document_twice_is_refused_and_applies_nothing() {
    let router = seeded().await;
    let overlapping = "Two document paths overlap with each other; must remove or rewrite one \
                       of these paths; path one: [x], path two: [x]";

    // Overlapping paths are a rule about the PATHS and not about the separator, so a comma
    // list earns it exactly as two clause keywords do.
    for (case, statement) in [
        (
            "the same attribute assigned twice in one comma list",
            format!("UPDATE \"{TABLE}\" SET x = 1, x = 2 WHERE pk = '{KEY}'"),
        ),
        (
            "the same attribute assigned and removed across two lists",
            format!("UPDATE \"{TABLE}\" SET x = 1, y = 2 REMOVE x, a WHERE pk = '{KEY}'"),
        ),
    ] {
        reseed(&router).await;
        let (status, answered) = on_surface(&router, "ExecuteStatement", &statement).await;
        assert_eq!(
            (status, message(&answered)),
            (400, overlapping.to_string()),
            "case {case:?} ({statement:?}): expected {overlapping:?}, got {status} with \
             {answered}"
        );
        let held = stored(&router).await;
        assert_eq!(
            held,
            seeded_item(),
            "case {case:?} ({statement:?}): a refused statement applies nothing, got {held}"
        );
    }
}
