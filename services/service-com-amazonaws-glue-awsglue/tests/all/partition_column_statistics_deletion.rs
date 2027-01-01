// SPDX-License-Identifier: CC0-1.0

//! `DeleteColumnStatisticsForPartition`: who may drop the statistics the Data Catalog holds for
//! one column of one stored partition, and what dropping them changes.
//!
//! Rule 1 — the statistics of a partition's column are WRITTEN through the partition, so the
//! call that drops them is authorized as the partition write (`glue:UpdatePartition`) taken on
//! the Data Catalog the request addresses: a caller whose identity-based policies do not allow
//! that action on that resource is refused `AccessDeniedException` naming it — however many
//! other partition actions it holds — and the stored statistics survive the refusal, while a
//! caller whose policies do allow it is served.
//!
//! Rule 2 — the delete addresses ONE column of ONE partition and is IDEMPOTENT over it: the
//! first call removes that column's statistics, every later one is served and removes nothing,
//! and nothing else moves — the partition is still readable by `GetPartition`, its sibling
//! columns keep what their write stored, and the same column of another partition keeps its own.
//! The absence of a column's statistics is reported where the catalog reports it, in band on the
//! READ's `Errors` list.
//!
//! Rule 3 — an address that resolves to no stored partition refuses the delete with the
//! operation's modelled miss, and a value list over the aggregate byte ceiling with its modelled
//! verdict on the request: the delete resolves its address exactly as the write of these
//! statistics does.
//!
//! The rows differ along what the rules generalise over: which policy decides and which resource
//! it is written for, how many columns hold statistics and which of them the delete names, how
//! many times the delete is repeated, which partition is addressed, and which part of the
//! address does not resolve.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::messages::{
    database_not_found, not_authorized_on_catalog, partition_values_too_large, table_not_found,
    CATALOG_NOT_FOUND,
};
use service_com_amazonaws_glue_awsglue::state::{
    catalog_arn, partition_statistics_partition_not_found, MAX_PARTITION_VALUES_AGGREGATE_BYTES,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::catalog_identity_authorization::{
    account_id, allow, emulator as authorizing_emulator, glue_as, session_of, ACCOUNT_KEY, REGION,
};
use crate::column_statistics_persistence::{assert_entry_matches, entry_of, statistics_cases};
use crate::wire::{call, emulator, error_code, error_message, ok, ACCOUNT_ID};
/// The error class a miss of the addressed record is reported under: "A specified entity does
/// not exist" (`EntityNotFoundException`, modelled on this operation — from
/// `smithy_query(query="operation",operation="DeleteColumnStatisticsForPartition")`).
const NOT_FOUND_CODE: &str = "EntityNotFoundException";

/// The error class a verdict on the REQUEST is reported under: "The input provided was not
/// valid" (`InvalidInputException`, modelled on the same operation — same query).
const INVALID_INPUT_CODE: &str = "InvalidInputException";

/// The error class an unauthorized caller is refused under: "Access to a resource was denied",
/// the class every Data Catalog surface that takes that decision answers with.
const ACCESS_DENIED_CODE: &str = "AccessDeniedException";

/// The IAM action this delete is authorized as, which the recorded refusal names: the partition
/// WRITE, not the operation's own name.
const PARTITION_WRITE_ACTION: &str = "glue:UpdatePartition";

/// The same action without this service's namespace, as the refusal builder takes it.
const PARTITION_WRITE_OPERATION: &str = "UpdatePartition";

/// An account number that is not the one this emulator serves, so an id carrying it addresses
/// another account's Data Catalog.
const FOREIGN_ACCOUNT: &str = "210987654321";

/// The partition key every table here is partitioned by, so one value addresses one partition.
const PARTITION_KEY: &str = "dt";

/// The partition this suite deletes statistics from, and the sibling it leaves alone.
const PARTITION: &str = "2026-01-05";
const OTHER_PARTITION: &str = "2026-01-06";

/// The columns every table here declares, taken from the shared round-trip rows so the figures a
/// write stores and a read answers are the ones that suite already pins.
fn columns() -> Vec<String> {
    statistics_cases()
        .iter()
        .take(3)
        .map(|row| row.column.to_string())
        .collect()
}

/// Create `database` holding `table`, partitioned by one key and declaring [`columns`], plus the
/// two partitions this suite addresses: statistics are addressed THROUGH a stored partition, so
/// both have to exist first.
async fn seed(router: &MultiServiceRouter, database: &str, table: &str) {
    let declared: Vec<Value> = statistics_cases()
        .iter()
        .take(3)
        .map(|row| json!({ "Name": row.column, "Type": row.column_type }))
        .collect();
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
                "StorageDescriptor": { "Columns": declared }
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

/// Store the shared rows' statistics for `written` against the partition `values` address.
async fn write_statistics(
    router: &MultiServiceRouter,
    database: &str,
    table: &str,
    values: &str,
    written: &[String],
) {
    let entries: Vec<Value> = statistics_cases()
        .iter()
        .filter(|row| written.iter().any(|column| column == row.column))
        .map(entry_of)
        .collect();
    let answer = ok(
        router,
        "UpdateColumnStatisticsForPartition",
        &json!({
            "DatabaseName": database,
            "TableName": table,
            "PartitionValues": [values],
            "ColumnStatisticsList": entries
        }),
    )
    .await;
    assert!(
        answer["Errors"].is_null() || answer["Errors"] == json!([]),
        "the write of {written:?} onto {values} must store every entry, got {answer}"
    );
}

/// `DeleteColumnStatisticsForPartition` for one column of one partition, as `(status, body)`.
async fn delete_statistics(
    router: &MultiServiceRouter,
    database: &str,
    table: &str,
    values: &[String],
    column: &str,
) -> (u16, Value) {
    call(
        router,
        "DeleteColumnStatisticsForPartition",
        &json!({
            "DatabaseName": database,
            "TableName": table,
            "PartitionValues": values,
            "ColumnName": column
        }),
    )
    .await
}

/// `GetColumnStatisticsForPartition` over `requested`, as the served body.
async fn read_statistics(
    router: &MultiServiceRouter,
    database: &str,
    table: &str,
    values: &str,
    requested: &[String],
) -> Value {
    ok(
        router,
        "GetColumnStatisticsForPartition",
        &json!({
            "DatabaseName": database,
            "TableName": table,
            "PartitionValues": [values],
            "ColumnNames": requested
        }),
    )
    .await
}

/// The `ColumnName` of every entry of a list member of an answer, in the order it was answered.
fn columns_in(answer: &Value, member: &str) -> Vec<String> {
    answer[member]
        .as_array()
        .unwrap_or_else(|| panic!("the answer must report {member}, got {answer}"))
        .iter()
        .map(|entry| {
            entry["ColumnName"]
                .as_str()
                .unwrap_or_else(|| panic!("every entry of {member} carries a ColumnName, got {entry}"))
                .to_string()
        })
        .collect()
}

/// A delete of one column's statistics is served however many times it is made, and it moves
/// NOTHING else: the sibling columns keep what their write stored, the same column of another
/// partition keeps its own, and the partition itself is still readable.
///
/// The rows differ along how many columns hold statistics, which one the delete names, and how
/// many times the delete is repeated.
#[tokio::test]
async fn a_repeated_delete_of_one_partition_columns_statistics_is_served() {
    let all = columns();
    // (case, the columns written, the column deleted, how many deletes are made)
    let cases: Vec<(&str, Vec<String>, String, usize)> = vec![
        (
            "the only column holding statistics, deleted twice",
            vec![all[0].clone()],
            all[0].clone(),
            2,
        ),
        (
            // The recorded shape: the column whose figures a DOUBLE write stored, dropped once.
            "one of two columns, deleted once",
            vec![all[0].clone(), all[1].clone()],
            all[1].clone(),
            1,
        ),
        (
            "the first of three columns, deleted three times",
            all.clone(),
            all[0].clone(),
            3,
        ),
        (
            "the last of three columns, deleted four times",
            all.clone(),
            all[2].clone(),
            4,
        ),
        (
            // A column name is addressed without regard to case, so this drops the entry the
            // write stored under the declared spelling.
            "a written column named in another casing",
            all.clone(),
            all[1].to_uppercase(),
            2,
        ),
        (
            "a declared column no write ever covered",
            vec![all[0].clone()],
            all[2].clone(),
            2,
        ),
        (
            "a column the table does not declare at all",
            vec![all[0].clone()],
            "never_declared".to_string(),
            2,
        ),
    ];

    for (case, written, deleted, repeats) in &cases {
        let case: &str = case;
        let router = emulator();
        seed(&router, "stats_db", "events").await;
        // Both partitions carry the same statistics, so what the delete leaves behind on the
        // sibling is what that sibling's own write stored.
        for values in [PARTITION, OTHER_PARTITION] {
            write_statistics(&router, "stats_db", "events", values, written).await;
        }

        for attempt in 0..*repeats {
            let (status, body) = delete_statistics(
                &router,
                "stats_db",
                "events",
                &[PARTITION.to_string()],
                deleted,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?} attempt {attempt}: the delete must be served, got {status} with \
                 {body}"
            );
            assert!(
                body.is_null() || body == json!({}),
                "case {case:?} attempt {attempt}: the delete reports no members, got {body}"
            );
        }

        // Every column that was written and NOT deleted still answers with exactly what the
        // write stored; the deleted one is reported in band, and never as a refusal.
        let folded = deleted.to_ascii_lowercase();
        let survivors: Vec<String> = written
            .iter()
            .filter(|column| column.to_ascii_lowercase() != folded)
            .cloned()
            .collect();
        let answer = read_statistics(&router, "stats_db", "events", PARTITION, &all).await;
        assert_eq!(
            columns_in(&answer, "ColumnStatisticsList"),
            survivors,
            "case {case:?}: expected the sibling columns {survivors:?} to keep their statistics, \
             got {answer}"
        );
        for row in statistics_cases()
            .iter()
            .filter(|row| survivors.iter().any(|column| column == row.column))
        {
            let entry = answer["ColumnStatisticsList"]
                .as_array()
                .and_then(|entries| {
                    entries
                        .iter()
                        .find(|entry| entry["ColumnName"] == json!(row.column))
                })
                .unwrap_or_else(|| {
                    panic!("case {case:?}: {} must keep its statistics, got {answer}", row.column)
                });
            assert_entry_matches(case, row, entry);
        }
        // The deleted column holds nothing afterwards, and its absence is reported IN BAND on
        // the read — never as a refusal — under the name the request asked for.
        let probe = read_statistics(
            &router,
            "stats_db",
            "events",
            PARTITION,
            std::slice::from_ref(deleted),
        )
        .await;
        assert!(
            probe["ColumnStatisticsList"]
                .as_array()
                .is_some_and(|entries| entries.is_empty()),
            "case {case:?}: the deleted column must hold no statistics, got {probe}"
        );
        assert_eq!(
            columns_in(&probe, "Errors"),
            vec![deleted.clone()],
            "case {case:?}: the absence must be reported in band, got {probe}"
        );

        // The SAME column of the sibling partition is untouched: the delete addresses one
        // partition, so the statistics stored against another survive it.
        let sibling = read_statistics(&router, "stats_db", "events", OTHER_PARTITION, written).await;
        assert_eq!(
            columns_in(&sibling, "ColumnStatisticsList"),
            *written,
            "case {case:?}: the sibling partition must keep every column it was written, got \
             {sibling}"
        );

        // ... and the partition itself is still there, with the values that address it.
        let read = ok(
            &router,
            "GetPartition",
            &json!({
                "DatabaseName": "stats_db",
                "TableName": "events",
                "PartitionValues": [PARTITION]
            }),
        )
        .await;
        assert_eq!(
            read["Partition"]["Values"],
            json!([PARTITION]),
            "case {case:?}: the partition itself must survive the delete, got {read}"
        );
    }
}

/// One row of the address table: the request it sends, and the refusal it must earn.
struct AddressCase {
    case: &'static str,
    catalog_id: &'static str,
    database: &'static str,
    table: &'static str,
    values: Vec<String>,
    /// The awsJson error code the refusal is reported under.
    code: &'static str,
    /// The wording the refusal carries, built where the service builds it.
    message: String,
}

/// An address this delete cannot resolve is refused, and the refusal NAMES what resolved to
/// nothing — resolved exactly as the write of these statistics resolves it.
///
/// The rows differ along which part of the address does not resolve: the catalog, the database,
/// the table and the value list, plus a value list past the aggregate byte ceiling, which is a
/// verdict on the request rather than a miss.
#[tokio::test]
async fn an_address_that_resolves_to_no_partition_refuses_the_delete() {
    let router = emulator();
    seed(&router, "address_db", "events").await;
    let all = columns();
    write_statistics(&router, "address_db", "events", PARTITION, &all).await;

    let over_ceiling = "z".repeat(MAX_PARTITION_VALUES_AGGREGATE_BYTES);
    let cases: Vec<AddressCase> = vec![
        AddressCase {
            case: "a database the catalog does not hold",
            catalog_id: ACCOUNT_ID,
            database: "no_such_db",
            table: "events",
            values: vec![PARTITION.to_string()],
            code: NOT_FOUND_CODE,
            message: database_not_found("no_such_db"),
        },
        AddressCase {
            case: "a table the database does not hold",
            catalog_id: ACCOUNT_ID,
            database: "address_db",
            table: "no_such_table",
            values: vec![PARTITION.to_string()],
            code: NOT_FOUND_CODE,
            message: table_not_found("no_such_table"),
        },
        AddressCase {
            case: "a catalog name this account registered nothing under",
            catalog_id: "catalog_nobody_created",
            database: "address_db",
            table: "events",
            values: vec![PARTITION.to_string()],
            code: NOT_FOUND_CODE,
            message: CATALOG_NOT_FOUND.to_string(),
        },
        AddressCase {
            // A catalog of ANOTHER account is reachable only through that catalog's own
            // resource-based policy, which this store can hold none of: the refusal is the
            // authorization one, naming the same action the identity-based half names.
            case: "a catalog of another account",
            catalog_id: FOREIGN_ACCOUNT,
            database: "address_db",
            table: "events",
            values: vec![PARTITION.to_string()],
            code: ACCESS_DENIED_CODE,
            message: not_authorized_on_catalog(
                PARTITION_WRITE_OPERATION,
                &catalog_arn(crate::wire::REGION, FOREIGN_ACCOUNT),
            ),
        },
        AddressCase {
            case: "a value list the table holds no partition for",
            catalog_id: ACCOUNT_ID,
            database: "address_db",
            table: "events",
            values: vec!["2030-12-31".to_string()],
            code: NOT_FOUND_CODE,
            message: partition_statistics_partition_not_found(&["2030-12-31".to_string()]),
        },
        AddressCase {
            case: "a value list past the aggregate byte ceiling",
            catalog_id: ACCOUNT_ID,
            database: "address_db",
            table: "events",
            values: vec![over_ceiling],
            code: INVALID_INPUT_CODE,
            message: partition_values_too_large(),
        },
    ];

    for AddressCase {
        case,
        catalog_id,
        database,
        table,
        values,
        code,
        message: expected,
    } in &cases
    {
        let (status, body) = call(
            &router,
            "DeleteColumnStatisticsForPartition",
            &json!({
                "CatalogId": catalog_id,
                "DatabaseName": database,
                "TableName": table,
                "PartitionValues": values,
                "ColumnName": all[0]
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: the delete needs a stored partition, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with(*code),
            "case {case:?}: expected {code}, got {} in {body}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            *expected,
            "case {case:?}: unexpected wording, got {body}"
        );
    }

    // Every refused delete removed nothing: the partition that DOES resolve still holds the
    // statistics its write stored, for every column.
    let answer = read_statistics(&router, "address_db", "events", PARTITION, &all).await;
    assert_eq!(
        columns_in(&answer, "ColumnStatisticsList"),
        all,
        "case \"after every refused delete\": nothing must have been removed, got {answer}"
    );
}

/// RULE: the delete is authorized as the partition write (`glue:UpdatePartition`) on the Data
/// Catalog the request addresses — a caller whose readable identity-based documents do not allow
/// THAT action on THAT resource is refused `AccessDeniedException` naming it, whatever other
/// partition actions it holds, and the statistics survive the refusal; a caller whose documents
/// do allow it is served and the statistics are gone.
///
/// IAM and STS are mounted beside this service on one engine, so what each row is judged against
/// is the document `iam:PutRolePolicy` persisted and the session `sts:AssumeRole` minted.
///
/// The rows differ along WHICH policy decides (the recorded grant of the partition read, the
/// partition delete and this operation; that grant with the partition write added; the partition
/// write alone; the partition write written for the TABLE instead of the catalog; a full grant
/// carrying an explicit deny of the write; a role with no document at all) and WHOSE credential
/// signs (a role session, and the account's own published credential, which holds no policies).
#[tokio::test]
async fn the_delete_is_authorized_as_the_partition_write_on_the_catalog() {
    let router = authorizing_emulator();
    let database = "authorized_stats";
    let table = "payments";
    let account = account_id();
    let catalog_arn = format!("arn:aws:glue:{REGION}:{account}:catalog");
    let database_arn = format!("arn:aws:glue:{REGION}:{account}:database/{database}");
    let table_arn = format!("arn:aws:glue:{REGION}:{account}:table/{database}/{table}");
    let scope = vec![
        catalog_arn.clone(),
        database_arn.clone(),
        table_arn.clone(),
    ];
    // The column whose figures the recorded run stored: the shared row reported under DOUBLE.
    let row = statistics_cases().remove(1);
    let column = row.column.to_string();

    // The catalog this suite acts in, created as the account itself — which holds no IAM
    // policies and is therefore not bounded by this decision.
    for (operation, body) in [
        (
            "CreateDatabase",
            json!({ "DatabaseInput": { "Name": database } }),
        ),
        (
            "CreateTable",
            json!({
                "DatabaseName": database,
                "TableInput": {
                    "Name": table,
                    "PartitionKeys": [{ "Name": PARTITION_KEY, "Type": "string" }],
                    "StorageDescriptor": {
                        "Columns": [{ "Name": row.column, "Type": row.column_type }]
                    }
                }
            }),
        ),
        (
            "CreatePartition",
            json!({
                "DatabaseName": database,
                "TableName": table,
                "PartitionInput": { "Values": [PARTITION] }
            }),
        ),
    ] {
        let (status, answered) = glue_as(&router, ACCOUNT_KEY, operation, &body).await;
        assert_eq!(
            status, 200,
            "setup {operation}: the account's own credential must be served, got {status} with \
             {answered}"
        );
    }

    // The recorded caller: the partition read, the partition delete and this very operation, on
    // the catalog, the database and the table — and nothing else.
    let recorded_grant = session_of(
        &router,
        "stats-delete-only",
        Some(allow(
            &[
                "glue:GetPartition",
                "glue:DeletePartition",
                "glue:DeleteColumnStatisticsForPartition",
            ],
            &scope,
        )),
    )
    .await;
    // Its twin, with the partition write added to the same policy.
    let with_write = session_of(
        &router,
        "stats-delete-and-write",
        Some(allow(
            &[
                "glue:GetPartition",
                "glue:DeletePartition",
                "glue:DeleteColumnStatisticsForPartition",
                PARTITION_WRITE_ACTION,
            ],
            &scope,
        )),
    )
    .await;
    // The partition write alone, on the catalog alone.
    let write_on_catalog = session_of(
        &router,
        "stats-write-on-catalog",
        Some(allow(
            &[PARTITION_WRITE_ACTION],
            std::slice::from_ref(&catalog_arn),
        )),
    )
    .await;
    // The same action, written for the TABLE instead: the decision is taken on the catalog, so
    // this grant says nothing about the call.
    let write_on_table = session_of(
        &router,
        "stats-write-on-table",
        Some(allow(
            &[PARTITION_WRITE_ACTION],
            std::slice::from_ref(&table_arn),
        )),
    )
    .await;
    // A grant of everything, and an explicit deny of the one action this call is taken as.
    let denied_write = session_of(
        &router,
        "stats-denied-write",
        Some(json!({
            "Version": "2012-10-17",
            "Statement": [
                { "Effect": "Allow", "Action": "glue:*", "Resource": "*" },
                { "Effect": "Deny", "Action": PARTITION_WRITE_ACTION, "Resource": "*" },
            ],
        })),
    )
    .await;
    // A role the account holds no document for at all.
    let no_document = session_of(&router, "stats-no-document", None).await;

    // Everything after `User: <the principal that signed>` in the refusal a row earns, which is
    // the action it may not perform, the resource the decision was taken on, and which of IAM's
    // rules withheld the grant. The principal itself is the session's own ARN, which varies per
    // run, so the row pins the clause rather than the name.
    let default_deny = format!(
        " is not authorized to perform: {PARTITION_WRITE_ACTION} on resource: {catalog_arn} \
         because no identity-based policy allows the {PARTITION_WRITE_ACTION} action"
    );
    let explicit_deny = format!(
        " is not authorized to perform: {PARTITION_WRITE_ACTION} on resource: {catalog_arn} with \
         an explicit deny in an identity-based policy"
    );

    // (case, the key the call is signed with, the expected refusal clause — `None` when the call
    // is served)
    let rows: Vec<(&str, &str, Option<&String>)> = vec![
        (
            "a role granted the partition read, the partition delete and this operation",
            &recorded_grant,
            Some(&default_deny),
        ),
        (
            "the same policy with the partition write added",
            &with_write,
            None,
        ),
        (
            "a role granted the partition write on the catalog alone",
            &write_on_catalog,
            None,
        ),
        (
            "a role granted the partition write for the table instead of the catalog",
            &write_on_table,
            Some(&default_deny),
        ),
        (
            "a role carrying an explicit deny of the partition write",
            &denied_write,
            Some(&explicit_deny),
        ),
        (
            "a role carrying no document at all",
            &no_document,
            Some(&default_deny),
        ),
        (
            "the account's own published credential",
            ACCOUNT_KEY,
            None,
        ),
    ];

    for (case, key, refusal) in rows {
        // Each row starts from the same state: the column's statistics stored against the
        // partition, written as the account itself.
        let (status, answered) = glue_as(
            &router,
            ACCOUNT_KEY,
            "UpdateColumnStatisticsForPartition",
            &json!({
                "DatabaseName": database,
                "TableName": table,
                "PartitionValues": [PARTITION],
                "ColumnStatisticsList": [entry_of(&row)]
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the setup write must be served, got {status} with {answered}"
        );

        let (status, answered) = glue_as(
            &router,
            key,
            "DeleteColumnStatisticsForPartition",
            &json!({
                "DatabaseName": database,
                "TableName": table,
                "PartitionValues": [PARTITION],
                "ColumnName": column
            }),
        )
        .await;

        let read = glue_as(
            &router,
            ACCOUNT_KEY,
            "GetColumnStatisticsForPartition",
            &json!({
                "DatabaseName": database,
                "TableName": table,
                "PartitionValues": [PARTITION],
                "ColumnNames": [column]
            }),
        )
        .await
        .1;

        match &refusal {
            Some(clause) => {
                assert_eq!(
                    answered["__type"].as_str(),
                    Some(ACCESS_DENIED_CODE),
                    "case {case:?}: expected the modelled refusal, got {status} with {answered}"
                );
                let message = answered["Message"]
                    .as_str()
                    .or_else(|| answered["message"].as_str())
                    .unwrap_or_default();
                assert!(
                    message.starts_with("User: "),
                    "case {case:?}: the refusal must name the principal that signed, got \
                     {message:?}"
                );
                assert!(
                    message.ends_with(clause.as_str()),
                    "case {case:?}: expected the refusal to end with {clause:?}, got {message:?}"
                );
                // The refusal changed nothing: the statistics are still readable.
                let entry = read["ColumnStatisticsList"]
                    .as_array()
                    .and_then(|entries| entries.first())
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: a refused delete must remove nothing, got {read}")
                    });
                assert_entry_matches(case, &row, entry);
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the call to be served, got {status} with {answered}"
                );
                assert!(
                    read["ColumnStatisticsList"]
                        .as_array()
                        .is_some_and(|entries| entries.is_empty()),
                    "case {case:?}: a served delete must remove the statistics, got {read}"
                );
                assert_eq!(
                    columns_in(&read, "Errors"),
                    vec![column.clone()],
                    "case {case:?}: the column must be reported in band afterwards, got {read}"
                );
                // ... and the partition itself is untouched.
                let partition = glue_as(
                    &router,
                    ACCOUNT_KEY,
                    "GetPartition",
                    &json!({
                        "DatabaseName": database,
                        "TableName": table,
                        "PartitionValues": [PARTITION]
                    }),
                )
                .await
                .1;
                assert_eq!(
                    partition["Partition"]["Values"],
                    json!([PARTITION]),
                    "case {case:?}: the partition itself must survive the delete, got {partition}"
                );
            }
        }
    }
}
