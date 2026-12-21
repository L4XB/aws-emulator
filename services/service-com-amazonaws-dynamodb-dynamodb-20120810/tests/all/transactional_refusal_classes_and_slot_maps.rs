// SPDX-License-Identifier: CC0-1.0

//! What a TRANSACTION answers when one of its members is turned down by the table it
//! addresses, what a transactional READ hands back per slot, and the two refusals a key
//! attribute decides — driven end to end over the wire.
//!
//! The rules pinned here:
//!
//! 1. a member of a transaction that the addressed table's KEY SCHEMA turns down is a failure
//!    of THAT member, so the call is `TransactionCanceledException` carrying `Message`
//!    "Transaction cancelled, please refer cancellation reasons for specific reasons [" + the
//!    comma-joined per-member reason codes + "]" and one `CancellationReasons` entry per
//!    member in request order — `ValidationError` with that member's own sentence, and `None`
//!    for every member that was not refused. It holds for the item API's
//!    `TransactWriteItems` and for the PartiQL `ExecuteTransaction` alike, and the SENTENCE
//!    is the item API's: "One or more parameter values were invalid: Missing the key <name> in
//!    the item" for a written item that gives a declared key attribute no value, and "The
//!    provided key element does not match the schema" for a key read as a whole;
//! 2. `TransactGetItems` answers one `ItemResponse` per `TransactItems` entry, each carrying
//!    its `Item` member: the map the get's projection came to, and the map with nothing in it
//!    where the get came to no name-value pair at all;
//! 3. a value that denotes no number at all is refused with "The parameter cannot be
//!    converted to a numeric value: " and the text the request sent behind it — the separator
//!    belongs to the fixed half, so a text of NO characters is named as the nothing it is;
//! 4. a read's document path that reaches INSIDE a key attribute of the key schema that read
//!    ADDRESSES is refused naming that attribute, while one reaching inside an attribute that
//!    is only ANOTHER index's key is served and simply matches nothing;
//! 5. a PartiQL statement that spells NEGATIVE ZERO as a decimal is refused naming the
//!    document holding the literal and where the statement spells it;
//! 6. `ExecuteTransaction` validates its statements in the order the request lists them and
//!    is refused for the FIRST statement that has a defect, whichever kind of defect that is.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, from `crate::emulator`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, emulator, error_code, message, ok};
use crate::table_items::create_active_table;

/// The clause every refusal of a parameter value in this service opens with, which the
/// documented `ValidationError` cancellation reason also states.
const INVALID_PARAMETER: &str = "One or more parameter values were invalid";

/// AWS's fixed sentence for a key read as a WHOLE that is not the table's.
const KEY_SCHEMA_MISMATCH: &str = "The provided key element does not match the schema";

/// The sentence a text that denotes no number at all earns, before the text it names.
const NOT_NUMERIC: &str = "The parameter cannot be converted to a numeric value";

/// The sentence a written item that gives `attribute` no value earns.
fn missing_the_key(attribute: &str) -> String {
    format!("{INVALID_PARAMETER}: Missing the key {attribute} in the item")
}

/// The `Message` a cancelled transaction carries: the fixed sentence over the per-member
/// reason codes, joined the way the response lists them.
fn cancelled_message(codes: &[&str]) -> String {
    format!(
        "Transaction cancelled, please refer cancellation reasons for specific reasons [{}]",
        codes.join(", ")
    )
}

/// The `(Code, Message)` pairs a response's `CancellationReasons` carries, in order, with
/// `None` for a reason that states no message.
fn reasons(body: &Value) -> Vec<(String, Option<String>)> {
    body["CancellationReasons"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|reason| {
            (
                reason["Code"].as_str().unwrap_or("<no Code>").to_string(),
                reason["Message"].as_str().map(ToString::to_string),
            )
        })
        .collect()
}

/// The table every transactional row addresses: a composite key schema, so a member can omit
/// either half of it.
const PAIRED: &str = "TxnRefusalPaired";

/// A table keyed by a partition key alone, so the rules are read for a schema of one element
/// as well as two.
const SOLO: &str = "TxnRefusalSolo";

/// An emulator holding the composite-keyed table above.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(
        &router,
        PAIRED,
        &[("pk", "HASH", "S"), ("sk", "RANGE", "N")],
    )
    .await;
    router
}

// ===========================================================================
// 1. A member the key schema turns down cancels the transaction
// ===========================================================================

/// One case: the item a transactional `Put` carries, and the reason its member must report.
struct MemberRow {
    case: &'static str,
    /// The `TransactItems` the request carries.
    elements: Vec<Value>,
    /// The `(Code, Message)` pairs the response must list, in request order.
    reasons: Vec<(&'static str, Option<String>)>,
}

#[tokio::test]
async fn a_member_the_key_schema_turns_down_cancels_the_transaction() {
    let router = emulator();
    create_active_table(
        &router,
        PAIRED,
        &[("pk", "HASH", "S"), ("sk", "RANGE", "N")],
    )
    .await;
    create_active_table(&router, SOLO, &[("only", "HASH", "S")]).await;

    // A `Put` whose item gives every declared key a value, for the slots that must report the
    // null code beside a refused one.
    let good_put = |partition: &str| {
        json!({"Put": {"TableName": PAIRED,
                       "Item": {"pk": {"S": partition}, "sk": {"N": "1"}}}})
    };
    // Rows differ in WHICH declared key the item omits, in the key schema's arity, in the
    // POSITION of the refused member, and in how many members the transaction carries.
    let rows: Vec<MemberRow> = vec![
        MemberRow {
            case: "an item with no value for the partition key",
            elements: vec![json!({"Put": {"TableName": PAIRED, "Item": {"sk": {"N": "1"}}}})],
            reasons: vec![("ValidationError", Some(missing_the_key("pk")))],
        },
        MemberRow {
            case: "an item with no value for the sort key",
            elements: vec![json!({"Put": {"TableName": PAIRED, "Item": {"pk": {"S": "a"}}}})],
            reasons: vec![("ValidationError", Some(missing_the_key("sk")))],
        },
        MemberRow {
            case: "an item with no value for either declared key",
            elements: vec![json!({"Put": {"TableName": PAIRED, "Item": {"spare": {"S": "x"}}}})],
            reasons: vec![("ValidationError", Some(missing_the_key("pk")))],
        },
        MemberRow {
            case: "a one-element schema whose item omits its only key",
            elements: vec![json!({"Put": {"TableName": SOLO, "Item": {"spare": {"S": "x"}}}})],
            reasons: vec![("ValidationError", Some(missing_the_key("only")))],
        },
        MemberRow {
            case: "the refused member LAST, beside one that is well formed",
            elements: vec![
                good_put("first"),
                json!({"Put": {"TableName": PAIRED, "Item": {"pk": {"S": "b"}}}}),
            ],
            reasons: vec![
                ("None", None),
                ("ValidationError", Some(missing_the_key("sk"))),
            ],
        },
        MemberRow {
            case: "the refused member FIRST, beside one that is well formed",
            elements: vec![
                json!({"Put": {"TableName": PAIRED, "Item": {"pk": {"S": "c"}}}}),
                good_put("second"),
            ],
            reasons: vec![
                ("ValidationError", Some(missing_the_key("sk"))),
                ("None", None),
            ],
        },
        MemberRow {
            case: "a Delete whose Key is not the schema's, read as a whole",
            elements: vec![json!({"Delete": {"TableName": PAIRED,
                                             "Key": {"pk": {"S": "d"}}}})],
            reasons: vec![("ValidationError", Some(KEY_SCHEMA_MISMATCH.to_string()))],
        },
    ];

    for row in &rows {
        let (status, body) = call(
            &router,
            "TransactWriteItems",
            json!({"TransactItems": row.elements}),
        )
        .await;
        let codes: Vec<&str> = row.reasons.iter().map(|(code, _)| *code).collect();
        let expected: Vec<(String, Option<String>)> = row
            .reasons
            .iter()
            .map(|(code, detail)| ((*code).to_string(), detail.clone()))
            .collect();
        let case = row.case;
        assert_eq!(
            (
                status,
                error_code(&body).as_str(),
                message(&body).as_str(),
                reasons(&body)
            ),
            (
                400,
                "TransactionCanceledException",
                cancelled_message(&codes).as_str(),
                expected
            ),
            "case {case:?}: expected the transaction cancelled with one reason per member, got \
             {status} with {body}"
        );
    }

    // The CONTROL: the same transaction with every declared key given a value COMMITS, and
    // the item it wrote is there to read — so the rows above are about the key the member
    // omitted rather than about the transaction.
    ok(
        &router,
        "TransactWriteItems",
        json!({"TransactItems": [good_put("control")]}),
    )
    .await;
    let read = ok(
        &router,
        "GetItem",
        json!({"TableName": PAIRED,
               "Key": {"pk": {"S": "control"}, "sk": {"N": "1"}},
               "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        read["Item"],
        json!({"pk": {"S": "control"}, "sk": {"N": "1"}}),
        "case a transaction every member of which is well formed: expected the written item \
         back, got {read}"
    );
}

#[tokio::test]
async fn a_statement_the_key_schema_turns_down_cancels_the_transaction() {
    let router = emulator();
    create_active_table(
        &router,
        PAIRED,
        &[("pk", "HASH", "S"), ("sk", "RANGE", "N")],
    )
    .await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": PAIRED, "Item": {"pk": {"S": "stored"}, "sk": {"N": "1"}}}),
    )
    .await;

    // A statement that changes the stored item, for the slots that report the null code
    // beside a refused one.
    let good = json!({"Statement": format!(
        "UPDATE \"{PAIRED}\" SET \"note\" = 'kept' WHERE \"pk\" = 'stored' AND \"sk\" = 1"
    )});
    // Rows differ in the STATEMENT that is refused (an insert whose tuple omits a declared
    // key, an update whose clause pins a key of another type), in WHICH key it is about, and
    // in the position of the refused statement.
    let rows: Vec<MemberRow> = vec![
        MemberRow {
            case: "an insert whose tuple gives the sort key no value",
            elements: vec![json!({"Statement": format!(
                "INSERT INTO \"{PAIRED}\" VALUE {{'pk': 'fresh'}}"
            )})],
            reasons: vec![("ValidationError", Some(missing_the_key("sk")))],
        },
        MemberRow {
            case: "an insert whose tuple gives the partition key no value",
            elements: vec![json!({"Statement": format!(
                "INSERT INTO \"{PAIRED}\" VALUE {{'sk': 2}}"
            )})],
            reasons: vec![("ValidationError", Some(missing_the_key("pk")))],
        },
        MemberRow {
            case: "a well-formed statement beside an insert missing a key",
            elements: vec![
                good.clone(),
                json!({"Statement": format!(
                    "INSERT INTO \"{PAIRED}\" VALUE {{'pk': 'fresh'}}"
                )}),
            ],
            reasons: vec![
                ("None", None),
                ("ValidationError", Some(missing_the_key("sk"))),
            ],
        },
        MemberRow {
            case: "an update pinning the sort key with a value of another type",
            elements: vec![
                good.clone(),
                json!({"Statement": format!(
                    "UPDATE \"{PAIRED}\" SET \"note\" = 'x' WHERE \"pk\" = 'stored' AND \
                     \"sk\" = 'one'"
                )}),
            ],
            reasons: vec![
                ("None", None),
                ("ValidationError", Some(KEY_SCHEMA_MISMATCH.to_string())),
            ],
        },
        MemberRow {
            case: "a delete pinning the partition key with a value of another type",
            elements: vec![json!({"Statement": format!(
                "DELETE FROM \"{PAIRED}\" WHERE \"pk\" = 7 AND \"sk\" = 1"
            )})],
            reasons: vec![("ValidationError", Some(KEY_SCHEMA_MISMATCH.to_string()))],
        },
    ];

    for row in &rows {
        let (status, body) = call(
            &router,
            "ExecuteTransaction",
            json!({"TransactStatements": row.elements}),
        )
        .await;
        let codes: Vec<&str> = row.reasons.iter().map(|(code, _)| *code).collect();
        let expected: Vec<(String, Option<String>)> = row
            .reasons
            .iter()
            .map(|(code, detail)| ((*code).to_string(), detail.clone()))
            .collect();
        let case = row.case;
        assert_eq!(
            (
                status,
                error_code(&body).as_str(),
                message(&body).as_str(),
                reasons(&body)
            ),
            (
                400,
                "TransactionCanceledException",
                cancelled_message(&codes).as_str(),
                expected
            ),
            "case {case:?}: expected the transaction cancelled with one reason per statement, \
             got {status} with {body}"
        );
    }

    // The CONTROL: nothing above was applied — a cancelled transaction writes nothing — and
    // the same well-formed statement on its own commits.
    ok(
        &router,
        "ExecuteTransaction",
        json!({"TransactStatements": [good]}),
    )
    .await;
    let read = ok(
        &router,
        "GetItem",
        json!({"TableName": PAIRED,
               "Key": {"pk": {"S": "stored"}, "sk": {"N": "1"}},
               "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        read["Item"]["note"],
        json!({"S": "kept"}),
        "case a transaction of one well-formed statement: expected the change applied, got \
         {read}"
    );
}

// ===========================================================================
// 2. Every transactional-read slot carries its Item map
// ===========================================================================

#[tokio::test]
async fn every_transactional_get_slot_carries_its_item_map() {
    let router = seeded().await;
    for partition in ["here", "beside", "beyond"] {
        ok(
            &router,
            "PutItem",
            json!({"TableName": PAIRED,
                   "Item": {"pk": {"S": partition}, "sk": {"N": "1"},
                            "note": {"S": "hello"}}}),
        )
        .await;
    }

    // Each row: the key a get addresses, the projection it states, and the map its slot must
    // carry. The rows span what the key holds and what the projection names of it; each
    // addresses its OWN key, because "transaction requests cannot include multiple operations
    // on one item".
    let rows: Vec<(&str, Value, Option<&str>, Value)> = vec![
        (
            "a key holding an item, read whole",
            json!({"pk": {"S": "here"}, "sk": {"N": "1"}}),
            None,
            json!({"pk": {"S": "here"}, "sk": {"N": "1"}, "note": {"S": "hello"}}),
        ),
        (
            "a key holding an item, projected on an attribute it holds",
            json!({"pk": {"S": "beside"}, "sk": {"N": "1"}}),
            Some("note"),
            json!({"note": {"S": "hello"}}),
        ),
        (
            "a key holding an item, projected on an attribute it does not hold",
            json!({"pk": {"S": "beyond"}, "sk": {"N": "1"}}),
            Some("absent"),
            json!({}),
        ),
        (
            "a key that holds no item",
            json!({"pk": {"S": "nowhere"}, "sk": {"N": "1"}}),
            None,
            json!({}),
        ),
        (
            "a key that holds no item, read under a projection",
            json!({"pk": {"S": "nowhere"}, "sk": {"N": "2"}}),
            Some("note"),
            json!({}),
        ),
    ];

    for (case, key, projection, expected) in &rows {
        let mut get = json!({"TableName": PAIRED, "Key": key.clone()});
        if let Some(projection) = projection {
            get["ProjectionExpression"] = Value::String((*projection).to_string());
        }
        let answered = ok(
            &router,
            "TransactGetItems",
            json!({"TransactItems": [{"Get": get}]}),
        )
        .await;
        assert_eq!(
            answered["Responses"][0]["Item"],
            *expected,
            "case {case:?}: every slot carries its Item map, got {answered}"
        );
    }

    // And the slots stay POSITIONAL: one transaction carrying every row reports one slot per
    // get, each holding its own map.
    let elements: Vec<Value> = rows
        .iter()
        .map(|(_, key, projection, _)| {
            let mut get = json!({"TableName": PAIRED, "Key": key.clone()});
            if let Some(projection) = projection {
                get["ProjectionExpression"] = Value::String((*projection).to_string());
            }
            json!({"Get": get})
        })
        .collect();
    let answered = ok(
        &router,
        "TransactGetItems",
        json!({"TransactItems": elements}),
    )
    .await;
    for (at, (case, _, _, expected)) in rows.iter().enumerate() {
        assert_eq!(
            answered["Responses"][at]["Item"],
            *expected,
            "case {case:?} at slot {at}: expected the map that get came to, got {answered}"
        );
    }
}

// ===========================================================================
// 3. The unreadable-number sentence names the text it could not convert
// ===========================================================================

#[tokio::test]
async fn the_unreadable_number_sentence_names_the_text_it_was_given() {
    let router = seeded().await;

    // Each row: the `N` text a request carried for a key value. The clause is the fixed
    // sentence, its separator, and the text as the request sent it — the empty text
    // included, which names the nothing it is.
    let texts: Vec<(&str, &str)> = vec![
        ("an empty text", ""),
        ("a word", "abc"),
        ("a sign with no digits", "-"),
        ("two decimal points", "1.2.3"),
        ("a hexadecimal spelling", "0x10"),
        ("an exponent with no mantissa", "e2"),
    ];

    for (case, text) in &texts {
        let expected = format!("{NOT_NUMERIC}: {text}");
        // The same text through three readers of a key value: the single-item read, the
        // transactional read, and the batched read.
        for (surface, operation, body) in [
            (
                "GetItem",
                "GetItem",
                json!({"TableName": PAIRED, "Key": {"pk": {"S": "p"}, "sk": {"N": text}}}),
            ),
            (
                "TransactGetItems",
                "TransactGetItems",
                json!({"TransactItems": [{"Get": {"TableName": PAIRED,
                                                  "Key": {"pk": {"S": "p"},
                                                          "sk": {"N": text}}}}]}),
            ),
            (
                "BatchGetItem",
                "BatchGetItem",
                json!({"RequestItems": {PAIRED: {"Keys": [{"pk": {"S": "p"},
                                                           "sk": {"N": text}}]}}}),
            ),
        ] {
            let (status, answered) = call(&router, operation, body).await;
            assert_eq!(
                (status, message(&answered).as_str()),
                (400, expected.as_str()),
                "case {case:?} on {surface}: expected {expected:?}, got {status} with {answered}"
            );
        }
    }
}

// ===========================================================================
// 4. A read's path into a key attribute of the schema it addresses
// ===========================================================================

/// The table the projection rows address: a composite key schema and one global secondary
/// index, so a path can name a key of the TABLE and a key of an index the read never
/// addresses.
const INDEXED: &str = "TxnRefusalIndexed";

/// AWS's fixed sentence for a path that reaches inside a key attribute.
fn not_a_scalar_key(attribute: &str) -> String {
    format!(
        "Key attributes must be scalars; list random access '[]' and map lookup '.' are not \
         allowed: Key: {attribute}"
    )
}

#[tokio::test]
async fn a_read_path_is_held_to_the_key_schema_the_read_addresses() {
    let router = emulator();
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": INDEXED,
            "KeySchema": [
                {"AttributeName": "pk", "KeyType": "HASH"},
                {"AttributeName": "sk", "KeyType": "RANGE"},
            ],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "sk", "AttributeType": "N"},
                {"AttributeName": "gpk", "AttributeType": "S"},
            ],
            "BillingMode": "PAY_PER_REQUEST",
            "GlobalSecondaryIndexes": [{
                "IndexName": "ByGpk",
                "KeySchema": [{"AttributeName": "gpk", "KeyType": "HASH"}],
                "Projection": {"ProjectionType": "ALL"},
            }],
        }),
    )
    .await;
    crate::emulator::describe_when_active(&router, "the indexed table", INDEXED).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": INDEXED,
               "Item": {"pk": {"S": "p"}, "sk": {"N": "1"}, "gpk": {"S": "g"}}}),
    )
    .await;
    let key = json!({"pk": {"S": "p"}, "sk": {"N": "1"}});

    // REFUSED: a path that reaches inside a key attribute of the key schema the read
    // ADDRESSES — the table's own for a read of the table, the index's for a read through it.
    let refused: Vec<(&str, &str, Value, String)> = vec![
        (
            "a get projecting into the partition key",
            "GetItem",
            json!({"TableName": INDEXED, "Key": key.clone(),
                   "ProjectionExpression": "pk.leaf"}),
            not_a_scalar_key("pk"),
        ),
        (
            "a get indexing the sort key as a list",
            "GetItem",
            json!({"TableName": INDEXED, "Key": key.clone(),
                   "ProjectionExpression": "sk[0]"}),
            not_a_scalar_key("sk"),
        ),
        (
            "a get projecting into the partition key behind an alias",
            "GetItem",
            json!({"TableName": INDEXED, "Key": key.clone(),
                   "ProjectionExpression": "#alias.leaf",
                   "ExpressionAttributeNames": {"#alias": "pk"}}),
            not_a_scalar_key("pk"),
        ),
        (
            "a scan THROUGH the index projecting into that index's key",
            "Scan",
            json!({"TableName": INDEXED, "IndexName": "ByGpk",
                   "ProjectionExpression": "gpk.leaf"}),
            not_a_scalar_key("gpk"),
        ),
        (
            "a transactional get projecting into the sort key",
            "TransactGetItems",
            json!({"TransactItems": [{"Get": {"TableName": INDEXED, "Key": key.clone(),
                                              "ProjectionExpression": "sk.leaf"}}]}),
            not_a_scalar_key("sk"),
        ),
    ];
    for (case, operation, request, stated) in &refused {
        let (status, body) = call(&router, operation, request.clone()).await;
        assert_eq!(
            (status, error_code(&body).as_str(), message(&body).as_str()),
            (400, "ValidationException", stated.as_str()),
            "case {case:?} on {operation}: expected {stated:?}, got {status} with {body}"
        );
    }

    // SERVED: a path reaching inside an attribute that is only ANOTHER index's key is an
    // ordinary attribute of the walk this read makes, so the read is served and the path
    // simply names a location the item does not hold — which is the EMPTY map.
    let (status, served) = call(
        &router,
        "GetItem",
        json!({"TableName": INDEXED, "Key": key.clone(),
               "ProjectionExpression": "gpk.leaf"}),
    )
    .await;
    assert_eq!(
        (status, served["Item"].clone()),
        (200, json!({})),
        "case a get projecting into an index key the get does not read through: expected the \
         empty item, got {status} with {served}"
    );
    let (status, served) = call(
        &router,
        "TransactGetItems",
        json!({"TransactItems": [{"Get": {"TableName": INDEXED, "Key": key,
                                          "ProjectionExpression": "gpk[0].leaf"}}]}),
    )
    .await;
    assert_eq!(
        (status, served["Responses"][0]["Item"].clone()),
        (200, json!({})),
        "case a transactional get projecting into an index key it does not read through: \
         expected the empty item, got {status} with {served}"
    );
}

// ===========================================================================
// 5. Negative zero, spelled as a decimal
// ===========================================================================

#[tokio::test]
async fn a_statement_spelling_negative_zero_as_a_decimal_is_refused() {
    let router = seeded().await;

    // Each row: the statement, and the clause it earns — the fixed sentence, the document
    // holding the literal, and where the statement spells it (line:column:width).
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "a negative zero under a key the insert writes",
            format!("INSERT INTO \"{PAIRED}\" VALUE {{'pk': 'a', 'sk': -0.0}}"),
            "0.0",
        ),
        (
            "a negative zero with several fractional digits",
            format!("INSERT INTO \"{PAIRED}\" VALUE {{'pk': 'a', 'sk': -0.000}}"),
            "0.000",
        ),
        (
            "a negative zero with no integral part",
            format!("INSERT INTO \"{PAIRED}\" VALUE {{'pk': 'a', 'sk': -.0}}"),
            ".0",
        ),
        (
            "a negative zero scaled by an exponent",
            format!("INSERT INTO \"{PAIRED}\" VALUE {{'pk': 'a', 'sk': -0.0e3}}"),
            "0.0e3",
        ),
        (
            "a negative zero a non-key attribute is assigned",
            format!(
                "UPDATE \"{PAIRED}\" SET \"amount\" = -0.0 WHERE \"pk\" = 'a' AND \"sk\" = 1"
            ),
            "0.0",
        ),
        (
            "a negative zero a clause compares a key against",
            format!("DELETE FROM \"{PAIRED}\" WHERE \"pk\" = 'a' AND \"sk\" = -0.0"),
            "0.0",
        ),
    ];

    for (case, statement, literal) in &rows {
        // The position the refusal names: the line, the column the literal opens at and its
        // own width, read off the statement text the row submits.
        let column = statement.find(literal).map_or(0, |at| at + 1);
        let expected = format!(
            "Negative zero decimal is not supported under key root at 1:{column}:{}",
            literal.chars().count()
        );
        let (status, body) = call(
            &router,
            "ExecuteStatement",
            json!({"Statement": statement}),
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str(), message(&body).as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected {expected:?}, got {status} with {body}"
        );
    }

    // The CONTROL: a literal that spells no negative-zero DECIMAL is stored as the number it
    // denotes — an integer zero however many zeroes it carries, a float zero, and a negative
    // value that is not zero.
    let served: Vec<(&str, String)> = vec![
        (
            "a negative integer zero",
            format!("INSERT INTO \"{PAIRED}\" VALUE {{'pk': 'int', 'sk': -0}}"),
        ),
        (
            "a negative zero float",
            format!("INSERT INTO \"{PAIRED}\" VALUE {{'pk': 'float', 'sk': -0e3}}"),
        ),
        (
            "a positive zero decimal",
            format!("INSERT INTO \"{PAIRED}\" VALUE {{'pk': 'positive', 'sk': +0.0}}"),
        ),
        (
            "a negative decimal that is not zero",
            format!("INSERT INTO \"{PAIRED}\" VALUE {{'pk': 'nonzero', 'sk': -0.5}}"),
        ),
    ];
    for (case, statement) in &served {
        let (status, body) = call(
            &router,
            "ExecuteStatement",
            json!({"Statement": statement}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the statement served, got {status} with {body}"
        );
    }
    // ...and the zero those inserts wrote is the canonical zero, which is what makes the rule
    // above about the SIGN the text carries rather than about the value.
    let read = ok(
        &router,
        "GetItem",
        json!({"TableName": PAIRED,
               "Key": {"pk": {"S": "int"}, "sk": {"N": "0"}},
               "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        read["Item"]["sk"],
        json!({"N": "0"}),
        "case a negative integer zero: the canonical zero addresses the item it wrote, got \
         {read}"
    );
}

// ===========================================================================
// 6. The statements of a transaction are validated in request order
// ===========================================================================

#[tokio::test]
async fn a_transaction_is_refused_for_its_first_defective_statement() {
    let router = seeded().await;

    // The defects, each as a statement and the clause it earns BEHIND the slot that carried
    // it: a check that names no further condition, a clause asking for an item image, a read
    // addressed at an index, and text that reads as no statement at all.
    let exists_defect = format!("EXISTS(SELECT * FROM \"{PAIRED}\" WHERE \"pk\" = 'a' AND \"sk\" = 1)");
    let returning_defect = format!(
        "UPDATE \"{PAIRED}\" SET \"note\" = 'x' WHERE \"pk\" = 'a' AND \"sk\" = 1 RETURNING \
         ALL NEW *"
    );
    let unparsable = format!("UPDATE \"{PAIRED}\" SET");
    let defects: Vec<(&str, String, &str)> = vec![
        (
            "a check that states no condition beside the key",
            exists_defect.clone(),
            "EXISTS() must contain a single item read with additional condition",
        ),
        (
            "a clause asking for an item image",
            returning_defect.clone(),
            "RETURNING clause is not supported in ExecuteTransaction.",
        ),
        (
            "text that reads as no statement",
            unparsable.clone(),
            "Statement wasn't well formed, can't be processed: Expected identifier for simple path",
        ),
    ];

    // Each defective statement is refused on its own, behind slot 0.
    for (case, statement, clause) in &defects {
        let expected = format!("Validation failed in TransactStatements[0]: {clause}");
        let (status, body) = call(
            &router,
            "ExecuteTransaction",
            json!({"TransactStatements": [{"Statement": statement}]}),
        )
        .await;
        assert_eq!(
            (status, message(&body).as_str()),
            (400, expected.as_str()),
            "case {case:?} alone: expected {expected:?}, got {status} with {body}"
        );
    }

    // And a transaction carrying TWO of them is refused for the FIRST, whichever pair it is
    // and whichever kind of defect stands where: the statements are validated in the order
    // the request lists them.
    for (first_case, first, clause) in &defects {
        for (second_case, second, _) in &defects {
            let expected = format!("Validation failed in TransactStatements[0]: {clause}");
            let (status, body) = call(
                &router,
                "ExecuteTransaction",
                json!({"TransactStatements": [
                    {"Statement": first},
                    {"Statement": second},
                ]}),
            )
            .await;
            assert_eq!(
                (status, message(&body).as_str()),
                (400, expected.as_str()),
                "case {first_case:?} before {second_case:?}: expected the FIRST statement's \
                 defect {expected:?}, got {status} with {body}"
            );
        }
    }
}

// ===========================================================================
// 7. A transaction whose statements carry `?` markers is served
// ===========================================================================

#[tokio::test]
async fn a_transaction_binds_every_marker_its_statements_spell() {
    let router = seeded().await;

    // The item every row is read against, written fresh before each of them so one row's
    // change is never another row's premise.
    let seed = json!({"pk": {"S": "bound"}, "sk": {"N": "1"}, "note": {"S": "after"},
                      "total": {"N": "5"}, "set": {"SS": ["a", "b"]}});

    // Each row: one statement of a transaction and the values its markers stand for. The rows
    // span the positions a `?` may stand in — an item's attribute, an assigned value, a
    // compared key, a member of a collection, an operand of a range, an argument of a call —
    // so a marker is counted wherever the statement spells one.
    let rows: Vec<(&str, String, Vec<Value>)> = vec![
        (
            "markers for an inserted item's attributes",
            format!("INSERT INTO \"{PAIRED}\" VALUE {{'pk': ?, 'sk': ?, 'note': ?}}"),
            vec![json!({"S": "m1"}), json!({"N": "1"}), json!({"S": "n"})],
        ),
        (
            "markers for an assigned value and a compared key",
            format!("UPDATE \"{PAIRED}\" SET \"note\" = ? WHERE \"pk\" = ? AND \"sk\" = ?"),
            vec![json!({"S": "after"}), json!({"S": "bound"}), json!({"N": "1"})],
        ),
        (
            "markers for a removed attribute's key",
            format!("UPDATE \"{PAIRED}\" REMOVE \"note\" WHERE \"pk\" = ? AND \"sk\" = ?"),
            vec![json!({"S": "bound"}), json!({"N": "1"})],
        ),
        (
            "a marker inside a collection the clause assigns",
            format!("UPDATE \"{PAIRED}\" SET \"tags\" = [?, ?] WHERE \"pk\" = ? AND \"sk\" = ?"),
            vec![
                json!({"S": "one"}),
                json!({"S": "two"}),
                json!({"S": "bound"}),
                json!({"N": "1"}),
            ],
        ),
        (
            "a marker inside a set the clause assigns",
            format!("UPDATE \"{PAIRED}\" SET \"set\" = ? WHERE \"pk\" = ? AND \"sk\" = ?"),
            vec![
                json!({"SS": ["a", "b"]}),
                json!({"S": "bound"}),
                json!({"N": "1"}),
            ],
        ),
        (
            "markers for a deleted item's key",
            format!("DELETE FROM \"{PAIRED}\" WHERE \"pk\" = ? AND \"sk\" = ?"),
            vec![json!({"S": "m1"}), json!({"N": "1"})],
        ),
        (
            "a marker the whole inserted item stands in",
            format!("INSERT INTO \"{PAIRED}\" VALUE ?"),
            vec![json!({"M": {"pk": {"S": "m2"}, "sk": {"N": "1"}}})],
        ),
        (
            "markers inside a nested document the clause assigns",
            format!(
                "UPDATE \"{PAIRED}\" SET \"doc\" = {{'leaf': ?}} WHERE \"pk\" = ? AND \"sk\" = ?"
            ),
            vec![
                json!({"S": "deep"}),
                json!({"S": "bound"}),
                json!({"N": "1"}),
            ],
        ),
        (
            "a marker an added set member stands in",
            format!(
                "UPDATE \"{PAIRED}\" SET \"set\" = set_add(\"set\", ?) WHERE \"pk\" = ? AND \
                 \"sk\" = ?"
            ),
            vec![
                json!({"SS": ["c"]}),
                json!({"S": "bound"}),
                json!({"N": "1"}),
            ],
        ),
        (
            "markers either side of a sum the clause assigns",
            format!(
                "UPDATE \"{PAIRED}\" SET \"total\" = ? + ? WHERE \"pk\" = ? AND \"sk\" = ?"
            ),
            vec![
                json!({"N": "1"}),
                json!({"N": "2"}),
                json!({"S": "bound"}),
                json!({"N": "1"}),
            ],
        ),
        (
            "a marker a check's further condition compares against",
            format!(
                "EXISTS(SELECT * FROM \"{PAIRED}\" WHERE \"pk\" = ? AND \"sk\" = ? AND \
                 \"note\" = ?)"
            ),
            vec![
                json!({"S": "bound"}),
                json!({"N": "1"}),
                json!({"S": "after"}),
            ],
        ),
        (
            "markers a range test compares a non-key attribute against",
            format!(
                "UPDATE \"{PAIRED}\" SET \"note\" = 'ranged' WHERE \"pk\" = ? AND \"sk\" = ? \
                 AND \"total\" BETWEEN ? AND ?"
            ),
            vec![
                json!({"S": "bound"}),
                json!({"N": "1"}),
                json!({"N": "0"}),
                json!({"N": "9"}),
            ],
        ),
        (
            "markers a membership test lists",
            format!(
                "UPDATE \"{PAIRED}\" SET \"note\" = 'listed' WHERE \"pk\" = ? AND \"sk\" = ? \
                 AND \"note\" IN [?, ?]"
            ),
            vec![
                json!({"S": "bound"}),
                json!({"N": "1"}),
                json!({"S": "after"}),
                json!({"S": "other"}),
            ],
        ),
        (
            "a marker a call compares a prefix against",
            format!(
                "UPDATE \"{PAIRED}\" SET \"note\" = 'prefixed' WHERE \"pk\" = ? AND \
                 \"sk\" = ? AND begins_with(\"note\", ?)"
            ),
            vec![
                json!({"S": "bound"}),
                json!({"N": "1"}),
                json!({"S": "af"}),
            ],
        ),
        (
            "a marker a size comparison states",
            format!(
                "UPDATE \"{PAIRED}\" SET \"note\" = 'sized' WHERE \"pk\" = ? AND \"sk\" = ? \
                 AND size(\"note\") > ?"
            ),
            vec![
                json!({"S": "bound"}),
                json!({"N": "1"}),
                json!({"N": "1"}),
            ],
        ),
        (
            "markers of the clause order the language states a write in",
            format!(
                "FROM \"{PAIRED}\" WHERE \"pk\" = ? AND \"sk\" = ? SET \"note\" = ?"
            ),
            vec![
                json!({"S": "bound"}),
                json!({"N": "1"}),
                json!({"S": "ordered"}),
            ],
        ),
        (
            "a marker a membership of a set the clause removes states",
            format!(
                "UPDATE \"{PAIRED}\" SET \"set\" = set_delete(\"set\", ?) WHERE \"pk\" = ? \
                 AND \"sk\" = ?"
            ),
            vec![
                json!({"SS": ["b"]}),
                json!({"S": "bound"}),
                json!({"N": "1"}),
            ],
        ),
        (
            "a marker a type test compares against",
            format!(
                "UPDATE \"{PAIRED}\" SET \"note\" = 'typed' WHERE \"pk\" = ? AND \"sk\" = ? \
                 AND attribute_type(\"note\", ?)"
            ),
            vec![
                json!({"S": "bound"}),
                json!({"N": "1"}),
                json!({"S": "S"}),
            ],
        ),
        (
            "a marker a containment test compares against",
            format!(
                "UPDATE \"{PAIRED}\" SET \"note\" = 'contained' WHERE \"pk\" = ? AND \
                 \"sk\" = ? AND contains(\"note\", ?)"
            ),
            vec![
                json!({"S": "bound"}),
                json!({"N": "1"}),
                json!({"S": "fte"}),
            ],
        ),
    ];

    for (case, statement, parameters) in &rows {
        // The premise every row is read against, written fresh: a row's own change never
        // decides the row after it.
        ok(
            &router,
            "PutItem",
            json!({"TableName": PAIRED, "Item": seed.clone()}),
        )
        .await;
        let (status, body) = call(
            &router,
            "ExecuteTransaction",
            json!({"TransactStatements": [
                {"Statement": statement, "Parameters": parameters},
            ]}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: every marker the statement spells is bound, got {status} with \
             {body}"
        );
    }

    // And the write the last row applied is there to read: the markers carried the values.
    let read = ok(
        &router,
        "GetItem",
        json!({"TableName": PAIRED,
               "Key": {"pk": {"S": "bound"}, "sk": {"N": "1"}},
               "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        read["Item"]["note"],
        json!({"S": "contained"}),
        "case a marker a containment test compares against: expected the change the statement \
         applied, got {read}"
    );

    // A READ transaction binds its markers the same way: the statement addresses one item by
    // the key its markers stand for, and the slot reports that item.
    let answered = ok(
        &router,
        "ExecuteTransaction",
        json!({"TransactStatements": [{
            "Statement": format!(
                "SELECT * FROM \"{PAIRED}\" WHERE \"pk\" = ? AND \"sk\" = ?"
            ),
            "Parameters": [{"S": "bound"}, {"N": "1"}],
        }]}),
    )
    .await;
    assert_eq!(
        answered["Responses"][0]["Item"]["note"],
        json!({"S": "contained"}),
        "case a read whose markers stand for the key: expected the addressed item, got \
         {answered}"
    );
}
