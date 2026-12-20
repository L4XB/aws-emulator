// SPDX-License-Identifier: CC0-1.0

//! Three control-plane refusals whose WORDING names what the request addressed, each over a
//! table of inputs rather than one recorded call:
//!
//! 1. a capacity move that moves nothing is refused naming the resource whose capacity would
//!    not change in EVERY clause of the sentence — the table as "the table", and a secondary
//!    index as `index <name>` — so a request that re-states one index's pair says which of a
//!    table's indexes was the no-op;
//! 2. a RESTORE whose `GlobalSecondaryIndexOverride` names an index the source never carried
//!    is refused with AWS's own sentence over that index name: "The indexes provided should
//!    match existing secondary indexes" (`RestoreTableFromBackup$GlobalSecondaryIndexOverride`)
//!    — the override SELECTS from what the source had, and a restore creates no index of its
//!    own — and no target table is created. The rule is the same for both restore surfaces;
//! 3. a value outside an enumerated member's set is refused with the admissible set stated in
//!    the order the service states that enum in, which is a property of the ENUM and not of
//!    the request that carried the value.
//!
//! The rows differ along what each rule generalises over: for rule 1 the resource (the table
//! and each of two indexes of it, each provisioned for a different pair) and the figures the
//! clauses report; for rule 2 the restore surface (from a backup and to a point in time), the
//! index name the override states and whether the source carried it; for rule 3 the form of
//! the rejected value (a value of another set, a misspelling, the right value in the wrong
//! case).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// The table the capacity rows address, provisioned so that it and each of its indexes has a
/// pair a request can re-state.
const CAPACITY_TABLE: &str = "NoOpCapacity";

/// The capacity the table itself is provisioned for.
const TABLE_PAIR: (i64, i64) = (5, 7);

/// The two indexes, each provisioned for a pair of its own, so a clause that drops the name
/// cannot say which of them a refusal is about.
const INDEX_PAIRS: [(&str, i64, i64); 2] = [("by-region", 1, 1), ("by-owner", 3, 4)];

/// The sentence a capacity move that moves nothing earns: `subject` is the resource the
/// request addressed and `holder` is what each `provisioned for …` clause names.
fn unchanged(subject: &str, holder: &str, read: i64, write: i64) -> String {
    format!(
        "The provisioned throughput for {subject} will not change. The requested value equals \
         the current value. Current ReadCapacityUnits provisioned for {holder}: {read}. \
         Requested ReadCapacityUnits: {read}. Current WriteCapacityUnits provisioned for \
         {holder}: {write}. Requested WriteCapacityUnits: {write}. Refer to the Amazon \
         DynamoDB Developer Guide for current limits and how to request higher limits."
    )
}

/// Create [`CAPACITY_TABLE`] with both indexes and wait out the transition the clock owes it.
async fn created_with_indexes(router: &MultiServiceRouter) {
    let indexes: Vec<Value> = INDEX_PAIRS
        .iter()
        .map(|(name, read, write)| {
            json!({
                "IndexName": name,
                "KeySchema": [{"AttributeName": name, "KeyType": "HASH"}],
                "Projection": {"ProjectionType": "ALL"},
                "ProvisionedThroughput": {"ReadCapacityUnits": read, "WriteCapacityUnits": write},
            })
        })
        .collect();
    let mut definitions = vec![json!({"AttributeName": "pk", "AttributeType": "S"})];
    definitions.extend(
        INDEX_PAIRS
            .iter()
            .map(|(name, _, _)| json!({"AttributeName": name, "AttributeType": "S"})),
    );
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": CAPACITY_TABLE,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": definitions,
            "BillingMode": "PROVISIONED",
            "ProvisionedThroughput": {
                "ReadCapacityUnits": TABLE_PAIR.0,
                "WriteCapacityUnits": TABLE_PAIR.1,
            },
            "GlobalSecondaryIndexes": indexes,
        }),
    )
    .await;
    describe_when_active(router, "create the provisioned table", CAPACITY_TABLE).await;
}

#[tokio::test]
async fn a_no_op_capacity_move_names_the_resource_it_would_not_change() {
    let router = emulator();
    created_with_indexes(&router).await;

    // (case, the request, the sentence it earns)
    let mut rows: Vec<(String, Value, String)> = vec![(
        "the table's own pair".to_string(),
        json!({
            "TableName": CAPACITY_TABLE,
            "ProvisionedThroughput": {
                "ReadCapacityUnits": TABLE_PAIR.0,
                "WriteCapacityUnits": TABLE_PAIR.1,
            },
        }),
        unchanged("the table", "the table", TABLE_PAIR.0, TABLE_PAIR.1),
    )];
    rows.extend(INDEX_PAIRS.iter().map(|(name, read, write)| {
        (
            format!("the pair of the index {name}"),
            json!({
                "TableName": CAPACITY_TABLE,
                "GlobalSecondaryIndexUpdates": [{"Update": {
                    "IndexName": name,
                    "ProvisionedThroughput": {
                        "ReadCapacityUnits": read,
                        "WriteCapacityUnits": write,
                    },
                }}],
            }),
            unchanged(
                &format!("the index {name}"),
                &format!("index {name}"),
                *read,
                *write,
            ),
        )
    }));

    for (case, request, expected) in &rows {
        let (status, body) = call(&router, "UpdateTable", request.clone()).await;
        assert_eq!(
            (status, error_code(&body).as_str(), message(&body).as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected {expected:?}, got {status} with {body}"
        );
        // A refused no-op transitions nothing, so the next row is served rather than
        // conflicting with work in flight.
        let described = ok(
            &router,
            "DescribeTable",
            json!({"TableName": CAPACITY_TABLE}),
        )
        .await;
        assert_eq!(
            described["Table"]["TableStatus"],
            json!("ACTIVE"),
            "case {case:?}: the refused move left the table settled, got {described}"
        );
    }
}

/// The sentence a restore override naming an index the source never carried earns.
fn absent_from_source(index: &str) -> String {
    format!(
        "Invalid Request: Index {index} does not match a secondary index that existed in the \
         source table and cannot be created during the restore operation"
    )
}

/// Poll `DescribeBackup` until the backup reports `AVAILABLE`, which is the state a restore
/// reads one in. The wait is for the CONDITION, bounded generously.
async fn backup_when_available(router: &MultiServiceRouter, arn: &str) {
    let started = std::time::Instant::now();
    let mut last = Value::Null;
    while started.elapsed() < std::time::Duration::from_secs(30) {
        let described = ok(router, "DescribeBackup", json!({"BackupArn": arn})).await;
        if described["BackupDescription"]["BackupDetails"]["BackupStatus"] == json!("AVAILABLE") {
            return;
        }
        last = described;
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("the backup never became AVAILABLE, last described as {last}");
}

/// One global secondary index declaration an override entry states.
fn override_entry(index: &str) -> Value {
    json!({
        "IndexName": index,
        "KeySchema": [{"AttributeName": "spine", "KeyType": "HASH"}],
        "Projection": {"ProjectionType": "ALL"},
    })
}

#[tokio::test]
async fn a_restore_override_naming_an_index_the_source_never_had_is_refused() {
    let router = emulator();
    const SOURCE: &str = "RestoreSource";
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": SOURCE,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "spine", "AttributeType": "S"},
            ],
            "BillingMode": "PAY_PER_REQUEST",
            "GlobalSecondaryIndexes": [override_entry("by-spine-recorded")],
            "PointInTimeRecoverySpecification": {"PointInTimeRecoveryEnabled": true},
        }),
    )
    .await;
    describe_when_active(&router, "create the restore source", SOURCE).await;
    ok(
        &router,
        "UpdateContinuousBackups",
        json!({"TableName": SOURCE,
               "PointInTimeRecoverySpecification": {"PointInTimeRecoveryEnabled": true}}),
    )
    .await;
    let backup = ok(
        &router,
        "CreateBackup",
        json!({"TableName": SOURCE, "BackupName": "override-source"}),
    )
    .await["BackupDetails"]["BackupArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    backup_when_available(&router, &backup).await;

    // Rows differ in the restore surface and in the index name the override states — one the
    // source never carried, whichever way the restore reads its source.
    let rows: Vec<(&str, &str, &str, Value)> = vec![
        (
            "a backup restore adding an index",
            "RestoreTableFromBackup",
            "by-spine",
            json!({
                "TargetTableName": "RestoredFromBackup",
                "BackupArn": backup.clone(),
                "GlobalSecondaryIndexOverride": [override_entry("by-spine")],
            }),
        ),
        (
            "a backup restore adding an index beside a recorded one",
            "RestoreTableFromBackup",
            "late-comer",
            json!({
                "TargetTableName": "RestoredFromBackupPair",
                "BackupArn": backup.clone(),
                "GlobalSecondaryIndexOverride": [
                    override_entry("by-spine-recorded"),
                    override_entry("late-comer"),
                ],
            }),
        ),
        (
            "a point-in-time restore adding an index",
            "RestoreTableToPointInTime",
            "by-spine",
            json!({
                "SourceTableName": SOURCE,
                "TargetTableName": "RestoredInTime",
                "UseLatestRestorableTime": true,
                "GlobalSecondaryIndexOverride": [override_entry("by-spine")],
            }),
        ),
    ];

    for (case, operation, index, request) in &rows {
        let expected = absent_from_source(index);
        let (status, body) = call(&router, operation, request.clone()).await;
        assert_eq!(
            (status, error_code(&body).as_str(), message(&body).as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?} ({operation}): expected {expected:?}, got {status} with {body}"
        );
        let target = request["TargetTableName"].as_str().unwrap_or_default();
        let (missing, answered) =
            call(&router, "DescribeTable", json!({"TableName": target})).await;
        assert_eq!(
            (missing, error_code(&answered).as_str()),
            (400, "ResourceNotFoundException"),
            "case {case:?} ({operation}): a refused restore creates no table, got {missing} \
             with {answered}"
        );
    }

    // The CONTROL: an override naming the index the source DID carry restores that index.
    let restored = ok(
        &router,
        "RestoreTableFromBackup",
        json!({
            "TargetTableName": "RestoredSelected",
            "BackupArn": backup,
            "GlobalSecondaryIndexOverride": [override_entry("by-spine-recorded")],
        }),
    )
    .await;
    let names: Vec<String> = restored["TableDescription"]["GlobalSecondaryIndexes"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|index| index["IndexName"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        names,
        vec!["by-spine-recorded".to_string()],
        "case the control: an override naming a recorded index restores it, got {restored}"
    );
}

#[tokio::test]
async fn an_unknown_performance_tier_states_the_admissible_set_in_the_order_the_service_does() {
    let router = emulator();
    const TABLE: &str = "TieredBulkWrites";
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
    describe_when_active(&router, "create the bulk-write target", TABLE).await;

    // Rows differ in the FORM of the rejected value: a word of no set at all, a misspelling of
    // an admissible value, and an admissible value in the wrong case.
    let rejected = ["TURBO", "ACCELARATED", "standard"];
    for value in rejected {
        let (status, body) = call(
            &router,
            "StartBulkPutItems",
            json!({"TableName": TABLE, "PerformanceTier": value,
                   "InputS3Configuration": {"S3Bucket": "input-bucket",
                                            "InputFormat": "DYNAMODB_JSON"},
                   "OutputS3Configuration": {"S3Bucket": "output-bucket",
                                             "OutputType": ["ERROR"]}}),
        )
        .await;
        let expected = format!(
            "1 validation error detected: Value '{value}' at 'performanceTier' failed to satisfy \
             constraint: Member must satisfy enum value set: [ACCELERATED, STANDARD]"
        );
        assert_eq!(
            (status, error_code(&body).as_str(), message(&body).as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {value:?}: expected {expected:?}, got {status} with {body}"
        );
    }
}
