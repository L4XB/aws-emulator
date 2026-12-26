// SPDX-License-Identifier: CC0-1.0

//! The OpenTelemetry protocol's trace export, served at `POST /v1/traces` — end to end over
//! the wire (the `Xray` harness in [`super::xray_wire`]), in the protocol an exporter speaks.
//!
//! The rules under test:
//!
//! * the endpoint serves the export: a batch of spans posted as the protocol's own protobuf
//!   message is answered HTTP 200 with an `ExportTraceServiceResponse`, never with a routing
//!   failure;
//! * an exported span becomes the segment it records — the same ingest `PutTraceSegments`
//!   performs — so the trace it belongs to is read back through `BatchGetTraces` under the
//!   trace id X-Ray's own documentation gives for a W3C one, with the service its resource
//!   named and the instants the span carried;
//! * the export asks for `xray:PutTraceSegments`, the ingest it performs: a caller granted
//!   that action is served and one whose policies do not grant it is refused HTTP 403
//!   `AccessDeniedException` with IAM's wording, having ingested nothing;
//! * a partially accepted export is reported as the protocol has a receiver report one — the
//!   count of spans it did not take in `partial_success.rejected_spans` — rather than by
//!   failing the whole export.
//!
//! The tables span what the rules generalise over: how many resources, scopes and spans one
//! export carries, whether a span is closed or still open, whether it is parented on another,
//! and whether the caller's policies grant the ingest.

use opentelemetry_proto::tonic::collector::trace::v1::{
    ExportTraceServiceRequest, ExportTraceServiceResponse,
};
use opentelemetry_proto::tonic::common::v1::{any_value, AnyValue, KeyValue};
use opentelemetry_proto::tonic::resource::v1::Resource;
use opentelemetry_proto::tonic::trace::v1::{ResourceSpans, ScopeSpans, Span};
use prost::Message as _;
use serde_json::{json, Value};
use service_com_amazonaws_cloudwatchlogs_logs_20140328::state as logs;
use std::sync::Arc;

use super::identity_authorization::{
    allow, emulator_with_identity, given_user_key, given_user_policy, not_authorized, user_arn,
    Refusal, ACCESS_DENIED, ACCESS_DENIED_STATUS, ACTION_PREFIX, USER_KEY_ID,
};
use super::xray_wire::{array, RawAnswer, Xray, DEFAULT_ACCESS_KEY_ID, DEFAULT_REGION};

/// The route the protocol's trace export is posted to, and the media type it travels in.
const EXPORT_PATH: &str = "/v1/traces";
const PROTOBUF: &str = "application/x-protobuf";

/// An export addressing no destination of its own.
const NO_HEADERS: &[(&str, &str)] = &[];

/// The headers an exporter addresses a destination log group with, which are the ones
/// CloudWatch Logs' own OTLP endpoint takes.
const LOG_GROUP_HEADER: &str = "x-aws-log-group";
const LOG_STREAM_HEADER: &str = "x-aws-log-stream";

/// The action an export asks for: the ingest it performs.
const EXPORT_ACTION: &str = "PutTraceSegments";

/// How many spans one export may carry: the ingest's own maximum for a batch of documents,
/// read from the service's own statement of it so this suite cannot drift from it.
const MAX_SPANS_PER_EXPORT: usize =
    service_com_amazonaws_xray_awsxray::state::MAX_SEGMENT_DOCUMENTS_PER_CALL;

/// The instants the spans below carry, in the nanoseconds the protocol counts them in.
const STARTED_NANOS: u64 = 1_700_000_400_000_000_000;
const ENDED_NANOS: u64 = 1_700_000_401_500_000_000;

/// One span of `trace`, identified by `span_id` and closed at `ended` (0 for a span the
/// exporter sent before it closed).
fn span(trace: [u8; 16], span_id: [u8; 8], parent: Vec<u8>, ended: u64) -> Span {
    Span {
        trace_id: trace.to_vec(),
        span_id: span_id.to_vec(),
        parent_span_id: parent,
        name: "handler".to_string(),
        start_time_unix_nano: STARTED_NANOS,
        end_time_unix_nano: ended,
        ..Span::default()
    }
}

/// One export of `spans`, recorded by the service `service_name` names.
fn export(service_name: &str, spans: Vec<Span>) -> Vec<u8> {
    let request = ExportTraceServiceRequest {
        resource_spans: vec![ResourceSpans {
            resource: Some(Resource {
                attributes: vec![KeyValue {
                    key: "service.name".to_string(),
                    value: Some(AnyValue {
                        value: Some(any_value::Value::StringValue(service_name.to_string())),
                    }),
                    ..KeyValue::default()
                }],
                ..Resource::default()
            }),
            scope_spans: vec![ScopeSpans {
                spans,
                ..ScopeSpans::default()
            }],
            ..ResourceSpans::default()
        }],
    };
    let mut body = Vec::new();
    request.encode(&mut body).expect("the export encodes");
    body
}

/// The X-Ray trace id a 16-byte trace id becomes, as X-Ray's own documentation gives it for a
/// W3C one: the first 4 bytes as the time field and the remaining 12 as the unique field.
fn xray_trace_id(trace: [u8; 16]) -> String {
    let hex = |bytes: &[u8]| -> String {
        bytes.iter().fold(String::new(), |mut written, byte| {
            use std::fmt::Write as _;
            let _ = write!(written, "{byte:02x}");
            written
        })
    };
    format!("1-{}-{}", hex(&trace[..4]), hex(&trace[4..]))
}

/// The export response an answer carries, which is the protocol's own message.
fn exported(answer: &RawAnswer) -> ExportTraceServiceResponse {
    assert_eq!(
        answer.content_type.as_deref(),
        Some(PROTOBUF),
        "an export is answered in the protocol it was sent in, got {answer:?}"
    );
    ExportTraceServiceResponse::decode(answer.body.as_slice())
        .expect("the answer is the protocol's own export response")
}

/// `google.rpc.Status`, the message the protocol states a REJECTED export in: an exporter
/// decodes a rejection as this to learn whether to retry or to re-authenticate. Declared here
/// with the field number the protocol's own definition assigns the message, so a rejection is
/// read back with the published layout rather than with the declarations that wrote it.
///
/// The MESSAGE is the whole body: this endpoint states the classification of a refusal in the
/// answer's HTTP status and in `x-amzn-errortype`, so the status code field of that definition
/// is not in the body and the body begins at the message's own field.
#[derive(Clone, PartialEq, ::prost::Message)]
struct Status {
    #[prost(string, tag = "2")]
    message: String,
}

/// The byte a `google.rpc.Status` carrying its message field FIRST begins with: the protobuf
/// tag of field 2 with the length-delimited wire type (`2 << 3 | 2`). A body stating the code
/// field would begin at field 1 instead.
const MESSAGE_FIELD_TAG: u8 = 0x12;

/// The rejection an answer carries, as the protocol's own message.
///
/// `pub(crate)` because the suite about an export authenticated by an X-Ray API key
/// (`crate::otlp_export_api_key`) reads a rejection of the same endpoint, so this target holds
/// one reading of that message rather than a copy per suite.
pub(crate) fn rejected(answer: &RawAnswer) -> String {
    assert_eq!(
        answer.content_type.as_deref(),
        Some(PROTOBUF),
        "a rejection is stated in the protocol the export was sent in, got {answer:?}"
    );
    assert_eq!(
        answer.body.first(),
        Some(&MESSAGE_FIELD_TAG),
        "the rejection body carries the message field and nothing ahead of it, got {:?}",
        &answer.body[..answer.body.len().min(16)]
    );
    Status::decode(answer.body.as_slice())
        .expect("the answer is the protocol's own rejection message")
        .message
}

/// The error shape this endpoint classifies a refusal of the REQUEST as
/// (`smithy_query(query="operation",operation="PutTraceSegments")` declares
/// `InvalidRequestException`).
const INVALID_REQUEST: &str = "InvalidRequestException";

/// The span kind the protocol numbers 2
/// (`opentelemetry_proto::tonic::trace::v1::span::SpanKind::Server`), and the name a delivered
/// event spells it with.
const SPAN_KIND_SERVER: i32 = 2;
const SERVER_KIND_NAME: &str = "SERVER";

/// RULE: an exported span becomes the segment it records, so the trace it belongs to is read
/// back through `BatchGetTraces` with the service its resource named and the instants it
/// carried — and an export every span of which was accepted reports no partial success.
#[tokio::test]
async fn an_exported_span_becomes_a_readable_trace() {
    let xray = Xray::new();
    let trace: [u8; 16] = [
        0x4e, 0xfa, 0xaf, 0x4d, 0x1e, 0x87, 0x20, 0xb3, 0x95, 0x41, 0x90, 0x19, 0x50, 0x01, 0x9e,
        0xe5,
    ];
    let root: [u8; 8] = [0x9a, 0xb0, 0, 0, 0, 0, 0, 1];
    let child: [u8; 8] = [0x9a, 0xb0, 0, 0, 0, 0, 0, 2];
    let body = export(
        "checkout",
        vec![
            span(trace, root, Vec::new(), ENDED_NANOS),
            span(trace, child, root.to_vec(), ENDED_NANOS),
        ],
    );

    let answered = xray
        .post_bytes(DEFAULT_ACCESS_KEY_ID, EXPORT_PATH, PROTOBUF, NO_HEADERS, body)
        .await;
    assert_eq!(
        answered.status, 200,
        "the export endpoint must serve the export, got {answered:?}"
    );
    let response = exported(&answered);
    assert!(
        response.partial_success.is_none(),
        "every span was accepted, so the export reports no partial success, got {response:?}"
    );

    // The spans are the segments of one trace, read back through the API.
    let id = xray_trace_id(trace);
    let read = xray.batch_get(std::slice::from_ref(&id), None).await;
    assert_eq!(
        read.status, 200,
        "reading the exported trace back must succeed, got {read:?}"
    );
    let traces = array(&read.body, "Traces");
    assert_eq!(
        traces.len(),
        1,
        "the export must be readable as one trace, got {:?}",
        read.body
    );
    let segments = array(&traces[0], "Segments");
    let documents: Vec<Value> = segments
        .iter()
        .map(|segment| {
            segment
                .get("Document")
                .and_then(Value::as_str)
                .map(|document| {
                    serde_json::from_str(document).expect("a stored document is a JSON document")
                })
                .unwrap_or(Value::Null)
        })
        .collect();
    assert_eq!(
        documents.len(),
        1,
        "the exported spans are the one trace tree they record, got {documents:?}"
    );
    let root_document = documents
        .iter()
        .find(|document| document.get("id").and_then(Value::as_str) == Some("9ab0000000000001"))
        .unwrap_or_else(|| panic!("the root span must be stored, got {documents:?}"));
    assert_eq!(
        (
            root_document.get("name").and_then(Value::as_str),
            root_document.get("trace_id").and_then(Value::as_str),
            root_document.get("start_time").and_then(Value::as_f64),
            root_document.get("end_time").and_then(Value::as_f64),
        ),
        (
            Some("checkout"),
            Some(id.as_str()),
            Some(1_700_000_400.0),
            Some(1_700_000_401.5),
        ),
        "the stored segment must carry what the span recorded, got {root_document}"
    );
    // The span recorded under it is the subsegment of its parent, which is how this service
    // assembles a trace's entities for a reader.
    let child_document = array(root_document, "subsegments")
        .iter()
        .find(|document| document.get("id").and_then(Value::as_str) == Some("9ab0000000000002"))
        .unwrap_or_else(|| panic!("the child span must be stored, got {root_document}"))
        .clone();
    assert_eq!(
        (
            child_document.get("parent_id").and_then(Value::as_str),
            child_document.get("type").and_then(Value::as_str),
        ),
        (Some("9ab0000000000001"), Some("subsegment")),
        "a span recorded under another is stored as its subsegment, got {child_document}"
    );
}

/// RULE: a span the exporter sent before it closed is the in-progress segment X-Ray
/// documents, and every span of every resource and scope of one export is taken in.
#[tokio::test]
async fn every_span_of_an_export_is_taken_in() {
    let xray = Xray::new();
    let first: [u8; 16] = [1; 16];
    let second: [u8; 16] = [2; 16];
    let request = ExportTraceServiceRequest {
        resource_spans: vec![
            ResourceSpans {
                resource: Some(Resource {
                    attributes: vec![KeyValue {
                        key: "service.name".to_string(),
                        value: Some(AnyValue {
                            value: Some(any_value::Value::StringValue("front".to_string())),
                        }),
                        ..KeyValue::default()
                    }],
                    ..Resource::default()
                }),
                scope_spans: vec![
                    ScopeSpans {
                        spans: vec![span(first, [0x11; 8], Vec::new(), ENDED_NANOS)],
                        ..ScopeSpans::default()
                    },
                    // A second scope of the same resource, carrying a span that is still open.
                    ScopeSpans {
                        spans: vec![span(second, [0x22; 8], Vec::new(), 0)],
                        ..ScopeSpans::default()
                    },
                ],
                ..ResourceSpans::default()
            },
        ],
    };
    let mut body = Vec::new();
    request.encode(&mut body).expect("the export encodes");

    let answered = xray
        .post_bytes(DEFAULT_ACCESS_KEY_ID, EXPORT_PATH, PROTOBUF, NO_HEADERS, body)
        .await;
    assert_eq!(
        answered.status, 200,
        "the export must be served, got {answered:?}"
    );
    assert!(
        exported(&answered).partial_success.is_none(),
        "both spans were accepted, got {answered:?}"
    );

    for (case, trace, in_progress) in [
        ("the closed span", first, false),
        ("the span that is still open", second, true),
    ] {
        let id = xray_trace_id(trace);
        let read = xray.batch_get(std::slice::from_ref(&id), None).await;
        let traces = array(&read.body, "Traces");
        assert_eq!(
            traces.len(),
            1,
            "case {case:?}: the span's trace must be readable, got {:?}",
            read.body
        );
        let document: Value = array(&traces[0], "Segments")
            .first()
            .and_then(|segment| segment.get("Document"))
            .and_then(Value::as_str)
            .map(|document| serde_json::from_str(document).expect("a JSON document"))
            .unwrap_or(Value::Null);
        assert_eq!(
            document.get("in_progress").and_then(Value::as_bool),
            in_progress.then_some(true),
            "case {case:?}: expected in_progress {in_progress}, got {document}"
        );
    }
}

/// RULE: the export asks for the ingest's own action, so a caller granted
/// `xray:PutTraceSegments` is served and one whose policies do not grant it is refused 403
/// `AccessDeniedException` with IAM's wording, having ingested nothing.
#[tokio::test]
async fn the_export_is_authorized_as_the_ingest_it_performs() {
    let (emulator, engine) = emulator_with_identity();
    given_user_key(&engine);
    let trace: [u8; 16] = [7; 16];
    let id = xray_trace_id(trace);
    let body = || {
        export(
            "checkout",
            vec![span(trace, [0x9a; 8], Vec::new(), ENDED_NANOS)],
        )
    };

    // (case, the document in force, the refusal the export then meets)
    let rows: Vec<(&str, Option<Value>, bool)> = vec![
        ("no policy at all", None, true),
        (
            "an allow of another action of this service",
            Some(allow(json!(format!("{ACTION_PREFIX}:GetGroup")))),
            true,
        ),
        (
            "an allow of exactly the ingest",
            Some(allow(json!(format!("{ACTION_PREFIX}:{EXPORT_ACTION}")))),
            false,
        ),
        (
            "an allow of every action of this service",
            Some(allow(json!(format!("{ACTION_PREFIX}:*")))),
            false,
        ),
    ];

    for (case, document, refused) in rows {
        given_user_policy(&engine, document.as_ref());
        let answered = emulator
            .post_bytes(USER_KEY_ID, EXPORT_PATH, PROTOBUF, NO_HEADERS, body())
            .await;
        if refused {
            let expected = not_authorized(
                &user_arn(),
                &format!("{ACTION_PREFIX}:{EXPORT_ACTION}"),
                None,
                Refusal::DefaultDeny,
            );
            // The rejection is the protocol's own message, carrying IAM's sentence and nothing
            // ahead of it: an exporter decodes that, not an AWS envelope, and reads the class
            // off the answer's own status and error type.
            assert_eq!(
                (answered.status, answered.error_type.as_deref()),
                (ACCESS_DENIED_STATUS, Some(ACCESS_DENIED)),
                "case {case:?}: expected the authorization refusal, got {answered:?}"
            );
            assert_eq!(
                rejected(&answered),
                expected,
                "case {case:?}: expected the rejection to state IAM's wording, got {answered:?}"
            );
            let read = emulator.batch_get(std::slice::from_ref(&id), None).await;
            assert!(
                array(&read.body, "Traces").is_empty(),
                "case {case:?}: a refused export must ingest nothing, got {:?}",
                read.body
            );
        } else {
            assert_eq!(
                answered.status, 200,
                "case {case:?}: a granted export must be served, got {answered:?}"
            );
            let read = emulator.batch_get(std::slice::from_ref(&id), None).await;
            assert_eq!(
                array(&read.body, "Traces").len(),
                1,
                "case {case:?}: a granted export must ingest its spans, got {:?}",
                read.body
            );
        }
    }
}

/// RULE: an export the service could not take every span of reports how many it rejected,
/// in the protocol's own partial success, and takes in the rest; an export carrying no span
/// at all is a well-formed export of nothing; and a body that is no export at all is refused
/// as a bad request rather than reported as an accepted one.
#[tokio::test]
async fn a_partially_accepted_export_reports_what_it_rejected() {
    let xray = Xray::new();
    let trace: [u8; 16] = [9; 16];

    // One span carrying no trace id at all beside one that records a segment: the first
    // records no entity this service could hold.
    let body = export(
        "checkout",
        vec![
            span([0; 16], [0x31; 8], Vec::new(), ENDED_NANOS),
            span(trace, [0x32; 8], Vec::new(), ENDED_NANOS),
        ],
    );
    let answered = xray
        .post_bytes(DEFAULT_ACCESS_KEY_ID, EXPORT_PATH, PROTOBUF, NO_HEADERS, body)
        .await;
    assert_eq!(
        answered.status, 200,
        "a partially accepted export is still served, got {answered:?}"
    );
    let partial = exported(&answered)
        .partial_success
        .expect("the export reports what it rejected");
    assert_eq!(
        partial.rejected_spans, 1,
        "expected exactly the span carrying no trace id to be rejected, got {partial:?}"
    );
    let id = xray_trace_id(trace);
    let read = xray.batch_get(std::slice::from_ref(&id), None).await;
    assert_eq!(
        array(&read.body, "Traces").len(),
        1,
        "the span beside it must be taken in, got {:?}",
        read.body
    );

    // An export of no spans at all.
    let mut empty = Vec::new();
    ExportTraceServiceRequest::default()
        .encode(&mut empty)
        .expect("the export encodes");
    let answered = xray
        .post_bytes(DEFAULT_ACCESS_KEY_ID, EXPORT_PATH, PROTOBUF, NO_HEADERS, empty)
        .await;
    assert_eq!(
        answered.status, 200,
        "an export carrying no span is a well-formed export of nothing, got {answered:?}"
    );
    assert!(
        exported(&answered).partial_success.is_none(),
        "an export of nothing rejected nothing, got {answered:?}"
    );

    // A body that is no export of this protocol.
    let answered = xray
        .post_bytes(
            DEFAULT_ACCESS_KEY_ID,
            EXPORT_PATH,
            PROTOBUF,
            NO_HEADERS,
            b"not an export at all".to_vec(),
        )
        .await;
    assert_eq!(
        (answered.status, answered.error_type.as_deref()),
        (400, Some(INVALID_REQUEST)),
        "a body that is no export must be refused as a bad request, got {answered:?}"
    );
    assert_eq!(
        rejected(&answered),
        "The request body is not an OTLP ExportTraceServiceRequest",
        "the rejection states why the body was not read, got {answered:?}"
    );

    // An export carrying more spans than the ingest takes in one batch is refused whole, in
    // the protocol's own rejection: the endpoint reads at most one span past that maximum, so
    // no export can grow what it builds without bound.
    let over_long: Vec<Span> = (0..=MAX_SPANS_PER_EXPORT)
        .map(|at| {
            let mut trace = [0u8; 16];
            trace[..8].copy_from_slice(&u64::try_from(at + 1).expect("the index fits").to_be_bytes());
            span(trace, [0x51; 8], Vec::new(), ENDED_NANOS)
        })
        .collect();
    let answered = xray
        .post_bytes(
            DEFAULT_ACCESS_KEY_ID,
            EXPORT_PATH,
            PROTOBUF,
            NO_HEADERS,
            export("checkout", over_long),
        )
        .await;
    assert_eq!(
        (answered.status, answered.error_type.as_deref()),
        (400, Some(INVALID_REQUEST)),
        "an export past the ingest's batch maximum must be refused whole, got {answered:?}"
    );
    assert!(
        !rejected(&answered).is_empty(),
        "the rejection states the ingest's own sentence, got {answered:?}"
    );
}

/// RULE: an export that NAMES its destination log group has its accepted spans delivered
/// there — each span as one JSON log event carrying the identifiers, the name, the kind, the
/// producing service's attributes and the instants the span itself carried, in the stream the
/// export named and in no other — while a span the ingest refused is delivered nowhere; an
/// export that names no group delivers to no group of its own.
#[tokio::test]
async fn an_export_naming_a_log_group_delivers_its_spans_there() {
    let xray = Xray::with_cloud_watch_logs();
    let group = "otlp-spans-probe";
    let stream = "spans";
    let trace: [u8; 16] = [0x5a; 16];

    // Two spans: one that records a segment, and one carrying no span id, which records no
    // entity this service could hold.
    let mut delivered = span(trace, [0x41; 8], Vec::new(), ENDED_NANOS);
    delivered.kind = SPAN_KIND_SERVER;
    let body = export(
        "checkout",
        vec![delivered, span(trace, [0; 8], Vec::new(), ENDED_NANOS)],
    );
    let answered = xray
        .post_bytes(
            DEFAULT_ACCESS_KEY_ID,
            EXPORT_PATH,
            PROTOBUF,
            &[(LOG_GROUP_HEADER, group), (LOG_STREAM_HEADER, stream)],
            body,
        )
        .await;
    assert_eq!(
        answered.status, 200,
        "the export must be served, got {answered:?}"
    );

    // The accepted span is an event of the named group, read through the API that group's
    // own service serves.
    let events = xray
        .logs_call(
            "FilterLogEvents",
            &json!({ "logGroupName": group, "logStreamNames": [stream] }),
        )
        .await;
    assert_eq!(
        events.status, 200,
        "the named log group must be readable, got {events:?}"
    );
    let messages: Vec<String> = array(&events.body, "events")
        .iter()
        .filter_map(|event| event.get("message").and_then(Value::as_str))
        .map(str::to_string)
        .collect();
    assert_eq!(
        messages.len(),
        1,
        "exactly the accepted span must be delivered, got {messages:?}"
    );
    let event: Value = serde_json::from_str(&messages[0]).expect("the event is a JSON document");
    assert_eq!(
        event,
        json!({
            "resource": {"attributes": {"service.name": "checkout"}},
            "traceId": "5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a",
            "spanId": "4141414141414141",
            "name": "handler",
            "kind": SERVER_KIND_NAME,
            "startTimeUnixNano": STARTED_NANOS,
            "endTimeUnixNano": ENDED_NANOS,
            "durationNano": ENDED_NANOS - STARTED_NANOS,
        }),
        "the delivered event must be the span the exporter sent, got {event}"
    );

    // And it is delivered into the stream the export named, and into no other stream of that
    // group: the stream is opened by the delivery itself.
    let streams = xray
        .logs_call("DescribeLogStreams", &json!({ "logGroupName": group }))
        .await;
    let named: Vec<String> = array(&streams.body, "logStreams")
        .iter()
        .filter_map(|held| held.get("logStreamName").and_then(Value::as_str))
        .map(str::to_string)
        .collect();
    assert_eq!(
        named,
        vec![stream.to_string()],
        "the export's spans go to exactly the stream it named, got {:?}",
        streams.body
    );

    // An export naming no group delivers to no group of its own: the account's own
    // destination is where its spans go, and this account has not switched it.
    let other: [u8; 16] = [0x6b; 16];
    let body = export(
        "checkout",
        vec![span(other, [0x42; 8], Vec::new(), ENDED_NANOS)],
    );
    let answered = xray
        .post_bytes(DEFAULT_ACCESS_KEY_ID, EXPORT_PATH, PROTOBUF, NO_HEADERS, body)
        .await;
    assert_eq!(
        answered.status, 200,
        "the export must be served, got {answered:?}"
    );
    let events = xray
        .logs_call("FilterLogEvents", &json!({ "logGroupName": group }))
        .await;
    let delivered = array(&events.body, "events").len();
    assert_eq!(
        delivered, 1,
        "an export naming no group must deliver nothing to the named one, got {:?}",
        events.body
    );
    // And it is still readable as a trace, which is where an export with no destination of
    // its own goes.
    let read = xray
        .batch_get(std::slice::from_ref(&xray_trace_id(other)), None)
        .await;
    assert_eq!(
        array(&read.body, "Traces").len(),
        1,
        "the export must still be taken in as a trace, got {:?}",
        read.body
    );
}

/// This service beside IAM, STS and CloudWatch Logs over ONE engine: an export that names a
/// destination log group is decided against the policies the IAM store holds and delivered
/// into the store CloudWatch Logs' own readers answer from, so the rule needs all four.
fn emulator_with_identity_and_logs() -> (Xray, Arc<engine::InMemoryEngine>) {
    let (mut emulator, engine) = emulator_with_identity();
    emulator.mount(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    (emulator, engine)
}

/// One policy document holding `statements`.
fn policy(statements: Vec<Value>) -> Value {
    json!({ "Version": "2012-10-17", "Statement": statements })
}

/// An `Allow` of `actions` on `resource`.
fn allow_on(actions: Value, resource: Value) -> Value {
    json!({ "Effect": "Allow", "Action": actions, "Resource": resource })
}

/// A `Deny` of `actions` on `resource`.
fn deny_on(actions: Value, resource: Value) -> Value {
    json!({ "Effect": "Deny", "Action": actions, "Resource": resource })
}

/// The actions CloudWatch Logs publishes for the ingestion an export addressed at a log group
/// performs: the put of the events, and the creation that opens the stream they go into
/// (`service_com_amazonaws_cloudwatchlogs_logs_20140328::state::log_stream_creation`).
const LOG_WRITE_ACTIONS: [&str; 2] = ["logs:CreateLogStream", "logs:PutLogEvents"];
const PUT_LOG_EVENTS: &str = "logs:PutLogEvents";

/// The sentence an export naming a log group its caller may not write to is refused with —
/// fixed text for the class, naming the header the destination was named in and the grant to
/// add, with nothing of the request in it.
const LOG_WRITE_DENIED: &str = "The caller is not authorized to write to the log group in \
                                x-aws-log-group. Allow logs:PutLogEvents on the log group and \
                                log stream in the caller's identity-based policies, and retry.";

/// RULE: an export that names a destination log group performs CloudWatch Logs' own ingestion
/// into it on the caller's behalf, so the caller's identity-based policies have to allow the
/// log writes that ingestion asks for on the named group and stream; an export they do not is
/// refused HTTP 400 `InvalidRequestException` with that class's fixed sentence, having
/// ingested nothing and written nothing into the group.
///
/// The rows span what the rule generalises over: which actions a document grants, the resource
/// a grant is scoped to (every resource, the group and the streams under it, exactly the stream
/// the export names, another group), the creation a stream that does not exist yet needs, and
/// an explicit deny of the put.
#[tokio::test]
async fn an_export_is_authorized_for_the_log_group_it_names() {
    let (emulator, engine) = emulator_with_identity_and_logs();
    given_user_key(&engine);
    let group = "otlp-authorized";
    let elsewhere = "otlp-another-group";
    let ingest = json!(format!("{ACTION_PREFIX}:{EXPORT_ACTION}"));
    let writes = json!(LOG_WRITE_ACTIONS.to_vec());
    for held in [group, elsewhere] {
        let made = emulator
            .logs_call("CreateLogGroup", &json!({ "logGroupName": held }))
            .await;
        assert_eq!(
            made.status, 200,
            "the destination log group must be creatable, got {made:?}"
        );
    }

    // (case, the stream this row's export names, the document in force, whether it is taken)
    let rows: Vec<(&str, &str, Value, bool)> = vec![
        (
            "the ingest alone",
            "spans-ingest-only",
            policy(vec![allow_on(ingest.clone(), json!("*"))]),
            false,
        ),
        (
            "the log writes on every resource",
            "spans-any-resource",
            policy(vec![
                allow_on(ingest.clone(), json!("*")),
                allow_on(writes.clone(), json!("*")),
            ]),
            true,
        ),
        (
            "the log writes on the group and the streams under it",
            "spans-group-scoped",
            policy(vec![
                allow_on(ingest.clone(), json!("*")),
                allow_on(
                    writes.clone(),
                    json!([
                        logs::log_group_arn(DEFAULT_REGION, group, false),
                        logs::log_group_arn(DEFAULT_REGION, group, true),
                    ]),
                ),
            ]),
            true,
        ),
        (
            "the log writes on exactly the stream the export names",
            "spans-exact-stream",
            policy(vec![
                allow_on(ingest.clone(), json!("*")),
                allow_on(
                    writes.clone(),
                    json!(logs::log_stream_arn(
                        DEFAULT_REGION,
                        group,
                        "spans-exact-stream"
                    )),
                ),
            ]),
            true,
        ),
        (
            "the log writes on another group",
            "spans-elsewhere",
            policy(vec![
                allow_on(ingest.clone(), json!("*")),
                allow_on(
                    writes.clone(),
                    json!(logs::log_group_arn(DEFAULT_REGION, elsewhere, true)),
                ),
            ]),
            false,
        ),
        (
            "the put without the creation the stream it names needs",
            "spans-no-creation",
            policy(vec![
                allow_on(ingest.clone(), json!("*")),
                allow_on(json!(PUT_LOG_EVENTS), json!("*")),
            ]),
            false,
        ),
        (
            "a deny of the put beside an allow of everything",
            "spans-denied",
            policy(vec![
                allow_on(json!("*"), json!("*")),
                deny_on(json!(PUT_LOG_EVENTS), json!("*")),
            ]),
            false,
        ),
    ];

    for (index, (case, stream, document, taken)) in rows.into_iter().enumerate() {
        given_user_policy(&engine, Some(&document));
        let trace: [u8; 16] = [u8::try_from(index).expect("the index fits") + 0x70; 16];
        let span_id: [u8; 8] = [u8::try_from(index).expect("the index fits") + 0xa0; 8];
        let answered = emulator
            .post_bytes(
                USER_KEY_ID,
                EXPORT_PATH,
                PROTOBUF,
                &[(LOG_GROUP_HEADER, group), (LOG_STREAM_HEADER, stream)],
                export("checkout", vec![span(trace, span_id, Vec::new(), ENDED_NANOS)]),
            )
            .await;
        let events = emulator
            .logs_call("FilterLogEvents", &json!({ "logGroupName": group }))
            .await;
        let delivered: Vec<String> = array(&events.body, "events")
            .iter()
            .filter_map(|event| event.get("message").and_then(Value::as_str))
            .filter(|message| message.contains(&hex::encode(trace)))
            .map(str::to_string)
            .collect();
        let read = emulator
            .batch_get(std::slice::from_ref(&xray_trace_id(trace)), None)
            .await;
        if taken {
            assert_eq!(
                answered.status, 200,
                "case {case:?}: an export the policies allow must be taken, got {answered:?}"
            );
            assert_eq!(
                delivered.len(),
                1,
                "case {case:?}: the span must be delivered into the named group, got \
                 {delivered:?}"
            );
            assert_eq!(
                array(&read.body, "Traces").len(),
                1,
                "case {case:?}: the span must be ingested as a trace, got {:?}",
                read.body
            );
        } else {
            assert_eq!(
                (answered.status, answered.error_type.as_deref()),
                (400, Some(INVALID_REQUEST)),
                "case {case:?}: expected the log-group write refusal, got {answered:?}"
            );
            assert_eq!(
                rejected(&answered),
                LOG_WRITE_DENIED,
                "case {case:?}: expected the fixed sentence of the class, got {answered:?}"
            );
            assert!(
                delivered.is_empty(),
                "case {case:?}: a refused export writes nothing into the group, got \
                 {delivered:?}"
            );
            assert!(
                array(&read.body, "Traces").is_empty(),
                "case {case:?}: a refused export ingests nothing, got {:?}",
                read.body
            );
        }
    }
}

/// The media type the protocol's JSON encoding of an export is carried under, which OTLP/HTTP
/// defines beside the protobuf one.
const OTLP_JSON: &str = "application/json";

/// The header an exporter states the content codings its body travelled under in.
const CONTENT_ENCODING_HEADER: &str = "content-encoding";

/// `payload` as a gzip stream: what an exporter configured to compress its exports ships.
fn gzipped(payload: &[u8]) -> Vec<u8> {
    use std::io::Write as _;

    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(payload).expect("the payload compresses");
    encoder.finish().expect("the gzip stream")
}

/// RULE: a content coding is how an export TRAVELLED rather than part of what it says — "the
/// client MAY gzip the content and in that case MUST include `Content-Encoding: gzip` request
/// header" (the OpenTelemetry protocol) — so an export whose body is compressed carries exactly
/// the spans the same export sent uncompressed carries, and is taken in as those spans.
///
/// The rows span what the rule generalises over: which of the protocol's two encodings the body
/// is in, whether it travelled compressed at all, and how the request SPELLS the coding — on its
/// own, in another case, among a list of codings, and as repeated header fields.
#[tokio::test]
async fn a_compressed_export_carries_the_spans_the_uncompressed_one_does() {
    let xray = Xray::new();

    // (case, the media type the body is carried under, the codings stated, whether it is
    // compressed)
    let rows: Vec<(&str, &str, &[&str], bool)> = vec![
        ("the protobuf encoding, uncompressed", PROTOBUF, &[], false),
        ("the protobuf encoding, gzipped", PROTOBUF, &["gzip"], true),
        (
            "the coding named in another case",
            PROTOBUF,
            &["GZIP"],
            true,
        ),
        (
            "the coding named among a list",
            PROTOBUF,
            &["identity, gzip"],
            true,
        ),
        (
            "the coding named in repeated header fields",
            PROTOBUF,
            &["identity", "gzip"],
            true,
        ),
        ("the JSON encoding, uncompressed", OTLP_JSON, &[], false),
        ("the JSON encoding, gzipped", OTLP_JSON, &["gzip"], true),
    ];

    for (index, (case, content_type, codings, compress)) in rows.iter().enumerate() {
        let trace: [u8; 16] = [u8::try_from(index).expect("the index fits") + 0xc0; 16];
        let span_id: [u8; 8] = [u8::try_from(index).expect("the index fits") + 0xd0; 8];
        let spans = vec![span(trace, span_id, Vec::new(), ENDED_NANOS)];
        let document = if *content_type == OTLP_JSON {
            let request = ExportTraceServiceRequest {
                resource_spans: vec![ResourceSpans {
                    resource: Some(Resource {
                        attributes: vec![KeyValue {
                            key: "service.name".to_string(),
                            value: Some(AnyValue {
                                value: Some(any_value::Value::StringValue("checkout".to_string())),
                            }),
                            ..KeyValue::default()
                        }],
                        ..Resource::default()
                    }),
                    scope_spans: vec![ScopeSpans {
                        spans,
                        ..ScopeSpans::default()
                    }],
                    ..ResourceSpans::default()
                }],
            };
            serde_json::to_vec(&request).expect("the export encodes as the protocol's JSON")
        } else {
            export("checkout", spans)
        };
        let body = if *compress {
            gzipped(&document)
        } else {
            document
        };
        let headers: Vec<(&str, &str)> = codings
            .iter()
            .map(|coding| (CONTENT_ENCODING_HEADER, *coding))
            .collect();

        let answered = xray
            .post_bytes(
                DEFAULT_ACCESS_KEY_ID,
                EXPORT_PATH,
                content_type,
                &headers,
                body,
            )
            .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: the export must be taken whichever coding it travelled under, got \
             {answered:?}"
        );
        assert!(
            exported(&answered).partial_success.is_none(),
            "case {case:?}: the span was accepted, so no partial success is reported, got \
             {answered:?}"
        );

        // The span is the segment it records, read back through the API: a body read as the
        // octets it travelled as would have carried no span at all.
        let id = xray_trace_id(trace);
        let read = xray.batch_get(std::slice::from_ref(&id), None).await;
        let traces = array(&read.body, "Traces");
        assert_eq!(
            traces.len(),
            1,
            "case {case:?}: the exported span must be readable as one trace, got {:?}",
            read.body
        );
        let document: Value = array(&traces[0], "Segments")
            .first()
            .and_then(|segment| segment.get("Document"))
            .and_then(Value::as_str)
            .map(|document| serde_json::from_str(document).expect("a stored JSON document"))
            .unwrap_or(Value::Null);
        assert_eq!(
            (
                document.get("name").and_then(Value::as_str),
                document.get("trace_id").and_then(Value::as_str),
                document.get("start_time").and_then(Value::as_f64),
                document.get("end_time").and_then(Value::as_f64),
            ),
            (
                Some("checkout"),
                Some(id.as_str()),
                Some(1_700_000_400.0),
                Some(1_700_000_401.5),
            ),
            "case {case:?}: the stored segment must carry what the span recorded, got {document}"
        );
    }
}
