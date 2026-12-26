// SPDX-License-Identifier: CC0-1.0

//! The HTTP ingestion endpoints served a request whose BODY travelled COMPRESSED.
//!
//! The rule under test: a content coding is how a body TRAVELLED rather than part of what it
//! says, so a request that compresses its body and states the coding it applied carries
//! exactly the records the same request sent uncompressed carries — the OpenTelemetry
//! protocol has an exporter compress an export that way ("the client MAY gzip the content and
//! in that case MUST include `Content-Encoding: gzip` request header"), which is what a
//! collector configured to compress its exports ships, and a client of either record-shaped
//! form compresses a batch the same way.
//!
//! The cases span what the rule generalises over: WHICH form the body is in (the log
//! collector's record, the structured JSON record, and the OpenTelemetry export document) and
//! how the request SPELLS the coding — on its own, in another case, among a list of codings,
//! and as repeated header fields. Each compressed request ships the very bytes an uncompressed
//! one of the same case shipped, and what each ingested is read back through `GetLogEvents`
//! and compared with what the uncompressed one ingested, so a body read as the octets it
//! travelled as cannot pass.

use serde_json::json;

use crate::delivery_identity_authorization::{form_encode, Emulator};
use crate::harness::now_ms;
use crate::http_ingestion_endpoints::{
    api_key, ingestible_group, stored, COLLECTOR_PATH, LOGS_API_KEY_SERVICE, STRUCTURED_JSON_PATH,
};

/// The path the OpenTelemetry form is served at. Stated here independently of the crate under
/// test.
const OTLP_PATH: &str = "/v1/logs";

/// The header a client names the codings its body travelled under in.
const CONTENT_ENCODING_HEADER: &str = "content-encoding";

/// Nanoseconds in one millisecond, the factor between the unit an OTLP log record states its
/// instant in and the one a log event's timestamp is counted in.
const NANOS_PER_MILLI: i64 = 1_000_000;

/// `payload` as a gzip stream: what a client that compresses its request body ships.
fn gzipped(payload: &[u8]) -> Vec<u8> {
    use std::io::Write as _;

    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(payload).expect("the payload compresses");
    encoder.finish().expect("the gzip stream")
}

/// The body one form of this surface carries `message` as, stating `stamp` as the instant the
/// record carries — so the compressed and the uncompressed shipping of one case's body are the
/// very same bytes.
fn body_for(path: &str, stamp: i64, message: &str) -> String {
    if path == COLLECTOR_PATH {
        return json!({"time": stamp / 1_000, "event": message}).to_string();
    }
    if path == STRUCTURED_JSON_PATH {
        return json!({"timestamp": stamp, "message": message}).to_string();
    }
    json!({
        "resourceLogs": [{
            "scopeLogs": [{
                "logRecords": [{
                    "timeUnixNano": (stamp * NANOS_PER_MILLI).to_string(),
                    "body": {"stringValue": message},
                }],
            }],
        }],
    })
    .to_string()
}

/// POST `body` to `path`, addressed to `group`/`stream` in the query string, presenting
/// `credential` as a bearer token and stating one `Content-Encoding` header field per entry of
/// `codings`.
async fn post_encoded(
    aws: &Emulator,
    path: &str,
    group: &str,
    stream: &str,
    credential: &str,
    codings: &[&str],
    body: Vec<u8>,
) -> (u16, bytes::Bytes) {
    let uri = format!(
        "{path}?logGroup={}&logStream={}",
        form_encode(group),
        form_encode(stream)
    );
    let mut request = http::Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", "application/json")
        .header("content-length", body.len().to_string())
        .header("authorization", credential);
    for coding in codings {
        request = request.header(CONTENT_ENCODING_HEADER, *coding);
    }
    let request = request
        .body(bytes::Bytes::from(body))
        .expect("a well-formed ingestion request");
    aws.answered(request).await
}

/// Ship `body` to `path` under `codings`, into a destination of this case's own, and answer
/// the records that destination holds afterwards.
async fn ingested(
    aws: &Emulator,
    case: &str,
    group: &str,
    path: &str,
    credential: &str,
    codings: &[&str],
    body: Vec<u8>,
) -> Vec<String> {
    let stream = "stream";
    ingestible_group(aws, group, stream, None).await;
    let (status, answered) = post_encoded(aws, path, group, stream, credential, codings, body).await;
    assert_eq!(
        status,
        200,
        "case {case:?}: expected the batch to be ingested, got {status} {:?}",
        String::from_utf8_lossy(&answered)
    );
    stored(aws, group, stream).await
}

/// RULE: a request to an HTTP ingestion endpoint is read with the content coding it declares
/// undone, so a compressed body carries the same records the uncompressed one does, whichever
/// form the body is in and however the request spells the coding.
#[tokio::test]
async fn a_compressed_body_carries_the_records_the_uncompressed_one_does() {
    let aws = Emulator::new();
    let key = api_key(&aws, "compressed-body-writer", LOGS_API_KEY_SERVICE).await;
    let credential = format!("Bearer {}", key.secret);
    // An instant inside the ingestion window, stated by every record so that the two
    // shippings of one case's body are identical bytes.
    let stamp = now_ms() - 60 * 1_000;

    // (the form the body is in, the name this suite calls it by)
    let forms = [
        (COLLECTOR_PATH, "the log collector form"),
        (STRUCTURED_JSON_PATH, "the structured JSON form"),
        (OTLP_PATH, "the OpenTelemetry form"),
    ];
    // How a request that compressed its body SPELLS the coding it applied.
    let spellings: [(&str, &[&str]); 4] = [
        ("the coding on its own", &["gzip"]),
        ("the coding in another case", &["GZIP"]),
        ("the coding among a list", &["identity, gzip"]),
        ("the coding in repeated header fields", &["identity", "gzip"]),
    ];

    for (form_index, (path, form)) in forms.into_iter().enumerate() {
        let message = format!("a record shipped to {form}");
        let document = body_for(path, stamp, &message);
        // What the SAME body ingests when it travels uncompressed, which is what every
        // compressed shipping of it must ingest too.
        let uncompressed = ingested(
            &aws,
            &format!("{form}, uncompressed"),
            &format!("compressed-body-{form_index}-plain"),
            path,
            &credential,
            &[],
            document.as_bytes().to_vec(),
        )
        .await;
        assert!(
            uncompressed.len() == 1 && uncompressed[0].contains(&message),
            "case {form:?}: the uncompressed body must ingest its one record, got \
             {uncompressed:?}"
        );

        for (spelling_index, (spelling, codings)) in spellings.into_iter().enumerate() {
            let case = format!("{form}, gzipped, {spelling}");
            let read = ingested(
                &aws,
                &case,
                &format!("compressed-body-{form_index}-{spelling_index}"),
                path,
                &credential,
                codings,
                gzipped(document.as_bytes()),
            )
            .await;
            assert_eq!(
                read, uncompressed,
                "case {case:?}: expected the records the uncompressed body carries \
                 ({uncompressed:?}), got {read:?}"
            );
        }
    }
}
