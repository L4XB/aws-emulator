// SPDX-License-Identifier: CC0-1.0

//! The shared harness for driving the assembled emulator over Amazon SQS and CloudWatch: the
//! whole router over one engine exactly as the binary assembles it, the RPC call this crate's
//! suites make to either service, and the seam that makes the next minute's metric reading due.
//!
//! The ROWS that used to live here — the `AWS/SQS` series a queue publishes about itself: each
//! message counted in exactly one depth gauge, a delivery, a return and a delete moving the
//! count between them, the counters of the data-plane calls the queue really served, a redrive
//! landing in the dead-letter queue's depth without being counted as a send to it, the reserved
//! namespace refusing a publish while the genuine series keeps carrying only real traffic, and
//! the reading the clock takes with no further SQS call — are asserted in the crate that OWNS
//! the publication, `services/service-com-amazonaws-sqs-amazonsqs/tests/all/queue_depth_metrics.rs`,
//! which mounts Amazon SQS and CloudWatch on one shared engine exactly as `core/router/src/lib.rs`
//! mounts them and drives the same rules over a superset of those rows. Nothing they asserted
//! is unasserted now.
//!
//! They were two copies of one reading, and this crate's one integration-test target links every
//! service crate and every router suite of the workspace, so its compiled code has to stay inside
//! the size ceiling the x86-64 release links under: of two copies, the one that stays is the one
//! in the crate whose service publishes the series. What remains here is the harness the suites
//! of THIS crate borrow (`cfn_change_set_deployed_alarm_is_held_by_cloudwatch`,
//! `cloudformation_queue_url_handed_to_a_downstream_resource`,
//! `cloudformation_update_repoints_the_crawler_event_queue`,
//! `sqs_backlog_alarm_drives_its_step_policy`), written once rather than copied into each of them.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use serde_json::{json, Value};
// The publication interval, read from the publishing service's own rule so this harness and
// the publisher cannot disagree about when the next reading falls due.
use service_com_amazonaws_sqs_amazonsqs::state::queue_depth_metrics::DEPTH_PUBLISH_INTERVAL;
use service_com_amazonaws_sqs_amazonsqs::state::ComAmazonawsSqsAmazonsqsState;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for.
const REGION: &str = "us-east-1";

/// CloudWatch's `X-Amz-Target` prefix and the signing name that routes a call to it.
const CLOUDWATCH_TARGET_PREFIX: &str = "GraniteServiceVersion20100801";
const CLOUDWATCH_SIGNING_NAME: &str = "monitoring";

/// The whole emulator over one engine, exactly as the binary assembles it, with the engine
/// handed back so a test can make the next minute's reading due through its seam.
pub(crate) fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine = aws_emulator_router::new_engine();
    let mut router = aws_emulator_router::build_router(Arc::clone(&engine));
    // Signature verification is the front door's concern, not this suite's.
    router.set_request_authentication(false);
    (router, engine)
}

/// A SigV4 `Authorization` whose credential scope names `signing_name`, which is what routes
/// the request. Nothing here is a credential: this router runs with request authentication
/// off, and the signature is never checked.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host, Signature=not-verified"
    )
}

/// One `X-Amz-Target` RPC call, as its status and parsed body.
pub(crate) async fn rpc(
    router: &MultiServiceRouter,
    signing_name: &str,
    target_prefix: &str,
    json_version: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("authorization", authorization(signing_name))
        .header(
            "content-type",
            format!("application/x-amz-json-{json_version}"),
        )
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One Amazon SQS call (`awsJson1_0`, `AmazonSQS.<Operation>`) that must answer 200.
pub(crate) async fn sqs(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, parsed) = rpc(router, "sqs", "AmazonSQS", "1.0", operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from Amazon SQS {operation}, got {status} with {parsed}"
    );
    parsed
}

/// One CloudWatch call (`awsJson1_0`), as its status and parsed body.
async fn cloudwatch_call(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    rpc(
        router,
        CLOUDWATCH_SIGNING_NAME,
        CLOUDWATCH_TARGET_PREFIX,
        "1.0",
        operation,
        body,
    )
    .await
}

/// The same, requiring a 200.
pub(crate) async fn cloudwatch(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, parsed) = cloudwatch_call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CloudWatch {operation}, got {status} with {parsed}"
    );
    parsed
}

/// A queue called `name` with `attributes`: its url.
pub(crate) async fn given_queue(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    attributes: &Value,
) -> String {
    let created = sqs(
        router,
        case,
        "CreateQueue",
        &json!({"QueueName": name, "Attributes": attributes}),
    )
    .await;
    created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a QueueUrl, got {created}"))
        .to_string()
}

/// Take the next minute's reading of every queue the store holds, and answer once it is in the
/// metric store.
///
/// The gauges are read once a minute, so a test driving several depths inside one minute would
/// otherwise see only the first of them. The next reading is made DUE through the engine seam
/// and then one SQS call takes it, which is what every request of that service does on its way
/// out — so no test waits for a minute to turn.
pub(crate) async fn take_reading(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    case: &str,
) {
    reopen_sample_slot(engine);
    sqs(router, case, "ListQueues", &json!({})).await;
}

/// Move the last reading recorded for every queue a minute into the past, so the next look at
/// the store takes a fresh one.
fn reopen_sample_slot(engine: &engine::InMemoryEngine) {
    let store = engine.state::<ComAmazonawsSqsAmazonsqsState>();
    let mut store = store.lock();
    for sampled in store.last_sampled_at.values_mut() {
        *sampled = sampled
            .checked_sub(DEPTH_PUBLISH_INTERVAL)
            .unwrap_or(*sampled);
    }
}

/// Wall-clock now as the epoch seconds a metric window is measured in.
pub(crate) fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64())
}
