// SPDX-License-Identifier: CC0-1.0

//! What Amazon DynamoDB answers about an `AWS::DynamoDB::Table` the instant the stack that owned
//! it reports `DELETE_COMPLETE`.
//!
//! RULE under test: **CloudFormation reports a resource — and so the stack that holds it —
//! `DELETE_COMPLETE` only once the service that OWNS the resource no longer holds it, so a read
//! of that resource made straight afterwards is that service's own absence refusal.** For a table
//! the refusal is `ResourceNotFoundException`, the client error (HTTP 400) `DescribeTable` models
//! for it (`smithy_query(query="operation",operation="DescribeTable",
//! model_path="services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json")`),
//! whose message AWS words `Requested resource not found: Table: <name> not found` with the name
//! taken from the request.
//!
//! Why it matters: `DeleteTable` is accepted, not carried out — "the specified table is in the
//! DELETING state until DynamoDB completes the deletion" — so a stack that reported the deletion
//! complete as soon as that call returned would leave a client's teardown assertion, its
//! `table_not_exists` waiter and a re-create under the same name facing a table that is still
//! there.
//!
//! The rows differ along what the rule generalises over: the SHAPE of the declared table, which
//! decides nothing about whether its removal is finished — a stream and a global secondary index,
//! a plain provisioned table, a sort-keyed table carrying a local AND a global secondary index,
//! and a table CloudFormation named itself rather than the template naming it. One case beside the
//! table goes further along the same axis: a table a client CHANGED out of band right before the
//! teardown, so the removal starts from the window that service refuses a delete in.
//!
//! The reads after the teardown take NO second look: a status the stack reports complete is a
//! statement about the estate as of that instant. `ListTables` is read beside the refusal,
//! because a table hidden from one read while the Region still lists it would be a table that is
//! not gone. Nothing here waits out a span — every stack is polled to its terminal status
//! (`harness::settled_stack_status`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::dynamodb_table_resources::dynamodb;
use crate::harness::{
    call, create_stack, member, physical_resource_id, router, settled_stack_status,
    stack_event_reasons, xml_text, REGION,
};
use crate::stack_owned_secret_teardown::error_code;

/// The logical id every row declares its table under.
const TABLE: &str = "Table";

/// The stack statuses this suite reads, written out as the wire spells them. Source: the model's
/// `StackStatus` enumeration.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// The status a table a client can use is reported in, and the refusal that service answers a
/// read of a table it does not hold with (`TableStatus` / `ResourceNotFoundException`).
const TABLE_ACTIVE: &str = "ACTIVE";
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The fixed halves of the message AWS words that refusal with, which the table name of the
/// REQUEST sits between.
const NOT_FOUND_PREFIX: &str = "Requested resource not found: Table: ";
const NOT_FOUND_SUFFIX: &str = " not found";

/// The message an awsJson error body carries, under either spelling the serializer may use for
/// it. The error CODE is read through the one reader this test target already has for an awsJson
/// refusal (`stack_owned_secret_teardown::error_code`).
fn error_message(answered: &Value) -> String {
    answered["message"]
        .as_str()
        .or(answered["Message"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// One row: the stack, the table's declared properties, and the name the template states where it
/// states one.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The `AWS::DynamoDB::Table` properties the template declares.
    properties: Value,
    /// The `TableName` the declaration carries, or `None` where CloudFormation names the table.
    declared_name: Option<&'static str>,
}

/// A provisioned capacity pair, as both a table and an index state one.
fn pair(read: u64, write: u64) -> Value {
    json!({"ReadCapacityUnits": read, "WriteCapacityUnits": write})
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an on-demand table with a stream and a global secondary index",
            stack: "deleted-table-streamed",
            properties: json!({
                "TableName": "deleted-table-streamed-table",
                "AttributeDefinitions": [
                    {"AttributeName": "pk", "AttributeType": "S"},
                    {"AttributeName": "gsipk", "AttributeType": "S"},
                ],
                "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                "BillingMode": "PAY_PER_REQUEST",
                "GlobalSecondaryIndexes": [{
                    "IndexName": "GsiIndex",
                    "KeySchema": [{"AttributeName": "gsipk", "KeyType": "HASH"}],
                    "Projection": {"ProjectionType": "ALL"},
                }],
                "StreamSpecification": {"StreamViewType": "NEW_AND_OLD_IMAGES"},
            }),
            declared_name: Some("deleted-table-streamed-table"),
        },
        Row {
            case: "a provisioned table with no index and no stream",
            stack: "deleted-table-provisioned",
            properties: json!({
                "TableName": "deleted-table-provisioned-table",
                "AttributeDefinitions": [{"AttributeName": "Id", "AttributeType": "S"}],
                "KeySchema": [{"AttributeName": "Id", "KeyType": "HASH"}],
                "BillingMode": "PROVISIONED",
                "ProvisionedThroughput": pair(5, 5),
            }),
            declared_name: Some("deleted-table-provisioned-table"),
        },
        Row {
            case: "a sort-keyed table with a local and a global secondary index",
            stack: "deleted-table-indexed",
            properties: json!({
                "TableName": "deleted-table-indexed-table",
                "AttributeDefinitions": [
                    {"AttributeName": "pk", "AttributeType": "S"},
                    {"AttributeName": "sk", "AttributeType": "N"},
                    {"AttributeName": "note", "AttributeType": "S"},
                    {"AttributeName": "tag", "AttributeType": "S"},
                ],
                "KeySchema": [
                    {"AttributeName": "pk", "KeyType": "HASH"},
                    {"AttributeName": "sk", "KeyType": "RANGE"},
                ],
                "BillingMode": "PROVISIONED",
                "ProvisionedThroughput": pair(2, 3),
                "LocalSecondaryIndexes": [{
                    "IndexName": "by-note",
                    "KeySchema": [
                        {"AttributeName": "pk", "KeyType": "HASH"},
                        {"AttributeName": "note", "KeyType": "RANGE"},
                    ],
                    "Projection": {"ProjectionType": "KEYS_ONLY"},
                }],
                "GlobalSecondaryIndexes": [{
                    "IndexName": "by-tag",
                    "KeySchema": [{"AttributeName": "tag", "KeyType": "HASH"}],
                    "Projection": {"ProjectionType": "KEYS_ONLY"},
                    "ProvisionedThroughput": pair(1, 1),
                }],
            }),
            declared_name: Some("deleted-table-indexed-table"),
        },
        Row {
            case: "a table CloudFormation named itself",
            stack: "deleted-table-generated",
            properties: json!({
                "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
                "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                "BillingMode": "PAY_PER_REQUEST",
                "StreamSpecification": {"StreamViewType": "KEYS_ONLY"},
            }),
            declared_name: None,
        },
    ]
}

/// The template one row deploys: its table, and nothing else — what is under test is the
/// resource's own absence once the stack that owned it is gone.
fn template(row: &Row) -> String {
    json!({
        "Resources": {TABLE: {"Type": "AWS::DynamoDB::Table",
                              "Properties": row.properties.clone()}},
    })
    .to_string()
}

/// A table a stack owned is GONE from Amazon DynamoDB as of the instant the stack reports
/// `DELETE_COMPLETE`: the read a client makes next is that service's own `ResourceNotFoundException`,
/// worded for the table name the request carried, and the Region no longer lists the table.
#[tokio::test]
async fn a_table_the_deleted_stack_owned_is_absent_the_moment_the_stack_completes() {
    for row in rows() {
        let case = row.case;
        let router = router();
        let (code, body) = create_stack(&router, row.stack, &template(&row), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected CreateStack to be accepted, got {code} {body}"
        );
        let stack_id = xml_text(&body, "StackId")
            .unwrap_or_else(|| panic!("case {case:?}: the create published no StackId in {body}"));
        let created = settled_stack_status(case, &router, REGION, &stack_id).await;
        assert_eq!(
            created, CREATE_COMPLETE,
            "case {case:?}: expected the stack to deploy, got {created} because {:?}",
            stack_event_reasons(&router, REGION, &stack_id).await
        );

        // The table really exists first, so the absence asserted below is the teardown's doing
        // and not a table that was never created.
        let name = physical_resource_id(&router, case, &stack_id, TABLE).await;
        if let Some(declared) = row.declared_name {
            assert_eq!(
                name, declared,
                "case {case:?}: expected the declared table name, got {name:?}"
            );
        }
        let (code, described) =
            dynamodb(&router, "DescribeTable", &json!({"TableName": name})).await;
        assert_eq!(
            (
                code,
                described
                    .pointer("/Table/TableStatus")
                    .and_then(Value::as_str)
            ),
            (200, Some(TABLE_ACTIVE)),
            "case {case:?}: expected DynamoDB to hold {name:?} as a usable table, got {code} \
             {described}"
        );

        delete_the_stack_and_assert_the_table_is_gone(case, &router, &stack_id, &name).await;
    }
}

/// A table the stack owned that a client CHANGED out of band just before the teardown is gone the
/// same way: `UpdateTable` leaves it reported `UPDATING` for a window of its own, which is a state
/// its own service refuses a delete in — so a teardown that reported the resource gone while that
/// window was still open would be reporting a table it had not deleted.
#[tokio::test]
async fn a_table_changed_out_of_band_before_the_teardown_is_absent_too() {
    let case = "a provisioned table whose capacity a client raised out of band";
    let router = router();
    let row = Row {
        case,
        stack: "deleted-table-retouched",
        properties: json!({
            "TableName": "deleted-table-retouched-table",
            "AttributeDefinitions": [{"AttributeName": "Id", "AttributeType": "S"}],
            "KeySchema": [{"AttributeName": "Id", "KeyType": "HASH"}],
            "BillingMode": "PROVISIONED",
            "ProvisionedThroughput": pair(5, 5),
        }),
        declared_name: Some("deleted-table-retouched-table"),
    };
    let (code, body) = create_stack(&router, row.stack, &template(&row), &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected CreateStack to be accepted, got {code} {body}"
    );
    let stack_id = xml_text(&body, "StackId")
        .unwrap_or_else(|| panic!("case {case:?}: the create published no StackId in {body}"));
    let created = settled_stack_status(case, &router, REGION, &stack_id).await;
    assert_eq!(
        created, CREATE_COMPLETE,
        "case {case:?}: expected the stack to deploy, got {created} because {:?}",
        stack_event_reasons(&router, REGION, &stack_id).await
    );
    let name = physical_resource_id(&router, case, &stack_id, TABLE).await;

    // The out-of-band change, made through that service's own wire as a client makes it.
    let (code, changed) = dynamodb(
        &router,
        "UpdateTable",
        &json!({"TableName": name, "ProvisionedThroughput": pair(10, 5)}),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected the out-of-band UpdateTable to be accepted, got {code} {changed}"
    );

    delete_the_stack_and_assert_the_table_is_gone(case, &router, &stack_id, &name).await;
}

/// Delete the stack, wait for it to settle, and assert that the table `name` is GONE from Amazon
/// DynamoDB as of the instant the stack reported the deletion complete — the whole rule this suite
/// holds, so no case spells it twice.
async fn delete_the_stack_and_assert_the_table_is_gone(
    case: &str,
    router: &MultiServiceRouter,
    stack_id: &str,
    name: &str,
) {
    let (code, body) = call(router, "DeleteStack", &[member("StackName", stack_id)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected DeleteStack to be accepted, got {code} {body}"
    );
    let deleted = settled_stack_status(case, router, REGION, stack_id).await;
    assert_eq!(
        deleted, DELETE_COMPLETE,
        "case {case:?}: expected the teardown to complete, got {deleted} because {:?}",
        stack_event_reasons(router, REGION, stack_id).await
    );

    // ONE read, taken as a client's teardown assertion takes it: the status the stack just
    // reported is a statement about the estate as of this instant.
    let (code, refused) = dynamodb(router, "DescribeTable", &json!({"TableName": name})).await;
    assert_eq!(
        (code, error_code(case, &refused).as_str()),
        (400, RESOURCE_NOT_FOUND),
        "case {case:?}: expected the read of {name:?} to be refused as a missing table, got \
         {code} {refused}"
    );
    assert_eq!(
        error_message(&refused),
        format!("{NOT_FOUND_PREFIX}{name}{NOT_FOUND_SUFFIX}"),
        "case {case:?}: expected the missing-table refusal's own wording for {name:?}, got \
         {refused}"
    );

    // ...and the Region holds no such table either, which is what says the row was REMOVED
    // rather than merely refused to one read.
    let (code, listed) = dynamodb(router, "ListTables", &json!({})).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected ListTables to answer, got {code} {listed}"
    );
    let names: Vec<String> = listed["TableNames"]
        .as_array()
        .map(|names| {
            names
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    assert!(
        !names.iter().any(|listed| listed == name),
        "case {case:?}: expected the Region to list no table {name:?} once the stack reports the \
         deletion complete, got {names:?}"
    );
}
