// SPDX-License-Identifier: CC0-1.0

//! Whether the regional endpoint a request reached serves this account at all.
//!
//! RULE under test: an account reaches a Region only once that Region is turned on for it —
//! the Regions AWS enables for every account, plus the opt-in Regions the account has enabled
//! through the Account API. A request addressed to a Region the account has NOT turned on is
//! REFUSED, with the unknown-credential class of this endpoint's own protocol, rather than
//! answered with an empty result: a client sweeping a partition's Regions must be able to tell
//! "this Region is not available to me" from "this Region holds nothing of mine".
//!
//! The rows differ along what the rule generalises over: which Region the request is addressed
//! to (four opt-in Regions from four geographies, four Regions AWS enables by default, and
//! Region codes that carry no opt-in status at all), which operation it names (a listing, a
//! read of one resource, and two mutations), and whether the account has enabled the Region at
//! the instant of the call — the last driven through the API that OWNS the opt-in, so the
//! admission is shown to read that state rather than a catalogue copy of its own.
//!
//! Every call goes through the front door a client uses: `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>`, addressed to its Region through the SigV4 credential
//! scope. Nothing reaches into a state struct, and nothing waits a fixed time: the opt-in
//! settles on the Account API's own clock, so a case polls for the ANSWER to change.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call_in_region, error_code, error_message};

/// Regions the AWS Account Management guide lists as opt-in, so an account that has not
/// enabled one reaches it nowhere. Four rows from four geographies.
const OPT_IN_REGIONS: [&str; 4] = ["ap-east-1", "eu-central-2", "il-central-1", "me-south-1"];

/// Regions the same source marks enabled by default, so every account reaches them without
/// opting in. Four rows from four geographies.
const DEFAULT_ENABLED_REGIONS: [&str; 4] =
    ["us-east-1", "eu-west-3", "ap-northeast-3", "sa-east-1"];

/// Region codes that carry no opt-in status for this account at all: Regions of the GovCloud,
/// China and isolated partitions, and a well-formed code naming no published Region. The
/// admission answers what AWS publishes about Regions rather than reading authorization out of
/// caller-controlled endpoint text, so these are served.
const UNPUBLISHED_REGIONS: [&str; 4] =
    ["us-gov-west-1", "cn-north-1", "us-iso-east-1", "zz-central-9"];

/// The Region one case opts in and out of again: an opt-in Region no other case here enables.
const OPTED_IN_REGION: &str = "ap-southeast-4";

/// The code AWS answers a request whose credential is not valid where it was presented with,
/// on an `awsJson` endpoint.
const UNRECOGNIZED_CLIENT: &str = "UnrecognizedClientException";

/// The sentence that refusal carries: entirely fixed text, with no part taken from the request
/// or from this account's state.
const INVALID_SECURITY_TOKEN: &str = "The security token included in the request is invalid.";

/// The status such a refusal is answered with: the credential a client presents at the front
/// door of a Region it has not enabled resolves to nothing there, which AWS answers as a
/// FORBIDDEN request.
const REFUSED_STATUS: u16 = 403;

/// How long a case waits for the account's opt-in state to take effect on this service before
/// calling the admission broken. Generous slack over the Account API's own transition span,
/// which this suite deliberately does not import: a case polls for the OBSERVED answer to
/// change rather than for a duration it was told.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long it waits between polls.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The parameter the cases that name one address. The rule is about the Region a request is
/// addressed to, so nothing else about the request varies.
const PARAMETER: &str = "/region-admission/held";

/// One emulator holding this service AND the Account API, over ONE shared engine — the way
/// `core/router` mounts them. The Account API is what turns a Region on for the account, and
/// this service reads that state, so a suite about the admission needs both.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_account_account::EmulatedService::new(
        engine,
    ));
    router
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
            "AWS4-HMAC-SHA256 Credential=AKIDSSMTEST/20260101/us-east-1/account/aws4_request, \
             SignedHeaders=host, Signature=00",
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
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

/// The operations each Region is presented with, and the body each carries: an account-wide
/// listing, a read that names one resource, and two MUTATIONS — so the admission is shown to
/// sit ahead of each class rather than only ahead of a listing.
fn calls() -> Vec<(&'static str, Value)> {
    vec![
        ("DescribeParameters", json!({})),
        (
            "PutParameter",
            json!({ "Name": PARAMETER, "Type": "String", "Value": "held" }),
        ),
        ("GetParameter", json!({ "Name": PARAMETER })),
        ("AddTagsToResource", json!({
            "ResourceType": "Parameter",
            "ResourceId": PARAMETER,
            "Tags": [{"Key": "Owner", "Value": "discovery"}],
        })),
    ]
}

/// The members a served answer of one of those calls would carry, so a case can assert the
/// refusal carried NONE of them: an answer a client could read as "this Region is enabled and
/// holds nothing" is exactly the defect.
const RESULT_MEMBERS: [&str; 3] = ["Parameters", "Parameter", "Version"];

/// Assert that `status` and `body` are the refusal a Region the account has not turned on
/// answers with — the status, the code and the sentence, which are the whole answer — and that
/// it reports nothing of this account.
fn assert_refused(case: &str, status: u16, body: &Value) {
    assert_eq!(
        (status, error_code(body), error_message(body)),
        (
            REFUSED_STATUS,
            UNRECOGNIZED_CLIENT.to_string(),
            INVALID_SECURITY_TOKEN.to_string()
        ),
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
            let (status, answered) = call_in_region(&router, region, operation, &body).await;
            assert_refused(&format!("{operation} in {region}"), status, &answered);
        }
    }
}

/// The counter-cases: a Region AWS enables for every account serves the same calls, and so
/// does a Region code that carries no opt-in status at all.
#[tokio::test]
async fn a_region_the_account_can_use_serves_every_operation() {
    let router = emulator();
    for region in DEFAULT_ENABLED_REGIONS.into_iter().chain(UNPUBLISHED_REGIONS) {
        for (operation, body) in calls() {
            let (status, answered) = call_in_region(&router, region, operation, &body).await;
            assert_eq!(
                status, 200,
                "case {operation} in {region}: a Region this account can use must serve it, got \
                 {status} with {answered}"
            );
        }
    }
}

/// A refused MUTATION wrote nothing: once the Region is opened, it holds none of what the
/// refused calls asked for.
#[tokio::test]
async fn enabling_a_region_through_the_account_api_opens_it_for_this_service() {
    let router = emulator();

    // Before any opt-in: refused, and the refused MUTATION writes nothing.
    let (status, refused) = call_in_region(
        &router,
        OPTED_IN_REGION,
        "PutParameter",
        &json!({ "Name": PARAMETER, "Type": "String", "Value": "held" }),
    )
    .await;
    assert_refused(
        &format!("PutParameter in {OPTED_IN_REGION} before the opt-in"),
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
        listed["Parameters"],
        json!([]),
        "case DescribeParameters in {OPTED_IN_REGION} after the opt-in: the Region a refused \
         put addressed holds nothing, got {listed}"
    );

    // The whole surface is served there now: the parameter is put and read back.
    let (status, put) = call_in_region(
        &router,
        OPTED_IN_REGION,
        "PutParameter",
        &json!({ "Name": PARAMETER, "Type": "String", "Value": "held" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case PutParameter in {OPTED_IN_REGION} after the opt-in: expected it served, got \
         {status} with {put}"
    );
    let (status, read) = call_in_region(
        &router,
        OPTED_IN_REGION,
        "GetParameter",
        &json!({ "Name": PARAMETER }),
    )
    .await;
    assert_eq!(
        (status, read["Parameter"]["Value"].clone()),
        (200, json!("held")),
        "case GetParameter in {OPTED_IN_REGION} after the opt-in: expected the value put there, \
         got {status} with {read}"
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
        &format!("DescribeParameters in {OPTED_IN_REGION} after the opt-out"),
        status,
        &after,
    );
}

/// Poll `DescribeParameters` in `region` until it is SERVED, answering the body it answered
/// then.
///
/// The CONDITION, not a duration: a Region whose opt-in has not settled yet is still refused,
/// so this looks again until the Region serves it or the generous [`SETTLE_DEADLINE`] passes.
async fn poll_until_served(router: &MultiServiceRouter, region: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let mut last = Value::Null;
    while Instant::now() < deadline {
        let (status, answered) = call_in_region(router, region, "DescribeParameters", &json!({}))
            .await;
        if status == 200 {
            return answered;
        }
        last = answered;
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("case {region}: the Region never began serving this account, last answer {last}")
}

/// Poll it until it is REFUSED again, answering the status and body it was refused with.
async fn poll_until_refused(router: &MultiServiceRouter, region: &str) -> (u16, Value) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let mut last = (200, Value::Null);
    while Instant::now() < deadline {
        let (status, answered) = call_in_region(router, region, "DescribeParameters", &json!({}))
            .await;
        if status != 200 {
            return (status, answered);
        }
        last = (status, answered);
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!(
        "case {region}: the Region never stopped serving this account, last answer {:?}",
        last.1
    )
}
