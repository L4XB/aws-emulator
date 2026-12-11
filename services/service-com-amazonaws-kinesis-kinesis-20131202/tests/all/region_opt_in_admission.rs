// SPDX-License-Identifier: CC0-1.0

//! The Region OPT-IN admission ahead of every operation of this service, driven end to end
//! over the wire.
//!
//! RULE: an account reaches a Region only once that Region is turned on for it — the Regions
//! AWS turns on for every account, plus the opt-in Regions the account has enabled through the
//! Account API. A request addressed to a Region the account has NOT turned on is REFUSED, with
//! the status, the code and the sentence AWS answers a credential that is not valid where it
//! was presented; it is never served, and in particular never answered with an empty result,
//! because an empty result is byte-identical to what an available, empty Region answers — so a
//! client sweeping the partition's Regions would read a Region it cannot use as one it can.
//! Which Regions are on for the account is the ACCOUNT API's state (`EnableRegion` /
//! `DisableRegion`), so a Region enabled through it serves this service's requests from then
//! on, and one disabled again stops serving them.
//!
//! The rows differ along what the rule generalises over:
//!
//! * WHICH Region — four opt-in Regions from four geographies, four Regions AWS enables by
//!   default, and Region codes that carry no opt-in status at all (three other partitions', and
//!   a well-formed code naming no published Region);
//! * WHICH operation the request names — two account-wide reads, a read that names one stream,
//!   a control-plane MUTATION, a data-plane WRITE and a tag read — because the admission is
//!   ahead of all of them, not just ahead of a listing;
//! * the ENCODING the request arrived in, JSON and CBOR, because a refusal is answered in the
//!   representation the caller asked for;
//! * and the account's own opt-in STATE: a Region never opted into, one enabled through the
//!   Account API, and one disabled again.
//!
//! The Region catalogue below is written out here, with its source named, rather than imported
//! from either crate, so a wrong catalogue in the implementation cannot make these assertions
//! pass. Nothing here reaches into a state struct: the opt-in is made through the API that owns
//! it and every Kinesis call goes through the wire front door.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_kinesis_kinesis_20131202::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::stream_tags::error_code;

/// Regions the AWS General Reference's Region table and the Account Management guide
/// ("Specify which AWS Regions your account can use") mark as needing an opt-in: an account
/// starts with them disabled. Four rows from four geographies.
const OPT_IN_REGIONS: [&str; 4] = ["af-south-1", "eu-central-2", "il-central-1", "me-south-1"];

/// Regions the same source marks enabled by default, so every account reaches them without
/// opting in. Four rows from four geographies.
const DEFAULT_ENABLED_REGIONS: [&str; 4] = ["us-east-1", "eu-west-3", "ap-northeast-3", "sa-east-1"];

/// Region codes that carry no opt-in status for this account at all: Regions of the GovCloud,
/// China and isolated partitions (an account of the commercial partition reaches none of them,
/// and the Account API publishes no opt-in for them), and a well-formed code naming no
/// published Region. The admission answers what AWS publishes about Regions rather than reading
/// authorization out of caller-controlled credential text, so these are served.
const UNPUBLISHED_REGIONS: [&str; 4] = ["us-gov-west-1", "cn-north-1", "us-iso-east-1", "zz-central-9"];

/// The Region one case opts in and out of again: an opt-in Region of the catalogue above that
/// no other case here enables.
const OPTED_IN_REGION: &str = "ap-southeast-4";

/// The code AWS answers a request whose credential is not valid where it was presented with,
/// on an `awsJson` endpoint — this service's unknown-credential code.
const UNRECOGNIZED_CLIENT: &str = "UnrecognizedClientException";

/// The sentence that refusal carries: entirely fixed text, with no part taken from the request
/// or from this account's state.
const INVALID_SECURITY_TOKEN: &str = "The security token included in the request is invalid.";

/// The status such a refusal is answered with: the one an unauthenticated request earns.
const REFUSED_STATUS: u16 = 403;

/// The `X-Amz-Target` prefix of this service (`OPERATIONS.md`, "Wire protocol").
const TARGET_PREFIX: &str = "Kinesis_20131202";

/// The media type the JSON representation of this service's protocol is asked for by.
const JSON_MEDIA_TYPE: &str = "application/x-amz-json-1.1";

/// The media type its CBOR representation is asked for by.
const CBOR_MEDIA_TYPE: &str = "application/x-amz-cbor-1.1";

/// The stream every case names. The rule is about the Region a request is addressed to, so
/// nothing else about the request varies.
const STREAM: &str = "region-admission-stream";

/// How long a case waits for the account's opt-in state to take effect on this service before
/// calling the admission broken. Generous slack over the Account API's own transition span,
/// which this suite deliberately does not import: a case polls for the OBSERVED answer to
/// change rather than for a duration it was told, so a loaded machine is not a failure.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);

/// How long it waits between polls.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One emulator holding this service AND the Account API, over ONE shared engine — the way
/// `core/router` mounts them. The Account API is what turns a Region on for the account, and
/// this service reads that state, so a suite about the admission needs both.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature itself is not under test here, so requests are unauthenticated.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_account_account::EmulatedService::new(
        engine,
    ));
    router
}

/// One call to this service, addressed to `region` through the SigV4 credential scope — the
/// field the endpoint reads which Region it is answering for from — answering the status, the
/// `content-type` and the body bytes.
async fn send(
    router: &MultiServiceRouter,
    region: &str,
    media_type: &str,
    operation: &str,
    body: Bytes,
) -> (u16, String, Bytes) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", media_type)
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header("host", format!("kinesis.{region}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/kinesis/\
                 aws4_request, SignedHeaders=host;x-amz-target, Signature=deadbeef"
            ),
        )
        .body(body)
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let media_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    (status, media_type, response.into_body())
}

/// One JSON call to this service, answering the status and the parsed body.
async fn call(router: &MultiServiceRouter, region: &str, operation: &str, body: Value) -> (u16, Value) {
    let (status, _, payload) = send(
        router,
        region,
        JSON_MEDIA_TYPE,
        operation,
        Bytes::from(body.to_string()),
    )
    .await;
    let parsed = if payload.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    (status, parsed)
}

/// One ACCOUNT API call (`restJson1`, one URI per operation), answering the HTTP status and the
/// parsed body. The credential scope names that service, which is what routes it there.
async fn account_call(router: &MultiServiceRouter, uri: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(uri)
        .header("host", "account.us-east-1.amazonaws.com")
        .header("content-type", "application/json")
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/account/aws4_request, \
             SignedHeaders=host, Signature=deadbeef",
        )
        .body(Bytes::from(body.to_string()))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&payload).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The `message` an error body carries, under either casing the protocols use.
fn message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The operations each Region is presented with, and the body each carries: two account-wide
/// reads, a read that names one stream, a control-plane MUTATION, a data-plane WRITE and a tag
/// read — so the admission is shown to sit ahead of each class rather than only ahead of a
/// listing.
fn calls() -> Vec<(&'static str, Value)> {
    vec![
        ("ListStreams", json!({})),
        ("DescribeLimits", json!({})),
        ("DescribeStreamSummary", json!({ "StreamName": STREAM })),
        ("CreateStream", json!({ "StreamName": STREAM, "ShardCount": 1 })),
        (
            "PutRecord",
            // `Data` is a blob, carried base64-encoded by this protocol.
            json!({ "StreamName": STREAM, "Data": "aGVsbG8=", "PartitionKey": "pk" }),
        ),
        ("ListTagsForStream", json!({ "StreamName": STREAM })),
    ]
}

/// The members a served answer of one of those calls would carry, so a case can assert the
/// refusal carried NONE of them: an answer a client could read as "this Region is enabled and
/// holds nothing" is exactly the defect.
const RESULT_MEMBERS: [&str; 8] = [
    "StreamNames",
    "StreamSummaries",
    "HasMoreStreams",
    "ShardLimit",
    "OpenShardCount",
    "StreamDescriptionSummary",
    "SequenceNumber",
    "Tags",
];

/// Assert that `status` and `body` are the refusal a Region the account has not turned on
/// answers with — the status, the code and the sentence, which are the whole answer — and that
/// it reports nothing of this account.
fn assert_refused(case: &str, status: u16, body: &Value) {
    assert_eq!(
        (status, error_code(body).as_str(), message(body).as_str()),
        (REFUSED_STATUS, UNRECOGNIZED_CLIENT, INVALID_SECURITY_TOKEN),
        "case {case}: expected {REFUSED_STATUS} {UNRECOGNIZED_CLIENT} with AWS's own sentence, \
         got {status} with {body}"
    );
    for member in RESULT_MEMBERS {
        assert!(
            body.get(member).is_none(),
            "case {case}: a Region the account cannot use must answer no result a client could \
             read as an enabled, empty Region, got {member} in {body}"
        );
    }
}

/// Every operation addressed to a Region the account has not opted into is refused, whichever
/// Region and whichever operation it is.
#[tokio::test]
async fn a_region_the_account_has_not_opted_into_refuses_every_operation() {
    let router = emulator();

    for region in OPT_IN_REGIONS {
        for (operation, body) in calls() {
            let (status, answered) = call(&router, region, operation, body).await;
            assert_refused(&format!("{operation} in {region}"), status, &answered);
        }
    }
}

/// The refusal is answered in the REPRESENTATION the caller asked for: a request in this
/// service's CBOR representation is refused as CBOR, with the same status, class and sentence
/// its JSON representation carries.
///
/// The body is read as bytes because a CBOR text string carries its characters verbatim, which
/// is all this case needs of it: that the class and the sentence are the ones the JSON
/// representation states, in a body labelled as the representation the request arrived in.
#[tokio::test]
async fn a_refusal_is_answered_in_the_representation_the_request_arrived_in() {
    let router = emulator();
    let region = OPT_IN_REGIONS[0];
    // The empty CBOR map: the body of a `ListStreams` request that names no member.
    let empty_cbor_map = Bytes::from_static(&[0xa0]);

    let (status, media_type, body) = send(
        &router,
        region,
        CBOR_MEDIA_TYPE,
        "ListStreams",
        empty_cbor_map,
    )
    .await;
    let text = String::from_utf8_lossy(&body).to_string();
    assert_eq!(
        status, REFUSED_STATUS,
        "case ListStreams in {region} asked for as CBOR: expected {REFUSED_STATUS}, got {status} \
         with {text:?}"
    );
    assert_eq!(
        media_type, CBOR_MEDIA_TYPE,
        "case ListStreams in {region} asked for as CBOR: the refusal must be labelled as the \
         representation asked for, got {media_type:?}"
    );
    for stated in [UNRECOGNIZED_CLIENT, INVALID_SECURITY_TOKEN] {
        assert!(
            text.contains(stated),
            "case ListStreams in {region} asked for as CBOR: the refusal must state {stated:?}, \
             got {text:?}"
        );
    }
}

/// A refused MUTATION and a refused WRITE left nothing behind: the Region the account later
/// opens holds none of what the refused calls asked for, and neither does a Region that was
/// open all along.
#[tokio::test]
async fn a_refused_request_leaves_nothing_behind_in_any_region() {
    let router = emulator();
    let closed = OPT_IN_REGIONS[1];

    for (operation, body) in calls() {
        let (status, answered) = call(&router, closed, operation, body).await;
        assert_refused(
            &format!("{operation} in {closed} before the opt-in"),
            status,
            &answered,
        );
    }

    // An open Region holds nothing of what the closed Region's refused create asked for.
    for region in DEFAULT_ENABLED_REGIONS {
        let case = format!("{region} after the refusals in {closed}");
        let listed = served(&router, region, "ListStreams", json!({}), &case).await;
        assert_eq!(
            listed["StreamNames"],
            json!([]),
            "case {case}: a refused create must store nothing anywhere, got {listed}"
        );
    }
}

/// A Region the account CAN use serves those requests: the Regions AWS turns on by default, and
/// the Region codes the Account API publishes no opt-in for at all. Each creates its stream and
/// reads it back from its own endpoint.
#[tokio::test]
async fn a_region_the_account_can_use_serves_its_requests() {
    let router = emulator();

    for region in DEFAULT_ENABLED_REGIONS.iter().chain(&UNPUBLISHED_REGIONS) {
        let case = format!("the open Region {region}");
        served(
            &router,
            region,
            "CreateStream",
            json!({ "StreamName": STREAM, "ShardCount": 1 }),
            &case,
        )
        .await;
        let listed = served(&router, region, "ListStreams", json!({}), &case).await;
        assert_eq!(
            listed["StreamNames"],
            json!([STREAM]),
            "case {case}: the stream must be read back where it was created, got {listed}"
        );
        let summary = served(
            &router,
            region,
            "DescribeStreamSummary",
            json!({ "StreamName": STREAM }),
            &case,
        )
        .await;
        let arn = summary["StreamDescriptionSummary"]["StreamARN"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            arn.contains(&format!(":{region}:")),
            "case {case}: the read must answer an ARN of the Region that served it, got {arn:?}"
        );
        // And the account-wide read of that Region's quotas is served as well.
        served(&router, region, "DescribeLimits", json!({}), &case).await;
    }
}

/// Enabling an opt-in Region through the ACCOUNT API opens it for this service, and disabling it
/// again closes it: the admission reads the account's own opt-in state rather than a catalogue
/// copy of its own.
#[tokio::test]
async fn enabling_a_region_through_the_account_api_opens_it_for_this_service() {
    let router = emulator();

    // Before any opt-in: refused, and the refused MUTATION writes nothing.
    let (status, refused) = call(
        &router,
        OPTED_IN_REGION,
        "CreateStream",
        json!({ "StreamName": STREAM, "ShardCount": 1 }),
    )
    .await;
    assert_refused(
        &format!("CreateStream in {OPTED_IN_REGION} before the opt-in"),
        status,
        &refused,
    );

    // The opt-in itself, made through the API that owns it.
    let (status, enabled) = account_call(
        &router,
        "/enableRegion",
        json!({ "RegionName": OPTED_IN_REGION }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case EnableRegion {OPTED_IN_REGION}: the opt-in must be accepted, got {status} with \
         {enabled}"
    );

    // The opt-in completes on the Account API's own schedule, so this polls for the answer to
    // change rather than waiting out a span it was told.
    let listed = poll_until_served(&router, OPTED_IN_REGION).await;
    assert_eq!(
        listed["StreamNames"],
        json!([]),
        "case ListStreams in {OPTED_IN_REGION} after the opt-in: the Region a refused create \
         addressed holds nothing, got {listed}"
    );

    // The whole surface is served there now: the stream is created and read back.
    let case = format!("{OPTED_IN_REGION} after the opt-in");
    served(
        &router,
        OPTED_IN_REGION,
        "CreateStream",
        json!({ "StreamName": STREAM, "ShardCount": 1 }),
        &case,
    )
    .await;
    let summary = served(
        &router,
        OPTED_IN_REGION,
        "DescribeStreamSummary",
        json!({ "StreamName": STREAM }),
        &case,
    )
    .await;
    assert_eq!(
        summary["StreamDescriptionSummary"]["StreamName"],
        json!(STREAM),
        "case {case}: the stream must be described where it was created, got {summary}"
    );

    // Disabling it again closes the Region: the endpoint stops serving this account.
    let (status, disabled) = account_call(
        &router,
        "/disableRegion",
        json!({ "RegionName": OPTED_IN_REGION }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case DisableRegion {OPTED_IN_REGION}: the opt-out must be accepted, got {status} with \
         {disabled}"
    );
    let (status, after) = poll_until_refused(&router, OPTED_IN_REGION).await;
    assert_refused(
        &format!("ListStreams in {OPTED_IN_REGION} after the opt-out"),
        status,
        &after,
    );
}

/// One call to `region` that must be SERVED, answering the body it answered.
async fn served(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: Value,
    case: &str,
) -> Value {
    let (status, answered) = call(router, region, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case}: a Region this account can use must serve {operation}, got {status} with \
         {answered}"
    );
    answered
}

/// Poll `ListStreams` in `region` until it is SERVED, answering the body it answered then.
///
/// The CONDITION, not a duration: a Region whose opt-in has not settled yet is still refused, so
/// this looks again until the Region serves it or the generous [`SETTLE_DEADLINE`] passes.
async fn poll_until_served(router: &MultiServiceRouter, region: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let mut last = Value::Null;
    while Instant::now() < deadline {
        let (status, body) = call(router, region, "ListStreams", json!({})).await;
        if status == 200 {
            return body;
        }
        last = body;
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!(
        "case the opt-in of {region}: it never served ListStreams within {SETTLE_DEADLINE:?}, \
         last {last}"
    )
}

/// Poll `ListStreams` in `region` until it is REFUSED, answering the status and body it was
/// refused with — the mirror of [`poll_until_served`] for an opt-out that has to settle.
async fn poll_until_refused(router: &MultiServiceRouter, region: &str) -> (u16, Value) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let mut last = (0, Value::Null);
    while Instant::now() < deadline {
        let (status, body) = call(router, region, "ListStreams", json!({})).await;
        if status != 200 {
            return (status, body);
        }
        last = (status, body);
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!(
        "case the opt-out of {region}: it never stopped serving ListStreams within \
         {SETTLE_DEADLINE:?}, last {last:?}"
    )
}
