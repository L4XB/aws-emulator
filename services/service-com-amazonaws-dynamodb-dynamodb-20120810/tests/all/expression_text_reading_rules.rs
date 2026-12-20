// SPDX-License-Identifier: CC0-1.0

//! Three rules about how an expression's TEXT is read, each over a table of inputs rather
//! than one recorded request:
//!
//! 1. the documented quota of 300 operators or functions counts what the expression STATES in
//!    the grammar it is read in. Every grammar of this service but one compares with `=` and is
//!    charged that comparison; an `UpdateExpression` ASSIGNS with it — "SET path = value" says
//!    where a value goes rather than relating two operands — so a clause's `=` is no operator
//!    and what an update states is the arithmetic its values compute with and the functions it
//!    calls. The refusal reports the count the expression stated;
//! 2. the substitution of an `ExpressionAttributeNames` entry is a LITERAL attribute name and
//!    is never re-read as a path: an alias defined as `slots[0]` names a top-level attribute
//!    spelled `slots[0]`, so writing through it adds that attribute and leaves the list
//!    `slots` alone, one expression may name both the alias and the real path, and the
//!    overlap rule still refuses an expression that names ONE location twice;
//! 3. the condition grammar states no arithmetic at all, so a `+` or `-` in it is a token the
//!    grammar has no position for and the parse stops AT it: `Syntax error; token: "<token>",
//!    near: "<the text around it>"`, whatever operand stands before the operator.
//!
//! The rows differ along what each rule generalises over: for rule 1 the grammar the
//! expression is read in (an update and a write's condition), the clause form (an assignment,
//! an addition, a subtraction, a function call) and how far the count is from the quota (one
//! short of it, at it, one past it); for rule 2 the bracket form the name carries (`[0]`,
//! nested names), the way the expression reaches it (`SET`, `attribute_exists`, a projection)
//! and whether a second clause names the same location or another one; for rule 3 the operand
//! before the operator (a function call, a document path, a substituted value) and the
//! operator itself (`+`, `-`).
//!
//! The quota and the grammars come from the documented expression reference and from the
//! members' own docs (`smithy_query(query="operation", operation="UpdateItem")` gives
//! `UpdateExpression`, `ConditionExpression` and `ExpressionAttributeNames`, "one or more
//! substitution tokens for attribute names in an expression").

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// The table every row addresses.
const TABLE: &str = "ExpressionTextRules";

/// The most operators or functions one expression may state, the documented quota.
const OPERATOR_QUOTA: usize = 300;

/// Create [`TABLE`] and wait out the transition the clock owes it.
async fn created(router: &MultiServiceRouter) {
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
    describe_when_active(router, "create the table", TABLE).await;
}

/// The whole message a refused expression member carries: the clause behind the member, inside
/// the counting envelope the members a WRITE states its intent through carry.
fn stated_for(member: &str, clause: &str) -> String {
    format!("1 validation error detected: Invalid {member}: {clause}")
}

/// The clause an expression past the operator quota earns.
fn over_quota(operators: usize) -> String {
    format!("The expression contains too many operators; operator count: {operators}")
}

/// An `UpdateExpression` of `clauses` clauses, each written with `form` — `{}` standing for
/// the attribute each clause addresses.
fn update_of(clauses: usize, form: &str) -> String {
    let stated: Vec<String> = (0..clauses)
        .map(|at| form.replace("{}", &format!("a{at}")))
        .collect();
    format!("SET {}", stated.join(","))
}

/// A `ConditionExpression` of `comparisons` comparisons joined by `AND`, which states
/// `2 * comparisons - 1` operators: one per comparison and one per connective.
fn conjunction_of(comparisons: usize) -> String {
    (0..comparisons)
        .map(|_| "a0 = :c".to_string())
        .collect::<Vec<String>>()
        .join(" AND ")
}

/// Write the item the arithmetic rows read their operands from: one numeric attribute per
/// clause they state, so an addition has something to add to.
async fn seed_counters(router: &MultiServiceRouter, key: &str, attributes: usize) {
    let mut item = serde_json::Map::new();
    item.insert("pk".to_string(), json!({"S": key}));
    for at in 0..attributes {
        item.insert(format!("a{at}"), json!({"N": "0"}));
    }
    ok(
        router,
        "PutItem",
        json!({"TableName": TABLE, "Item": Value::Object(item)}),
    )
    .await;
}

#[tokio::test]
async fn the_operator_quota_counts_what_the_grammar_states() {
    let router = emulator();
    created(&router).await;
    seed_counters(&router, "counters", OPERATOR_QUOTA + 1).await;

    // (case, the member, the expression, the count it states)
    let refused: Vec<(String, &str, String, usize)> = vec![
        (
            format!("{} additions", OPERATOR_QUOTA + 1),
            "UpdateExpression",
            update_of(OPERATOR_QUOTA + 1, "{}={}+:v"),
            OPERATOR_QUOTA + 1,
        ),
        (
            format!("{} subtractions", OPERATOR_QUOTA + 1),
            "UpdateExpression",
            update_of(OPERATOR_QUOTA + 1, "{}={}-:v"),
            OPERATOR_QUOTA + 1,
        ),
        (
            format!("{OPERATOR_QUOTA} additions and one function call"),
            "UpdateExpression",
            format!(
                "{},spare=if_not_exists(spare,:v)",
                update_of(OPERATOR_QUOTA, "{}={}+:v")
            ),
            OPERATOR_QUOTA + 1,
        ),
        (
            // The other half of the rule: where the grammar COMPARES with `=`, the
            // comparison is one of the operators the quota counts, so 151 of them joined by
            // 150 `AND`s state 301.
            "151 comparisons in a condition".to_string(),
            "ConditionExpression",
            conjunction_of(151),
            OPERATOR_QUOTA + 1,
        ),
    ];

    for (case, member, expression, operators) in &refused {
        let request = match *member {
            "ConditionExpression" => json!({
                "TableName": TABLE, "Key": {"pk": {"S": "counters"}},
                "UpdateExpression": "SET spare = :v",
                "ConditionExpression": expression,
                "ExpressionAttributeValues": {":v": {"N": "1"}, ":c": {"N": "0"}},
            }),
            _ => json!({
                "TableName": TABLE, "Key": {"pk": {"S": "counters"}},
                "UpdateExpression": expression,
                "ExpressionAttributeValues": {":v": {"N": "1"}},
            }),
        };
        let (status, body) = call(&router, "UpdateItem", request).await;
        let expected = stated_for(member, &over_quota(*operators));
        assert_eq!(
            (status, error_code(&body).as_str(), message(&body).as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected {expected:?}, got {status} with {body}"
        );
    }
}

#[tokio::test]
async fn an_update_inside_the_operator_quota_is_applied() {
    let router = emulator();
    created(&router).await;
    seed_counters(&router, "applied", OPERATOR_QUOTA + 1).await;

    // The CONTROLS for the quota, each one state short of the refusals above: the additions
    // at the quota apply, and MORE assignments than the quota apply too, because an
    // assignment's `=` is no operator of the expression at all.
    let served: Vec<(String, String)> = vec![
        (
            format!("{OPERATOR_QUOTA} additions are at the quota"),
            update_of(OPERATOR_QUOTA, "{}={}+:v"),
        ),
        (
            format!("{} assignments state no operator", OPERATOR_QUOTA + 1),
            update_of(OPERATOR_QUOTA + 1, "{}=:v"),
        ),
    ];

    for (case, expression) in &served {
        let (status, body) = call(
            &router,
            "UpdateItem",
            json!({"TableName": TABLE, "Key": {"pk": {"S": "applied"}},
                   "UpdateExpression": expression,
                   "ExpressionAttributeValues": {":v": {"N": "1"}},
                   "ReturnValues": "ALL_NEW"}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: an expression inside the quota is applied, got {status} with {body}"
        );
        assert_eq!(
            body["Attributes"]["a0"],
            json!({"N": "1"}),
            "case {case:?}: the update must have been applied to the item, got {body}"
        );
    }
}

#[tokio::test]
async fn a_substituted_attribute_name_is_a_literal_name_and_not_a_path() {
    let router = emulator();
    created(&router).await;
    // The item every row reads: a list the bracketed NAMES look like paths into, so a
    // substitution read as a path would address one of its elements instead.
    ok(
        &router,
        "PutItem",
        json!({"TableName": TABLE,
               "Item": {"pk": {"S": "literal"},
                        "slots": {"L": [{"S": "zero"}, {"S": "one"}]},
                        "shelf": {"L": [{"S": "a"}, {"S": "b"}, {"S": "c"}]}}}),
    )
    .await;

    // Rows differ in the bracketed form the alias stands for and in how the expression
    // reaches the attribute it names.
    let names: Vec<(&str, &str)> = vec![
        ("a bracketed first element", "slots[0]"),
        ("a bracketed later element", "shelf[2]"),
        ("a bracketed name under a dot", "slots[0].inner"),
    ];

    for (case, literal) in &names {
        let (status, body) = call(
            &router,
            "UpdateItem",
            json!({"TableName": TABLE, "Key": {"pk": {"S": "literal"}},
                   "UpdateExpression": "SET #lit = :tag",
                   "ExpressionAttributeNames": {"#lit": literal},
                   "ExpressionAttributeValues": {":tag": {"S": "written"}},
                   "ReturnValues": "ALL_NEW"}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a substituted name is an attribute name, got {status} with {body}"
        );
        assert_eq!(
            body["Attributes"][*literal],
            json!({"S": "written"}),
            "case {case:?}: the write must land at the literal attribute {literal:?}, got {body}"
        );
    }

    // The list the names look like paths into is untouched by any of them.
    let read = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "literal"}}, "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        read["Item"]["slots"],
        json!({"L": [{"S": "zero"}, {"S": "one"}]}),
        "case the untouched list: writing through the literal names left 'slots' alone, got \
         {read}"
    );

    // Because they are DIFFERENT locations, one expression may name both — and what each
    // clause wrote is read back at the location that clause addressed.
    let both = ok(
        &router,
        "UpdateItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "literal"}},
               "UpdateExpression": "SET #lit = :lit, slots[0] = :element",
               "ExpressionAttributeNames": {"#lit": "slots[0]"},
               "ExpressionAttributeValues": {":lit": {"S": "the attribute"},
                                             ":element": {"S": "the element"}},
               "ReturnValues": "ALL_NEW"}),
    )
    .await;
    assert_eq!(
        (
            both["Attributes"]["slots[0]"].clone(),
            both["Attributes"]["slots"]["L"][0].clone()
        ),
        (json!({"S": "the attribute"}), json!({"S": "the element"})),
        "case both locations: each clause writes the location it addresses, got {both}"
    );

    // And a condition and a projection over the alias address that same literal attribute.
    let gated = ok(
        &router,
        "UpdateItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "literal"}},
               "UpdateExpression": "SET #lit = :next",
               "ConditionExpression": "attribute_exists(#lit)",
               "ExpressionAttributeNames": {"#lit": "slots[0]"},
               "ExpressionAttributeValues": {":next": {"S": "gated"}},
               "ReturnValues": "ALL_NEW"}),
    )
    .await;
    assert_eq!(
        gated["Attributes"]["slots[0]"],
        json!({"S": "gated"}),
        "case a condition over the alias: the literal attribute exists, so the write runs, got \
         {gated}"
    );
    let projected = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "literal"}},
               "ProjectionExpression": "#lit",
               "ExpressionAttributeNames": {"#lit": "slots[0]"},
               "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        projected["Item"],
        json!({"slots[0]": {"S": "gated"}}),
        "case a projection over the alias: it reports the literal attribute alone, got \
         {projected}"
    );

    // The overlap rule still holds over the locations the clauses really address: ONE
    // location named twice is refused, whichever spelling each clause reached it by.
    let overlapping: Vec<(&str, Value)> = vec![
        (
            "the same literal name in two clauses",
            json!({"TableName": TABLE, "Key": {"pk": {"S": "literal"}},
                   "UpdateExpression": "SET #lit = :one, #same = :two",
                   "ExpressionAttributeNames": {"#lit": "shelf[2]", "#same": "shelf[2]"},
                   "ExpressionAttributeValues": {":one": {"S": "1"}, ":two": {"S": "2"}}}),
        ),
        (
            "the same list element in two clauses",
            json!({"TableName": TABLE, "Key": {"pk": {"S": "literal"}},
                   "UpdateExpression": "SET shelf[2] = :one, shelf[2] = :two",
                   "ExpressionAttributeValues": {":one": {"S": "1"}, ":two": {"S": "2"}}}),
        ),
    ];
    for (case, request) in overlapping {
        let (status, body) = call(&router, "UpdateItem", request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: one location named twice is refused, got {status} with {body}"
        );
        assert!(
            message(&body).contains("Two document paths overlap with each other"),
            "case {case:?}: expected the overlap refusal, got {}",
            message(&body)
        );
    }
}

#[tokio::test]
async fn arithmetic_in_a_condition_is_a_syntax_error_at_the_operator() {
    let router = emulator();
    created(&router).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": TABLE,
               "Item": {"pk": {"S": "arithmetic"}, "amount_n": {"N": "5"},
                        "line_items": {"L": [{"S": "one"}]}}}),
    )
    .await;

    // Rows differ in the operand written before the operator and in the operator itself; the
    // token and the window are read out of the expression the request sent.
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        (
            "a size() call before a plus",
            "size(line_items) + :one > :two",
            "+",
            ") + :one",
        ),
        (
            "a document path before a minus",
            "amount_n - :one > :two",
            "-",
            "amount_n - :one",
        ),
        (
            "a substituted value before a plus",
            ":one + :two > :two",
            "+",
            ":one + :two",
        ),
        (
            "arithmetic on the right of the comparison",
            "amount_n > :one + :two",
            "+",
            ":one + :two",
        ),
    ];

    for (case, expression, token, near) in &rows {
        let (status, body) = call(
            &router,
            "UpdateItem",
            json!({"TableName": TABLE, "Key": {"pk": {"S": "arithmetic"}},
                   "UpdateExpression": "SET spare = :one",
                   "ConditionExpression": expression,
                   "ExpressionAttributeValues": {":one": {"N": "1"}, ":two": {"N": "2"}}}),
        )
        .await;
        let expected = stated_for(
            "ConditionExpression",
            &format!("Syntax error; token: \"{token}\", near: \"{near}\""),
        );
        assert_eq!(
            (status, error_code(&body).as_str(), message(&body).as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected {expected:?}, got {status} with {body}"
        );
    }

    // The CONTROL: the same arithmetic in the member that HAS it — an update's value — is
    // applied, and `size()` compared without arithmetic is a condition this grammar reads.
    let applied = ok(
        &router,
        "UpdateItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "arithmetic"}},
               "UpdateExpression": "SET amount_n = amount_n + :one",
               "ConditionExpression": "size(line_items) = :one",
               "ExpressionAttributeValues": {":one": {"N": "1"}},
               "ReturnValues": "ALL_NEW"}),
    )
    .await;
    assert_eq!(
        applied["Attributes"]["amount_n"],
        json!({"N": "6"}),
        "case the control: arithmetic belongs to the update's value, got {applied}"
    );
}
