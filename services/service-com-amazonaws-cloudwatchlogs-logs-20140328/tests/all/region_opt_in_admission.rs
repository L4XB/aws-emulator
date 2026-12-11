// SPDX-License-Identifier: CC0-1.0

//! The Region OPT-IN admission ahead of every operation of this service, driven end to end
//! over the wire.
//!
//! RULE: an account reaches a Region only once that Region is turned on for it — the Regions
//! AWS turns on for every account, plus the opt-in Regions the account has enabled through the
//! Account API. A request whose signed Region the account has NOT turned on is REFUSED, with
//! the status, the code and the sentence AWS answers a credential that is not valid where it
//! was presented; it is never served, and in particular never answered out of this account's
//! store, because such an answer is indistinguishable from what an available Region holding
//! the same resources would answer — so a client sweeping the partition's Regions would read a
//! Region it cannot call at all as one it can, and count one Region's log groups once per
//! Region swept. Which Regions are on for the account is the ACCOUNT API's state
//! (`EnableRegion` / `DisableRegion`), so a Region enabled through it serves this service's
//! requests from then on, and one disabled again stops serving them.
//!
//! The rows differ along what the rule generalises over:
//!
//! * WHICH Region — four opt-in Regions from four geographies, four Regions AWS enables by
//!   default, and Region codes that carry no opt-in status at all (three other partitions', and
//!   a well-formed code naming no published Region);
//! * WHICH operation the request names — two account-wide listings, a read that names one log
//!   group, a control-plane CREATE and a control-plane DELETE — because the admission is ahead
//!   of all of them, not just ahead of a listing;
//! * and the account's own opt-in STATE: a Region never opted into, one enabled through the
//!   Account API, and one disabled again.
//!
//! The Region catalogue below is written out here, with its source named, rather than imported
//! from either crate, so a wrong catalogue in the implementation cannot make these assertions
//! pass. Nothing here reaches into a state struct: the opt-in is made through the API that owns
//! it and every CloudWatch Logs call goes through the wire front door.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// Regions the AWS General Reference's Region table and the Account Management guide
/// ("Specify which AWS Regions your account can use") mark as needing an opt-in: an account
/// starts with them disabled. Four rows from four geographies.
const OPT_IN_REGIONS: [&str; 4] = ["mx-central-1", "ap-east-1", "eu-central-2", "me-south-1"];

/// Regions the same source marks enabled by default, so every account reaches them without
/// opting in. Four rows from four geographies.
const DEFAULT_ENABLED_REGIONS: [&str; 4] = ["us-east-1", "eu-west-2", "ap-northeast-1", "sa-east-1"];

/// Region codes that carry no opt-in status for this account at all: Regions of the GovCloud,
/// China and isolated partitions (an account of the commercial partition reaches none of them,
/// and the Account API publishes no opt-in for them), and a well-formed code naming no
/// published Region. The admission answers what AWS publishes about Regions rather than
/// reading authorization out of caller-controlled endpoint text, so these are served.
const UNPUBLISHED_REGIONS: [&str; 4] =
    ["us-gov-west-1", "cn-north-1", "us-iso-east-1", "zz-central-9"];

/// The Region one case opts in and out of again: an opt-in Region of the catalogue above that
/// no other case here enables.
const OPTED_IN_REGION: &str = "il-central-1";

/// The code AWS answers a request whose credential is not valid where it was presented with,
/// on an `awsJson` endpoint — this service's unknown-credential code.
const UNRECOGNIZED_CLIENT: &str = "UnrecognizedClientException";

/// The sentence that refusal carries: entirely fixed text, with no part taken from the request
/// or from this account's state.
const INVALID_SECURITY_TOKEN: &str = "The security token included in the request is invalid.";

/// The status such a refusal is answered at: the one a request whose credential does not speak
/// for the endpoint it reached earns.
const REFUSED_STATUS: u16 = 403;

/// How long a case waits for the account's opt-in state to take effect on this service before
/// calling the admission broken. Generous slack over the Account API's own transition span,
/// which this suite deliberately does not import: a case polls for the OBSERVED answer to
/// change rather than for a duration it was told, so a loaded machine is not a failure.
const SETTLE_DEADLINE: std::time::Duration = std::time::Duration::from_secs(30);

/// How long it waits between polls.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(25);

/// The log group every case names. The rule is about the Region a request is addressed to, so
/// nothing else about the request varies.
const LOG_GROUP: &str = "/region-admission/group";

/// One emulator holding this service AND the Account API, over ONE shared engine — the way
/// `core/router` mounts them. The Account API is what turns a Region on for the account, and
/// this service reads that state, so a suite about the admission needs both.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_account_account::EmulatedService::new(
        engine,
    ));
    router
}

/// One `awsJson1_1` call to this service, addressed to `region` through the SigV4 credential
/// scope — the field the endpoint reads which Region it is answering for from.
async fn call(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("Logs_20140328.{operation}"))
        .header("host", format!("logs.{region}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDLOGSTEST/20260101/{region}\
                 /logs/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
            ),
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
            "AWS4-HMAC-SHA256 Credential=AKIDLOGSTEST/20260101/us-east-1/account/aws4_request, \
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

/// The error code an `awsJson` body carries, with the shape-id namespace a `__type` may be
/// qualified with dropped.
fn error_code(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The `message` such a body carries.
fn message(body: &Value) -> String {
    body["message"]
        .as_str()
        .or_else(|| body["Message"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// The operations each Region is presented with, and the body each carries: two account-wide
/// listings, a read that names one log group, and two control-plane MUTATIONS — so the
/// admission is shown to sit ahead of each class rather than only ahead of a listing.
fn calls() -> Vec<(&'static str, Value)> {
    vec![
        ("DescribeLogGroups", json!({})),
        ("ListLogGroups", json!({})),
        (
            "DescribeLogStreams",
            json!({ "logGroupName": LOG_GROUP }),
        ),
        ("CreateLogGroup", json!({ "logGroupName": LOG_GROUP })),
        ("DeleteLogGroup", json!({ "logGroupName": LOG_GROUP })),
    ]
}

/// The members a served answer of one of those calls would carry, so a case can assert the
/// refusal carried NONE of them: a refusal a client could read as "this Region is enabled and
/// holds these log groups" is exactly the defect.
const RESULT_MEMBERS: [&str; 3] = ["logGroups", "logStreams", "nextToken"];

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
             read as this Region's own, got {member} in {body}"
        );
    }
}

/// Every operation addressed to a Region the account has not opted into is refused, whichever
/// Region and whichever operation it is — and the refusal carries none of the log groups the
/// account holds in the Region it CAN use.
#[tokio::test]
async fn a_region_the_account_has_not_opted_into_refuses_every_operation() {
    let router = emulator();
    // The home Region holds a log group, so a foreign Region answering out of this account's
    // store would be visible in the body rather than only in the status.
    served(
        &router,
        DEFAULT_ENABLED_REGIONS[0],
        "CreateLogGroup",
        json!({ "logGroupName": LOG_GROUP }),
        "the home Region",
    )
    .await;

    for region in OPT_IN_REGIONS {
        for (operation, body) in calls() {
            let (status, answered) = call(&router, region, operation, body).await;
            assert_refused(&format!("{operation} in {region}"), status, &answered);
            assert!(
                !serde_json::to_string(&answered)
                    .unwrap_or_default()
                    .contains(LOG_GROUP),
                "case {operation} in {region}: a Region the account cannot use must serve none \
                 of another Region's log groups, got {answered}"
            );
        }
    }
}

/// A refused call changed nothing: the log group the home Region holds is still there, and the
/// Region the refused CREATE addressed holds nothing once it is opened.
#[tokio::test]
async fn a_refused_request_leaves_every_region_as_it_was() {
    let router = emulator();
    let home = DEFAULT_ENABLED_REGIONS[0];
    let closed = OPT_IN_REGIONS[0];
    served(
        &router,
        home,
        "CreateLogGroup",
        json!({ "logGroupName": LOG_GROUP }),
        "the home Region",
    )
    .await;

    for (operation, body) in calls() {
        let (status, answered) = call(&router, closed, operation, body).await;
        assert_refused(
            &format!("{operation} in {closed}"),
            status,
            &answered,
        );
    }

    // The refused DELETE revoked nothing where the group really is.
    let listed = served(&router, home, "DescribeLogGroups", json!({}), "after the refusals").await;
    assert_eq!(
        listed["logGroups"][0]["logGroupName"],
        json!(LOG_GROUP),
        "case the home Region after the refusals: a refused call must leave the group that was \
         created, got {listed}"
    );
}

/// A Region the account CAN use serves every one of those operations: the Regions AWS turns on
/// by default, and the Region codes the Account API publishes no opt-in for at all. Each
/// creates its log group and reads it back from its own endpoint.
#[tokio::test]
async fn a_region_the_account_can_use_serves_its_requests() {
    let router = emulator();

    for region in DEFAULT_ENABLED_REGIONS.iter().chain(&UNPUBLISHED_REGIONS) {
        let case = format!("the open Region {region}");
        let created = served(
            &router,
            region,
            "CreateLogGroup",
            json!({ "logGroupName": LOG_GROUP }),
            &case,
        )
        .await;
        assert_eq!(
            created,
            json!({}),
            "case {case}: CreateLogGroup answers an empty body, got {created}"
        );
        let listed = served(&router, region, "DescribeLogGroups", json!({}), &case).await;
        assert_eq!(
            listed["logGroups"][0]["logGroupName"],
            json!(LOG_GROUP),
            "case {case}: the group must be read back where it was created, got {listed}"
        );
        // Left as it was found, so the next Region of the loop starts from the same state.
        served(
            &router,
            region,
            "DeleteLogGroup",
            json!({ "logGroupName": LOG_GROUP }),
            &case,
        )
        .await;
    }
}

/// Enabling an opt-in Region through the ACCOUNT API opens it for this service, and disabling
/// it again closes it: the admission reads the account's own opt-in state rather than a
/// catalogue copy of its own.
#[tokio::test]
async fn enabling_a_region_through_the_account_api_opens_it_for_this_service() {
    let router = emulator();

    // Before any opt-in: refused, and the refused CREATE writes nothing.
    let (status, refused) = call(
        &router,
        OPTED_IN_REGION,
        "CreateLogGroup",
        json!({ "logGroupName": LOG_GROUP }),
    )
    .await;
    assert_refused(
        &format!("CreateLogGroup in {OPTED_IN_REGION} before the opt-in"),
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
        listed["logGroups"],
        json!([]),
        "case DescribeLogGroups in {OPTED_IN_REGION} after the opt-in: the Region a refused \
         create addressed holds nothing, got {listed}"
    );

    // The whole surface is served there now: the group is created and read back.
    let case = format!("{OPTED_IN_REGION} after the opt-in");
    served(
        &router,
        OPTED_IN_REGION,
        "CreateLogGroup",
        json!({ "logGroupName": LOG_GROUP }),
        &case,
    )
    .await;
    let described = served(&router, OPTED_IN_REGION, "DescribeLogGroups", json!({}), &case).await;
    assert_eq!(
        described["logGroups"][0]["logGroupName"],
        json!(LOG_GROUP),
        "case {case}: the group must be described where it was created, got {described}"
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
        &format!("DescribeLogGroups in {OPTED_IN_REGION} after the opt-out"),
        status,
        &after,
    );
}

/// The SIGNED HTTP INGESTION endpoint is held to the same admission, though this service's
/// model binds no operation for it: a POST addressed to a closed Region is refused with the
/// Region refusal, and the same POST to an open Region is answered by the plane itself — some
/// other answer, whatever it is, and never this refusal.
#[tokio::test]
async fn the_signed_ingestion_endpoint_is_admitted_by_its_region_too() {
    let router = emulator();

    for region in OPT_IN_REGIONS {
        let (status, answered) = ingest(&router, region).await;
        assert_refused(&format!("the ingestion POST in {region}"), status, &answered);
    }

    for region in DEFAULT_ENABLED_REGIONS {
        let (status, answered) = ingest(&router, region).await;
        assert_ne!(
            (status, error_code(&answered).as_str()),
            (REFUSED_STATUS, UNRECOGNIZED_CLIENT),
            "case the ingestion POST in {region}: an open Region must reach the plane that \
             serves it, got {status} with {answered}"
        );
    }
}

/// One SIGNED POST to the structured-JSON ingestion endpoint, addressed to `region` through the
/// SigV4 credential scope.
///
/// The path is written out here (`crate::http_ingestion_endpoints::STRUCTURED_JSON_PATH` states
/// the same one) because what this case is about is the Region the request is signed for, not
/// the record it carries.
async fn ingest(router: &MultiServiceRouter, region: &str) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/ingest/json")
        .header("content-type", "application/json")
        .header("host", format!("logs.{region}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDLOGSTEST/20260101/{region}\
                 /logs/aws4_request, SignedHeaders=host, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&json!({
                "logGroupName": LOG_GROUP,
                "logStreamName": "stream",
                "records": [{ "timestamp": 1_767_225_600_000_i64, "message": "hello" }],
            }))
            .expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    (status, parsed)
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

/// Poll `DescribeLogGroups` in `region` until it is SERVED, answering the body it answered then.
///
/// The CONDITION, not a duration: a Region whose opt-in has not settled yet is still refused,
/// so this looks again until the Region serves it or the generous [`SETTLE_DEADLINE`] passes.
async fn poll_until_served(router: &MultiServiceRouter, region: &str) -> Value {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    let mut last = Value::Null;
    while std::time::Instant::now() < deadline {
        let (status, body) = call(router, region, "DescribeLogGroups", json!({})).await;
        if status == 200 {
            return body;
        }
        last = body;
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!(
        "case the opt-in of {region}: it never served DescribeLogGroups within \
         {SETTLE_DEADLINE:?}, last {last}"
    )
}

/// Poll `DescribeLogGroups` in `region` until it is REFUSED, answering the status and body it
/// was refused with — the mirror of [`poll_until_served`] for an opt-out that has to settle.
async fn poll_until_refused(router: &MultiServiceRouter, region: &str) -> (u16, Value) {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    let mut last = (0, Value::Null);
    while std::time::Instant::now() < deadline {
        let (status, body) = call(router, region, "DescribeLogGroups", json!({})).await;
        if status != 200 {
            return (status, body);
        }
        last = (status, body);
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!(
        "case the opt-out of {region}: it never stopped serving DescribeLogGroups within \
         {SETTLE_DEADLINE:?}, last {last:?}"
    )
}
