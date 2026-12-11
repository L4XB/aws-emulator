// SPDX-License-Identifier: CC0-1.0

//! What `ResultSize` counts for a statement whose result is read in the CSV
//! form, driven end-to-end over the wire — every call below is a real `POST /`
//! with `X-Amz-Target: RedshiftData.<Operation>` dispatched through the router.
//!
//! The rule under test: `ResultSize` is "the size in bytes of the returned
//! results", so it is the size of the DOCUMENT the result was returned in, and
//! the form the submission asked for (`ResultFormat`) is what that document is.
//! A result read in the CSV form travels as one CSV document — a header record
//! of the column names, then one record per row, with the separators, the
//! quoting and the CRLF terminators that format carries — so the size reported
//! for it is exactly the bytes `GetStatementResultV2` serves for it. A result
//! read as JSON records travels one record per row instead, and is measured as
//! the characters of its values plus the fixed framing of each record, which the
//! column names are no part of.
//!
//! Each case below is checked against the bytes the reader really serves (the
//! invariant), and the first one against a document counted out by hand (the
//! form). The rows differ in how many columns a row carries, how many rows the
//! result has, how long the column NAMES are — they cost bytes in a CSV document
//! and nothing in a record — whether a value is NULL, whether a value's own text
//! carries the separator, a quote or a line break (which the format quotes), how
//! many bytes a multi-byte value takes, and whether the result returned any row
//! at all.

use serde_json::{json, Value};

use super::emulator::{id_of, list, number, Emulator};

/// What one record of a result read as JSON records costs beyond the characters
/// of its values: the framing the row is returned in.
const RECORD_FRAMING_BYTES: i64 = 10;

/// One row of the sizing table: the statements that prepare the relation, and
/// the statement whose result is sized.
struct SizeRow {
    label: &'static str,
    setup: &'static [&'static str],
    sql: &'static str,
}

/// The relation the stored-row cases read.
const PARCELS: &[&str] = &[
    "CREATE TABLE parcel (parcel_id INTEGER NOT NULL, destination VARCHAR(24) NOT NULL, \
     grams INTEGER, fragile BOOLEAN)",
    "INSERT INTO parcel VALUES (301, 'harbor depot', 1250, true), (302, 'north yard', NULL, \
     false), (303, 'east dock', 480, true)",
];

/// The table: one row per shape of result the rule generalises over.
const ROWS: &[SizeRow] = &[
    SizeRow {
        label: "two columns of one row",
        setup: &[],
        sql: "SELECT 1 AS a, 'x' AS b",
    },
    SizeRow {
        label: "four columns of three rows, one of them NULL",
        setup: PARCELS,
        sql: "SELECT parcel_id, destination, grams, fragile FROM parcel ORDER BY parcel_id",
    },
    SizeRow {
        label: "the same rows under one long column name",
        setup: PARCELS,
        sql: "SELECT parcel_id AS the_identifier_of_the_parcel FROM parcel ORDER BY parcel_id",
    },
    SizeRow {
        label: "a value whose own text carries the separator",
        setup: &[],
        sql: "SELECT 'a,b' AS t",
    },
    SizeRow {
        label: "a value whose own text carries a quote",
        setup: &[],
        sql: "SELECT 'a\"b' AS t",
    },
    SizeRow {
        label: "a value whose own text carries a line break",
        setup: &[],
        sql: "SELECT 'a' || char(10) || 'b' AS t",
    },
    SizeRow {
        label: "text counted in the bytes it takes, not the characters it spells",
        setup: &[],
        sql: "SELECT 'hé' AS t",
    },
    SizeRow {
        label: "one column of three rows",
        setup: &[],
        sql: "SELECT 1 AS n UNION ALL SELECT 22 UNION ALL SELECT 333",
    },
    SizeRow {
        label: "a result that returned no row, which is the header alone",
        setup: PARCELS,
        sql: "SELECT parcel_id FROM parcel WHERE parcel_id < 0",
    },
];

/// Submit `sql` in `format` on a fresh emulator, after `setup`, and answer the
/// emulator and the statement's `Id`.
async fn submitted(case: &SizeRow, format: &str) -> (Emulator, String) {
    let emulator = Emulator::new();
    for statement in case.setup {
        emulator.run(statement).await;
    }
    let described = emulator
        .execute_and_wait(&json!({
            "ClusterIdentifier": "my-cluster",
            "Database": "dev",
            "DbUser": "awsuser",
            "Sql": case.sql,
            "ResultFormat": format,
        }))
        .await;
    assert_eq!(
        described["Status"], "FINISHED",
        "case {}: expected a FINISHED statement, got {described}",
        case.label
    );
    (emulator, id_of(&described))
}

/// The whole CSV document a statement's result is served as: every page's text,
/// in order, which is the document the first page leads with the header of.
async fn served_document(emulator: &Emulator, case: &str, id: &str) -> String {
    let mut document = String::new();
    let mut token: Option<String> = None;
    loop {
        let mut request = json!({"Id": id});
        if let Some(next) = &token {
            request["NextToken"] = json!(next);
        }
        let fetched = emulator.ok("GetStatementResultV2", &request).await;
        for record in list(&fetched, "Records") {
            let text = record["CSVRecords"].as_str().unwrap_or_else(|| {
                panic!("case {case}: a CSV page must carry its text, got {record}")
            });
            document.push_str(text);
        }
        token = fetched["NextToken"].as_str().map(ToString::to_string);
        if token.is_none() {
            return document;
        }
    }
}

/// `ResultSize` for a CSV result is the bytes of the CSV document the reader
/// serves for it.
#[tokio::test]
async fn a_csv_results_size_is_the_bytes_of_the_document_it_is_served_as() {
    for case in ROWS {
        let (emulator, id) = submitted(case, "CSV").await;
        let described = emulator.ok("DescribeStatement", &json!({"Id": id})).await;
        let document = served_document(&emulator, case.label, &id).await;
        let served = i64::try_from(document.len()).unwrap_or(i64::MAX);
        assert_eq!(
            number(&described, "ResultSize"),
            served,
            "case {}: expected the {served} bytes of the served document {document:?}, got \
             {described}",
            case.label
        );
    }
}

/// The form of that document, counted out by hand: the header record of the
/// column names and one record per row, every record terminated by CRLF.
#[tokio::test]
async fn the_csv_document_is_a_header_and_one_record_per_row() {
    let case = SizeRow {
        label: "three rows of two columns",
        setup: &[
            "CREATE TABLE part (id INTEGER, label VARCHAR(8))",
            "INSERT INTO part VALUES (1, 'bolt'), (22, 'washer'), (333, 'nut')",
        ],
        sql: "SELECT id, label FROM part ORDER BY id",
    };
    let (emulator, id) = submitted(&case, "CSV").await;
    let described = emulator.ok("DescribeStatement", &json!({"Id": id})).await;

    // `id,label` (8 + 2) and the records `1,bolt` (6 + 2), `22,washer` (9 + 2)
    // and `333,nut` (7 + 2).
    let expected = 10 + 8 + 11 + 9;
    assert_eq!(
        number(&described, "ResultSize"),
        expected,
        "a four-record document of {expected} bytes must be reported as such, got {described}"
    );
    assert_eq!(
        served_document(&emulator, case.label, &id).await,
        "id,label\r\n1,bolt\r\n22,washer\r\n333,nut\r\n",
        "the reader must serve that very document"
    );
}

/// The same rows read as JSON records are measured as records instead: the text
/// of each row's values plus one framing per row, with the column names no part
/// of it.
#[tokio::test]
async fn a_json_results_size_is_the_records_it_was_returned_in() {
    for case in ROWS {
        let (emulator, id) = submitted(case, "JSON").await;
        let described = emulator.ok("DescribeStatement", &json!({"Id": id})).await;
        let fetched = emulator
            .ok("GetStatementResult", &json!({"Id": id}))
            .await;
        let expected: i64 = list(&fetched, "Records")
            .iter()
            .map(|record| {
                let values = record.as_array().cloned().unwrap_or_default();
                let text: i64 = values.iter().map(text_bytes).sum();
                text + RECORD_FRAMING_BYTES
            })
            .sum();
        assert_eq!(
            number(&described, "ResultSize"),
            expected,
            "case {}: expected the {expected} bytes of the {} record(s) served, got {described}",
            case.label,
            list(&fetched, "Records").len()
        );
    }
}

/// How many bytes one served value's text takes: the characters the warehouse
/// prints for it, as the member it arrived under spells them.
fn text_bytes(field: &Value) -> i64 {
    if field.get("isNull").is_some() {
        return 0;
    }
    for member in ["booleanValue", "longValue", "doubleValue"] {
        if let Some(value) = field.get(member) {
            return i64::try_from(value.to_string().len()).unwrap_or(0);
        }
    }
    let text = field
        .get("stringValue")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("a served value carries no text member: {field}"));
    i64::try_from(text.len()).unwrap_or(0)
}
