// SPDX-License-Identifier: CC0-1.0

//! How a streamed write answers a payload the addressed table's CURRENT Iceberg
//! schema does not admit: `PutRows` read against the columns the table declares.
//!
//! The rules under test:
//!
//! * a payload carrying a row that does not match the table's schema — one that
//!   holds no value for a column the schema marks required, or one whose value
//!   is of a type its column does not hold — is refused WHOLE under the error
//!   code the service answers that class with, at HTTP 400, stating the
//!   zero-based position of the first offending row in the payload; nothing of
//!   such a write reaches the table, so the channel is left exactly as it was;
//! * a row that carries a value for every required column, each of its column's
//!   own type, matches the schema and is accepted — a column the schema marks
//!   optional may be omitted or carry null;
//! * an Avro payload whose WRITER SCHEMA carries a field naming no column of the
//!   table is the invalid payload the model declares
//!   (`BadRequestException`), worded with the offending writer field and what
//!   the caller does about it ("each field of the writer schema must match a
//!   column of the table").
//!
//! The rows below span what the rules generalise over: both values of
//! `payloadFormat`, the required column's position among the table's columns and
//! among the payload's rows, the two ways a row holds no value for a column
//! (omitted and null), the column types a value is read as, and a table whose
//! columns no data object is written against.

use serde_json::{json, Value};

use crate::harness::{assert_served, served, Emulator, Reply};

const REGION: &str = "us-west-2";
const NAMESPACE: &str = "logistics";
const TABLE: &str = "shipments";

/// The error code this service answers a payload whose rows the table's schema
/// does not admit with.
const SCHEMA_VALIDATION: &str = "SchemaValidationException";

/// The code the model declares for a payload this operation will not read at
/// all — "the request is invalid or malformed".
const BAD_REQUEST: &str = "BadRequestException";

/// The columns of the table most cases write to: ONE required column of a
/// numeric type, then two optional ones of other types.
fn required_first() -> Value {
    json!([
        { "name": "part_no", "type": "long", "required": true },
        { "name": "label", "type": "string", "required": false },
        { "name": "mass_kg", "type": "double", "required": false },
    ])
}

/// A table whose REQUIRED column is neither the first one nor of the type the
/// table above requires: the rule is about required-ness, not about a position
/// or a type.
fn required_last() -> Value {
    json!([
        { "name": "label", "type": "string", "required": false },
        { "name": "dispatched", "type": "boolean", "required": true },
    ])
}

/// A table declaring a column no data object is written against (a `decimal`,
/// which is no leaf of a data file) beside a required one: the schema is still
/// what a row is matched against.
fn required_beside_a_non_leaf() -> Value {
    json!([
        { "name": "part_no", "type": "long", "required": true },
        { "name": "price", "type": "decimal(10, 2)", "required": false },
    ])
}

/// A table bucket, a namespace and one Iceberg table declaring `fields`, with
/// the table's ARN.
async fn create_table(emulator: &Emulator, bucket: &str, fields: Value) -> String {
    let case = "the table a case writes to";
    let bucket_arn = served(
        emulator
            .create_table_bucket(REGION, &json!({ "name": bucket }))
            .await,
        "CreateTableBucket",
        case,
    )
    .text("arn");
    assert_served(
        &emulator
            .create_namespace(REGION, &bucket_arn, &json!({ "namespace": [NAMESPACE] }))
            .await,
        "CreateNamespace",
        case,
    );
    assert_served(
        &emulator
            .create_table(
                REGION,
                &bucket_arn,
                NAMESPACE,
                &json!({
                    "name": TABLE,
                    "format": "ICEBERG",
                    "metadata": { "iceberg": { "schema": { "fields": fields } } },
                }),
            )
            .await,
        "CreateTable",
        case,
    );
    served(
        emulator
            .get_table(REGION, &bucket_arn, NAMESPACE, TABLE)
            .await,
        "GetTable",
        case,
    )
    .text("tableARN")
}

/// The query members that address the default channel of `table_arn`.
fn channel_query(table_arn: &str) -> Vec<(&'static str, String)> {
    vec![("tableArn", table_arn.to_string())]
}

/// Write `payload` to the default channel of `table_arn`.
async fn put_rows(emulator: &Emulator, table_arn: &str, format: &str, payload: Vec<u8>) -> Reply {
    emulator
        .put_rows(REGION, &channel_query(table_arn), format, payload)
        .await
}

/// `rows` as a newline-delimited JSON payload: "each row is one JSON object on
/// its own line".
fn json_payload(rows: &[Value]) -> Vec<u8> {
    let mut payload = String::new();
    for row in rows {
        payload.push_str(&row.to_string());
        payload.push('\n');
    }
    payload.into_bytes()
}

/// A single Apache Avro Object Container File whose writer schema declares
/// `fields` (each a name and the Avro type its values are written as) and which
/// carries `rows`, each a value per field in that order — written by the Avro
/// implementation itself, which is the form the model admits.
fn avro_payload(fields: &[(&str, Value)], rows: &[Vec<::apache_avro::types::Value>]) -> Vec<u8> {
    use ::apache_avro::types::Value as AvroValue;

    let declared: Vec<Value> = fields
        .iter()
        .map(|(name, kind)| json!({ "name": name, "type": kind }))
        .collect();
    let schema = ::apache_avro::Schema::parse_str(
        &json!({ "type": "record", "name": "row", "fields": declared }).to_string(),
    )
    .expect("the writer schema parses");
    let mut writer = ::apache_avro::Writer::new(&schema, Vec::new());
    for row in rows {
        let record: Vec<(String, AvroValue)> = fields
            .iter()
            .map(|(name, _)| (*name).to_string())
            .zip(row.iter().cloned())
            .collect();
        writer
            .append(AvroValue::Record(record))
            .expect("the writer takes a row of its own schema");
    }
    writer.into_inner().expect("the container file is written")
}

/// The sentence a row that does not match the table's schema is refused with.
fn row_does_not_match(index: u64, stated: &str) -> String {
    format!("Row at index {index} does not match the table schema: {stated}")
}

/// One payload a table's schema does not admit: what the case is, the table it
/// is written to, the format it states, its bytes, and the row the refusal
/// names — the row's zero-based position in THIS payload and what about it does
/// not match.
struct Refused<'a> {
    case: &'a str,
    table_arn: &'a str,
    format: &'a str,
    payload: Vec<u8>,
    index: u64,
    stated: &'a str,
}

/// RULE: a payload carrying a row the table's current schema does not admit is
/// refused whole, under the schema-validation code at HTTP 400, naming the
/// zero-based position of the first offending row in the payload — and the
/// channel is left as it was.
#[tokio::test]
async fn a_row_the_schema_does_not_admit_refuses_the_whole_payload_with_its_index() {
    use ::apache_avro::types::Value as AvroValue;

    let emulator = Emulator::new();
    let required_first_arn =
        create_table(&emulator, "schema-required-first", required_first()).await;
    let required_last_arn = create_table(&emulator, "schema-required-last", required_last()).await;
    let non_leaf_arn = create_table(
        &emulator,
        "schema-required-non-leaf",
        required_beside_a_non_leaf(),
    )
    .await;

    // The two ways a row fails to match, as the refusal states them.
    let missing = "a required column is missing or null";
    let mistyped = "a value does not match its column's type";

    let rows: Vec<Refused<'_>> = vec![
        Refused {
            case: "a JSON payload whose last row omits the required column",
            table_arn: &required_first_arn,
            format: "JSON",
            payload: json_payload(&[
                json!({ "part_no": 7, "label": "a", "mass_kg": 1.5 }),
                json!({ "part_no": 8, "label": "b", "mass_kg": 2.5 }),
                json!({ "label": "c", "mass_kg": 3.5 }),
            ]),
            index: 2,
            stated: missing,
        },
        Refused {
            case: "a JSON payload whose first row omits the required column",
            table_arn: &required_first_arn,
            format: "JSON",
            payload: json_payload(&[
                json!({ "label": "a" }),
                json!({ "part_no": 8, "label": "b" }),
            ]),
            index: 0,
            stated: missing,
        },
        Refused {
            case: "a JSON payload whose second row carries null for the required column",
            table_arn: &required_first_arn,
            format: "JSON",
            payload: json_payload(&[
                json!({ "part_no": 7 }),
                json!({ "part_no": null, "label": "b" }),
            ]),
            index: 1,
            stated: missing,
        },
        Refused {
            case: "a table whose required column is its last, of a boolean type",
            table_arn: &required_last_arn,
            format: "JSON",
            payload: json_payload(&[
                json!({ "label": "a", "dispatched": true }),
                json!({ "label": "b" }),
            ]),
            index: 1,
            stated: missing,
        },
        Refused {
            case: "a table declaring a column no data object is written against",
            table_arn: &non_leaf_arn,
            format: "JSON",
            payload: json_payload(&[json!({ "price": "10.00" })]),
            index: 0,
            stated: missing,
        },
        Refused {
            case: "a JSON payload whose middle row carries text in a long column",
            table_arn: &required_first_arn,
            format: "JSON",
            payload: json_payload(&[
                json!({ "part_no": 7 }),
                json!({ "part_no": "seven-thousand-two" }),
                json!({ "part_no": 9 }),
            ]),
            index: 1,
            stated: mistyped,
        },
        Refused {
            case: "a JSON payload whose second row carries a number in a string column",
            table_arn: &required_first_arn,
            format: "JSON",
            payload: json_payload(&[
                json!({ "part_no": 7, "label": "a" }),
                json!({ "part_no": 8, "label": 12 }),
            ]),
            index: 1,
            stated: mistyped,
        },
        Refused {
            case: "a JSON payload whose first row carries a boolean in a double column",
            table_arn: &required_first_arn,
            format: "JSON",
            payload: json_payload(&[json!({ "part_no": 7, "mass_kg": true })]),
            index: 0,
            stated: mistyped,
        },
        Refused {
            case: "an Avro payload whose writer schema omits the required column",
            table_arn: &required_first_arn,
            format: "AVRO",
            payload: avro_payload(
                &[("label", json!("string")), ("mass_kg", json!("double"))],
                &[vec![
                    AvroValue::String("a".to_string()),
                    AvroValue::Double(1.5),
                ]],
            ),
            index: 0,
            stated: missing,
        },
        Refused {
            case: "an Avro payload whose third row carries null for the required column",
            table_arn: &required_first_arn,
            format: "AVRO",
            payload: avro_payload(
                &[("part_no", json!(["null", "long"]))],
                &[
                    vec![AvroValue::Union(1, Box::new(AvroValue::Long(7)))],
                    vec![AvroValue::Union(1, Box::new(AvroValue::Long(8)))],
                    vec![AvroValue::Union(0, Box::new(AvroValue::Null))],
                ],
            ),
            index: 2,
            stated: missing,
        },
        Refused {
            case: "an Avro payload writing text to a long column",
            table_arn: &required_first_arn,
            format: "AVRO",
            payload: avro_payload(
                &[("part_no", json!("string"))],
                &[vec![AvroValue::String("seven".to_string())]],
            ),
            index: 0,
            stated: mistyped,
        },
    ];

    for row in rows {
        let Refused {
            case,
            table_arn,
            format,
            payload,
            index,
            stated,
        } = row;
        let refused = put_rows(&emulator, table_arn, format, payload).await;
        let expected = row_does_not_match(index, stated);
        assert_eq!(
            (refused.status, refused.error_code.as_deref()),
            (400, Some(SCHEMA_VALIDATION)),
            "case {case:?}: expected the schema-validation refusal, got {status} {code:?} {body}",
            status = refused.status,
            code = refused.error_code,
            body = refused.body
        );
        assert_eq!(
            refused.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {actual:?}",
            actual = refused.message()
        );
        // The whole payload is refused: no row of it reached the table, so the
        // channel a write would have opened does not exist.
        let read = emulator.get_channel(REGION, &channel_query(table_arn)).await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: a refused write leaves the channel alone, got {status} {body}",
            status = read.status,
            body = read.body
        );
    }
}

/// RULE: a row carrying a value for every required column, each of its column's
/// own type, matches the schema and is accepted — an optional column may be
/// omitted or carry null — and the rows it accepted are what the channel then
/// buffers.
#[tokio::test]
async fn a_row_that_matches_the_schema_is_accepted_and_buffered() {
    use ::apache_avro::types::Value as AvroValue;

    let emulator = Emulator::new();
    let table_arn = create_table(&emulator, "schema-accepted-rows", required_first()).await;

    // (case, the format, the payload, the rows it holds)
    let rows: Vec<(&str, &str, Vec<u8>, i64)> = vec![
        (
            "a JSON row carrying only the required column",
            "JSON",
            json_payload(&[json!({ "part_no": 7 })]),
            1,
        ),
        (
            "JSON rows carrying null for the optional columns",
            "JSON",
            json_payload(&[
                json!({ "part_no": 8, "label": null, "mass_kg": null }),
                json!({ "part_no": 9, "label": "b", "mass_kg": 2.5 }),
            ]),
            2,
        ),
        (
            "an Avro row of every column",
            "AVRO",
            avro_payload(
                &[
                    ("part_no", json!("long")),
                    ("label", json!("string")),
                    ("mass_kg", json!("double")),
                ],
                &[vec![
                    AvroValue::Long(10),
                    AvroValue::String("c".to_string()),
                    AvroValue::Double(3.5),
                ]],
            ),
            1,
        ),
    ];

    let mut written = 0i64;
    for (case, format, payload, count) in rows {
        let accepted = served(
            put_rows(&emulator, &table_arn, format, payload).await,
            "PutRows",
            case,
        );
        assert_eq!(
            accepted.body["acceptedRows"].as_i64(),
            Some(count),
            "case {case:?}: expected the payload's own row count, got {body}",
            body = accepted.body
        );
        written += count;

        // Read back through the channel the write opened: the rows it accepted
        // are the ones buffered for the table.
        let read = served(
            emulator.get_channel(REGION, &channel_query(&table_arn)).await,
            "GetChannel",
            case,
        );
        assert_eq!(
            read.body["approximateNumberOfBufferedRows"].as_i64(),
            Some(written),
            "case {case:?}: expected the {written} rows written so far to be buffered, got {body}",
            body = read.body
        );
    }

    // The same rule holds for a table declaring a column no data object is
    // written against: what a row is matched against is the SCHEMA.
    let non_leaf_arn = create_table(
        &emulator,
        "schema-accepted-non-leaf",
        required_beside_a_non_leaf(),
    )
    .await;
    let case = "a row of a table whose columns no data object is written against";
    let accepted = served(
        put_rows(
            &emulator,
            &non_leaf_arn,
            "JSON",
            json_payload(&[json!({ "part_no": 11, "price": "10.00" })]),
        )
        .await,
        "PutRows",
        case,
    );
    assert_eq!(
        accepted.body["acceptedRows"].as_i64(),
        Some(1),
        "case {case:?}: expected the row to be accepted, got {body}",
        body = accepted.body
    );
}

/// RULE: an Avro payload whose writer schema carries a field naming no column of
/// the table is refused as the invalid payload the model declares, worded with
/// that writer field and the remediation — "each field of the writer schema must
/// match a column of the table".
#[tokio::test]
async fn an_avro_writer_field_naming_no_column_is_refused_as_an_invalid_payload() {
    use ::apache_avro::types::Value as AvroValue;

    let emulator = Emulator::new();
    let table_arn = create_table(&emulator, "schema-writer-fields", required_first()).await;

    // (case, the field the writer schema carries beside the table's columns)
    let rows: Vec<(&str, &str)> = vec![
        ("a writer field the table has no column for", "priority"),
        ("a writer field whose name differs in case", "Part_no"),
    ];
    for (case, field) in rows {
        let refused = put_rows(
            &emulator,
            &table_arn,
            "AVRO",
            avro_payload(
                &[("part_no", json!("long")), (field, json!("long"))],
                &[vec![AvroValue::Long(7), AvroValue::Long(1)]],
            ),
        )
        .await;
        let expected = format!(
            "The request payload is invalid: The Avro writer schema does not match the table \
             schema. Writer field `{field}` does not have the name of any column in the table. \
             Remove the writer field, or rename it to the name of a column in the table, and \
             then retry the request."
        );
        assert_eq!(
            (refused.status, refused.error_code.as_deref()),
            (400, Some(BAD_REQUEST)),
            "case {case:?}: expected the invalid-payload refusal, got {status} {code:?} {body}",
            status = refused.status,
            code = refused.error_code,
            body = refused.body
        );
        assert_eq!(
            refused.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {actual:?}",
            actual = refused.message()
        );
        let read = emulator.get_channel(REGION, &channel_query(&table_arn)).await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: a refused write leaves the channel alone, got {status} {body}",
            status = read.status,
            body = read.body
        );
    }

    // A container whose writer schema is no RECORD declares no field at all, so
    // it is not this refusal: such a file carries no rows of a table, which is
    // what the malformed-payload class states.
    let case = "an Avro container whose writer schema is not a record";
    let schema = ::apache_avro::Schema::parse_str(&json!({ "type": "string" }).to_string())
        .expect("the writer schema parses");
    let mut writer = ::apache_avro::Writer::new(&schema, Vec::new());
    writer
        .append(AvroValue::String("a".to_string()))
        .expect("the writer takes a value of its own schema");
    let payload = writer.into_inner().expect("the container file is written");
    let refused = put_rows(&emulator, &table_arn, "AVRO", payload).await;
    assert_eq!(
        (refused.status, refused.error_code.as_deref()),
        (400, Some(BAD_REQUEST)),
        "case {case:?}: expected the invalid-payload refusal, got {status} {code:?} {body}",
        status = refused.status,
        code = refused.error_code,
        body = refused.body
    );
    assert_eq!(
        refused.message(),
        "The payload is not a single Apache Avro Object Container File (OCF) of rows.",
        "case {case:?}: expected the sentence this service states that class with, got {actual:?}",
        actual = refused.message()
    );
}
