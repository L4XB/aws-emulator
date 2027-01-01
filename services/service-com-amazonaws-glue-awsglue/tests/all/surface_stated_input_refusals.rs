// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the two surfaces that judge the input they ADDRESS a record by in
//! their own validator: the column statistics of ONE PARTITION, and the metadata pairs of a
//! schema VERSION.
//!
//! The rule under test: where a Glue surface judges a member of its own request itself, the
//! refusal is the reading operation's own modelled `InvalidInputException` (HTTP 400) carrying
//! that surface's sentence in the `Message` member the model declares — never the cross-service
//! constraint validator's `ValidationException`, whose code no operation of this API models and
//! whose lowercase `message` no client of it reads. Two surfaces state such a refusal:
//!
//! 1. The statistics of one partition are addressed by the VALUES naming that partition, so a
//!    value list that names no partition is refused as the address it is not — `Partition
//!    values cannot be null or empty` for a list the request carried none of, and `Partition
//!    value cannot be null or empty. One or more partition values is null or empty.` for a list
//!    carrying values one of which is no value — before anything is resolved. A list that DOES
//!    name a partition reaches the lookup, whose miss names the address it could not resolve.
//! 2. A schema version's metadata pair is addressed by its key and its value, and the surface
//!    names each as a parameter of its own: a value outside the character set the member's type
//!    admits is `Parameter: <parameter> contains one or more characters that are not valid.`,
//!    and one outside that type's length is `Parameter: <parameter> contains too many or too
//!    few characters.`
//!
//! The suites are TABLES whose rows differ along what the rules generalise over: which
//! operation of the surface read the request, how the value list fails to name a partition
//! (absent, empty, one value empty, which position, how many), which member of the pair carried
//! the offending value, and how that value departs from its type (which unadmitted character,
//! and which end of the length). Every sentence is written out here as a literal rather than
//! read from the service, so these suites pin the WORDING instead of restating it, and every
//! call goes over the wire through the shared [`crate::wire`] harness.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::column_statistics_persistence::{entry_of, statistics_cases};
use crate::wire::{call, emulator, error_code, error_message, ok};

/// The error class every refusal of this rule travels in, as the awsJson envelope names it.
const INVALID_INPUT: &str = "InvalidInputException";

/// The class the lookup's own miss travels in, which is NOT an input refusal.
const NOT_FOUND: &str = "EntityNotFoundException";

/// The sentence the statistics surface refuses a request carrying no value LIST with.
const VALUES_NULL_OR_EMPTY: &str = "Partition values cannot be null or empty";

/// The sentence it refuses a list carrying values one of which is no value with.
const VALUE_NULL_OR_EMPTY: &str =
    "Partition value cannot be null or empty. One or more partition values is null or empty.";

/// The database and table the partition suites address.
const STATS_DATABASE: &str = "stated_input_db";
const STATS_TABLE: &str = "events";

/// The values the seeded partition is stored at: two keys, so a row can empty either position.
const HELD_VALUES: [&str; 2] = ["2026-01-01", "eu-west-1"];

/// The three operations that address one partition's statistics by its values
/// (`smithy_query(query="operation",operation="GetColumnStatisticsForPartition,UpdateColumnStatisticsForPartition,DeleteColumnStatisticsForPartition")`).
const STATISTICS_OPERATIONS: [&str; 3] = [
    "DeleteColumnStatisticsForPartition",
    "GetColumnStatisticsForPartition",
    "UpdateColumnStatisticsForPartition",
];

/// An emulator holding [`STATS_TABLE`] with one partition at [`HELD_VALUES`] carrying
/// statistics for one column, so every row below addresses a surface that has something to
/// answer for.
async fn emulator_holding_a_partition() -> MultiServiceRouter {
    let router = emulator();
    let row = statistics_cases().remove(0);
    ok(
        &router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": STATS_DATABASE } }),
    )
    .await;
    ok(
        &router,
        "CreateTable",
        &json!({
            "DatabaseName": STATS_DATABASE,
            "TableInput": {
                "Name": STATS_TABLE,
                "PartitionKeys": [
                    { "Name": "dt", "Type": "string" },
                    { "Name": "region", "Type": "string" }
                ],
                "StorageDescriptor": {
                    "Columns": [{ "Name": row.column, "Type": row.column_type }]
                }
            }
        }),
    )
    .await;
    ok(
        &router,
        "CreatePartition",
        &json!({
            "DatabaseName": STATS_DATABASE,
            "TableName": STATS_TABLE,
            "PartitionInput": { "Values": HELD_VALUES }
        }),
    )
    .await;
    ok(
        &router,
        "UpdateColumnStatisticsForPartition",
        &json!({
            "DatabaseName": STATS_DATABASE,
            "TableName": STATS_TABLE,
            "PartitionValues": HELD_VALUES,
            "ColumnStatisticsList": [entry_of(&row)]
        }),
    )
    .await;
    router
}

/// The request `operation` sends for the partition `values` names, or for no value list at all
/// when `values` is `None`.
fn statistics_request(operation: &str, values: Option<&Value>) -> Value {
    let row = statistics_cases().remove(0);
    let mut body = json!({
        "DatabaseName": STATS_DATABASE,
        "TableName": STATS_TABLE,
    });
    if let Some(values) = values {
        body["PartitionValues"] = values.clone();
    }
    match operation {
        "DeleteColumnStatisticsForPartition" => body["ColumnName"] = json!(row.column),
        "GetColumnStatisticsForPartition" => body["ColumnNames"] = json!([row.column]),
        _ => body["ColumnStatisticsList"] = json!([entry_of(&row)]),
    }
    body
}

/// RULE: a value list that names no partition is the statistics surface's own refusal — 400
/// `InvalidInputException` carrying its sentence for which half of the address was missing —
/// whichever of the three operations read it.
///
/// The rows differ along how the list fails to name a partition: the member left out, the list
/// carried with no values, and a list of values one or both of which carries no characters, at
/// each position of a two-key address.
#[tokio::test]
async fn a_value_list_that_names_no_partition_is_the_statistics_surfaces_own_refusal() {
    let router = emulator_holding_a_partition().await;

    // (case, the value list the request carried, the sentence the surface states)
    let rows: Vec<(&str, Option<Value>, &str)> = vec![
        ("no value list at all", None, VALUES_NULL_OR_EMPTY),
        (
            "a list carrying no values",
            Some(json!([])),
            VALUES_NULL_OR_EMPTY,
        ),
        (
            "the only value carrying no characters",
            Some(json!([""])),
            VALUE_NULL_OR_EMPTY,
        ),
        (
            "the first of two values carrying none",
            Some(json!(["", HELD_VALUES[1]])),
            VALUE_NULL_OR_EMPTY,
        ),
        (
            "the second of two values carrying none",
            Some(json!([HELD_VALUES[0], ""])),
            VALUE_NULL_OR_EMPTY,
        ),
        (
            "both values carrying none",
            Some(json!(["", ""])),
            VALUE_NULL_OR_EMPTY,
        ),
    ];

    for (case, values, expected) in &rows {
        for operation in STATISTICS_OPERATIONS {
            let case = format!("{case} on {operation}");
            let (status, body) = call(
                &router,
                operation,
                &statistics_request(operation, values.as_ref()),
            )
            .await;
            assert_eq!(
                (status, error_code(&body)),
                (400, INVALID_INPUT.to_string()),
                "case {case:?}: expected 400 {INVALID_INPUT}, got {status} with {body}"
            );
            assert_eq!(
                error_message(&body),
                *expected,
                "case {case:?}: expected the surface's own sentence, got {}",
                error_message(&body)
            );
        }
    }

    // Every refused call left the statistics where they were: the partition that DOES resolve
    // still answers for the column the write stored.
    let read = ok(
        &router,
        "GetColumnStatisticsForPartition",
        &statistics_request(
            "GetColumnStatisticsForPartition",
            Some(&json!(HELD_VALUES)),
        ),
    )
    .await;
    assert_eq!(
        read["ColumnStatisticsList"].as_array().map(Vec::len),
        Some(1),
        "after every refusal: the stored statistics must still be served, got {read}"
    );
}

/// RULE: a value list that DOES name a partition reaches the lookup, so the refusals above are
/// decisions at the ADDRESS rule and not a blanket refusal of a value list — and the lookup's
/// own miss names the address it could not resolve, as the bracketed list that names a
/// partition.
///
/// The rows differ along how many values the unheld address carries and how it differs from the
/// held one.
#[tokio::test]
async fn a_value_list_that_names_a_partition_reaches_the_lookup() {
    let router = emulator_holding_a_partition().await;

    // (case, the value list the request carried)
    let rows: Vec<(&str, Vec<&str>)> = vec![
        ("another date in the held region", vec!["2030-12-31", "eu-west-1"]),
        ("the held date in another region", vec!["2026-01-01", "us-east-1"]),
        ("one value where the table declares two", vec!["2026-01-01"]),
        (
            "three values where the table declares two",
            vec!["2026-01-01", "eu-west-1", "extra"],
        ),
    ];

    for (case, values) in &rows {
        for operation in STATISTICS_OPERATIONS {
            let case = format!("{case} on {operation}");
            let (status, body) = call(
                &router,
                operation,
                &statistics_request(operation, Some(&json!(values))),
            )
            .await;
            assert_eq!(
                (status, error_code(&body)),
                (400, NOT_FOUND.to_string()),
                "case {case:?}: a list naming a partition reaches the lookup, got {status} with \
                 {body}"
            );
            assert_eq!(
                error_message(&body),
                format!("Partition [{}] not found", values.join(", ")),
                "case {case:?}: the miss must name the address it could not resolve, got {}",
                error_message(&body)
            );
        }
    }

    // And the address the table DOES hold a partition for is served.
    let read = ok(
        &router,
        "GetColumnStatisticsForPartition",
        &statistics_request(
            "GetColumnStatisticsForPartition",
            Some(&json!(HELD_VALUES)),
        ),
    )
    .await;
    assert_eq!(
        read["ColumnStatisticsList"].as_array().map(Vec::len),
        Some(1),
        "case \"the held address\": the read must serve the stored statistics, got {read}"
    );
}

// ---------------------------------------------------------------------------
// the metadata pair of a schema version
// ---------------------------------------------------------------------------

/// The registry, schema set and definition the metadata suites address.
const REGISTRY: &str = "stated-input-registry";
const SCHEMA: &str = "stated-input-schema";
const AVRO: &str = r#"{"type":"record","name":"User","fields":[{"name":"id","type":"string"}]}"#;

/// The two operations that address ONE metadata pair by the wrapper carrying it.
const METADATA_PAIR_OPERATIONS: [&str; 2] =
    ["PutSchemaVersionMetadata", "RemoveSchemaVersionMetadata"];

/// The bounds the pair's two members declare: `MetadataKeyString` length 1..128 and
/// `MetadataValueString` length 1..256
/// (`smithy_query(query="shape",shape="MetadataKeyString,MetadataValueString")`).
const MAX_KEY_CHARS: usize = 128;
const MAX_VALUE_CHARS: usize = 256;
const MIN_PAIR_CHARS: usize = 1;

/// The sentence the surface refuses a pair member outside its type's CHARACTER SET with.
fn not_valid(parameter: &str) -> String {
    format!("Parameter: {parameter} contains one or more characters that are not valid.")
}

/// The sentence it refuses a pair member outside its type's LENGTH with.
fn length_outside_range(parameter: &str) -> String {
    format!("Parameter: {parameter} contains too many or too few characters.")
}

/// An emulator holding one version of [`SCHEMA`], and that version's `SchemaVersionId`.
async fn emulator_holding_a_version() -> (MultiServiceRouter, String) {
    let router = emulator();
    ok(&router, "CreateRegistry", &json!({ "RegistryName": REGISTRY })).await;
    let created = ok(
        &router,
        "CreateSchema",
        &json!({
            "RegistryId": { "RegistryName": REGISTRY },
            "SchemaName": SCHEMA,
            "DataFormat": "AVRO",
            "Compatibility": "NONE",
            "SchemaDefinition": AVRO,
        }),
    )
    .await;
    let version_id = created["SchemaVersionId"]
        .as_str()
        .unwrap_or_else(|| panic!("the create must report a version id, got {created}"))
        .to_string();
    (router, version_id)
}

/// RULE: a metadata pair member outside what the type it targets admits is the surface's own
/// refusal — 400 `InvalidInputException` naming that member as the parameter the surface spells
/// it, and saying which of its two checks the value was outside of.
///
/// The rows differ along which member carried the value, which character the member's set does
/// not admit (a space, and punctuation outside it), and which end of the member's length the
/// value was outside — each asserted against both operations that address a pair.
#[tokio::test]
async fn a_metadata_pair_member_outside_its_type_is_the_surfaces_own_refusal() {
    let (router, version_id) = emulator_holding_a_version().await;

    // (case, the key sent, the value sent, the sentence the surface states)
    let rows: Vec<(&str, String, String, String)> = vec![
        (
            "a key carrying a space",
            "stage key".to_string(),
            "orders".to_string(),
            not_valid("key"),
        ),
        (
            "a key carrying punctuation its set excludes",
            "owner#1".to_string(),
            "orders".to_string(),
            not_valid("key"),
        ),
        (
            "a value carrying a space",
            "owner".to_string(),
            "the orders team".to_string(),
            not_valid("value"),
        ),
        (
            "a value carrying punctuation its set excludes",
            "owner".to_string(),
            "orders!".to_string(),
            not_valid("value"),
        ),
        (
            "a key one character past its maximum",
            "k".repeat(MAX_KEY_CHARS + 1),
            "orders".to_string(),
            length_outside_range("key"),
        ),
        (
            "a key far past its maximum",
            "k".repeat(MAX_KEY_CHARS * 4),
            "orders".to_string(),
            length_outside_range("key"),
        ),
        (
            "a key carrying no characters at all",
            String::new(),
            "orders".to_string(),
            length_outside_range("key"),
        ),
        (
            "a value one character past its maximum",
            "owner".to_string(),
            "v".repeat(MAX_VALUE_CHARS + 1),
            length_outside_range("value"),
        ),
        (
            "a value carrying no characters at all",
            "owner".to_string(),
            String::new(),
            length_outside_range("value"),
        ),
    ];

    for (case, key, value, expected) in &rows {
        for operation in METADATA_PAIR_OPERATIONS {
            let case = format!("{case} on {operation}");
            let (status, body) = call(
                &router,
                operation,
                &json!({
                    "SchemaVersionId": version_id,
                    "MetadataKeyValue": { "MetadataKey": key, "MetadataValue": value },
                }),
            )
            .await;
            assert_eq!(
                (status, error_code(&body)),
                (400, INVALID_INPUT.to_string()),
                "case {case:?}: expected 400 {INVALID_INPUT}, got {status} with {body}"
            );
            assert_eq!(
                error_message(&body),
                *expected,
                "case {case:?}: expected the surface's own sentence, got {}",
                error_message(&body)
            );
        }
    }
}

/// RULE: a pair whose members are inside what their types admit is served, so the refusals above
/// are decisions at each member's own bounds and not a blanket refusal.
///
/// The rows are the published ends of both members' lengths and the punctuation their shared
/// character set admits, which is where a bound is proved rather than assumed.
#[tokio::test]
async fn a_metadata_pair_inside_what_its_types_admit_is_served() {
    let (router, version_id) = emulator_holding_a_version().await;

    // (case, the key sent, the value sent)
    let rows: Vec<(&str, String, String)> = vec![
        (
            "both members at their shortest",
            "k".repeat(MIN_PAIR_CHARS),
            "v".repeat(MIN_PAIR_CHARS),
        ),
        (
            "a key at its longest",
            "k".repeat(MAX_KEY_CHARS),
            "orders".to_string(),
        ),
        (
            "a value at its longest",
            "owner".to_string(),
            "v".repeat(MAX_VALUE_CHARS),
        ),
        (
            "the punctuation the set admits",
            "team.data_platform".to_string(),
            "a+b/c@d.e".to_string(),
        ),
    ];

    for (case, key, value) in &rows {
        let pair = json!({
            "SchemaVersionId": version_id,
            "MetadataKeyValue": { "MetadataKey": key, "MetadataValue": value },
        });
        ok(&router, "PutSchemaVersionMetadata", &pair).await;
        let (status, removed) = call(&router, "RemoveSchemaVersionMetadata", &pair).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the pair the put stored must be removable, got {status} with \
             {removed}"
        );
    }
}
