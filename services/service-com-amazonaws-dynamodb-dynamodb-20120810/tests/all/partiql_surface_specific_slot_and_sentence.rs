// SPDX-License-Identifier: CC0-1.0

//! The two answers the PartiQL surfaces state on their OWN account, driven end to end over the
//! wire: which slots of a read transaction carry an `Item` member, and which sentence a
//! single-statement call refuses the documented nesting quota with.
//!
//! RULE A — an `ItemResponse` carries one OPTIONAL `Item` member and nothing else
//! (`smithy_query(query="shape", shape="ItemResponse")`: no `@required`, no `@default`, so the
//! member holding a map, the member holding the map with nothing in it and the member absent are
//! three different wire values), and
//! WHICH slots carry it is each OPERATION's own rule. A PartiQL read transaction
//! carries it for every statement whose key MATCHED a row — holding the
//! attributes the `SELECT` projected, the map with nothing in it where it projected none — and
//! leaves it out only where the statement matched no row, so the member is what tells a
//! read of an existing row from one of a key that holds nothing, whatever it projected. A
//! `TransactGetItems` get decides the same member on the PAIRS its read came to instead, on the
//! strength of a clause of its own ("If a
//! requested item could not be retrieved, the corresponding ItemResponse object is
//! Null, or if the requested item has no projected attributes, the corresponding ItemResponse
//! object is an empty Map", `TransactGetItems$Responses`: both clauses are the object with no
//! member in it), which `ExecuteTransactionOutput$Responses` states nothing of — so one read set
//! answers two bodies, one per reader.
//!
//! RULE B — a value nesting past the documented attribute-depth quota ("DynamoDB supports nested
//! attributes up to 32 levels deep" — "Service, Account, and Table Quotas") is refused with a 400
//! `ValidationException` whose message states that quota, and WHICH sentence states it follows the
//! surface: a call that runs ONE statement is refused with the quota lead-in alone, while every
//! surface that refuses the quota about an ITEM's attributes — the item writers and the
//! multi-statement surfaces — follows the lead-in with `: ` and the item-attributes detail clause,
//! inside that surface's own validation envelope. Neither sentence depends on what the value is or
//! how it arrived: a statement that spelled the value out and one that bound it to a `?` marker
//! answer alike, whatever verb carried it. A value AT the documented depth is stored and reads
//! back whole, so the rows are about the quota's boundary and not a blanket refusal.
//!
//! The rows differ along what each rule generalises over: for RULE A what the addressed key holds
//! (a row carrying the projected attribute, a row carrying none of it, no row at all), what the
//! statement projects (one attribute, one beside an attribute no row holds, only attributes no row
//! holds, the whole row) and how the key is stated (spelled into the statement, and bound through
//! `Parameters`); for RULE B the surface, the verb the statement carried the value in, whether the
//! value was spelled or bound, how far past the quota it goes and which datatype nests it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, emulator, error_code, message, ok};
use crate::table_items::create_active_table;

/// The table every read and write below addresses: a composite key, so a statement addresses one
/// row through two equalities.
const TABLE: &str = "surfaceslotsentence";

/// The attribute only the first stored row carries.
const PROJECTED: &str = "attr";

/// The documented depth a value may nest to, read off the store so the rows cannot drift from the
/// ceiling the service holds.
const MAX_ATTRIBUTE_DEPTH: usize =
    service_com_amazonaws_dynamodb_dynamodb_20120810::state::MAX_ATTRIBUTE_DEPTH;

/// AWS's sentence for a value past that quota on the surfaces that state the detail clause: the
/// lead-in, the `: ` separator and the clause naming the item's attributes. Written out here
/// rather than read off the crate under test, so the WORDING is what these rows are held to.
const NESTING_WITH_CLAUSE: &str = "Nesting Levels have exceeded supported limits: Attributes in \
                                   the item have nested levels beyond supported limit";

/// AWS's sentence for the same quota on the surface that runs ONE statement: the lead-in, which
/// is the whole message there — no separator and no detail clause after it.
const NESTING_LEAD_IN: &str = "Nesting Levels have exceeded supported limits";

/// The envelope AWS counts ONE violated member of an input in.
const ONE_VIOLATION: &str = "1 validation error detected: ";

/// The sort key of the row that carries [`PROJECTED`].
const CARRYING: &str = "s1";

/// The sort key of the row that carries none of the projected attributes.
const SPARSE: &str = "s2";

/// A sort key no row is ever written under.
const MISSING: &str = "s3";

/// The emulator holding that table with the two rows seeded: one carrying the projected attribute
/// and one carrying none of it.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S"), ("sk", "RANGE", "S")]).await;
    for item in [
        json!({"pk": {"S": "p1"}, "sk": {"S": CARRYING}, PROJECTED: {"S": "v1"}}),
        json!({"pk": {"S": "p1"}, "sk": {"S": SPARSE}, "other": {"N": "7"}}),
    ] {
        ok(&router, "PutItem", json!({"TableName": TABLE, "Item": item})).await;
    }
    router
}

/// One row of RULE A: what the statements project and the `Item` member each reader must report
/// for the carrying row, the sparse row and the key that holds none, in that order.
struct Row {
    case: &'static str,
    /// The projection, as a statement spells it (`*` for the whole row).
    projection: &'static str,
    /// What the PartiQL read transaction answers per slot.
    selected: [Option<Value>; 3],
    /// What `TransactGetItems` answers per slot for the same three reads — the same maps, but its
    /// own rule for which slots carry the member at all.
    got: [Option<Value>; 3],
}

/// The rows, over what the statement projects of each addressed row.
fn rows() -> Vec<Row> {
    let pair = json!({PROJECTED: {"S": "v1"}});
    let carrying_row = json!({"pk": {"S": "p1"}, "sk": {"S": CARRYING}, PROJECTED: {"S": "v1"}});
    let sparse_row = json!({"pk": {"S": "p1"}, "sk": {"S": SPARSE}, "other": {"N": "7"}});
    vec![
        Row {
            case: "one attribute, which only the carrying row holds",
            projection: PROJECTED,
            selected: [Some(pair.clone()), Some(json!({})), None],
            got: [
                Some(pair.clone()),
                Some(json!({})),
                Some(json!({})),
            ],
        },
        Row {
            case: "that attribute beside one no row holds",
            projection: "attr, nowhere",
            selected: [Some(pair.clone()), Some(json!({})), None],
            got: [Some(pair), Some(json!({})), Some(json!({}))],
        },
        Row {
            case: "only attributes no row holds",
            projection: "nowhere",
            selected: [Some(json!({})), Some(json!({})), None],
            got: [
                Some(json!({})),
                Some(json!({})),
                Some(json!({})),
            ],
        },
        Row {
            case: "the whole row",
            projection: "*",
            selected: [Some(carrying_row.clone()), Some(sparse_row.clone()), None],
            got: [Some(carrying_row), Some(sparse_row), Some(json!({}))],
        },
    ]
}

/// The `Responses` the PartiQL read transaction reports for the three sort keys under
/// `projection`, with the keys spelled into each statement.
async fn selected(router: &MultiServiceRouter, projection: &str) -> Value {
    let statements: Vec<Value> = [CARRYING, SPARSE, MISSING]
        .into_iter()
        .map(|sort| {
            json!({"Statement": format!(
                "SELECT {projection} FROM \"{TABLE}\" WHERE pk = 'p1' AND sk = '{sort}'"
            )})
        })
        .collect();
    ok(
        router,
        "ExecuteTransaction",
        json!({"TransactStatements": statements}),
    )
    .await["Responses"]
        .clone()
}

/// The `Responses` `TransactGetItems` reports for the same three reads.
async fn transacted(router: &MultiServiceRouter, projection: &str) -> Value {
    let elements: Vec<Value> = [CARRYING, SPARSE, MISSING]
        .into_iter()
        .map(|sort| {
            let mut get = json!({
                "TableName": TABLE,
                "Key": {"pk": {"S": "p1"}, "sk": {"S": sort}},
            });
            if projection != "*" {
                get["ProjectionExpression"] = Value::String(projection.to_string());
            }
            json!({"Get": get})
        })
        .collect();
    ok(
        router,
        "TransactGetItems",
        json!({"TransactItems": elements}),
    )
    .await["Responses"]
        .clone()
}

/// The `Item` members of `responses`, one per slot, `None` where the slot carries no member — and
/// an assertion that no slot carries any other member, which is the whole of the `ItemResponse`
/// shape.
fn members(case: &str, reader: &str, responses: &Value) -> Vec<Option<Value>> {
    let slots = responses
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?} ({reader}): expected a list, got {responses}"));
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

#[tokio::test]
async fn each_transactional_reader_carries_the_member_the_rule_calls_for() {
    let router = seeded().await;

    for row in rows() {
        for (reader, responses, expected) in [
            (
                "ExecuteTransaction",
                selected(&router, row.projection).await,
                row.selected.clone(),
            ),
            (
                "TransactGetItems",
                transacted(&router, row.projection).await,
                row.got.clone(),
            ),
        ] {
            let answered = members(row.case, reader, &responses);
            let expected: Vec<Option<Value>> = expected.to_vec();
            assert_eq!(
                answered, expected,
                "case {:?} ({reader}): expected the members {expected:?}, got {responses}",
                row.case
            );
        }
    }
}

#[tokio::test]
async fn a_statement_that_binds_its_key_answers_the_same_three_shapes() {
    let router = seeded().await;

    // The keys bound through `Parameters` rather than spelled into the statement: what a slot
    // carries follows the row it matched, not the form the key arrived in.
    let statements: Vec<Value> = [CARRYING, SPARSE, MISSING]
        .into_iter()
        .map(|sort| {
            json!({
                "Statement": format!(
                    "SELECT {PROJECTED} FROM \"{TABLE}\" WHERE pk = ? AND sk = ?"
                ),
                "Parameters": [{"S": "p1"}, {"S": sort}],
            })
        })
        .collect();
    let answered = ok(
        &router,
        "ExecuteTransaction",
        json!({"TransactStatements": statements}),
    )
    .await;
    assert_eq!(
        answered["Responses"],
        json!([{"Item": {PROJECTED: {"S": "v1"}}}, {"Item": {}}, {}]),
        "case the keys bound through Parameters: expected the carrying row to report its pair, the \
         sparse row the member holding no pair, and only the missing key no member, got {answered}"
    );

    // Those reads reported projections and changed nothing: the sparse row is still whole and the
    // key that held nothing still holds nothing.
    let sparse = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "p1"}, "sk": {"S": SPARSE}},
               "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        sparse["Item"],
        json!({"pk": {"S": "p1"}, "sk": {"S": SPARSE}, "other": {"N": "7"}}),
        "case the sparse row: a projecting read leaves it whole, got {sparse}"
    );
    let missing = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "p1"}, "sk": {"S": MISSING}},
               "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        missing.get("Item"),
        None,
        "case the missing key: a read must not mint the row it reported absent, got {missing}"
    );
}

/// Which datatype a row of RULE B nests its value in.
#[derive(Clone, Copy, Debug)]
enum Nesting {
    Lists,
    Maps,
}

/// A value nesting `levels` deep, counting the value itself: `levels - 1` containers of that
/// datatype around one scalar leaf.
fn nested(levels: usize, how: Nesting) -> Value {
    let mut value = json!({"S": "deepest"});
    for _ in 1..levels {
        value = match how {
            Nesting::Lists => json!({"L": [value]}),
            Nesting::Maps => json!({"M": {"inner": value}}),
        };
    }
    value
}

/// One surface of RULE B: how a request carries `deep` to the quota, and the WHOLE message that
/// surface refuses it with.
struct Surface {
    case: &'static str,
    operation: &'static str,
    request: fn(&Value) -> Value,
    expected: fn() -> String,
}

/// The surfaces the rule covers: the single-statement PartiQL call, for a value it binds, one it
/// spells out and one it only compares against, beside the transactional statement surface and an
/// item write.
fn surfaces() -> Vec<Surface> {
    vec![
        Surface {
            case: "a parameter of the single-statement surface",
            operation: "ExecuteStatement",
            request: |deep| {
                json!({"Statement": format!(
                           "INSERT INTO \"{TABLE}\" VALUE {{'pk': 'deep', 'sk': 's1', 'doc': ?}}"),
                       "Parameters": [deep]})
            },
            expected: || NESTING_LEAD_IN.to_string(),
        },
        Surface {
            case: "a value the single-statement surface spells out",
            operation: "ExecuteStatement",
            request: |deep| {
                json!({"Statement": format!(
                    "UPDATE \"{TABLE}\" SET doc = {} WHERE pk = 'p1' AND sk = '{CARRYING}'",
                    spelled(deep)
                )})
            },
            expected: || NESTING_LEAD_IN.to_string(),
        },
        Surface {
            case: "a value a single statement compares a stored one against",
            operation: "ExecuteStatement",
            request: |deep| {
                json!({"Statement": format!("SELECT * FROM \"{TABLE}\" WHERE doc = ?"),
                       "Parameters": [deep]})
            },
            expected: || NESTING_LEAD_IN.to_string(),
        },
        Surface {
            case: "a parameter of the transactional statement surface",
            operation: "ExecuteTransaction",
            request: |deep| {
                json!({"TransactStatements": [{
                    "Statement": format!(
                        "INSERT INTO \"{TABLE}\" VALUE {{'pk': 'deep', 'sk': 's1', 'doc': ?}}"),
                    "Parameters": [deep],
                }]})
            },
            expected: || NESTING_WITH_CLAUSE.to_string(),
        },
        Surface {
            case: "the item of an item write",
            operation: "PutItem",
            request: |deep| {
                json!({"TableName": TABLE,
                       "Item": {"pk": {"S": "deep"}, "sk": {"S": "s1"}, "doc": deep}})
            },
            expected: || format!("{ONE_VIOLATION}{NESTING_WITH_CLAUSE}"),
        },
    ]
}

/// A nested value as a PartiQL statement SPELLS it: the leaf in quotes inside the containers the
/// value nests it in, so the statement surface reaches the quota without binding a parameter.
fn spelled(value: &Value) -> String {
    if let Some(list) = value.get("L").and_then(Value::as_array) {
        return format!("[{}]", spelled(&list[0]));
    }
    if let Some(map) = value.get("M").and_then(Value::as_object) {
        let (name, held) = map.iter().next().expect("a nested map holds one member");
        return format!("{{'{name}': {}}}", spelled(held));
    }
    format!("'{}'", value["S"].as_str().unwrap_or_default())
}

#[tokio::test]
async fn the_nesting_quota_states_the_sentence_its_surface_takes() {
    let router = seeded().await;

    for surface in surfaces() {
        for how in [Nesting::Lists, Nesting::Maps] {
            // One level past the quota, and well past it: how far past never changes the sentence.
            for past in [1, 9] {
                let levels = MAX_ATTRIBUTE_DEPTH + past;
                let case = format!("{} nesting {levels} levels of {how:?}", surface.case);
                let deep = nested(levels, how);
                let (status, answered) =
                    call(&router, surface.operation, (surface.request)(&deep)).await;
                assert_eq!(
                    (status, error_code(&answered).as_str()),
                    (400, "ValidationException"),
                    "case {case:?}: expected 400 ValidationException, got {status} with {answered}"
                );
                let expected = (surface.expected)();
                let stated = message(&answered);
                assert_eq!(
                    stated, expected,
                    "case {case:?}: expected {expected:?}, got {stated:?}"
                );
            }
        }
    }

    // Nothing any refused call carried was written.
    let refused = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "deep"}, "sk": {"S": "s1"}},
               "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        refused.get("Item"),
        None,
        "case a refused write: it stores nothing, got {refused}"
    );

    // AT the documented depth the same statement is served and the value reads back whole, which
    // is what makes the rows above about the quota's boundary.
    let admitted = nested(MAX_ATTRIBUTE_DEPTH, Nesting::Maps);
    ok(
        &router,
        "ExecuteStatement",
        json!({"Statement": format!(
                   "INSERT INTO \"{TABLE}\" VALUE {{'pk': 'admitted', 'sk': 's1', 'doc': ?}}"),
               "Parameters": [admitted.clone()]}),
    )
    .await;
    let stored = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "admitted"}, "sk": {"S": "s1"}},
               "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        stored["Item"]["doc"], admitted,
        "case a parameter at the documented depth: it is stored whole, got {stored}"
    );
}
