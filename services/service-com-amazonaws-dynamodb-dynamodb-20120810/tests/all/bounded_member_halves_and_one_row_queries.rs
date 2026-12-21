// SPDX-License-Identifier: CC0-1.0

//! Four refusal rules about a request's OWN members, each read over a TABLE of inputs rather
//! than one recorded request:
//!
//! 1. a text an `N` carries that denotes no number is refused with that class's fixed
//!    sentence, and the text the request sent is named behind it as `: <text>` — the
//!    separator belongs to the SENTENCE, so a literal of no characters is named behind it as
//!    the nothing it is;
//! 2. an ATTRIBUTE NAME a legacy condition carries — the name its entry is keyed by, and the
//!    key of any map inside an operand — is held to the ceiling the model declares on the
//!    shape every member carrying a name targets (`smithy_query(query="shape",
//!    shape="com.amazonaws.dynamodb#AttributeName")` gives `@length` 0..65535), and that rule
//!    is applied BEFORE the operand's type is compared against the key schema: a name past
//!    the ceiling is refused for its size whatever type the value it names sits in;
//! 3. a table-naming member PAST the maximum its shape declares (`TableArn`, `@length`
//!    1..1024) is refused by that maximum, with the member named as the model spells it on
//!    the wire and NOTHING of the rejected value echoed — on the keyed UPDATE as on the keyed
//!    READ and the single-item WRITE;
//! 4. a `Query` whose key condition pins EVERY element of the TABLE'S OWN key can return at
//!    most one row — "the primary key uniquely identifies each item in the table" — so it
//!    reports no page and an `ExclusiveStartKey` beside it is refused for the query not being
//!    restartable, wherever that key falls relative to the condition. A secondary index's key
//!    identifies no single entry, so the same condition read through one still pages.
//!
//! Each rule carries its CONTROL, so none of them passes by refusing everything: a text that
//! IS a number, a name AT the ceiling, a name the member admits, and a condition that leaves a
//! sort key free are all served or refused by the other rule they are about.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};
use crate::table_items::create_active_table;

/// The table rules 1 to 3 address: a string partition key and a NUMBER sort key, so a
/// malformed `N` can arrive as a key as well as as an attribute.
const TABLE: &str = "BoundedMemberHalves";

/// The envelope a clause about a member of the input itself is counted in.
const ENVELOPE: &str = "1 validation error detected: ";

/// The refusal `request` earns, held to the class first so another refusal cannot pass for
/// the one a row is about.
async fn refusal(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: Value,
) -> String {
    let (status, body) = call(router, operation, request).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case {case:?} ({operation}): expected 400 ValidationException, got {status} with {body}"
    );
    message(&body)
}

// ===========================================================================
// RULE 1 — the separator belongs to the sentence that introduces the literal
// ===========================================================================

/// The fixed sentence a text that denotes no number earns.
const NOT_NUMERIC: &str = "The parameter cannot be converted to a numeric value";

/// That sentence over `literal`: the sentence, its separator, and the literal the request
/// sent behind it — the nothing it sent included.
fn conversion_clause(literal: &str) -> String {
    format!("{NOT_NUMERIC}: {literal}")
}

#[tokio::test]
async fn a_numeric_literal_is_named_behind_the_separator_that_introduces_it() {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S"), ("sk", "RANGE", "N")]).await;

    // The literals span the forms a text that is no number takes, the text of NO characters
    // among them — the one that shows which half of the template the separator belongs to.
    for literal in ["", "abc", "-", "1.2.3", "1e", "0x10"] {
        let clause = conversion_clause(literal);
        // Each surface states a clause about a value it was handed in its own form: a
        // batched write states it bare, a single-item write counts it in the envelope.
        let surfaces: Vec<(&str, &str, Value, String)> = vec![
            (
                "a key a batched write deletes",
                "BatchWriteItem",
                json!({"RequestItems": {TABLE: [
                    {"DeleteRequest": {"Key": {"pk": {"S": "a"}, "sk": {"N": literal}}}},
                ]}}),
                clause.clone(),
            ),
            (
                "an item attribute a single-item write stores",
                "PutItem",
                json!({"TableName": TABLE,
                       "Item": {"pk": {"S": "a"}, "sk": {"N": "1"}, "v": {"N": literal}}}),
                format!("{ENVELOPE}{clause}"),
            ),
        ];
        for (position, operation, request, expected) in surfaces {
            let case = format!("the literal {literal:?} as {position}");
            let stated = refusal(&router, &case, operation, request).await;
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    // THE CONTROL: a literal that IS a number is stored and reads back, so the rows above
    // are about the text and not about the surfaces that carried it.
    ok(
        &router,
        "PutItem",
        json!({"TableName": TABLE,
               "Item": {"pk": {"S": "a"}, "sk": {"N": "1"}, "v": {"N": "1.5"}}}),
    )
    .await;
    let read = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "a"}, "sk": {"N": "1"}},
               "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        read["Item"]["v"],
        json!({"N": "1.5"}),
        "case a literal that is a number: expected it stored, got {read}"
    );
}

// ===========================================================================
// RULE 2 — the attribute-name ceiling outranks the condition's type comparison
// ===========================================================================

/// The ceiling the model declares on an attribute name, in bytes, and the first size past it
/// — which is the size the sentence states.
const MAX_ATTRIBUTE_NAME_BYTES: usize = 65535;

/// The sentence a name past that ceiling earns, whichever member carried it.
fn too_large() -> String {
    format!(
        "Attribute name is too large, must be less than {} bytes",
        MAX_ATTRIBUTE_NAME_BYTES + 1
    )
}

/// The sentence an operand whose TYPE is not the one the schema declares for the attribute it
/// is compared with earns — the rule the name ceiling is stated ahead of.
const CONDITION_TYPE: &str =
    "One or more parameter values were invalid: Condition parameter type does not match schema \
     type";

/// A name of `bytes` ASCII characters, which is `bytes` UTF-8 bytes.
fn name_of(bytes: usize) -> String {
    "n".repeat(bytes)
}

/// An `M` value holding ONE entry under `name`, which is where a condition operand carries an
/// attribute name of the caller's own.
fn map_keyed_by(name: &str) -> Value {
    let mut map = serde_json::Map::new();
    map.insert(name.to_string(), json!({"S": "a"}));
    json!({ "M": Value::Object(map) })
}

/// A condition MAP holding one `condition` under `name` — the member a legacy key condition
/// or filter arrives in, keyed by the attribute it is about.
fn conditions_keyed_by(name: &str, condition: Value) -> Value {
    let mut map = serde_json::Map::new();
    map.insert(name.to_string(), condition);
    Value::Object(map)
}

/// A legacy condition entry comparing an attribute with `operands` for equality.
fn equality(operands: Vec<Value>) -> Value {
    json!({"ComparisonOperator": "EQ", "AttributeValueList": operands})
}

#[tokio::test]
async fn an_attribute_name_past_its_ceiling_is_refused_before_the_schema_type_comparison() {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S"), ("sk", "RANGE", "N")]).await;

    let over = name_of(MAX_ATTRIBUTE_NAME_BYTES + 1);
    let far_over = name_of(MAX_ATTRIBUTE_NAME_BYTES * 2);

    // Each row: the case and the request. The rows span WHERE the over-long name sits (a map
    // key inside a condition operand, the same key one list deeper, and the name the entry
    // itself is keyed by), WHICH condition map carried it (the key condition a query reads
    // and the filter map it narrows its result with) and HOW far past the ceiling it is.
    let rows: Vec<(&str, Value)> = vec![
        (
            "a map key inside a key-condition operand",
            json!({"TableName": TABLE,
                   "KeyConditions": conditions_keyed_by(
                       "pk", equality(vec![map_keyed_by(&over)]))}),
        ),
        (
            "a map key one list deeper inside a key-condition operand",
            json!({"TableName": TABLE,
                   "KeyConditions": conditions_keyed_by(
                       "pk", equality(vec![json!({"L": [map_keyed_by(&over)]})]))}),
        ),
        (
            "a map key far past the ceiling inside a key-condition operand",
            json!({"TableName": TABLE,
                   "KeyConditions": conditions_keyed_by(
                       "pk", equality(vec![map_keyed_by(&far_over)]))}),
        ),
        (
            "the name a key-condition entry is keyed by",
            json!({"TableName": TABLE,
                   "KeyConditions": conditions_keyed_by(
                       &over, equality(vec![json!({"S": "a"})]))}),
        ),
        (
            "a map key inside a filter operand",
            json!({"TableName": TABLE,
                   "KeyConditions": conditions_keyed_by("pk", equality(vec![json!({"S": "a"})])),
                   "QueryFilter": conditions_keyed_by(
                       "note", equality(vec![map_keyed_by(&over)]))}),
        ),
        (
            "the name a filter entry is keyed by",
            json!({"TableName": TABLE,
                   "KeyConditions": conditions_keyed_by("pk", equality(vec![json!({"S": "a"})])),
                   "QueryFilter": conditions_keyed_by(
                       &over, equality(vec![json!({"S": "a"})]))}),
        ),
    ];

    let expected = too_large();
    for (case, request) in rows {
        let stated = refusal(&router, case, "Query", request).await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // THE BOUNDARY: a name AT the ceiling is inside it, so the same operand is held to the
    // rule the ceiling is stated ahead of — its type against the key schema's — which shows
    // the order of the two and that the ceiling is the first size that is too large.
    let at_the_ceiling = refusal(
        &router,
        "a map key at the ceiling inside a key-condition operand",
        "Query",
        json!({"TableName": TABLE,
               "KeyConditions": conditions_keyed_by(
                   "pk",
                   equality(vec![map_keyed_by(&name_of(MAX_ATTRIBUTE_NAME_BYTES))]))}),
    )
    .await;
    assert_eq!(
        at_the_ceiling, CONDITION_TYPE,
        "case a map key at the ceiling: expected the type comparison {CONDITION_TYPE:?}, got \
         {at_the_ceiling:?}"
    );

    // And a key condition whose names and types the rules admit is served.
    let served = ok(
        &router,
        "Query",
        json!({"TableName": TABLE,
               "KeyConditions": conditions_keyed_by("pk", equality(vec![json!({"S": "a"})]))}),
    )
    .await;
    assert_eq!(
        served["Count"],
        json!(0),
        "case a well-formed key condition: expected an empty page, got {served}"
    );
}

// ===========================================================================
// RULE 3 — a table-naming member past its maximum echoes nothing
// ===========================================================================

/// The maximum the shape every table-naming member targets declares.
const MAX_TABLE_ARN: usize = 1024;

#[tokio::test]
async fn a_table_name_past_the_members_maximum_names_the_member_and_echoes_nothing() {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S"), ("sk", "RANGE", "N")]).await;

    let expected = format!(
        "{ENVELOPE}Value at 'TableName' failed to satisfy constraint: Member must have length \
         less than or equal to {MAX_TABLE_ARN}"
    );

    // Each row: the operation and the rest of the request it carries beside the name. The
    // rows span the operations that answer the selector check — the keyed UPDATE, the keyed
    // READ and the single-item WRITE — and the lengths span one character past the maximum
    // and far past it.
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "a keyed update",
            "UpdateItem",
            json!({"Key": {"pk": {"S": "a"}, "sk": {"N": "1"}},
                   "UpdateExpression": "SET note = :v",
                   "ExpressionAttributeValues": {":v": {"S": "x"}}}),
        ),
        (
            "a keyed read",
            "GetItem",
            json!({"Key": {"pk": {"S": "a"}, "sk": {"N": "1"}}}),
        ),
        (
            "a single-item write",
            "PutItem",
            json!({"Item": {"pk": {"S": "a"}, "sk": {"N": "1"}}}),
        ),
    ];

    for (case, operation, rest) in rows {
        for length in [MAX_TABLE_ARN + 1, MAX_TABLE_ARN * 2] {
            let name = "q".repeat(length);
            let mut request = rest.clone();
            request["TableName"] = json!(name);
            let case = format!("{case} naming a table of {length} characters");
            let stated = refusal(&router, &case, operation, request).await;
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
            assert!(
                !stated.contains(&name),
                "case {case:?}: the clause must echo none of the rejected name, got a message \
                 of {} bytes",
                stated.len()
            );
        }
    }

    // THE CONTROL: a name the member ADMITS is not refused by that maximum at all — the one
    // AT it included, which is the last value inside the bound.
    for (case, name) in [
        ("a name at the member's maximum", "q".repeat(MAX_TABLE_ARN)),
        ("the table this suite created", TABLE.to_string()),
    ] {
        let (status, body) = call(
            &router,
            "GetItem",
            json!({"TableName": name, "Key": {"pk": {"S": "a"}, "sk": {"N": "1"}}}),
        )
        .await;
        assert!(
            !message(&body).contains("less than or equal to 1024"),
            "case {case:?}: a name inside the bound states no maximum, got {status} with {body}"
        );
    }
}

// ===========================================================================
// RULE 4 — a query that can return at most one row cannot be restarted
// ===========================================================================

/// AWS's fixed sentence for such a query.
const AT_MOST_ONE_ROW: &str = "The query can return at most one row and cannot be restarted";

/// The table keyed on its PARTITION KEY ALONE, whose one key element a condition pins with
/// the partition equality every key condition states.
const SIMPLE: &str = "OneRowSimple";

/// The table keyed on a partition and a sort key, carrying a composite secondary index and
/// one keyed on its own partition attribute alone.
const COMPOSITE: &str = "OneRowComposite";

/// Those two indexes of it.
const COMPOSITE_INDEX: &str = "ByGpkGsk";
const SIMPLE_INDEX: &str = "ByHpk";

/// An emulator holding both tables, each with one item so a page has something to report.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, SIMPLE, &[("pk", "HASH", "S")]).await;
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": COMPOSITE,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"},
                          {"AttributeName": "sk", "KeyType": "RANGE"}],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "sk", "AttributeType": "N"},
                {"AttributeName": "gpk", "AttributeType": "S"},
                {"AttributeName": "gsk", "AttributeType": "N"},
                {"AttributeName": "hpk", "AttributeType": "S"},
            ],
            "BillingMode": "PAY_PER_REQUEST",
            "GlobalSecondaryIndexes": [
                {"IndexName": COMPOSITE_INDEX,
                 "KeySchema": [{"AttributeName": "gpk", "KeyType": "HASH"},
                               {"AttributeName": "gsk", "KeyType": "RANGE"}],
                 "Projection": {"ProjectionType": "ALL"}},
                {"IndexName": SIMPLE_INDEX,
                 "KeySchema": [{"AttributeName": "hpk", "KeyType": "HASH"}],
                 "Projection": {"ProjectionType": "ALL"}},
            ],
        }),
    )
    .await;
    describe_when_active(&router, "the composite table", COMPOSITE).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": SIMPLE, "Item": {"pk": {"S": "one"}}}),
    )
    .await;
    for sort in ["1", "2"] {
        ok(
            &router,
            "PutItem",
            json!({"TableName": COMPOSITE, "Item": {
                "pk": {"S": "one"}, "sk": {"N": sort},
                "gpk": {"S": "g"}, "gsk": {"N": sort},
                "hpk": {"S": "h"},
            }}),
        )
        .await;
    }
    router
}

#[tokio::test]
async fn a_query_pinning_every_key_element_cannot_be_restarted_from_a_token() {
    let router = seeded().await;

    // Each row: the case, the request, and the page it is SERVED — `None` where the query
    // cannot be restarted at all, and the row count where it can, which is every query over a
    // SECONDARY INDEX, whose key identifies no single entry. The rows span the SCHEMA the
    // query reads (a table keyed on its partition key alone, a composite table's own key
    // through either generation of the key-condition member, a composite secondary index and
    // one keyed on its partition attribute alone) and WHERE the token falls (the one key the
    // condition selects, and a key the condition never reads) — the sentence is about what the
    // query can return, so where the token falls does not decide it.
    let rows: Vec<(&str, Value, Option<u64>)> = vec![
        (
            "a table keyed on its partition key alone",
            json!({"TableName": SIMPLE,
                   "KeyConditionExpression": "pk = :p",
                   "ExpressionAttributeValues": {":p": {"S": "one"}},
                   "ExclusiveStartKey": {"pk": {"S": "one"}}}),
            None,
        ),
        (
            "the same table with a token in another partition",
            json!({"TableName": SIMPLE,
                   "KeyConditionExpression": "pk = :p",
                   "ExpressionAttributeValues": {":p": {"S": "one"}},
                   "ExclusiveStartKey": {"pk": {"S": "other"}}}),
            None,
        ),
        (
            "a composite key pinned by two equalities",
            json!({"TableName": COMPOSITE,
                   "KeyConditionExpression": "pk = :p AND sk = :s",
                   "ExpressionAttributeValues": {":p": {"S": "one"}, ":s": {"N": "1"}},
                   "ExclusiveStartKey": {"pk": {"S": "one"}, "sk": {"N": "1"}}}),
            None,
        ),
        (
            "the same condition with a token the sort equality excludes",
            json!({"TableName": COMPOSITE,
                   "KeyConditionExpression": "pk = :p AND sk = :s",
                   "ExpressionAttributeValues": {":p": {"S": "one"}, ":s": {"N": "1"}},
                   "ExclusiveStartKey": {"pk": {"S": "one"}, "sk": {"N": "2"}}}),
            None,
        ),
        (
            "the same condition stated through the legacy key-conditions map",
            json!({"TableName": COMPOSITE, "KeyConditions": {
                       "pk": {"ComparisonOperator": "EQ", "AttributeValueList": [{"S": "one"}]},
                       "sk": {"ComparisonOperator": "EQ", "AttributeValueList": [{"N": "1"}]},
                   },
                   "ExclusiveStartKey": {"pk": {"S": "one"}, "sk": {"N": "1"}}}),
            None,
        ),
        (
            "a composite secondary index pinned by two equalities",
            json!({"TableName": COMPOSITE, "IndexName": COMPOSITE_INDEX,
                   "KeyConditionExpression": "gpk = :g AND gsk = :s",
                   "ExpressionAttributeValues": {":g": {"S": "g"}, ":s": {"N": "1"}},
                   "ExclusiveStartKey": {"gpk": {"S": "g"}, "gsk": {"N": "1"},
                                         "pk": {"S": "one"}, "sk": {"N": "1"}}}),
            // The index holds one entry per stored item, the condition selects the one at
            // `gsk = 1`, and the token is that entry: the page past it is empty.
            Some(0),
        ),
        (
            "a secondary index keyed on its partition attribute alone",
            json!({"TableName": COMPOSITE, "IndexName": SIMPLE_INDEX,
                   "KeyConditionExpression": "hpk = :h",
                   "ExpressionAttributeValues": {":h": {"S": "h"}},
                   "ExclusiveStartKey": {"hpk": {"S": "h"},
                                         "pk": {"S": "one"}, "sk": {"N": "1"}}}),
            // BOTH stored items carry this index's key, so the condition selects two entries
            // and the token names the first: the page past it carries the second.
            Some(1),
        ),
    ];

    for (case, request, served) in rows {
        // A condition over a SECONDARY INDEX pins no unique key — many items may carry one
        // index key — so such a query still walks a page and the token resumes it strictly
        // after the entry it names: those rows are the BOUNDARY of this rule.
        if let Some(count) = served {
            let page = ok(&router, "Query", request).await;
            assert_eq!(
                page["Count"],
                json!(count),
                "case {case:?}: an index query resumes from its token, got {page}"
            );
            continue;
        }
        let stated = refusal(&router, case, "Query", request).await;
        assert_eq!(
            stated, AT_MOST_ONE_ROW,
            "case {case:?}: expected {AT_MOST_ONE_ROW:?}, got {stated:?}"
        );
    }

    // THE CONTROLS. A condition that leaves the sort key FREE selects a range of keys, which
    // is what a page walks: the token resumes it.
    let page = ok(
        &router,
        "Query",
        json!({"TableName": COMPOSITE,
               "KeyConditionExpression": "pk = :p",
               "ExpressionAttributeValues": {":p": {"S": "one"}},
               "Limit": 1}),
    )
    .await;
    let resumed = ok(
        &router,
        "Query",
        json!({"TableName": COMPOSITE,
               "KeyConditionExpression": "pk = :p",
               "ExpressionAttributeValues": {":p": {"S": "one"}},
               "ExclusiveStartKey": page["LastEvaluatedKey"].clone()}),
    )
    .await;
    assert_eq!(
        resumed["Count"],
        json!(1),
        "case a condition that leaves the sort key free: the token resumes the page, got \
         {resumed}"
    );

    // And a condition that NARROWS the sort key without pinning it keeps the boundary
    // sentences, so the one-row refusal has not swallowed them.
    let outside = refusal(
        &router,
        "a token the range predicate excludes",
        "Query",
        json!({"TableName": COMPOSITE,
               "KeyConditionExpression": "pk = :p AND sk > :s",
               "ExpressionAttributeValues": {":p": {"S": "one"}, ":s": {"N": "1"}},
               "ExclusiveStartKey": {"pk": {"S": "one"}, "sk": {"N": "1"}}}),
    )
    .await;
    assert_eq!(
        outside, "The provided starting key does not match the range key predicate",
        "case a token the range predicate excludes: expected the predicate sentence, got \
         {outside:?}"
    );

    // And such a query without a token is served: the refusals above are about the token the
    // request carried beside the condition.
    let one = ok(
        &router,
        "Query",
        json!({"TableName": COMPOSITE,
               "KeyConditionExpression": "pk = :p AND sk = :s",
               "ExpressionAttributeValues": {":p": {"S": "one"}, ":s": {"N": "1"}}}),
    )
    .await;
    assert_eq!(
        one["Count"],
        json!(1),
        "case a fully pinned condition with no token: expected the one row, got {one}"
    );
}
