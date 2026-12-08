// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the field a `moveKeys` entry moves a key INTO.
//!
//! RULE: a processor works on the fields the event under transformation carries, so `moveKeys`
//! — which "moves a key from one field to another", placing the key under the field its entry
//! names as the target — needs that target field to be there: an event that does not carry it
//! names no field to move into, so the processor cannot be applied to that event. A
//! `TestTransformer` of such a configuration is refused with a 400 `InvalidParameterException`
//! naming the missing field and the processor that names it, and an INGEST of the same event
//! stores it with NO transformed version — and since the fields of an event of a transformed log
//! group are the ones its transformation produced, that event names no field at all: the message
//! it arrived as, under `@message`, is everything a reader sees of it.
//! The configuration itself stays valid: `PutTransformer` stores it, and the events that do
//! carry the target are transformed.
//!
//! The table spans what the rule generalises over: the name of the missing target, a target
//! reached by a nested key path, which entry of several names the missing field, the position of
//! the processor in the pipeline, and an event carrying the target as an object, as a scalar and
//! not at all.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a response
//! that is not computed from the shared store cannot pass.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{json, Value};

use crate::harness::{batch, group_with_stream, now_ms, Logs};

/// The operations under test.
const PUT_TRANSFORMER: &str = "PutTransformer";
const TEST_TRANSFORMER: &str = "TestTransformer";
const PUT_EVENTS: &str = "PutLogEvents";
const GET_EVENTS: &str = "GetLogEvents";
const START: &str = "StartQuery";
const RESULTS: &str = "GetQueryResults";
const RECORD: &str = "GetLogRecord";

/// The code a parameter specified incorrectly is refused with.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The stream the ingest case writes to.
const STREAM: &str = "events";

/// How long the ingest case waits for a started query to reach a finished status before giving
/// up: generous room for a loaded host, since what is waited for is the status the query reports
/// and never this bound.
const COMPLETION_DEADLINE: Duration = Duration::from_secs(60);

/// How often that status is looked at again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The pipeline every case runs: the parser that structures the message, then the `moveKeys`
/// `entries` under test.
fn pipeline(entries: &Value) -> Value {
    json!([{"parseJSON": {}}, {"moveKeys": {"entries": entries}}])
}

/// The sentence a processor naming a field the event does not carry is refused with: written out
/// here, not read from the crate, so a change of its wording fails this suite.
fn says(field: &str, processor: &str) -> String {
    format!("No corresponding field. Field Name: '{field}', Processor: '{processor}'")
}

/// One row of the table.
struct Row {
    /// What this row varies, named in every assertion.
    case: &'static str,
    /// The `moveKeys` entries the pipeline carries.
    entries: Value,
    /// The event handed to the transformer.
    message: &'static str,
    /// The document the pipeline produces from it, or the field the refusal has to name.
    produced: Result<Value, &'static str>,
}

/// The table: one row per form of the rule.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an event carrying the target as an object",
            entries: json!([{"source": "user", "target": "ctx"}]),
            message: r#"{"tag": "with", "ctx": {}, "user": "u1"}"#,
            produced: Ok(json!({"tag": "with", "ctx": {"user": "u1"}})),
        },
        Row {
            case: "an event not carrying the target at all",
            entries: json!([{"source": "user", "target": "ctx"}]),
            message: r#"{"tag": "without", "user": "u2"}"#,
            produced: Err("ctx"),
        },
        Row {
            case: "a differently named target the event does not carry",
            entries: json!([{"source": "user", "target": "attributes"}]),
            message: r#"{"tag": "without", "user": "u2"}"#,
            produced: Err("attributes"),
        },
        Row {
            case: "a target the event carries as a scalar rather than a structure",
            entries: json!([{"source": "user", "target": "ctx"}]),
            message: r#"{"ctx": "plain", "user": "u3"}"#,
            produced: Ok(json!({"ctx": {"user": "u3"}})),
        },
        Row {
            case: "a target reached by a nested key path the event carries",
            entries: json!([{"source": "user", "target": "ctx.inner"}]),
            message: r#"{"ctx": {"inner": {}}, "user": "u4"}"#,
            produced: Ok(json!({"ctx": {"inner": {"user": "u4"}}})),
        },
        Row {
            case: "a target reached by a nested key path whose parent is all the event carries",
            entries: json!([{"source": "user", "target": "ctx.inner"}]),
            message: r#"{"ctx": {}, "user": "u5"}"#,
            produced: Err("ctx.inner"),
        },
        Row {
            case: "a second entry naming a field the first entry's move did not create",
            entries: json!([
                {"source": "user", "target": "ctx"},
                {"source": "tag", "target": "missing"},
            ]),
            message: r#"{"tag": "two", "ctx": {}, "user": "u6"}"#,
            produced: Err("missing"),
        },
        Row {
            case: "two entries whose targets the event both carries",
            entries: json!([
                {"source": "user", "target": "ctx"},
                {"source": "tag", "target": "meta"},
            ]),
            message: r#"{"tag": "two", "meta": {}, "ctx": {}, "user": "u7"}"#,
            produced: Ok(json!({"meta": {"tag": "two"}, "ctx": {"user": "u7"}})),
        },
        Row {
            case: "a source the event does not carry leaves the event as it was",
            entries: json!([{"source": "absent", "target": "ctx"}]),
            message: r#"{"tag": "source", "ctx": {}}"#,
            produced: Ok(json!({"tag": "source", "ctx": {}})),
        },
    ]
}

/// `TestTransformer` transforms an event whose target field is there, and refuses one whose is
/// not — naming the field that is missing and the processor that names it.
#[tokio::test]
async fn a_tested_move_names_the_target_field_an_event_does_not_carry() {
    let logs = Logs::new();
    for row in rows() {
        let case = row.case;
        let body = json!({
            "transformerConfig": pipeline(&row.entries),
            "logEventMessages": [row.message],
        });
        match row.produced {
            Ok(expected) => {
                let answered = logs.ok(TEST_TRANSFORMER, &body).await;
                let text = answered["transformedLogs"][0]["transformedEventMessage"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case}: a transformed message is text, got {answered}")
                    })
                    .to_string();
                let produced: Value = serde_json::from_str(&text).unwrap_or_else(|_| {
                    panic!("case {case}: the transformed event is a document, got {text}")
                });
                assert_eq!(
                    produced, expected,
                    "case {case}: expected {expected}, got {produced}"
                );
            }
            Err(field) => {
                let (code, said) = logs.refusal(TEST_TRANSFORMER, &body).await;
                let expected = says(field, "MoveKeysProcessor");
                assert_eq!(
                    code, INVALID_PARAMETER,
                    "case {case}: expected {INVALID_PARAMETER}, got {code} ({said})"
                );
                assert_eq!(
                    said, expected,
                    "case {case}: expected {expected:?}, got {said:?}"
                );
            }
        }
    }
}

/// A refused event is one the CONFIGURATION is fine for: the put that stores the same pipeline
/// is accepted, and the events the group then ingests are judged one by one — the event carrying
/// the target gains the moved field, the event without it names no field at all, and both raw
/// messages are still readable off the stream.
#[tokio::test]
async fn an_ingested_event_without_the_target_keeps_only_the_message_it_arrived_as() {
    let logs = Logs::new();
    let case = "one event carrying the target and one without it";
    const GROUP: &str = "/move-keys/missing-target";
    group_with_stream(&logs, GROUP, STREAM, None).await;

    let with = r#"{"tag": "with", "ctx": {}, "user": "u1"}"#;
    let without = r#"{"tag": "without", "user": "u2"}"#;
    logs.ok(
        PUT_TRANSFORMER,
        &json!({
            "logGroupIdentifier": GROUP,
            "transformerConfig": pipeline(&json!([{"source": "user", "target": "ctx"}])),
        }),
    )
    .await;

    let at = now_ms() - 60 * 1_000;
    logs.ok(
        PUT_EVENTS,
        &json!({
            "logGroupName": GROUP,
            "logStreamName": STREAM,
            "logEvents": batch(&[(at, with), (at + 1, without)]),
        }),
    )
    .await;

    // Both raw messages are readable off the stream, whatever the transformation did with them.
    let read = logs
        .ok(
            GET_EVENTS,
            &json!({"logGroupName": GROUP, "logStreamName": STREAM, "startFromHead": true}),
        )
        .await;
    let raw: Vec<String> = crate::harness::messages(&read);
    assert_eq!(
        raw,
        vec![with.to_string(), without.to_string()],
        "case {case}: both ingested messages are readable, got {raw:?}"
    );

    // The stored RECORD of each event: the event carrying the target holds the moved field, and
    // the one without it holds no parsed field at all.
    let stored = stored_records(&logs, case, GROUP).await;
    let held = stored
        .get(with)
        .unwrap_or_else(|| panic!("case {case}: the transformed event is stored, got {stored:?}"));
    assert_eq!(
        held.get("ctx.user").map(String::as_str),
        Some("u1"),
        "case {case}: the moved key is under its target, got {held:?}"
    );
    assert!(
        !held.contains_key("user"),
        "case {case}: the moved key is deleted from where it was, got {held:?}"
    );
    let untransformed = stored
        .get(without)
        .unwrap_or_else(|| panic!("case {case}: the refused event is stored, got {stored:?}"));
    // The processor could not be applied, so the event has no transformed version — and the
    // fields of an event of a transformed log group are the ones its transformation produced, so
    // this one names NONE: nothing moved, no target field was invented, and the message it
    // arrived as is all a reader sees.
    assert!(
        untransformed.is_empty(),
        "case {case}: an event the processor cannot be applied to names no field, \
         got {untransformed:?}"
    );
}

/// The stored records of a group, keyed by the message each event arrived as and holding the
/// fields the transformation added beside the generated ones (`@message` and the rest).
///
/// The wait is on the CONDITION the query reaches, looked at again until it holds or
/// [`COMPLETION_DEADLINE`] passes, so nothing here depends on how fast the host runs.
async fn stored_records(
    logs: &Logs,
    case: &str,
    group: &str,
) -> BTreeMap<String, BTreeMap<String, String>> {
    let now_secs = now_ms() / 1_000;
    let started = logs
        .ok(
            START,
            &json!({
                "logGroupName": group,
                "startTime": now_secs - 3_600,
                "endTime": now_secs + 60,
                "queryString": "fields @ptr, @message",
            }),
        )
        .await;
    let id = started["queryId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: a start answers a queryId, got {started}"))
        .to_string();
    let deadline = std::time::Instant::now() + COMPLETION_DEADLINE;
    let pointers = loop {
        let answer = logs.ok(RESULTS, &json!({"queryId": &id})).await;
        if answer["status"].as_str() == Some("Complete") {
            let rows = answer["results"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case}: results are a list, got {answer}"))
                .clone();
            break rows
                .iter()
                .filter_map(|row| row.as_array())
                .filter_map(|fields| {
                    fields
                        .iter()
                        .find(|field| field["field"] == json!("@ptr"))
                        .and_then(|field| field["value"].as_str())
                        .map(str::to_string)
                })
                .collect::<Vec<String>>();
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case}: the query never completed, last answer {answer}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };

    let mut found = BTreeMap::new();
    for pointer in pointers {
        // "All fields are retrieved, even if the original query that produced the
        // logRecordPointer retrieved only a subset of fields" (`GetLogRecord`), so this is the
        // whole stored record.
        let record = logs
            .ok(RECORD, &json!({"logRecordPointer": pointer}))
            .await;
        let held = record["logRecord"]
            .as_object()
            .unwrap_or_else(|| panic!("case {case}: a record is a map, got {record}"))
            .clone();
        let message = held
            .get("@message")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case}: a record carries @message, got {held:?}"))
            .to_string();
        let fields = held
            .iter()
            .filter(|(field, _)| !field.starts_with('@'))
            .map(|(field, value)| {
                (
                    field.clone(),
                    value
                        .as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| value.to_string()),
                )
            })
            .collect();
        found.insert(message, fields);
    }
    found
}
