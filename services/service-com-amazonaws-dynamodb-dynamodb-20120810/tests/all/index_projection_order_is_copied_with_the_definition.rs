// SPDX-License-Identifier: CC0-1.0

//! The ORDER of an index's projected attribute list where a stored index definition is
//! COPIED: the record a backup keeps of it, and the table a restore rebuilds from that
//! record.
//!
//! RULE: `Projection$NonKeyAttributes` targets `NonKeyAttributeNameList`, an ordered LIST
//! (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#NonKeyAttributeNameList")`
//! gives `list` with `@length` 1..20, no `@uniqueItems` and no sort trait), so the names an
//! index declaration carries are a SEQUENCE belonging to that one index: every surface that
//! reports an index definition reports the sequence as declared, and every surface that
//! COPIES a definition copies that same sequence onto the index it belongs to — the record
//! `DescribeBackup` reports of the source table, the `TableDescription` a restore answers
//! with, and every later read of the restored table.
//!
//! The suite beside this one (`index_projection_list_order`) pins the rule where a
//! declaration is ACCEPTED (`CreateTable`, `UpdateTable`) and read back; this one pins it
//! across the copies, which carry the definition through the backup record
//! (`GlobalSecondaryIndexInfo`/`LocalSecondaryIndexInfo`) rather than through the table's own
//! description.
//!
//! The rows span what the rule generalises over: how many names the list carries (two, four
//! and the twenty the member's maximum admits), the order they are declared in (interleaved
//! orders no sort reproduces, and a descending one), and the index kind carrying the
//! projection — and the GLOBAL and LOCAL index of each row carry the same names in
//! DIFFERENT orders, so a copy that paired an index with another index's sequence is caught
//! rather than hidden by two identical lists.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{
    call, describe_when_active, emulator, ok, ACTIVE_DEADLINE, POLL_INTERVAL,
};

/// The projected lists the rows declare: the case, and the names in the order the request
/// states them for the GLOBAL secondary index.
///
/// The longest row carries twenty names, the maximum `NonKeyAttributeNameList` admits
/// (`@length` 1..20), so the list at the member's own ceiling is covered beside the short
/// ones, and each order is one no sort of its own names reproduces.
fn projected_orders() -> Vec<(&'static str, Vec<String>)> {
    let twenty: Vec<String> = (0..20).map(|at| format!("p{:02}", 19 - at)).collect();
    vec![
        (
            "two names, the later one first",
            vec!["y", "x"].into_iter().map(String::from).collect(),
        ),
        (
            "four names interleaved",
            vec!["c", "a", "d", "b"]
                .into_iter()
                .map(String::from)
                .collect(),
        ),
        ("twenty names, descending", twenty),
    ]
}

/// The order the LOCAL secondary index of the same row declares: the same names, rotated by
/// one, so the two indexes of one table never carry the same sequence.
fn rotated(names: &[String]) -> Vec<String> {
    let mut rotated = names.to_vec();
    rotated.rotate_left(1);
    rotated
}

/// A create whose global and local secondary index each project their own order of the same
/// names.
fn create_with_indexes(name: &str, global: &[String], local: &[String]) -> Value {
    json!({
        "TableName": name,
        "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"},
                      {"AttributeName": "sk", "KeyType": "RANGE"}],
        "AttributeDefinitions": [
            {"AttributeName": "pk", "AttributeType": "S"},
            {"AttributeName": "sk", "AttributeType": "S"},
            {"AttributeName": "gk", "AttributeType": "S"},
            {"AttributeName": "lk", "AttributeType": "S"},
        ],
        "BillingMode": "PAY_PER_REQUEST",
        "GlobalSecondaryIndexes": [{
            "IndexName": "by-gk",
            "KeySchema": [{"AttributeName": "gk", "KeyType": "HASH"}],
            "Projection": {"ProjectionType": "INCLUDE", "NonKeyAttributes": global},
        }],
        "LocalSecondaryIndexes": [{
            "IndexName": "by-lk",
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"},
                          {"AttributeName": "lk", "KeyType": "RANGE"}],
            "Projection": {"ProjectionType": "INCLUDE", "NonKeyAttributes": local},
        }],
    })
}

/// The `NonKeyAttributes` one index of `holder` reports, by the member its kind is listed in
/// and the index's own name — one reader for the table's own description, for a later read of
/// it and for the backup's record of its features, since all three list an index definition
/// the same way.
fn projected_names(holder: &Value, member: &str, index: &str) -> Value {
    holder[member]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|entry| entry["IndexName"] == json!(index))
        .map_or(Value::Null, |entry| {
            entry["Projection"]["NonKeyAttributes"].clone()
        })
}

/// Take one backup of `table` and poll `DescribeBackup` until it is `AVAILABLE` — the state a
/// restore reads it from — answering the `BackupDescription` reported then.
///
/// Every poll must answer 200: a backup an accepted create reported is never missing. The
/// wait is bounded, and a backup that never settles panics naming the last answer rather than
/// hanging.
async fn available_backup(router: &MultiServiceRouter, case: &str, table: &str) -> Value {
    let arn = ok(
        router,
        "CreateBackup",
        json!({"TableName": table, "BackupName": "projection-order"}),
    )
    .await["BackupDetails"]["BackupArn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let started = std::time::Instant::now();
    let mut last = Value::Null;
    while started.elapsed() < ACTIVE_DEADLINE {
        let (status, body) = call(router, "DescribeBackup", json!({"BackupArn": arn})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeBackup must resolve the backup the create reported, got \
             {status} with {body}"
        );
        if body["BackupDescription"]["BackupDetails"]["BackupStatus"] == json!("AVAILABLE") {
            return body["BackupDescription"].clone();
        }
        last = body;
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!(
        "case {case:?}: the backup of {table} never became AVAILABLE within \
         {ACTIVE_DEADLINE:?}, last answer {last}"
    );
}

#[tokio::test]
async fn a_backup_and_the_table_restored_from_it_keep_each_index_declared_order() {
    let router = emulator();
    for (row, (case, global)) in projected_orders().into_iter().enumerate() {
        let source = format!("proj-copy-{row}");
        let target = format!("proj-copy-restored-{row}");
        let local = rotated(&global);
        ok(
            &router,
            "CreateTable",
            create_with_indexes(&source, &global, &local),
        )
        .await;
        describe_when_active(&router, case, &source).await;

        // The record the backup keeps of the table's features carries each index's own
        // sequence.
        let recorded = available_backup(&router, case, &source).await;
        let features = recorded["SourceTableFeatureDetails"].clone();
        for (kind, member, index, declared) in [
            (
                "the global secondary index",
                "GlobalSecondaryIndexes",
                "by-gk",
                &global,
            ),
            (
                "the local secondary index",
                "LocalSecondaryIndexes",
                "by-lk",
                &local,
            ),
        ] {
            let reported = projected_names(&features, member, index);
            let expected = json!(declared);
            assert_eq!(
                reported, expected,
                "case {case:?} ({kind}, the backup's record): expected {expected}, got \
                 {reported}"
            );
        }

        // ...and so does the table the restore rebuilds from that record, both in the answer
        // the restore itself gives and in the reader a client polls afterwards.
        let arn = recorded["BackupDetails"]["BackupArn"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let restored = ok(
            &router,
            "RestoreTableFromBackup",
            json!({"TargetTableName": target, "BackupArn": arn}),
        )
        .await["TableDescription"]
            .clone();
        let described = describe_when_active(&router, case, &target).await;
        for (surface, holder) in [
            ("the restore's own answer", &restored),
            ("a later read of the restored table", &described),
        ] {
            for (kind, member, index, declared) in [
                (
                    "the global secondary index",
                    "GlobalSecondaryIndexes",
                    "by-gk",
                    &global,
                ),
                (
                    "the local secondary index",
                    "LocalSecondaryIndexes",
                    "by-lk",
                    &local,
                ),
            ] {
                let reported = projected_names(holder, member, index);
                let expected = json!(declared);
                assert_eq!(
                    reported, expected,
                    "case {case:?} ({kind}, {surface}): expected {expected}, got {reported}"
                );
            }
        }
    }
}
