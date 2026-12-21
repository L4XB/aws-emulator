// SPDX-License-Identifier: CC0-1.0

//! What `PutTraceSegments` reports for a segment-document member whose JSON
//! value is of a type that member cannot hold — end to end over the wire (the
//! `Xray` harness in [`super::xray_wire`]).
//!
//! The rule under test: every member of the segment schema carries ONE JSON
//! type — `trace_id`, `id` and `name` a string, `start_time` and `end_time` a
//! number, the types the operation's own documentation gives them
//! (`smithy_query(query="doc",shape="com.amazonaws.xray#PutTraceSegments")`: an
//! `id` "in 16 hexadecimal digits", a `trace_id` of "three numbers separated by
//! hyphens", times "in floating point seconds in epoch time") — so a value of
//! any OTHER type is no value of that member at all and the document is reported
//! exactly as one that did not carry the member, with `Missing<Member>`. Only a
//! value of the member's OWN type whose form the member does not accept is
//! reported `Invalid<Member>`. Either way the entry is keyed under the
//! document's own `id` and its `Message` is the fixed text of the segment class
//! followed by that entry's own `ErrorCode`.
//!
//! The rows span what the rule generalises over: every member the operation
//! documents as required, crossed with every JSON type that is not the member's
//! own (number, float, boolean, array, object and null for a string member;
//! string, boolean, array, object and null for a number member), beside the
//! control rows of the member's own type and a form it does not accept. The
//! sibling suites word the rejection sentences
//! ([`super::segment_rejection_message_wording`]) and enumerate the member rules
//! themselves ([`super::segment_document_rejections`]); this one is about which
//! of the two classes an unreadable VALUE falls into.

use serde_json::{json, Value};

use super::xray_wire::{array, root_document, trace_id, Answer, Xray};

/// The interval the documents below record, read from no clock, so what a case
/// asserts follows from the documents alone.
const STARTED: f64 = 1_700_000_200.0;
const ENDED: f64 = 1_700_000_201.0;

/// The fixed text a rejection of a document read AS a segment leads with.
const SEGMENT_MESSAGE_PREFIX: &str = "Invalid segment. ErrorCode: ";

/// One row: the member spoiled, the value put in its place, and the `ErrorCode`
/// due for it.
struct Row {
    case: String,
    document: String,
    code: String,
    /// The `Id` the entry is keyed under: the document's own `id`, unless the
    /// row is the one whose `id` itself carries no readable value.
    id: Option<String>,
}

/// The `UnprocessedTraceSegment` entries of one answer.
fn unprocessed(answer: &Answer) -> &[Value] {
    array(&answer.body, "UnprocessedTraceSegments")
}

/// The JSON values that are of no string member's type. A string member reads
/// nothing from any of them.
fn not_a_string() -> Vec<(&'static str, Value)> {
    vec![
        ("a JSON integer", json!(7)),
        ("a JSON float", json!(1.5)),
        ("a JSON boolean", json!(true)),
        ("a JSON array", json!(["1-58406520-a006649127e371903a2de979"])),
        ("a JSON object", json!({ "value": "1-58406520-a006649127e371903a2de979" })),
        ("JSON null", Value::Null),
    ]
}

/// The JSON values that are of no number member's type.
fn not_a_number() -> Vec<(&'static str, Value)> {
    vec![
        ("a JSON string", json!("1700000200")),
        ("a JSON boolean", json!(false)),
        ("a JSON array", json!([STARTED])),
        ("a JSON object", json!({ "seconds": STARTED })),
        ("JSON null", Value::Null),
    ]
}

/// One member's rules: its document name, the `Missing<Member>` code due when no
/// value of it can be read, and the values that are of another type than the
/// member's own.
type MemberRules = (&'static str, &'static str, Vec<(&'static str, Value)>);

/// Every required member, with the JSON values that are of another type than the
/// member's own and the `Missing<Member>` code each of them is due.
fn unreadable_values() -> Vec<Row> {
    let members: Vec<MemberRules> = vec![
        ("trace_id", "MissingTraceId", not_a_string()),
        ("id", "MissingId", not_a_string()),
        ("name", "MissingName", not_a_string()),
        ("start_time", "MissingStartTime", not_a_number()),
        // An `end_time` that reads as nothing leaves a document that named
        // neither an end nor a declaration of being in progress, which is the
        // absent-`end_time` fault.
        ("end_time", "MissingEndTime", not_a_number()),
    ];

    let mut rows = Vec::new();
    for (member, code, values) in members {
        for (shape, value) in values {
            let index = u32::try_from(rows.len()).expect("the row count fits");
            let id = format!("7c0100000000{index:04x}");
            let mut document = root_document(
                &id,
                &trace_id(700 + index),
                "type-rules",
                STARTED,
                Some(ENDED),
            );
            document[member] = value;
            rows.push(Row {
                case: format!("{member} as {shape}"),
                document: document.to_string(),
                code: code.to_string(),
                id: (member != "id").then(|| id.clone()),
            });
        }
    }
    rows
}

/// The control rows: a value of the member's OWN type that the member does not
/// accept, which is the other class — `Invalid<Member>`.
fn unaccepted_forms() -> Vec<Row> {
    // The three string-but-rejected trace-id forms are the ones X-Ray's trace id
    // documents rule out: hexadecimal that is not lower-case, the three parts
    // run together, and a version other than 1.
    let well_formed = "1-58406520-a006649127e371903a2de979";
    let forms: Vec<(&str, &str, &str, Value)> = vec![
        (
            "a trace_id upper-cased",
            "trace_id",
            "InvalidTraceId",
            json!(well_formed.to_uppercase()),
        ),
        (
            "a trace_id with its hyphens removed",
            "trace_id",
            "InvalidTraceId",
            json!(well_formed.replace('-', "")),
        ),
        (
            "a trace_id of a version other than 1",
            "trace_id",
            "InvalidTraceId",
            json!(well_formed.replacen("1-", "2-", 1)),
        ),
        (
            "an id that is not 16 hexadecimal digits",
            "id",
            "InvalidId",
            json!("7c01"),
        ),
        (
            "a start_time further from the epoch than a trace is recorded at",
            "start_time",
            "InvalidStartTime",
            json!(1e30),
        ),
        (
            "an end_time further from the epoch than a trace is recorded at",
            "end_time",
            "InvalidEndTime",
            json!(1e30),
        ),
    ];

    forms
        .into_iter()
        .enumerate()
        .map(|(position, (case, member, code, value))| {
            let index = u32::try_from(position).expect("the row count fits") + 800;
            let id = format!("7c0200000000{index:04x}");
            let mut document = root_document(
                &id,
                &trace_id(index),
                "form-rules",
                STARTED,
                Some(ENDED),
            );
            document[member] = value;
            Row {
                case: case.to_string(),
                document: document.to_string(),
                code: code.to_string(),
                // The rejection is keyed under the `id` exactly as submitted,
                // which for the malformed-`id` row is that malformed value.
                id: document
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            }
        })
        .collect()
}

/// Assert one entry: its `ErrorCode`, the `Id` it is keyed under, and the fixed
/// text of its class followed by the code restated.
fn assert_entry(row: &Row, entry: &Value) {
    let case = &row.case;
    assert_eq!(
        entry.get("ErrorCode").and_then(Value::as_str),
        Some(row.code.as_str()),
        "case {case:?}: expected ErrorCode {:?}, got {entry:?}",
        row.code
    );
    assert_eq!(
        entry.get("Id").and_then(Value::as_str),
        row.id.as_deref(),
        "case {case:?}: expected the entry keyed under {:?}, got {entry:?}",
        row.id
    );
    let due = format!("{SEGMENT_MESSAGE_PREFIX}{}", row.code);
    assert_eq!(
        entry.get("Message").and_then(Value::as_str),
        Some(due.as_str()),
        "case {case:?}: expected the Message {due:?}, got {entry:?}"
    );
}

#[tokio::test]
async fn a_member_of_a_type_it_cannot_hold_is_reported_as_one_that_carried_no_value() {
    let xray = Xray::new();

    let rows: Vec<Row> = unreadable_values()
        .into_iter()
        .chain(unaccepted_forms())
        .collect();
    let documents: Vec<String> = rows.iter().map(|row| row.document.clone()).collect();
    let put = xray.put_segments(&documents).await;
    assert_eq!(
        put.status, 200,
        "a batch of defective documents still answers 200, got {put:?}"
    );
    let answered = unprocessed(&put);
    assert_eq!(
        answered.len(),
        rows.len(),
        "each of the {} defective documents needs its own entry, got {answered:?}",
        rows.len()
    );
    for (row, entry) in rows.iter().zip(answered) {
        assert_entry(row, entry);
    }
}

#[tokio::test]
async fn an_end_time_that_reads_as_nothing_leaves_a_document_its_in_progress_flag_completes() {
    let xray = Xray::new();
    let trace = trace_id(860);
    let id = "7c03000000000001";

    // The same document twice: once with an `end_time` of a type the member
    // cannot hold and nothing saying it is in progress — refused for the end it
    // never named — and once with that flag, which is the other half of
    // "specify either an end_time or in_progress", so the document lands and a
    // reader of the trace sees it.
    let mut open = root_document(id, &trace, "half-open", STARTED, None);
    open["end_time"] = json!("still running");
    let put = xray.put_segments(&[open.to_string()]).await;
    assert_eq!(put.status, 200, "the call must answer, got {put:?}");
    assert!(
        unprocessed(&put).is_empty(),
        "a document declaring itself in progress lands however its end_time reads, got {:?}",
        unprocessed(&put)
    );

    let mut closed = root_document(id, &trace_id(861), "half-open", STARTED, Some(ENDED));
    closed["end_time"] = json!(["later"]);
    let refused = xray.put_segments(&[closed.to_string()]).await;
    assert_eq!(refused.status, 200, "the call must answer, got {refused:?}");
    let answered = unprocessed(&refused);
    assert_eq!(
        answered.len(),
        1,
        "a document that named neither an end nor a progress flag is refused, got {answered:?}"
    );
    assert_entry(
        &Row {
            case: "end_time as a JSON array, with no in_progress".to_string(),
            document: closed.to_string(),
            code: "MissingEndTime".to_string(),
            id: Some(id.to_string()),
        },
        &answered[0],
    );

    // The accepted one is really stored, not merely unreported.
    let read = xray.batch_get(std::slice::from_ref(&trace), None).await;
    assert_eq!(read.status, 200, "the trace must be served, got {read:?}");
    let traces = array(&read.body, "Traces");
    assert_eq!(
        traces.len(),
        1,
        "the accepted document must be readable back, got {read:?}"
    );
    let segments = array(&traces[0], "Segments");
    assert_eq!(
        segments.len(),
        1,
        "the trace holds exactly the accepted document, got {read:?}"
    );
    assert_eq!(
        segments[0].get("Id").and_then(Value::as_str),
        Some(id),
        "the stored segment is the one submitted, got {read:?}"
    );
}
