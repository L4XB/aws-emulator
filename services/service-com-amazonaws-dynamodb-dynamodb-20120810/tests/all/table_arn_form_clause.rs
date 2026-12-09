// SPDX-License-Identifier: CC0-1.0

//! The ONE clause a value spelled as an ARN that is not this service's table ARN earns, at
//! WHATEVER member path carried it, driven end to end over this service's wire protocol.
//!
//! RULE under test: a table-naming member accepts either a bare name or the table's ARN
//! ("You can also provide the Amazon Resource Name (ARN) of the table in this parameter" —
//! `smithy_query(query="doc",shape="com.amazonaws.dynamodb#DescribeTableInput",member="TableName")`,
//! whose target `TableArn` is `@length` 1..=1024 with no modelled pattern), and a value
//! spelled as an ARN that the service cannot read as a table's ARN BY FORM — any field
//! missing or empty, a field count that is not an ARN's, or a resource name outside the
//! form a table name must take, which a resource PATH such as `<table>/stream/<label>` or
//! `<table>/index/<name>` is as much as a name of the wrong spelling or below the floor is — is
//! refused with HTTP 400 `ValidationException` stating ONE fixed constraint sentence: the
//! ARN template followed by all three rules a resource name must satisfy. The ARN form is a
//! single composite constraint, which is why its sentence enumerates its parts rather than
//! naming the one the value broke, so every value refused by it reads the same clause; only
//! the member path (the member being validated) and the echoed value come from the request.
//! A value that IS a table ARN down to its resource name and breaks only that name's length
//! CEILING is the one exception, refused for that single violation.
//!
//! `tests/all/table_arn_resource_name_refusals.rs` asserts that clause for the
//! request-level `tableName`; what this suite adds is the half of the rule that is about
//! the MEMBER PATH and about the values that are still served. The rows differ along HOW
//! the value fails the form (the kind and depth of a sub-resource path, each resource-name
//! bound and the pattern, a field left empty, a field count short of one), carried by ONE
//! ELEMENT of a transactional request, whose clause names the list, the element's position,
//! the action it states and the leaf member; and the last test keeps the rule honest by
//! driving the values that are NOT refused: a table ARN whose resource name sits on each
//! published bound, and a well-formed one naming a table that is not there.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok, REGION};

/// The account every ARN this emulator mints carries (`engine::mock_account_id`), and so
/// the account a caller spelling a table's ARN by hand addresses.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The one key attribute every table below is created with.
const PARTITION_KEY: &str = "pk";

/// The table the sub-resource rows address, so no refusal here is about an empty store.
const TABLE: &str = "arn-form-clause";

/// The form a table name must take, and so the form the resource name of a table's ARN is
/// held to: the `CreateTable$TableName` doc's own bounds and pattern
/// (`smithy_query(query="doc",shape="com.amazonaws.dynamodb#CreateTableInput",member="TableName")`).
const MIN_NAME_LENGTH: usize = 3;
const MAX_NAME_LENGTH: usize = 255;
const NAME_PATTERN: &str = "[a-zA-Z0-9_.-]+";

/// The whole message such a value earns at `path`, with `value` echoed as the request
/// spelled it: the validation envelope and AWS's fixed ARN-format sentence.
fn arn_format_message(path: &str, value: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{path}' failed to satisfy constraint: \
         Valid ARN format is \
         'arn:<awsPartition>:<vendor>:<region>:<subscriber>:resourceType/resourceName', where \
         Resource name must have length less than or equal to {MAX_NAME_LENGTH}, Resource name \
         must have length greater than or equal to {MIN_NAME_LENGTH}, Resource name must satisfy \
         regular expression pattern: {NAME_PATTERN}"
    )
}

/// A table ARN of this endpoint's Region naming `resource` as its resource name.
fn table_arn(resource: &str) -> String {
    format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/{resource}")
}

/// Create `name` and wait for the `CREATING` -> `ACTIVE` transition the clock owes it.
async fn active_table(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "KeySchema": [{"AttributeName": PARTITION_KEY, "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": PARTITION_KEY, "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(router, "a table a row addresses", name).await;
}

/// (case, the value sent). Every row is spelled as an ARN and none of them is a table's:
/// the first three carry a sub-resource path of a different kind and depth, the next three
/// break the resource name's floor or pattern (and an absent name, which breaks the minimum and
/// the pattern at once), and the last three are not readable as an ARN at all.
fn rows() -> Vec<(&'static str, String)> {
    let shortest_refused = "z".repeat(MIN_NAME_LENGTH - 1);
    vec![
        (
            "a stream sub-resource path",
            table_arn(&format!("{TABLE}/stream/2026-01-01T00:00:00.000")),
        ),
        (
            "an index sub-resource path",
            table_arn(&format!("{TABLE}/index/by-part")),
        ),
        (
            "a path deeper than a sub-resource",
            table_arn(&format!("{TABLE}/stream/label/extra")),
        ),
        (
            "a resource name one character below the minimum length",
            table_arn(&shortest_refused),
        ),
        (
            "a resource name holding a character the pattern excludes",
            table_arn("not a name"),
        ),
        ("no resource name at all", table_arn("")),
        (
            "an empty vendor field",
            format!("arn:aws::{REGION}:{ACCOUNT}:table/{TABLE}"),
        ),
        (
            "an empty subscriber field",
            format!("arn:aws:dynamodb:{REGION}::table/{TABLE}"),
        ),
        (
            "one field too few",
            format!("arn:aws:dynamodb:{REGION}:table/{TABLE}"),
        ),
    ]
}

#[tokio::test]
async fn a_transactional_element_states_the_same_clause_at_its_own_member_path() {
    let router = emulator();
    active_table(&router, TABLE).await;

    // The same clause, reported at the path of the member that carried the value: the
    // list, the element's 1-based position in it, the action it states and the leaf
    // member. The offending element sits behind a good one, so the path is read off the
    // request rather than assumed to be the first element's.
    let good = json!({"Get": {"TableName": TABLE, "Key": {PARTITION_KEY: {"S": "one"}}}});
    for (case, value) in rows() {
        let expected = arn_format_message("transactItems.2.member.get.tableName", &value);
        let offending =
            json!({"Get": {"TableName": value, "Key": {PARTITION_KEY: {"S": "one"}}}});
        let (status, answered) = call(
            &router,
            "TransactGetItems",
            json!({"TransactItems": [good.clone(), offending]}),
        )
        .await;
        assert_eq!(
            (
                status,
                error_code(&answered).as_str(),
                message(&answered).as_str()
            ),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected {expected:?}, got {status} with {answered}"
        );
    }
}

#[tokio::test]
async fn a_transactional_element_states_the_length_clause_at_its_own_member_path_too() {
    let router = emulator();
    active_table(&router, TABLE).await;

    // The exception to the composite clause, at the member path of the element that carried it:
    // a table ARN whose resource name is of the characters the form admits and past its floor,
    // and breaks only the ceiling, is refused for that one rule. The rows differ in how far past
    // the ceiling the name sits.
    for (case, name) in [
        (
            "one character past the ceiling",
            "z".repeat(MAX_NAME_LENGTH + 1),
        ),
        ("far past the ceiling", "z".repeat(MAX_NAME_LENGTH * 3)),
    ] {
        let value = table_arn(&name);
        let expected = format!(
            "1 validation error detected: Value '{value}' at \
             'transactItems.1.member.get.tableName' failed to satisfy constraint: Table name of \
             ARN must have length less than or equal to {MAX_NAME_LENGTH}"
        );
        let (status, answered) = call(
            &router,
            "TransactGetItems",
            json!({"TransactItems": [{"Get": {"TableName": value,
                                              "Key": {PARTITION_KEY: {"S": "one"}}}}]}),
        )
        .await;
        assert_eq!(
            (
                status,
                error_code(&answered).as_str(),
                message(&answered).as_str()
            ),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected {expected:?}, got {status} with {answered}"
        );
    }
}

#[tokio::test]
async fn a_table_arn_whose_resource_name_takes_the_form_still_addresses_its_table() {
    let router = emulator();

    // Each published bound of the resource name, from the inside: the shortest and the
    // longest name the form admits. A value ON a bound is served, which is what makes the
    // refusals above about the form rather than about ARNs in the member.
    let shortest = "z".repeat(MIN_NAME_LENGTH);
    let longest = "z".repeat(MAX_NAME_LENGTH);
    for name in [&shortest, &longest] {
        active_table(&router, name).await;
        let described = ok(&router, "DescribeTable", json!({"TableName": table_arn(name)})).await;
        assert_eq!(
            described["Table"]["TableName"],
            json!(name),
            "case a resource name of {} characters: expected the table it names, got {described}",
            name.chars().count()
        );
    }

    // And a well-formed table ARN of a table that is simply not there is answered about
    // the TABLE rather than about the value's form.
    let absent = table_arn("arn-form-clause-absent");
    let (status, answered) = call(&router, "DescribeTable", json!({"TableName": absent})).await;
    assert_eq!(
        (status, error_code(&answered).as_str()),
        (400, "ResourceNotFoundException"),
        "case a well-formed ARN of an absent table: expected the table to be reported missing, \
         got {status} with {answered}"
    );
}
