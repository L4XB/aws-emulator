// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the OTLP logs endpoint's CREDENTIALS and for the LARGE LOG OBJECTS an
//! oversized record is split into.
//!
//! The rules under test:
//!
//! * `POST /v1/logs` is served on this service's own endpoint, so it takes either credential an
//!   AWS endpoint takes: a SigV4 signature, exactly as every modelled operation of this service
//!   does — nothing of a bearer credential is asked of such a request, so no log group has to
//!   have bearer token authentication enabled for one — or a CloudWatch Logs API key presented
//!   as a bearer token, which the endpoint verifies itself and which a log group must have
//!   enabled. A request presenting neither authenticates nothing and is refused.
//! * "when log events contain fields that would cause the total event size to exceed 1MB […]
//!   the excess portions are stored as Large Log Objects (LLOs) and these fields are processed
//!   separately and LLO reference system fields (in the format `@ptr.$[path.to.field]`) are
//!   added" (`GetLogObject`): a record past that ceiling is neither refused nor stored whole —
//!   the fields that take it past keep what fits, closed by the marker saying they were cut,
//!   each excess portion becomes one large log object, and the reference field named for that
//!   field's path carries the `logObjectPointer` `GetLogObject` streams the object back under.
//!
//! The credential table spans what the rule generalises over: which credential is presented
//! (a signature, an API key, another scheme, none at all) against what the destination states
//! about bearer token authentication (enabled, never enabled). The split table spans WHICH
//! field takes the record past the ceiling (its body, one of its attributes, both at once) and
//! a record inside the ceiling, which is split at nothing.
//!
//! Each case drives the surface the way a client does — a `POST` through the router that mounts
//! the service — and reads what was ingested back through `GetLogEvents` and `GetLogObject`, so
//! a record that was not stored, and an object no pointer resolves to, cannot pass. The
//! SIGNATURE itself is the front door's to verify and is not what these cases assert: the
//! router they run on verifies none, exactly as it verifies none for the modelled operations
//! the other suites drive.

use serde_json::{json, Value};

use crate::delivery_identity_authorization::Emulator;
use crate::harness::now_ms;
use crate::http_ingestion_endpoints::{
    api_key, ingestible_group, stored, LOGS_API_KEY_SERVICE,
};
use crate::live_tail_sessions::decode_frames;

/// The path the OpenTelemetry form is served at. Stated here independently of the crate under
/// test.
const OTLP_PATH: &str = "/v1/logs";

/// The headers a client names its destination in.
const LOG_GROUP_HEADER: &str = "x-aws-log-group";
const LOG_STREAM_HEADER: &str = "x-aws-log-stream";

/// The Region the credential scopes below name.
const REGION: &str = "us-west-2";

/// A SigV4 `Authorization` header, as a client that signs its post sends one: the algorithm,
/// the credential scope this service reads the caller and the Region from, and a signature.
fn sigv4_credential() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/logs/aws4_request, \
         SignedHeaders=host;x-aws-log-group;x-aws-log-stream, Signature=0123456789abcdef"
    )
}

/// The largest single log event CloudWatch Logs holds. Source: `PutLogEvents` — "Each log
/// event can be no larger than 1 MB." Stated here independently of the crate under test.
const MAX_LOG_EVENT_BYTES: usize = 1_048_576;

/// What a TRUNCATED field closes with, in place of the portion that moved into a large log
/// object.
const TRUNCATION_MARK: &str = "...[TRUNCATED]";

/// Nanoseconds in one millisecond, the factor between the unit an OTLP log record states its
/// instant in and the one a log event's timestamp is counted in.
const NANOS_PER_MILLI: i64 = 1_000_000;

/// One OTLP logs export document in the protocol's JSON encoding, carrying one log record with
/// `body` and `attributes`.
fn export_document(at_ms: i64, body: &str, attributes: &[(&str, String)]) -> String {
    let attributes: Vec<Value> = attributes
        .iter()
        .map(|(key, value)| json!({"key": key, "value": {"stringValue": value}}))
        .collect();
    json!({
        "resourceLogs": [{
            "scopeLogs": [{
                "logRecords": [{
                    "timeUnixNano": (at_ms * NANOS_PER_MILLI).to_string(),
                    "body": {"stringValue": body},
                    "attributes": attributes,
                }],
            }],
        }],
    })
    .to_string()
}

/// POST one export document to the OTLP endpoint, addressed to `group`/`stream` in the headers
/// an OTLP client names its destination in, presenting `credential` where one is given.
async fn post(
    aws: &Emulator,
    group: &str,
    stream: &str,
    credential: Option<&str>,
    body: &str,
) -> (u16, bytes::Bytes) {
    let mut request = http::Request::builder()
        .method("POST")
        .uri(OTLP_PATH)
        .header("content-type", "application/json")
        .header(LOG_GROUP_HEADER, group)
        .header(LOG_STREAM_HEADER, stream);
    if let Some(credential) = credential {
        request = request.header("authorization", credential);
    }
    let request = request
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed export request");
    aws.answered(request).await
}

/// RULE: the OTLP endpoint takes either credential an AWS endpoint takes, and a request
/// presenting neither authenticates nothing.
#[tokio::test]
async fn the_otlp_endpoint_takes_either_credential_an_aws_endpoint_takes() {
    let aws = Emulator::new();
    let key = api_key(&aws, "otlp-signed-writer", LOGS_API_KEY_SERVICE).await;
    let bearer = format!("Bearer {}", key.secret);
    let signature = sigv4_credential();
    let stream = "stream";
    let at = now_ms() - 60 * 1_000;

    // (case, whether the group enabled bearer token authentication, the credential, the status)
    let rows: Vec<(&str, bool, Option<&str>, u16)> = vec![
        (
            "a SigV4 signature, on a group that never enabled bearer token authentication",
            false,
            Some(signature.as_str()),
            200,
        ),
        (
            "a SigV4 signature, on a group that enabled it",
            true,
            Some(signature.as_str()),
            200,
        ),
        (
            "a CloudWatch Logs API key, on a group that enabled it",
            true,
            Some(bearer.as_str()),
            200,
        ),
        (
            "a CloudWatch Logs API key, on a group that never enabled it",
            false,
            Some(bearer.as_str()),
            403,
        ),
        ("another authentication scheme", true, Some("Basic dXNlcjo="), 403),
        ("no credential at all", true, None, 403),
    ];

    for (index, (case, enabled, credential, expected)) in rows.iter().enumerate() {
        let group = format!("otlp-credential-{index}");
        if *enabled {
            ingestible_group(&aws, &group, stream, None).await;
        } else {
            aws.ok("CreateLogGroup", &json!({"logGroupName": group}))
                .await;
            aws.ok(
                "CreateLogStream",
                &json!({"logGroupName": group, "logStreamName": stream}),
            )
            .await;
        }
        let (status, answered) = post(
            &aws,
            &group,
            stream,
            *credential,
            &export_document(at, case, &[]),
        )
        .await;
        assert_eq!(
            status,
            *expected,
            "case {case:?}: expected HTTP {expected}, got {status} with {:?}",
            String::from_utf8_lossy(&answered)
        );
        let read_back = stored(&aws, &group, stream).await;
        let ingested = if *expected == 200 {
            vec![json!({
                "timeUnixNano": (at * NANOS_PER_MILLI).to_string(),
                "body": case,
                "attributes": {},
            })
            .to_string()]
        } else {
            Vec::new()
        };
        assert_eq!(
            read_back, ingested,
            "case {case:?}: expected {ingested:?} in the stream, got {read_back:?}"
        );
    }
}

/// One row of the split table: the case, the record's body, its attributes, and the paths of
/// the fields that must have moved into a large log object.
type SplitRow = (
    &'static str,
    String,
    Vec<(&'static str, String)>,
    Vec<&'static str>,
);

/// RULE: a record whose fields take it past the largest log event is stored with those fields
/// truncated and one reference field each, whose pointer `GetLogObject` resolves to the excess
/// portion — so the kept part and the object are together the field the client logged.
#[tokio::test]
async fn a_record_past_the_largest_log_event_is_split_into_large_log_objects() {
    let aws = Emulator::new();
    let key = api_key(&aws, "otlp-large-writer", LOGS_API_KEY_SERVICE).await;
    let credential = format!("Bearer {}", key.secret);
    let stream = "stream";
    let at = now_ms() - 60 * 1_000;

    let small = "a line that fits".to_string();
    let wide = "W".repeat(MAX_LOG_EVENT_BYTES + 4_096);
    // (case, the record's body, its attributes, the paths whose fields must have moved)
    let rows: Vec<SplitRow> = vec![
        (
            "a record inside the ceiling",
            small.clone(),
            vec![("probe", small.clone())],
            Vec::new(),
        ),
        (
            "an oversized body",
            wide.clone(),
            vec![("probe", small.clone())],
            vec!["body"],
        ),
        (
            "an oversized attribute",
            small.clone(),
            vec![("payload", wide.clone())],
            vec!["attributes.payload"],
        ),
        (
            "an oversized body beside an oversized attribute",
            wide.clone(),
            vec![("payload", wide.clone())],
            vec!["attributes.payload", "body"],
        ),
    ];

    for (index, (case, body, attributes, moved)) in rows.iter().enumerate() {
        let group = format!("otlp-large-{index}");
        ingestible_group(&aws, &group, stream, None).await;
        let (status, answered) = post(
            &aws,
            &group,
            stream,
            Some(&credential),
            &export_document(at, body, attributes),
        )
        .await;
        assert_eq!(
            status,
            200,
            "case {case:?}: a record past the ceiling is split, not refused, got {status} with \
             {:?}",
            String::from_utf8_lossy(&answered)
        );

        let read_back = stored(&aws, &group, stream).await;
        let [held] = &read_back[..] else {
            panic!("case {case:?}: expected the one record in the stream, got {read_back:?}");
        };
        assert!(
            held.len() <= MAX_LOG_EVENT_BYTES,
            "case {case:?}: the stored event must fit {MAX_LOG_EVENT_BYTES} bytes, got {}",
            held.len()
        );
        let event: Value = serde_json::from_str(held)
            .unwrap_or_else(|error| panic!("case {case:?}: the stored record is JSON: {error}"));

        // The reference fields the record carries are exactly the paths that moved.
        let mut references: Vec<String> = event
            .as_object()
            .map(|object| {
                object
                    .keys()
                    .filter(|member| member.starts_with("@ptr."))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        references.sort();
        let expected: Vec<String> = moved.iter().map(|path| reference_field(path)).collect();
        assert_eq!(
            references, expected,
            "case {case:?}: expected the reference fields {expected:?}, got {references:?}"
        );

        for path in moved {
            let logged = match *path {
                "body" => body.clone(),
                other => attributes
                    .iter()
                    .find(|(key, _)| other == format!("attributes.{key}"))
                    .map(|(_, value)| value.clone())
                    .unwrap_or_else(|| panic!("case {case:?}: {other} is a field of the record")),
            };
            let kept = field_at(case, &event, path);
            assert!(
                kept.ends_with(TRUNCATION_MARK),
                "case {case:?}: the field at {path} says it was cut, got {:?}",
                &kept[kept.len().saturating_sub(32)..]
            );
            let pointer = event
                .get(reference_field(path))
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: {path} carries a pointer, got {event}"));
            let object = fetched_object(&aws, case, pointer).await;
            let whole = format!(
                "{}{object}",
                kept.strip_suffix(TRUNCATION_MARK).unwrap_or_default()
            );
            assert_eq!(
                whole, logged,
                "case {case:?}: the kept part of {path} and the object it points at are the \
                 field the client logged, got {} bytes against {}",
                whole.len(),
                logged.len()
            );
        }

        // A field that fits is stored whole, and the record keeps every other member.
        if moved.is_empty() {
            assert_eq!(
                field_at(case, &event, "body"),
                *body,
                "case {case:?}: a body inside the ceiling is stored whole"
            );
            assert_eq!(
                field_at(case, &event, "attributes.probe"),
                small,
                "case {case:?}: an attribute inside the ceiling is stored whole"
            );
        }
    }
}

/// The reference field that stands for the field at `path`, as `GetLogObject` publishes the
/// format: `@ptr.` and that field's own selector, each segment of the path in brackets. Stated
/// here independently of the crate under test.
fn reference_field(path: &str) -> String {
    let selected: String = path
        .split('.')
        .map(|segment| format!("['{segment}']"))
        .collect();
    format!("@ptr.${selected}")
}

/// The value the stored record holds at `path`: its `body`, or one of its attributes.
fn field_at(case: &str, event: &Value, path: &str) -> String {
    let held = match path.split_once('.') {
        Some(("attributes", key)) => event.get("attributes").and_then(|map| map.get(key)),
        _ => event.get(path),
    };
    held.and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: the record holds text at {path}, got {event}"))
        .to_string()
}

/// The bytes `GetLogObject` streams back for `pointer`, read off the event stream the way an
/// SDK's decoder reads one: the `data` of every `fields` event, in order.
async fn fetched_object(aws: &Emulator, case: &str, pointer: &str) -> String {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", "Logs_20140328.GetLogObject")
        .header("authorization", sigv4_credential())
        .body(bytes::Bytes::from(
            json!({"logObjectPointer": pointer}).to_string(),
        ))
        .expect("a well-formed GetLogObject request");
    let (status, payload) = aws.answered(request).await;
    assert_eq!(
        status,
        200,
        "case {case:?}: a pointer the ingestion minted resolves, got {status} with {:?}",
        String::from_utf8_lossy(&payload)
    );
    decode_frames(case, &payload)
        .iter()
        .filter(|frame| frame.event_type == "fields")
        .map(|frame| {
            let data = frame
                .payload
                .get("data")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: a fields event carries data, got {}", frame.payload)
                });
            let bytes = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, data)
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: a blob travels as base64: {error}")
                });
            String::from_utf8(bytes)
                .unwrap_or_else(|error| panic!("case {case:?}: the object is text: {error}"))
        })
        .collect()
}
