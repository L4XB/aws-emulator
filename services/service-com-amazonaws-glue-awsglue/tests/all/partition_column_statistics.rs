// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the Glue Data Catalog's PARTITION-level column-statistics store:
//! `UpdateColumnStatisticsForPartition` and the `GetColumnStatisticsForPartition` read that
//! serves what it wrote.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rule under test: the statistics of a column are a record of the container whose data
//! they were measured over, addressed by catalog, database, table, the `PartitionValues` of
//! ONE partition and then the column. A write persists each submitted `ColumnStatistics`
//! against that address — at most one entry per column, so a later write of the same column
//! supersedes the earlier one — and a read naming that column answers with exactly what was
//! stored, while every requested column the catalog holds no statistics for is reported in
//! `Errors` with the status staying 200. Both are PARTIAL-SUCCESS surfaces: an entry the
//! catalog cannot store is reported in the write's `Errors` while the rest of the list is
//! stored. An address that resolves to no stored partition — a database, a table, a catalog
//! or a value list the catalog holds none for — refuses write and read alike with the
//! operation's modelled miss, and a value list over the aggregate byte ceiling is refused as
//! invalid input.
//!
//! The rows differ along what the rule generalises over: the `ColumnStatisticsType` the
//! figures are reported under (with the declared column type and the figures each one
//! carries), the instant the statistics were generated, how many columns one call addresses,
//! which partition of the table is addressed, whether the partition declares columns of its
//! own, and which part of the address does not resolve.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::messages::{
    column_statistics_data_member_missing, database_not_found, partition_values_too_large,
    table_not_found, CATALOG_NOT_FOUND, COLUMN_STATISTICS_NOT_FOUND,
};
use service_com_amazonaws_glue_awsglue::state::{
    partition_statistics_partition_not_found, MAX_PARTITION_VALUES_AGGREGATE_BYTES,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::column_statistics_persistence::{
    assert_entry_matches, data_member, entry_of, statistics_cases, StatisticsCase,
};
use crate::wire::{assert_echoed, call, emulator, error_code, error_message, ok, ACCOUNT_ID};

/// The error class a miss of the addressed record is reported under: "A specified entity does
/// not exist" (`EntityNotFoundException`, modelled on both operations — from
/// `smithy_query(query="operation",operation="UpdateColumnStatisticsForPartition,GetColumnStatisticsForPartition")`).
const NOT_FOUND_CODE: &str = "EntityNotFoundException";

/// The error class a refusal of the REQUEST is reported under: "The input provided was not
/// valid" (`InvalidInputException`, modelled on both operations — same query).
const INVALID_INPUT_CODE: &str = "InvalidInputException";

/// The partition key every table here is partitioned by, so one value addresses one partition.
const PARTITION_KEY: &str = "dt";

/// The partition this suite writes statistics onto, and the sibling it leaves alone.
const PARTITION: &str = "2024-01-01";
const OTHER_PARTITION: &str = "2024-01-02";

/// One `Column` per row of the round-trip table, in the order the rows declare them.
fn declared_columns() -> Vec<Value> {
    statistics_cases()
        .iter()
        .map(|row| json!({ "Name": row.column, "Type": row.column_type }))
        .collect()
}

/// Create `database` holding `table`, partitioned by one key and declaring one column per row
/// of the round-trip table, plus the two partitions this suite addresses: statistics are
/// addressed THROUGH a stored partition, so both have to exist first.
async fn seed(router: &MultiServiceRouter, database: &str, table: &str) {
    ok(
        router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": database } }),
    )
    .await;
    ok(
        router,
        "CreateTable",
        &json!({
            "DatabaseName": database,
            "TableInput": {
                "Name": table,
                "PartitionKeys": [{ "Name": PARTITION_KEY, "Type": "string" }],
                "StorageDescriptor": { "Columns": declared_columns() }
            }
        }),
    )
    .await;
    for values in [PARTITION, OTHER_PARTITION] {
        ok(
            router,
            "CreatePartition",
            &json!({
                "DatabaseName": database,
                "TableName": table,
                "PartitionInput": { "Values": [values] }
            }),
        )
        .await;
    }
}

/// One statistics write onto the partition `values` address, answering the HTTP status and
/// body.
async fn write_statistics(
    router: &MultiServiceRouter,
    database: &str,
    table: &str,
    values: &[&str],
    entries: &[Value],
) -> (u16, Value) {
    call(
        router,
        "UpdateColumnStatisticsForPartition",
        &json!({
            "CatalogId": ACCOUNT_ID,
            "DatabaseName": database,
            "TableName": table,
            "PartitionValues": values,
            "ColumnStatisticsList": entries
        }),
    )
    .await
}

/// One statistics read of that partition, answering the HTTP status and body.
async fn read_statistics(
    router: &MultiServiceRouter,
    database: &str,
    table: &str,
    values: &[&str],
    columns: &[&str],
) -> (u16, Value) {
    call(
        router,
        "GetColumnStatisticsForPartition",
        &json!({
            "DatabaseName": database,
            "TableName": table,
            "PartitionValues": values,
            "ColumnNames": columns
        }),
    )
    .await
}

/// The entries of a list member of an answer, which both surfaces report whether or not it
/// holds anything.
fn entries_of<'a>(case: &str, body: &'a Value, member: &str) -> &'a [Value] {
    body.get(member)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_else(|| panic!("case {case:?}: the answer must report {member}, got {body}"))
}

/// The `ColumnName` of every entry of a `ColumnStatisticsList`, in the order it was answered.
fn answered_columns(case: &str, body: &Value) -> Vec<String> {
    entries_of(case, body, "ColumnStatisticsList")
        .iter()
        .map(|entry| {
            entry
                .get("ColumnName")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: every answered entry carries a ColumnName, got {entry}")
                })
                .to_string()
        })
        .collect()
}

/// The `ColumnName` of every entry of an `Errors` list of a READ, in the order it was
/// reported.
fn failed_columns(case: &str, body: &Value) -> Vec<String> {
    entries_of(case, body, "Errors")
        .iter()
        .map(|entry| {
            entry
                .get("ColumnName")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: every reported column carries a ColumnName, got {entry}")
                })
                .to_string()
        })
        .collect()
}

/// Assert the read answered exactly the statistics the row's write stored, and reported
/// nothing in `Errors`.
fn assert_round_trip(case: &str, row: &StatisticsCase<'_>, body: &Value) {
    let answered = entries_of(case, body, "ColumnStatisticsList");
    assert_eq!(
        answered.len(),
        1,
        "case {case:?}: the one written column must be answered once, got {body}"
    );
    assert_entry_matches(case, row, &answered[0]);
    assert!(
        entries_of(case, body, "Errors").is_empty(),
        "case {case:?}: a column the catalog holds statistics for is not reported in Errors, \
         got {body}"
    );
}

// ---------------------------------------------------------------------------
// the round trip
// ---------------------------------------------------------------------------

/// Statistics a write stored for a column OF A PARTITION are read back entry for entry, and
/// that column is NOT named in `Errors`.
///
/// One row per `ColumnStatisticsType`, each with its own declared column type, its own instant
/// and its own figures.
#[tokio::test]
async fn statistics_written_for_a_partitions_column_are_read_back() {
    let router = emulator();
    seed(&router, "stats_db", "events").await;

    for row in statistics_cases() {
        let case = row.case;
        let (status, body) =
            write_statistics(&router, "stats_db", "events", &[PARTITION], &[entry_of(&row)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the write must answer 200, got {status} with {body}"
        );
        assert!(
            entries_of(case, &body, "Errors").is_empty(),
            "case {case:?}: a well-formed entry must be stored, got {body}"
        );

        let (status, body) =
            read_statistics(&router, "stats_db", "events", &[PARTITION], &[row.column]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the read must answer 200, got {status} with {body}"
        );
        assert_round_trip(case, &row, &body);
    }
}

/// A later write of the same column of the same partition supersedes the earlier one: there is
/// at most one entry per column, so the read reports the figures the LAST write stored.
#[tokio::test]
async fn a_second_write_of_a_column_supersedes_the_first() {
    let router = emulator();
    seed(&router, "replace_db", "events").await;
    let first = statistics_cases().remove(0);
    let second = StatisticsCase {
        case: "the second write of the same column",
        column: first.column,
        column_type: first.column_type,
        statistics_type: first.statistics_type,
        analyzed_time: 1_710_000_000.0,
        figures: json!({
            "MinimumValue": -5,
            "MaximumValue": 77,
            "NumberOfNulls": 12,
            "NumberOfDistinctValues": 3
        }),
    };

    for row in [&first, &second] {
        let (status, body) =
            write_statistics(&router, "replace_db", "events", &[PARTITION], &[entry_of(row)]).await;
        assert_eq!(
            status, 200,
            "case {:?}: the write must answer 200, got {status} with {body}",
            row.case
        );
    }

    let (_, body) =
        read_statistics(&router, "replace_db", "events", &[PARTITION], &[first.column]).await;
    assert_round_trip(second.case, &second, &body);
}

/// The requested columns are answered in the order their container DECLARES them, whatever
/// order the request listed them in, and a column the catalog holds no statistics for is
/// reported in `Errors` instead — in the order it was asked for, with the status staying 200.
///
/// The rows differ along whether the addressed partition declares columns of its own: one
/// created with a storage descriptor listing them in REVERSE, which is the order its read
/// answers in, and one created without any, which answers in its table's order.
#[tokio::test]
async fn a_read_answers_the_requested_columns_in_the_declared_order() {
    let router = emulator();
    seed(&router, "order_db", "events").await;
    let rows = statistics_cases();
    let declared: Vec<&str> = rows.iter().map(|row| row.column).collect();
    let mut reversed = declared.clone();
    reversed.reverse();

    // A third partition declaring the SAME columns in the reverse order, so the order a read
    // answers in is the one its own container declares.
    let reversed_columns: Vec<Value> = declared_columns().into_iter().rev().collect();
    ok(
        &router,
        "CreatePartition",
        &json!({
            "DatabaseName": "order_db",
            "TableName": "events",
            "PartitionInput": {
                "Values": ["2024-01-03"],
                "StorageDescriptor": { "Columns": reversed_columns }
            }
        }),
    )
    .await;

    // (case, the partition addressed, the column order its read must answer in)
    let cases: [(&str, &str, Vec<&str>); 2] = [
        (
            "a partition that declares no columns of its own",
            PARTITION,
            declared.clone(),
        ),
        (
            "a partition declaring its own columns in reverse",
            "2024-01-03",
            reversed.clone(),
        ),
    ];

    let entries: Vec<Value> = rows.iter().map(entry_of).collect();
    for (case, partition, expected) in cases {
        let (status, body) =
            write_statistics(&router, "order_db", "events", &[partition], &entries).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the write of the whole list must answer 200, got {status} with {body}"
        );

        // Asked for in the reverse of the table's order, with one column asked for twice and
        // one the catalog holds no statistics for.
        let mut asked = reversed.clone();
        asked.push(declared[0]);
        asked.push("not_written");
        let (status, body) =
            read_statistics(&router, "order_db", "events", &[partition], &asked).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a read answers 200 whatever the catalog holds, got {status} with \
             {body}"
        );

        // Every requested column the catalog holds statistics for, in the declared order,
        // with the repeated one answered twice at the place its column is declared.
        let mut wanted: Vec<String> = expected.iter().map(|name| name.to_string()).collect();
        let repeated = wanted
            .iter()
            .position(|name| name == declared[0])
            .expect("the repeated column is one of the declared ones");
        wanted.insert(repeated + 1, declared[0].to_string());
        assert_eq!(
            answered_columns(case, &body),
            wanted,
            "case {case:?}: expected {wanted:?} in the declared order, got {body}"
        );
        assert_eq!(
            failed_columns(case, &body),
            vec!["not_written".to_string()],
            "case {case:?}: the column with no statistics must be reported in Errors, got {body}"
        );
        let reported = &entries_of(case, &body, "Errors")[0];
        assert_eq!(
            reported.get("Error").and_then(|error| error.get("ErrorCode")),
            Some(&json!(NOT_FOUND_CODE)),
            "case {case:?}: expected {NOT_FOUND_CODE} for a column with no statistics, got \
             {reported}"
        );
        assert_eq!(
            reported
                .get("Error")
                .and_then(|error| error.get("ErrorMessage")),
            Some(&json!(COLUMN_STATISTICS_NOT_FOUND)),
            "case {case:?}: expected the service's own wording, got {reported}"
        );
    }
}

/// The statistics of a column belong to ONE partition: the same column of another partition of
/// the SAME table carries the statistics that partition's own write stored, a partition
/// nothing wrote for carries none, and the table's own statistics are untouched by a
/// partition write.
#[tokio::test]
async fn statistics_belong_to_the_partition_they_were_written_for() {
    let router = emulator();
    seed(&router, "one_db", "events").await;
    let rows = statistics_cases();
    let row = &rows[0];
    let other = StatisticsCase {
        case: "the other partition's own write",
        column: row.column,
        column_type: row.column_type,
        statistics_type: row.statistics_type,
        analyzed_time: 1_680_000_000.0,
        figures: json!({
            "MinimumValue": 100,
            "MaximumValue": 200,
            "NumberOfNulls": 5,
            "NumberOfDistinctValues": 42
        }),
    };

    write_statistics(&router, "one_db", "events", &[PARTITION], &[entry_of(row)]).await;

    // The sibling partition holds nothing until it is written for itself.
    let case = "a partition nothing wrote for";
    let (status, body) =
        read_statistics(&router, "one_db", "events", &[OTHER_PARTITION], &[row.column]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: a read answers 200 whatever the catalog holds, got {status} with {body}"
    );
    assert!(
        entries_of(case, &body, "ColumnStatisticsList").is_empty(),
        "case {case:?}: another partition's statistics are not this one's, got {body}"
    );
    assert_eq!(
        failed_columns(case, &body),
        vec![row.column.to_string()],
        "case {case:?}: the unwritten column must be reported in Errors, got {body}"
    );

    // Nor does a partition write reach the TABLE's own statistics store.
    let (status, body) = call(
        &router,
        "GetColumnStatisticsForTable",
        &json!({
            "DatabaseName": "one_db",
            "TableName": "events",
            "ColumnNames": [row.column]
        }),
    )
    .await;
    let case = "the table the written partition belongs to";
    assert_eq!(
        status, 200,
        "case {case:?}: a read answers 200 whatever the catalog holds, got {status} with {body}"
    );
    assert!(
        entries_of(case, &body, "ColumnStatisticsList").is_empty(),
        "case {case:?}: a partition write stores nothing on its table, got {body}"
    );

    // Each partition then answers with its own write.
    write_statistics(
        &router,
        "one_db",
        "events",
        &[OTHER_PARTITION],
        &[entry_of(&other)],
    )
    .await;
    let (_, body) =
        read_statistics(&router, "one_db", "events", &[OTHER_PARTITION], &[row.column]).await;
    assert_round_trip(other.case, &other, &body);
    let (_, body) = read_statistics(&router, "one_db", "events", &[PARTITION], &[row.column]).await;
    assert_round_trip(row.case, row, &body);
}

// ---------------------------------------------------------------------------
// the entries the write cannot store
// ---------------------------------------------------------------------------

/// A submitted entry whose `StatisticsData` does not carry the member its own `Type` names
/// states no statistics: it is reported in the write's `Errors`, with the entry as sent, and
/// nothing is stored for its column — while the well-formed entries of the same call are.
///
/// The rows differ along which `ColumnStatisticsType` was stated and which member was sent
/// instead of the one it selects.
#[tokio::test]
async fn an_entry_that_states_no_figures_is_reported_and_not_stored() {
    let router = emulator();
    seed(&router, "refused_db", "events").await;
    let good = statistics_cases().remove(0);

    // (case, the stated Type, the data members the entry carries)
    let cases: Vec<(&str, &str, Value)> = vec![
        ("LONG with no member at all", "LONG", json!({})),
        (
            "STRING carrying the LONG member instead",
            "STRING",
            json!({ "LongColumnStatisticsData": {
                "NumberOfNulls": 0,
                "NumberOfDistinctValues": 1
            }}),
        ),
    ];

    for (case, statistics_type, data) in cases {
        let mut statistics_data = json!({ "Type": statistics_type });
        if let (Value::Object(carried), Value::Object(target)) = (&data, &mut statistics_data) {
            for (member, value) in carried {
                target.insert(member.clone(), value.clone());
            }
        }
        let refused = json!({
            "ColumnName": "label",
            "ColumnType": "string",
            // An integer instant, so the entry the answer echoes back compares as sent: the
            // wire carries a whole-second timestamp as a whole number.
            "AnalyzedTime": 1_700_000_000i64,
            "StatisticsData": statistics_data
        });

        let (status, body) = write_statistics(
            &router,
            "refused_db",
            "events",
            &[PARTITION],
            &[entry_of(&good), refused.clone()],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a partial-success write answers 200, got {status} with {body}"
        );

        let reported = entries_of(case, &body, "Errors");
        assert_eq!(
            reported.len(),
            1,
            "case {case:?}: exactly the unusable entry must be reported, got {body}"
        );
        assert_echoed(case, &refused, &reported[0]["ColumnStatistics"]);
        assert_eq!(
            reported[0]
                .get("Error")
                .and_then(|error| error.get("ErrorCode")),
            Some(&json!(INVALID_INPUT_CODE)),
            "case {case:?}: expected {INVALID_INPUT_CODE}, got {body}"
        );
        assert_eq!(
            reported[0]
                .get("Error")
                .and_then(|error| error.get("ErrorMessage")),
            Some(&json!(column_statistics_data_member_missing(
                statistics_type,
                data_member(statistics_type)
            ))),
            "case {case:?}: expected the service's own wording, got {body}"
        );

        // Nothing was stored for the refused entry's column, while the well-formed one was.
        let (_, body) = read_statistics(
            &router,
            "refused_db",
            "events",
            &[PARTITION],
            &["label", good.column],
        )
        .await;
        assert_eq!(
            failed_columns(case, &body),
            vec!["label".to_string()],
            "case {case:?}: the refused entry stored nothing, got {body}"
        );
        assert_eq!(
            answered_columns(case, &body),
            vec![good.column.to_string()],
            "case {case:?}: the well-formed entry of the same call must be stored, got {body}"
        );
    }
}

// ---------------------------------------------------------------------------
// the address
// ---------------------------------------------------------------------------

/// Statistics are addressed THROUGH a stored partition, so an address that resolves to none
/// refuses the write and the read alike with `EntityNotFoundException` — and persists
/// nothing. A value list this surface resolves no partition for is NAMED by the refusal, as
/// the bracketed list that names a partition wherever this service names one.
///
/// The rows differ along which part of the address does not resolve: the database, the table,
/// the catalog (an id no catalog of this account answers to), and a value list the table holds
/// no partition for.
#[tokio::test]
async fn an_address_that_resolves_to_no_partition_is_not_found() {
    let router = emulator();
    seed(&router, "address_db", "events").await;
    let row = statistics_cases().remove(0);

    // (case, the catalog id, the database, the table, the values, the expected wording)
    let cases: [(&str, &str, &str, &str, &str, String); 4] = [
        (
            "a database the catalog does not hold",
            ACCOUNT_ID,
            "no_such_db",
            "events",
            PARTITION,
            database_not_found("no_such_db"),
        ),
        (
            "a table the database does not hold",
            ACCOUNT_ID,
            "address_db",
            "no_such_table",
            PARTITION,
            table_not_found("no_such_table"),
        ),
        (
            "a catalog this account does not hold",
            "210987654321",
            "address_db",
            "events",
            PARTITION,
            CATALOG_NOT_FOUND.to_string(),
        ),
        (
            "a value list the table holds no partition for",
            ACCOUNT_ID,
            "address_db",
            "events",
            "2030-12-31",
            partition_statistics_partition_not_found(&["2030-12-31".to_string()]),
        ),
    ];

    for (case, catalog_id, database, table, values, expected) in cases {
        let (status, body) = call(
            &router,
            "UpdateColumnStatisticsForPartition",
            &json!({
                "CatalogId": catalog_id,
                "DatabaseName": database,
                "TableName": table,
                "PartitionValues": [values],
                "ColumnStatisticsList": [entry_of(&row)]
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a write needs a stored partition, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with(NOT_FOUND_CODE),
            "case {case:?}: expected {NOT_FOUND_CODE} from the write, got {} in {body}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: unexpected wording from the write, got {body}"
        );

        let (status, body) = call(
            &router,
            "GetColumnStatisticsForPartition",
            &json!({
                "CatalogId": catalog_id,
                "DatabaseName": database,
                "TableName": table,
                "PartitionValues": [values],
                "ColumnNames": [row.column]
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a read needs a stored partition, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with(NOT_FOUND_CODE),
            "case {case:?}: expected {NOT_FOUND_CODE} from the read, got {} in {body}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: unexpected wording from the read, got {body}"
        );
    }

    // The refused writes stored nothing: the partition that DOES resolve still holds no
    // statistics for the column they carried.
    let case = "after every refused write";
    let (_, body) = read_statistics(
        &router,
        "address_db",
        "events",
        &[PARTITION],
        &[row.column],
    )
    .await;
    assert!(
        entries_of(case, &body, "ColumnStatisticsList").is_empty(),
        "case {case:?}: a refused write must persist nothing, got {body}"
    );
}

/// A partition value list over the AGGREGATE byte ceiling addresses no partition of any table,
/// so both statistics surfaces refuse it as invalid input with the service's fixed sentence —
/// the same verdict every other operation that takes a value list reaches
/// (`crate::partition_value_byte_limit`).
///
/// The rows differ along how the aggregate is reached: one value past the ceiling on its own,
/// and two values whose separator bytes carry the pair past it.
#[tokio::test]
async fn a_value_list_over_the_aggregate_ceiling_is_refused() {
    let router = emulator();
    seed(&router, "aggregate_db", "events").await;
    let row = statistics_cases().remove(0);
    let expected = partition_values_too_large();

    // (case, the value list sent) — the aggregate counts each value's UTF-8 bytes plus one
    // per value, so both rows are one byte past `MAX_PARTITION_VALUES_AGGREGATE_BYTES`.
    let cases: Vec<(&str, Vec<String>)> = vec![
        (
            "one value past the ceiling on its own",
            vec!["z".repeat(MAX_PARTITION_VALUES_AGGREGATE_BYTES)],
        ),
        (
            "two values whose separators carry them past it",
            vec![
                "a".repeat(MAX_PARTITION_VALUES_AGGREGATE_BYTES / 2),
                "b".repeat(MAX_PARTITION_VALUES_AGGREGATE_BYTES / 2 - 1),
            ],
        ),
    ];

    for (case, values) in cases {
        let aggregate: usize = values.iter().map(|value| value.len() + 1).sum();
        assert!(
            aggregate > MAX_PARTITION_VALUES_AGGREGATE_BYTES,
            "case {case:?}: the row must be over the ceiling, it aggregates to {aggregate}"
        );

        for (operation, request) in [
            (
                "UpdateColumnStatisticsForPartition",
                json!({
                    "DatabaseName": "aggregate_db",
                    "TableName": "events",
                    "PartitionValues": values,
                    "ColumnStatisticsList": [entry_of(&row)]
                }),
            ),
            (
                "GetColumnStatisticsForPartition",
                json!({
                    "DatabaseName": "aggregate_db",
                    "TableName": "events",
                    "PartitionValues": values,
                    "ColumnNames": [row.column]
                }),
            ),
        ] {
            let (status, body) = call(&router, operation, &request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: {operation} must refuse the list, got {status} with {body}"
            );
            assert!(
                error_code(&body).ends_with(INVALID_INPUT_CODE),
                "case {case:?}: expected {INVALID_INPUT_CODE} from {operation}, got {} in {body}",
                error_code(&body)
            );
            assert_eq!(
                error_message(&body),
                expected,
                "case {case:?}: unexpected wording from {operation}, got {body}"
            );
        }
    }
}
