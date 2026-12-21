// SPDX-License-Identifier: CC0-1.0

//! THE RULE UNDER TEST: a dataset reports the `FormatOptions` that APPLY to it — the branch
//! for the format its data is in, carrying the members the write spelled out plus the ones
//! the service settles for that format — rather than only the members a write happened to
//! carry. `FormatOptions` is "a set of options that define the structure of either
//! comma-separated value (CSV), Excel, or JSON input" with a `Csv`, an `Excel` and a `Json`
//! branch (`smithy_query(query="shape", shape="FormatOptions")`), and `JsonOptions$MultiLine`
//! is a boolean with `@default false` (`smithy_query(query="shape", shape="JsonOptions")`),
//! so a JSON dataset reports that member at its default rather than eliding it, and a CSV
//! dataset reports the delimiter and header-row reading its data is split on. A format
//! `FormatOptions` holds no branch for (`PARQUET`, `ORC` — `smithy_query(query="shape",
//! shape="InputFormat")`) has no options to report, and neither has a dataset whose record
//! states no format at all.
//!
//! `DescribeDataset` and `ListDatasets` read one and the same record, so both report it, and
//! `UpdateDataset` — the PUT that replaces the whole definition — re-settles it, which is
//! what lets a client round-trip a read into an update without dropping the dataset's
//! parsing options.
//!
//! The table spans what the rule generalises over: every value of the modelled `InputFormat`
//! enum, a dataset that declares no `Format` at all (where the format follows from the S3
//! object's name), options carried in full, in part and not at all, and the `Input`
//! definitions that name no object.

use serde_json::{json, Value};

use crate::databrew_harness::{label, s3_input, Emulator, Reply};

/// The delimiter a comma-separated dataset is read with when its options name none: CSV is
/// comma-separated by name (model: `CsvOptions$Delimiter` — "a single character that
/// specifies the delimiter being used in the CSV file").
const SETTLED_DELIMITER: &str = ",";

/// Whether the first record is the header when the options say nothing (model:
/// `CsvOptions$HeaderRow` — "a variable that specifies whether the first row in the file is
/// parsed as the header. If this value is false, column names are auto-generated").
const SETTLED_HEADER_ROW: bool = true;

/// One row: the dataset definition a write carries, and the `FormatOptions` every read of
/// that dataset must then report (`Value::Null` for none at all).
struct FormatCase {
    case: &'static str,
    /// The `Format` member the write carries, if any.
    format: Option<&'static str>,
    /// The `Input` the write carries.
    input: Value,
    /// The `FormatOptions` the write carries, if any.
    carried: Option<Value>,
    /// What a read of the stored dataset reports.
    expected: Value,
}

/// Every row of the table. `Format` spans every value of the modelled `InputFormat` enum
/// (`smithy_query(query="shape", shape="InputFormat")`: CSV, JSON, PARQUET, EXCEL, ORC) plus
/// the dataset that declares none, crossed with options carried in full, in part and not at
/// all.
fn format_cases() -> Vec<FormatCase> {
    vec![
        FormatCase {
            // The recorded instance: a JSON dataset whose write carried no options at all
            // still reports the branch's defaulted member.
            case: "json, no options carried",
            format: Some("JSON"),
            input: s3_input("in/events.json"),
            carried: None,
            expected: json!({"Json": {"MultiLine": false}}),
        },
        FormatCase {
            case: "json, multi-line carried",
            format: Some("JSON"),
            input: s3_input("in/events.json"),
            carried: Some(json!({"Json": {"MultiLine": true}})),
            expected: json!({"Json": {"MultiLine": true}}),
        },
        FormatCase {
            case: "no format declared, a json object",
            format: None,
            input: s3_input("in/events.json"),
            carried: None,
            expected: json!({"Json": {"MultiLine": false}}),
        },
        FormatCase {
            case: "csv, no options carried",
            format: Some("CSV"),
            input: s3_input("in/rows.csv"),
            carried: None,
            expected: json!({"Csv": {"Delimiter": SETTLED_DELIMITER, "HeaderRow": SETTLED_HEADER_ROW}}),
        },
        FormatCase {
            case: "csv, only the delimiter carried",
            format: Some("CSV"),
            input: s3_input("in/rows.csv"),
            carried: Some(json!({"Csv": {"Delimiter": "|"}})),
            expected: json!({"Csv": {"Delimiter": "|", "HeaderRow": SETTLED_HEADER_ROW}}),
        },
        FormatCase {
            case: "csv, only the header row carried",
            format: Some("CSV"),
            input: s3_input("in/rows.csv"),
            carried: Some(json!({"Csv": {"HeaderRow": false}})),
            expected: json!({"Csv": {"Delimiter": SETTLED_DELIMITER, "HeaderRow": false}}),
        },
        FormatCase {
            case: "no format declared, a csv object",
            format: None,
            input: s3_input("in/rows.csv"),
            carried: None,
            expected: json!({"Csv": {"Delimiter": SETTLED_DELIMITER, "HeaderRow": SETTLED_HEADER_ROW}}),
        },
        FormatCase {
            // Excel options are the write's own: the service settles no member of them.
            case: "excel, one named sheet",
            format: Some("EXCEL"),
            input: s3_input("in/book.xlsx"),
            carried: Some(json!({"Excel": {"SheetNames": ["Q1"], "HeaderRow": true}})),
            expected: json!({"Excel": {"SheetNames": ["Q1"], "HeaderRow": true}}),
        },
        FormatCase {
            case: "parquet, no options carried",
            format: Some("PARQUET"),
            input: s3_input("in/part-0.parquet"),
            carried: None,
            expected: Value::Null,
        },
        FormatCase {
            case: "orc, no options carried",
            format: Some("ORC"),
            input: s3_input("in/part-0.orc"),
            carried: None,
            expected: Value::Null,
        },
        FormatCase {
            case: "no format declared, an object of no stated format",
            format: None,
            input: s3_input("in/rows.dat"),
            carried: None,
            expected: Value::Null,
        },
        FormatCase {
            // A catalog-backed dataset names no object, so nothing states a format for it.
            case: "a data catalog input, no format declared",
            format: None,
            input: json!({
                "DataCatalogInputDefinition": {"DatabaseName": "sales", "TableName": "orders"},
            }),
            carried: None,
            expected: Value::Null,
        },
        FormatCase {
            // A database-backed dataset that DOES declare its format still reports the
            // options that format is read with.
            case: "a database input declaring csv",
            format: Some("CSV"),
            input: json!({
                "DatabaseInputDefinition": {
                    "GlueConnectionName": "conn",
                    "DatabaseTableName": "orders",
                },
            }),
            carried: None,
            expected: json!({"Csv": {"Delimiter": SETTLED_DELIMITER, "HeaderRow": SETTLED_HEADER_ROW}}),
        },
    ]
}

/// The request body a row writes.
fn definition(case: &FormatCase, name: Option<&str>) -> Value {
    let mut body = json!({"Input": case.input.clone()});
    if let Some(name) = name {
        body["Name"] = json!(name);
    }
    if let Some(format) = case.format {
        body["Format"] = json!(format);
    }
    if let Some(carried) = &case.carried {
        body["FormatOptions"] = carried.clone();
    }
    body
}

/// The `Dataset` entry `ListDatasets` reports for `name`, or `Value::Null`.
async fn listed(emulator: &Emulator, name: &str) -> Value {
    let listed = emulator.call("GET", "/datasets", None).await;
    listed.body["Datasets"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|entry| entry["Name"] == json!(name))
        .unwrap_or(Value::Null)
}

/// `DescribeDataset` on `name`.
async fn describe(emulator: &Emulator, name: &str) -> Reply {
    emulator
        .call("GET", &format!("/datasets/{}", label(name)), None)
        .await
}

/// A created dataset reports the options its format is read with, through
/// `DescribeDataset` and through the `Dataset` projection `ListDatasets` reports.
#[tokio::test]
async fn a_created_dataset_reports_the_options_its_format_is_read_with() {
    let emulator = Emulator::new();

    for case in format_cases() {
        let name = format!("ds-{}", case.case.replace([',', ' '], "-"));
        let created = emulator
            .call("POST", "/datasets", Some(definition(&case, Some(&name))))
            .await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected CreateDataset to answer 200, got {} {:?}",
            case.case, created.status, created.body
        );

        let described = describe(&emulator, &name).await;
        assert_eq!(
            described.member("FormatOptions"),
            case.expected,
            "case {:?}: expected DescribeDataset to report FormatOptions {:?}, got {:?}",
            case.case,
            case.expected,
            described.member("FormatOptions")
        );

        let entry = listed(&emulator, &name).await;
        let reported = entry
            .get("FormatOptions")
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            reported, case.expected,
            "case {:?}: expected the listed FormatOptions {:?}, got {reported:?}",
            case.case, case.expected
        );
    }
}

/// `UpdateDataset` re-settles the options for the definition it carries, and a read of the
/// updated dataset reports them — so a client can read a dataset and put the definition it
/// read back without dropping its parsing options.
#[tokio::test]
async fn an_updated_dataset_reports_the_options_its_new_format_is_read_with() {
    let emulator = Emulator::new();

    let name = "re-settled ds";
    let created = emulator
        .call(
            "POST",
            "/datasets",
            Some(json!({
                "Name": name,
                "Input": s3_input("in/rows.csv"),
                "Format": "CSV",
                "FormatOptions": {"Csv": {"Delimiter": ";", "HeaderRow": false}},
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the dataset every update below addresses must be created, got {} {:?}",
        created.status, created.body
    );

    for case in format_cases() {
        let updated = emulator
            .call(
                "PUT",
                &format!("/datasets/{}", label(name)),
                Some(definition(&case, None)),
            )
            .await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: expected UpdateDataset to answer 200, got {} {:?}",
            case.case, updated.status, updated.body
        );

        let described = describe(&emulator, name).await;
        assert_eq!(
            described.member("FormatOptions"),
            case.expected,
            "case {:?}: expected the updated dataset to report FormatOptions {:?}, got {:?}",
            case.case,
            case.expected,
            described.member("FormatOptions")
        );
    }

    // The definition a read reports is one an update accepts unchanged, and putting it back
    // changes nothing a later read sees.
    let before = describe(&emulator, name).await;
    let round_trip = emulator
        .call(
            "PUT",
            &format!("/datasets/{}", label(name)),
            Some(json!({
                "Input": before.member("Input"),
                "Format": before.member("Format"),
                "FormatOptions": before.member("FormatOptions"),
            })),
        )
        .await;
    assert_eq!(
        round_trip.status, 200,
        "case \"the read definition put back\": expected 200, got {} {:?}",
        round_trip.status, round_trip.body
    );
    let after = describe(&emulator, name).await;
    for member in ["Format", "FormatOptions", "Input"] {
        assert_eq!(
            after.member(member),
            before.member(member),
            "case \"the read definition put back\": {member} must survive the round trip, was \
             {:?}, got {:?}",
            before.member(member),
            after.member(member)
        );
    }
}
