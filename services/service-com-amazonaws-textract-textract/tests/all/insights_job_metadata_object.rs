// SPDX-License-Identifier: CC0-1.0

//! What a document insights job LEAVES BEHIND for the caller that only holds its `JobArn`:
//! the job-metadata object, and the objects it indexes.
//!
//! THE RULE UNDER TEST: once a job reaches a terminal status, the metadata document under
//! the location the request named is an object the caller can fetch, and every claim it
//! makes is backed by state — it names the job's own identifier, records that the asset was
//! processed, reports each asset with the Amazon S3 location that asset was READ from, and
//! reports for each segment of it whether a blueprint extracted it, naming the custom
//! extraction's own object only where one did. Every path it names is an object the job
//! really wrote, and each of those objects is stored with no media type of its own, so the
//! object store serves them under its documented default.
//!
//! The rows differ along what the rule generalises over: whether a blueprint was in play
//! (so whether there is a custom extraction to name), where under the bucket the results
//! were asked for (a nested prefix or the bucket root), and which object the document was
//! read from.

use std::time::{Duration, Instant};

use image::ImageFormat;
use serde_json::{json, Value};
use service_com_amazonaws_textract_textract::state::{insights, intelligence};
use smithy_server_runtime::MultiServiceRouter;

use crate::raster_documents::{encode, render, Paper};
use crate::s3_sourced_documents::{call, emulator, given_bucket, given_object, BUCKET};

/// The Region both services are addressed in, as `crate::s3_sourced_documents` addresses
/// them.
const REGION: &str = "us-east-1";

/// A SigV4 credential scope naming Amazon S3, which is what routes a raw request to the
/// object store. No authenticator is registered, so the signature is never checked.
const S3_AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/s3/aws4_request, \
     SignedHeaders=host, Signature=0000";

/// The media type Amazon S3 reports for an object stored by a write that declared none
/// (`services/service-com-amazonaws-s3-amazons3/src/state/refusals.rs`,
/// `DEFAULT_CONTENT_TYPE`).
const STORE_DEFAULT_MEDIA_TYPE: &str = "binary/octet-stream";

/// How long a poll loop waits for a job's completion to be reported before calling it a
/// defect. Generous on purpose: nothing here asserts on how long anything took.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How often the loop looks again. The loop waits for the CONDITION, not for a time.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The lines every staged page is drawn from: labelled fields, so a blueprint has something
/// to extract.
const PAGE_LINES: &[&str] = &["INVOICE NUMBER: 7781", "TOTAL AMOUNT: 1250.00"];

/// The paper the staged page is drawn on: large enough for the recogniser to read the
/// characters back.
fn paper() -> Paper {
    Paper {
        scale: 4,
        ..Paper::plain()
    }
}

fn string_member(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// One raw path-style `GetObject` against the emulator's Amazon S3 front door: the status,
/// the response headers a reader sees, and the object's own bytes.
async fn s3_get(router: &MultiServiceRouter, key: &str) -> (u16, Vec<(String, String)>, Vec<u8>) {
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("https://s3.{REGION}.amazonaws.com/{BUCKET}/{key}"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", S3_AUTHORIZATION)
        .body(bytes::Bytes::new())
        .expect("the request builds");
    let response = router.dispatch(request).await;
    let headers = response
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_ascii_lowercase(),
                value.to_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    (response.status().as_u16(), headers, response.body().to_vec())
}

/// The value of one response header, when the answer carried it.
fn header(headers: &[(String, String)], name: &str) -> Option<String> {
    headers
        .iter()
        .find(|(header, _)| header == name)
        .map(|(_, value)| value.clone())
}

/// `StartDocumentInsights`, and the `JobArn` it minted.
async fn start_job(router: &MultiServiceRouter, case: &str, request: &Value) -> String {
    let (status, body) = call(router, "StartDocumentInsights", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartDocumentInsights must succeed, got {status} with {body}"
    );
    string_member(&body, "JobArn")
}

/// The identifier a `JobArn` carries, which is what names the objects the job wrote.
fn job_id_of(job_arn: &str) -> String {
    job_arn.rsplit('/').next().unwrap_or_default().to_string()
}

/// Look again at `job_arn` until its completion is reported, and hand back that answer.
async fn settled(router: &MultiServiceRouter, case: &str, job_arn: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = call(router, "GetDocumentInsights", &json!({ "JobArn": job_arn })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetDocumentInsights must succeed, got {status} with {body}"
        );
        if body.get("Status").and_then(Value::as_str) != Some(intelligence::JOB_STATUS_IN_PROGRESS)
        {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the job never reported its completion, last answer {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// `CreateProject`, and the `ProjectArn` it minted.
async fn create_project(router: &MultiServiceRouter, case: &str, request: &Value) -> String {
    let (status, body) = call(router, "CreateProject", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateProject must succeed, got {status} with {body}"
    );
    string_member(&body, "ProjectArn")
}

/// One row: where the document was read from, where the results were asked for, and whether
/// a blueprint was in play.
struct Case {
    name: &'static str,
    /// The key the page is staged under.
    input_key: &'static str,
    /// The path under the bucket the `OutputConfiguration` names, empty for the bucket root.
    output_prefix: &'static str,
    /// Whether the job runs under a blueprint, so whether a custom extraction is produced.
    under_a_blueprint: bool,
}

/// The key one of the job's output objects takes under this row's output location.
fn output_key(case: &Case, job_id: &str, object: &str) -> String {
    if case.output_prefix.is_empty() {
        format!("{job_id}/{object}")
    } else {
        format!("{}/{job_id}/{object}", case.output_prefix)
    }
}

/// The `s3://` URI of that object.
fn output_uri(case: &Case, job_id: &str, object: &str) -> String {
    format!("s3://{BUCKET}/{}", output_key(case, job_id, object))
}

/// RULE: a job that reached a terminal status has left its metadata document at
/// `<output-prefix>/<jobId>/job_metadata.json`, and that document indexes the job's own
/// outputs and names where the asset was read from.
#[tokio::test]
async fn a_finished_jobs_metadata_object_indexes_what_the_job_really_wrote() {
    let cases = [
        Case {
            name: "a blueprint, results under a nested prefix",
            input_key: "documents/invoice.png",
            output_prefix: "out/nested",
            under_a_blueprint: true,
        },
        Case {
            name: "a blueprint, results at the bucket root",
            input_key: "documents/rooted/invoice.png",
            output_prefix: "",
            under_a_blueprint: true,
        },
        Case {
            name: "no blueprint, results under a prefix",
            input_key: "documents/plain.png",
            output_prefix: "out",
            under_a_blueprint: false,
        },
    ];

    let router = emulator();
    given_bucket(&router).await;
    let page = encode(&render(PAGE_LINES, paper()), ImageFormat::Png);
    for case in &cases {
        given_object(&router, case.input_key, &page).await;
    }
    // The published blueprint the matching rows run under: one of the catalogue this
    // service publishes, so no row depends on a blueprint of its own making.
    let published = intelligence::PUBLIC_BLUEPRINTS
        .iter()
        .find(|entry| entry.blueprint_name == "public-invoice")
        .expect("the published catalogue names an invoice blueprint");
    let blueprint_arn = intelligence::public_blueprint_arn(REGION, published.blueprint_name);

    for case in &cases {
        let mut request = json!({
            "InputConfiguration": { "S3Uri": format!("s3://{BUCKET}/{}", case.input_key) },
            "OutputConfiguration": {
                "S3Uri": if case.output_prefix.is_empty() {
                    format!("s3://{BUCKET}")
                } else {
                    format!("s3://{BUCKET}/{}", case.output_prefix)
                },
            },
        });
        if case.under_a_blueprint {
            request["Blueprints"] = json!([{ "BlueprintArn": blueprint_arn.clone() }]);
        } else {
            // A job runs under a project or a set of blueprints: a row with no blueprint
            // still needs a configuration, so it runs under a project that associates none.
            let project = create_project(
                &router,
                case.name,
                &json!({
                    "ProjectName": format!("insights-{}", case.input_key.len()),
                    // `ExtractionConfiguration` is required of every project; this one asks
                    // for the levels and the text rendering the default extraction asks for.
                    "ExtractionConfiguration": {
                        "BoundingBox": { "State": "ENABLED" },
                        "Granularity": { "Types": ["DOCUMENT", "PAGE", "LINE", "WORD"] },
                        "OutputFormat": {
                            "AdditionalFileFormat": { "State": "DISABLED" },
                            "TextFormat": { "Types": ["PLAIN_TEXT"] },
                        },
                    },
                }),
            )
            .await;
            request["ProjectArn"] = json!(project);
        }
        let job_arn = start_job(&router, case.name, &request).await;
        let job_id = job_id_of(&job_arn);
        let answer = settled(&router, case.name, &job_arn).await;
        assert_eq!(
            answer.get("Status").and_then(Value::as_str),
            Some(intelligence::JOB_STATUS_SUCCEEDED),
            "case {:?}: the job must run to completion, got {answer}",
            case.name
        );

        // The metadata object lives where the job reported it, and is served as the object
        // it is rather than as an error document.
        let metadata_key = output_key(case, &job_id, insights::JOB_METADATA_OBJECT);
        assert_eq!(
            answer
                .get("OutputConfiguration")
                .map(|output| string_member(output, "S3Uri")),
            Some(format!("s3://{BUCKET}/{metadata_key}")),
            "case {:?}: the job must report the metadata object it wrote, got {answer}",
            case.name
        );
        let (status, headers, body) = s3_get(&router, &metadata_key).await;
        assert_eq!(
            status, 200,
            "case {:?}: the metadata object {metadata_key:?} must be fetchable, got HTTP \
             {status}",
            case.name
        );
        // A job declares no media type for its output, so the store reports its own default
        // and the usual object headers come with it.
        assert_eq!(
            header(&headers, "content-type"),
            Some(STORE_DEFAULT_MEDIA_TYPE.to_string()),
            "case {:?}: expected the store's default media type, got {:?}",
            case.name,
            header(&headers, "content-type")
        );
        assert_eq!(
            header(&headers, "accept-ranges"),
            Some("bytes".to_string()),
            "case {:?}: expected the object's range header, got {:?}",
            case.name,
            header(&headers, "accept-ranges")
        );
        for name in ["etag", "last-modified"] {
            assert!(
                header(&headers, name).is_some_and(|value| !value.is_empty()),
                "case {:?}: the object answer must carry {name}, got {headers:?}",
                case.name
            );
        }

        let metadata = serde_json::from_slice::<Value>(&body).unwrap_or_else(|error| {
            panic!(
                "case {:?}: the metadata must be the JSON document it is: {error}",
                case.name
            )
        });
        assert_eq!(
            string_member(&metadata, "job_id"),
            job_id,
            "case {:?}: the metadata names the job's own identifier, got {metadata}",
            case.name
        );
        assert_eq!(
            string_member(&metadata, "job_status"),
            insights::JOB_METADATA_STATUS_PROCESSED,
            "case {:?}: the metadata records that the asset was processed, got {metadata}",
            case.name
        );

        // One entry per asset: a submit names one input object, so one asset, reported with
        // the location it was read from.
        let assets = metadata
            .get("output_metadata")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            assets.len(),
            1,
            "case {:?}: one submitted object is one asset, got {metadata}",
            case.name
        );
        let asset = &assets[0];
        assert_eq!(
            asset.get("asset_id").and_then(Value::as_i64),
            Some(0),
            "case {:?}: the one asset is indexed from zero, got {metadata}",
            case.name
        );
        assert_eq!(
            asset.get("asset_input_path"),
            Some(&json!({ "s3_bucket": BUCKET, "s3_key": case.input_key })),
            "case {:?}: the asset names where it was read from, got {metadata}",
            case.name
        );

        let segments = asset
            .get("segment_metadata")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            segments.len(),
            1,
            "case {:?}: the asset has the one segment, got {metadata}",
            case.name
        );
        let segment = &segments[0];
        let expected_status = if case.under_a_blueprint {
            insights::CUSTOM_STATUS_MATCH
        } else {
            insights::CUSTOM_STATUS_NO_MATCH
        };
        assert_eq!(
            string_member(segment, "custom_status"),
            expected_status,
            "case {:?}: the segment reports whether a blueprint extracted it, got {metadata}",
            case.name
        );
        let custom_uri = output_uri(case, &job_id, insights::CUSTOM_OUTPUT_OBJECT);
        assert_eq!(
            segment.get("custom_path").and_then(Value::as_str),
            case.under_a_blueprint.then_some(custom_uri.as_str()),
            "case {:?}: the custom extraction is named exactly where one was produced, got \
             {metadata}",
            case.name
        );

        // Every path the metadata names is an object that is really there — and the object
        // it does NOT name is really absent, rather than unnamed and present.
        let mut named: Vec<String> = vec![string_member(segment, "standard_path")];
        if case.under_a_blueprint {
            named.push(custom_uri.clone());
        }
        for uri in &named {
            let key = uri
                .strip_prefix(&format!("s3://{BUCKET}/"))
                .unwrap_or_default();
            assert!(!key.is_empty(), "case {:?}: {uri:?} names no key", case.name);
            let (status, _, _) = s3_get(&router, key).await;
            assert_eq!(
                status, 200,
                "case {:?}: the path {uri:?} the metadata names must hold an object, got HTTP \
                 {status}",
                case.name
            );
        }
        if !case.under_a_blueprint {
            let (status, _, _) = s3_get(
                &router,
                &output_key(case, &job_id, insights::CUSTOM_OUTPUT_OBJECT),
            )
            .await;
            assert_eq!(
                status, 404,
                "case {:?}: a job no blueprint extracted writes no custom output, got HTTP \
                 {status}",
                case.name
            );
        }
    }
}
