// SPDX-License-Identifier: CC0-1.0

//! A table owns its resource policy, but each Query and Scan addresses one source.
//! Exercise the real table and two populated indexes under separate assumed roles.

use crate::emulator::error_code;
use crate::least_privilege_roles::{
    allow, assumed_session, ddb_as, ddb_ok_as, emulator_with_iam, index_arn, policy, table_arn,
    ACCOUNT, AMBIENT_KEY,
};
use serde_json::json;

const TABLE: &str = "ProjectionScope";
const LEFT: &str = "left-index";
const RIGHT: &str = "right-index";

#[tokio::test]
async fn read_scope_follows_the_addressed_source_for_resource_grants_and_denials() {
    let router = emulator_with_iam();
    let table = table_arn(TABLE);
    let left = index_arn(TABLE, LEFT);
    let right = index_arn(TABLE, RIGHT);
    let actions = json!(["dynamodb:Query", "dynamodb:Scan"]);
    let both = json!([table, left]);
    let identity = allow(actions.clone(), json!([table, left, right]));
    let cases = [
        (
            "TableReader",
            "Allow",
            json!(table),
            None,
            [true, false, false],
        ),
        (
            "LeftReader",
            "Allow",
            json!(left),
            None,
            [false, true, false],
        ),
        ("DualReader", "Allow", both, None, [true, true, false]),
        (
            "ExceptLeft",
            "Deny",
            json!(left),
            Some(identity.as_str()),
            [true, false, true],
        ),
    ];
    let mut statements = Vec::new();
    let mut readers = Vec::new();
    for (role, effect, scope, grants, expected) in cases {
        let session = assumed_session(&router, role, role, grants).await;
        readers.push((role, session, expected));
        statements.push(json!({
            "Effect": effect, "Principal": {"AWS": format!("arn:aws:iam::{ACCOUNT}:role/{role}")},
            "Action": actions, "Resource": scope,
        }));
    }
    let partition = json!({"AttributeName": "pk", "KeyType": "HASH"});
    let indexes = [(LEFT, "sk1"), (RIGHT, "sk2")].map(|(name, sort)| {
        json!({
            "IndexName": name,
            "KeySchema": [partition, {"AttributeName": sort, "KeyType": "RANGE"}],
            "Projection": {"ProjectionType": "ALL"}
        })
    });
    let attributes =
        ["pk", "sk1", "sk2"].map(|name| json!({"AttributeName": name, "AttributeType": "S"}));
    ddb_ok_as(
        &router,
        AMBIENT_KEY,
        "CreateTable",
        json!({
            "TableName": TABLE, "BillingMode": "PAY_PER_REQUEST", "KeySchema": [partition],
            "AttributeDefinitions": attributes, "GlobalSecondaryIndexes": indexes,
            "ResourcePolicy": policy(json!(statements))
        }),
    )
    .await;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        let data = ddb_ok_as(
            &router,
            AMBIENT_KEY,
            "DescribeTable",
            json!({"TableName": TABLE}),
        )
        .await;
        if data["Table"]["TableStatus"] == "ACTIVE" {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "table did not settle");
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    }
    let item = json!({"pk": {"S": "one"}, "sk1": {"S": "a"}, "sk2": {"S": "b"}});
    ddb_ok_as(
        &router,
        AMBIENT_KEY,
        "PutItem",
        json!({"TableName": TABLE, "Item": item}),
    )
    .await;
    let mut mismatches = Vec::new();
    for (role, session, expected) in readers {
        for (index, allowed) in [None, Some(LEFT), Some(RIGHT)].into_iter().zip(expected) {
            for op in ["Query", "Scan"] {
                let mut request = json!({"TableName": TABLE});
                if let Some(name) = index {
                    request["IndexName"] = json!(name);
                }
                if op == "Query" {
                    request["KeyConditionExpression"] = json!("pk = :key");
                    request["ExpressionAttributeValues"] = json!({":key": {"S": "one"}});
                }
                let (status, data) = ddb_as(&router, &session, op, request).await;
                let correct = if allowed {
                    status == 200 && data["Items"] == json!([item])
                } else {
                    status == 400 && error_code(&data) == "AccessDeniedException"
                };
                if !correct {
                    mismatches.push((role, index, op, allowed, status));
                }
            }
        }
    }
    assert!(
        mismatches.is_empty(),
        "reader, source, operation, expected grant, status: {mismatches:?}"
    );
}
