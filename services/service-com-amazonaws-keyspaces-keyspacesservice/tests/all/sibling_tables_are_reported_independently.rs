// SPDX-License-Identifier: CC0-1.0

//! A keyspace's tables are reported INDEPENDENTLY of one another.
//!
//! The rule under test: `GetTable` reports every table a `CreateTable` accepted and no
//! `DeleteTable` has removed — its own stored status (the `CREATING` the create leaves it
//! in, and the `ACTIVE` the clock settles it into), its own `cdcSpecification` and its own
//! `latestStreamArn` — whatever else the keyspace holds beside it. "Within a keyspace,
//! table names must be unique", so differently named tables coexist and a read of one
//! neither hides nor is hidden by a read of another.
//!
//! The rows span what the rule generalises over — how MANY sibling tables the keyspace
//! holds (one, two, five), which `ViewType` each table's stream publishes (the model's own
//! `ops::types::VIEW_TYPE_VALUES` catalog, cycled), whether a sibling was created with no
//! `cdcSpecification` at all, and the FORM of the table names (short, maximal-length,
//! mixed case) — and every table of every row is read back, starting with the FIRST one
//! created, which is the one a later sibling could evict.
//!
//! The report is backed by state and not fabricated: a name the keyspace never held is
//! still refused with the modelled `ResourceNotFoundException` while its siblings are
//! reported, and a table whose deletion has completed stops being reported while its
//! siblings stay.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_keyspaces_keyspacesservice::ops::types::{
    TABLE_STATUS_VALUES, VIEW_TYPE_VALUES,
};
use service_com_amazonaws_keyspaces_keyspacesservice::scaffolded;
use service_com_amazonaws_keyspaces_keyspacesservice::state as keyspaces;

use super::cdc_streams::{reported_cdc, Cdc};
use super::keyspace_table_lifecycle::{
    assert_failure, assert_ok, error_code, minimal_schema, table_arn, REGION,
};

/// How long a poll waits for the statuses the clock owes before giving up: generously more
/// than the spans this service stores, because only the CONDITION is under test, never how
/// fast the host reaches it.
fn settle_deadline() -> Instant {
    Instant::now() + Duration::from_secs(60)
}

/// How long a poll waits between looks. Short enough to keep the suite quick, and nothing
/// in the suite asserts on it.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One keyspace under test: the tables it is given, each as `(name, Some(viewType))` for a
/// table created with CDC enabled and `(name, None)` for one created with no
/// `cdcSpecification` at all.
struct Row {
    case: &'static str,
    keyspace: &'static str,
    tables: Vec<(String, Option<&'static str>)>,
}

/// The rows: one CDC table, two (the shape the recorded multi-table flow creates), five,
/// and a keyspace mixing CDC and non-CDC tables. The view types cycle through the model's
/// own catalog, so a table's stream is not always the same one.
fn rows() -> Vec<Row> {
    let cdc_table = |keyspace: &str, index: usize| -> (String, Option<&'static str>) {
        (
            format!("{keyspace}_t{index}"),
            Some(VIEW_TYPE_VALUES[index % VIEW_TYPE_VALUES.len()]),
        )
    };
    let numbered = |keyspace: &'static str, count: usize| -> Row {
        Row {
            case: keyspace,
            keyspace,
            tables: (0..count).map(|index| cdc_table(keyspace, index)).collect(),
        }
    };
    vec![
        numbered("siblings_one", 1),
        numbered("siblings_two", 2),
        numbered("siblings_five", 5),
        Row {
            case: "siblings_mixed",
            keyspace: "siblings_mixed",
            tables: vec![
                // The FIRST table of this keyspace has CDC enabled; the ones after it
                // differ in form as well as in kind, so neither the name's shape nor the
                // absence of a `cdcSpecification` decides what is reported.
                ("a".to_string(), Some("NEW_IMAGE")),
                ("MixedCase_Table".to_string(), None),
                // The maximal `tableName` the model admits (`len 1..48`).
                (format!("t{}", "x".repeat(47 - "t".len())), Some("KEYS_ONLY")),
            ],
        },
    ]
}

/// Create one table, with the `cdcSpecification` the row asks for (and none at all when it
/// asks for none), and answer the ARN the create reports.
async fn create_table(
    emulator: &Cdc,
    case: &str,
    keyspace: &str,
    table: &str,
    view_type: Option<&str>,
) -> String {
    let mut request = json!({
        "keyspaceName": keyspace,
        "tableName": table,
        "schemaDefinition": minimal_schema("pk"),
        "capacitySpecification": {"throughputMode": "PAY_PER_REQUEST"},
    });
    if let Some(view_type) = view_type {
        request["cdcSpecification"] = json!({"status": "ENABLED", "viewType": view_type});
    }
    let created = assert_ok(case, emulator.keyspaces("CreateTable", request).await);
    assert_eq!(
        created["resourceArn"],
        json!(table_arn(keyspace, table)),
        "case {case:?}: the create of {table:?} must answer the table's own ARN, got {created}"
    );
    created["resourceArn"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// `GetTable` for one table, asserting it is SERVED and reports a modelled `TableStatus`.
async fn reported_table(emulator: &Cdc, case: &str, keyspace: &str, table: &str) -> Value {
    let (status, body) = emulator
        .keyspaces(
            "GetTable",
            json!({"keyspaceName": keyspace, "tableName": table}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetTable must report table {table:?}, which CreateTable accepted and \
         nothing deleted, got {status} {body}"
    );
    let reported = body["status"].as_str().unwrap_or_default().to_string();
    assert!(
        TABLE_STATUS_VALUES.contains(&reported.as_str()),
        "case {case:?}: table {table:?} must report a modelled TableStatus, got {reported:?} \
         in {body}"
    );
    body
}

/// Poll `GetTable` until the clock has settled the table into `ACTIVE` — with its CDC
/// stream `ENABLED` when the table was created with one — and answer that report.
async fn settled_table(
    emulator: &Cdc,
    case: &str,
    keyspace: &str,
    table: &str,
    cdc: bool,
) -> Value {
    let deadline = settle_deadline();
    loop {
        let body = reported_table(emulator, case, keyspace, table).await;
        let active = body["status"] == json!(keyspaces::TABLE_STATUS_ACTIVE);
        let stream_enabled = !cdc
            || reported_cdc(&body).0.as_deref() == Some(keyspaces::CDC_STATUS_ENABLED);
        if active && stream_enabled {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: table {table:?} must settle ACTIVE (with its CDC stream ENABLED \
             when it has one), last saw {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: every table of a keyspace is reported with its own status, CDC specification and
/// stream, however many siblings the keyspace holds.
#[tokio::test]
async fn every_table_of_a_keyspace_is_reported_whatever_its_siblings() {
    let emulator = Cdc::start();
    let rows = rows();

    // Every keyspace and every table first, so each row's tables are CREATING at the same
    // time and a later create has every chance to disturb an earlier table's entry.
    for row in &rows {
        emulator.create_keyspace(row.keyspace).await;
        for (table, view_type) in &row.tables {
            create_table(&emulator, row.case, row.keyspace, table, *view_type).await;
            // A table a create has just accepted is reported at once, in whatever status
            // it holds: the create is asynchronous, so the caller's wait-until-ACTIVE loop
            // has to have a status to look at from its very first call.
            reported_table(&emulator, row.case, row.keyspace, table).await;
        }
    }

    let mut stream_arns: BTreeSet<String> = BTreeSet::new();
    for row in &rows {
        let case = row.case;
        for (table, view_type) in &row.tables {
            let reported = settled_table(&emulator, case, row.keyspace, table, view_type.is_some())
                .await;
            assert_eq!(
                (
                    reported["keyspaceName"].as_str(),
                    reported["tableName"].as_str(),
                    reported["resourceArn"].as_str()
                ),
                (
                    Some(row.keyspace),
                    Some(table.as_str()),
                    Some(table_arn(row.keyspace, table).as_str())
                ),
                "case {case:?}: GetTable must report the table it was asked for, got {reported}"
            );

            let (cdc_status, cdc_view, stream_arn) = reported_cdc(&reported);
            match view_type {
                Some(expected) => {
                    assert_eq!(
                        (cdc_status.as_deref(), cdc_view.as_deref()),
                        (Some(keyspaces::CDC_STATUS_ENABLED), Some(*expected)),
                        "case {case:?}: table {table:?} must report the CDC stream its create \
                         asked for, got {reported}"
                    );
                    let stream_arn = stream_arn.unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: table {table:?} with CDC enabled must report a \
                             latestStreamArn, got {reported}"
                        )
                    });
                    assert!(
                        stream_arn.starts_with(&format!("arn:aws:cassandra:{REGION}:"))
                            && stream_arn.contains(&format!(
                                "/keyspace/{}/table/{table}/stream/",
                                row.keyspace
                            )),
                        "case {case:?}: the stream ARN must name the table it follows, got \
                         {stream_arn}"
                    );
                    assert!(
                        stream_arns.insert(stream_arn.clone()),
                        "case {case:?}: table {table:?} must have a stream of its own, but \
                         {stream_arn} was already reported for another table"
                    );
                    // The data plane answers for that very stream, and for it alone.
                    assert_eq!(
                        emulator.listed_stream_arns(case, row.keyspace, table).await,
                        vec![stream_arn],
                        "case {case:?}: ListStreams must report the stream of {table:?}"
                    );
                }
                None => assert_eq!(
                    (cdc_status, cdc_view, stream_arn),
                    (None, None, None),
                    "case {case:?}: table {table:?} was created with no cdcSpecification, so it \
                     has no CDC settings to report, got {reported}"
                ),
            }
        }
    }
}

/// RULE, the other way round: what is reported is what the store HOLDS — a table the
/// keyspace never held is not found, and one whose deletion has completed stops being
/// found, while every sibling goes on being reported.
#[tokio::test]
async fn a_table_the_keyspace_does_not_hold_is_not_found_beside_the_ones_it_does() {
    let emulator = Cdc::start();
    let keyspace = "siblings_absent";
    emulator.create_keyspace(keyspace).await;
    for (table, view_type) in [("kept_first", "NEW_IMAGE"), ("dropped_second", "KEYS_ONLY")] {
        create_table(&emulator, keyspace, keyspace, table, Some(view_type)).await;
    }
    for table in ["kept_first", "dropped_second"] {
        settled_table(&emulator, keyspace, keyspace, table, true).await;
    }

    // A name no create ever took in this keyspace. The status is this protocol's own
    // client-error status, as `client_error_status.rs` pins for every modelled client
    // exception of this service; the TYPE in the body is what names the fault.
    assert_failure(
        "never_created",
        emulator
            .keyspaces(
                "GetTable",
                json!({"keyspaceName": keyspace, "tableName": "never_created"}),
            )
            .await,
        scaffolded::CLIENT_ERROR_STATUS,
        "ResourceNotFoundException",
    );

    // A table whose deletion has completed: gone, while its sibling is reported
    // unchanged — the same report, by the same rule, either side of the delete.
    assert_ok(
        "delete_sibling",
        emulator
            .keyspaces(
                "DeleteTable",
                json!({"keyspaceName": keyspace, "tableName": "dropped_second"}),
            )
            .await,
    );
    let deadline = settle_deadline();
    loop {
        let (status, body) = emulator
            .keyspaces(
                "GetTable",
                json!({"keyspaceName": keyspace, "tableName": "dropped_second"}),
            )
            .await;
        if status == scaffolded::CLIENT_ERROR_STATUS
            && error_code(&body) == "ResourceNotFoundException"
        {
            break;
        }
        assert_eq!(
            body["status"],
            json!(keyspaces::TABLE_STATUS_DELETING),
            "case \"delete_sibling\": a table on its way out reports DELETING until it is \
             gone, got {status} {body}"
        );
        assert!(
            Instant::now() < deadline,
            "case \"delete_sibling\": the deleted table must stop being reported, last saw \
             {status} {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    let kept = reported_table(&emulator, "delete_sibling", keyspace, "kept_first").await;
    assert_eq!(
        (
            kept["status"].as_str(),
            reported_cdc(&kept).0.as_deref(),
            kept["resourceArn"].as_str()
        ),
        (
            Some(keyspaces::TABLE_STATUS_ACTIVE),
            Some(keyspaces::CDC_STATUS_ENABLED),
            Some(table_arn(keyspace, "kept_first").as_str())
        ),
        "case \"delete_sibling\": deleting one table must leave its sibling reported as it \
         was, got {kept}"
    );
}
