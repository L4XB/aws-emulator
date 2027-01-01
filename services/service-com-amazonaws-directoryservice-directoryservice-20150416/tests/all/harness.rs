// SPDX-License-Identifier: CC0-1.0

//! The HTTP plumbing a suite in this crate shares.
//!
//! A case goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: DirectoryService_20150416.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router. Nothing here reaches into the state struct,
//! so a response that is not computed from persisted state cannot pass.
//!
//! This is the module a NEW suite should reach for: the suites written before it
//! (`directory_lifecycle`, which the Region-aware suites import from, and `snapshots`)
//! each carry their own copy of these five functions, and this is the one copy that is
//! not tied to a slice of the service.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_directoryservice_directoryservice_20150416::{state, EmulatedService};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix: the service shape's name, `DirectoryService_20150416`.
const TARGET_PREFIX: &str = "DirectoryService_20150416";

/// Delete the directory `directory_id` and confirm the account no longer holds it, so a
/// caller that asserts on its absence does so against a read and not against a span of time.
///
/// The delete takes the directory away within the call, so the poll below settles on its
/// first look; it is a poll all the same, so the case waits for the CONDITION it is about
/// rather than for a span of time.
pub(crate) async fn delete_directory_and_wait(
    router: &MultiServiceRouter,
    directory_id: &str,
    case: &str,
) {
    ok(
        router,
        "DeleteDirectory",
        json!({ "DirectoryId": directory_id }),
        case,
    )
    .await;
    poll_until_absent(router, directory_id, case).await;
}

/// The stage the reporting operation gives for `directory_id`, or `None` once the account
/// holds no directory under it.
///
/// A read FILTERED by an id the account holds no directory under is REFUSED with the modelled
/// not-found error — the answer a delete-and-wait client's poll settles on, and the same one an
/// id no directory was ever minted under is given — so the absence of a record is read off that
/// refusal whichever of the two it is.
pub(crate) async fn reported_stage(
    router: &MultiServiceRouter,
    directory_id: &str,
    case: &str,
) -> Option<String> {
    let (status, parsed) = call(
        router,
        "DescribeDirectories",
        json!({ "DirectoryIds": [directory_id] }),
    )
    .await;
    if status == 400 {
        assert_eq!(
            parsed["__type"],
            json!("EntityDoesNotExistException"),
            "case {case:?}: expected the modelled not-found refusal for an id the account holds \
             no directory under, got {parsed}"
        );
        return None;
    }
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeDirectories to answer 200 for {directory_id}, got \
         {status} with {parsed}"
    );
    parsed["DirectoryDescriptions"]
        .as_array()
        .and_then(|page| page.first().cloned())
        .map(|described| described["Stage"].as_str().unwrap_or_default().to_string())
}

/// The stage a directory serves its callers in, as `DescribeDirectories` reports it.
pub(crate) const STAGE_ACTIVE: &str = "Active";

/// How long a polled condition may take to hold before a case fails: far longer than any
/// span this service publishes, and well inside what a client's waiter allows, so a loaded
/// machine does not decide the outcome. Shared, so every suite that polls bounds its wait
/// the one way.
pub(crate) const POLL_DEADLINE: Duration = Duration::from_secs(20);

/// How often a poll asks.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Wait until `directory_id` REPORTS itself in service, by polling the reporting operation
/// the way a client with a waiter does.
///
/// The CONDITION is what is waited for rather than a span of time, so a case that needs a
/// serving directory does not depend on how fast the host runs: the poll asks again until
/// the stage it reads is the serving one, or until a deadline far beyond any span this
/// service publishes has passed.
pub(crate) async fn poll_until_in_service(
    router: &MultiServiceRouter,
    directory_id: &str,
    case: &str,
) {
    poll_until(
        router,
        directory_id,
        case,
        "report itself in service",
        |observed| observed == Some(STAGE_ACTIVE),
    )
    .await;
}

/// Wait until the account holds NO record for `directory_id`, by polling the same reporting
/// operation — the condition a case about a deleted directory waits for.
pub(crate) async fn poll_until_absent(
    router: &MultiServiceRouter,
    directory_id: &str,
    case: &str,
) {
    poll_until(router, directory_id, case, "leave the store", |observed| {
        observed.is_none()
    })
    .await;
}

/// Wait until `directory_id` reports itself in `stage` — any stage of the chain a create
/// owes, including a transient one — by polling the same reporting operation.
///
/// The generalisation of [`poll_until_in_service`], for a case whose subject is a stage
/// the directory passes THROUGH: the CONDITION is what is waited for rather than a span of
/// time, so the case does not depend on how fast the host runs.
pub(crate) async fn poll_until_reported_stage(
    router: &MultiServiceRouter,
    directory_id: &str,
    stage: &str,
    case: &str,
) {
    poll_until(
        router,
        directory_id,
        case,
        &format!("report itself in {stage}"),
        |observed| observed == Some(stage),
    )
    .await;
}

/// Poll the reporting operation for `directory_id` until the stage it reports satisfies
/// `settled`, or fail naming the case, what was waited for and the last stage observed.
async fn poll_until(
    router: &MultiServiceRouter,
    directory_id: &str,
    case: &str,
    awaited: &str,
    settled: impl Fn(Option<&str>) -> bool,
) {
    poll_until_reported(
        case,
        &format!("{directory_id} to {awaited}"),
        POLL_DEADLINE,
        || reported_stage(router, directory_id, case),
        |observed: &Option<String>| settled(observed.as_deref()),
    )
    .await;
}

/// Poll `probe` until the value it answers satisfies `settled`, and answer that value — or
/// fail naming the case, what was waited for and the last value observed.
///
/// THE one polling loop of this harness, so every condition a suite waits for is bounded
/// the same way and no case waits a fixed span instead: a case waits for the CONDITION a
/// client's waiter waits for, so none of them depends on how fast the host runs. `probe`
/// is the reporting operation the condition is about, and `deadline` is the waiting
/// suite's own bound — far beyond every span the subject it waits on publishes.
pub(crate) async fn poll_until_reported<T, P, F>(
    case: &str,
    awaited: &str,
    deadline: Duration,
    probe: P,
    settled: impl Fn(&T) -> bool,
) -> T
where
    T: std::fmt::Debug,
    P: Fn() -> F,
    F: std::future::Future<Output = T>,
{
    let started = Instant::now();
    loop {
        let observed = probe().await;
        if settled(&observed) {
            return observed;
        }
        assert!(
            started.elapsed() < deadline,
            "case {case:?}: expected {awaited} within {deadline:?}, last observed {observed:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A router with just this service mounted on a fresh engine.
pub(crate) fn service() -> MultiServiceRouter {
    service_with_its_store().0
}

/// The same router, beside the engine it holds its records in: a store of its own per case, so
/// the instant one case materialises a chain for cannot reach another case's record.
///
/// [`service`] is this with the engine dropped. A suite that SUPPLIES the clock rather than
/// waiting for it ([`clock_reaches`]) needs the engine, so both come from here and no suite
/// mounts the service a second way.
pub(crate) fn service_with_its_store() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The tests exercise the service, not SigV4: requests carry a credential scope so
    // the router can name the target service, but no real signature.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// Materialise, for the store behind `engine`, everything the clock owes at `at` — the one seam
/// every reporting operation of this service calls, handed the instant a client's probe lands
/// at instead of the instant the test runs at.
///
/// What it is for: the stages after a create are owed to the CLOCK, so a case about a look
/// taken long after the call states that instant here instead of sleeping until it arrives —
/// no case then depends on how fast the host runs.
pub(crate) fn clock_reaches(engine: &engine::InMemoryEngine, at: SystemTime) {
    state::service_state(engine)
        .expect("the in-memory engine carries this service's store")
        .lock()
        .advance_clock(at);
}

/// The cadence a client's waiter polls a directory create at: a look spaced far wider than any
/// span the create chain publishes. Twenty seconds stands for it as a waiter's interval, not as
/// a span of this service.
pub(crate) const WAITER_INTERVAL: Duration = Duration::from_secs(20);

/// Two looks taken far later than any span this service publishes, so a stage reported as
/// reached when the LOOK happened cannot pass for one reported as reached when its step fell
/// due.
pub(crate) const AN_HOUR: Duration = Duration::from_secs(60 * 60);
pub(crate) const A_DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// When the whole chain a create owes has fallen due: the legs the walk divides
/// [`state::DIRECTORY_CREATE_CHAIN_SPAN`] into. Read off the service's own published spans, so
/// a case states the rule and not a clock reading.
pub(crate) fn chain_runs_out() -> Duration {
    state::DIRECTORY_REQUESTED_SPAN.saturating_add(state::DIRECTORY_BUILD_SPAN)
}

/// A timestamp member of a description, in the seconds the wire carries it in.
///
/// THE one reading of a reported instant in this crate's suites, so a case that compares one
/// against an instant it computed reads it the one way.
pub(crate) fn reported_instant(described: &Value, member: &str, case: &str) -> f64 {
    described[member]
        .as_f64()
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member} timestamp, got {described}"))
}

/// The creates this control plane answers EARLY, each with a minimal well-formed body for
/// `name`: a rule about the chain a create owes belongs to the chain rather than to one
/// directory type, so a suite grading it runs every type whose create answers before the
/// directory exists over the same cases.
pub(crate) fn creates(name: &str) -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "a Managed Microsoft AD",
            "CreateMicrosoftAD",
            crate::microsoft_ad::minimal_microsoft_ad(name),
        ),
        (
            "a Simple AD",
            "CreateDirectory",
            crate::directory_lifecycle::minimal_create(name),
        ),
    ]
}

/// One `awsJson1_1` call, returning the WHOLE response — headers included.
///
/// The seam [`call`] is built on, for a rule about the response envelope itself (the
/// request-id header a refusal carries) rather than about its body.
pub(crate) async fn call_raw(
    router: &MultiServiceRouter,
    operation: &str,
    body: Value,
) -> http::Response<bytes::Bytes> {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "ds.us-east-1.amazonaws.com")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDDSTEST/20260101/us-east-1/ds/aws4_request, \
             SignedHeaders=host;x-amz-target, Signature=00",
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    router.dispatch(request).await
}

/// One `awsJson1_1` call, returning the HTTP status and the parsed response body.
pub(crate) async fn call(
    router: &MultiServiceRouter,
    operation: &str,
    body: Value,
) -> (u16, Value) {
    let response = call_raw(router, operation, body).await;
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

/// A call that must succeed, returning its body.
pub(crate) async fn ok(
    router: &MultiServiceRouter,
    operation: &str,
    body: Value,
    case: &str,
) -> Value {
    let (status, parsed) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200, got {status} with {parsed}"
    );
    parsed
}

/// A call that must be refused with HTTP 400 and the given modelled error code.
pub(crate) async fn refused(
    router: &MultiServiceRouter,
    operation: &str,
    body: Value,
    expected_code: &str,
    case: &str,
) {
    let (status, parsed) = call(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected {operation} to answer 400, got {status} with {parsed}"
    );
    let wire_type = parsed["__type"].as_str().unwrap_or_default();
    assert!(
        wire_type.contains(expected_code),
        "case {case:?}: expected {expected_code} from {operation}, got {parsed}"
    );
}

/// A required string member of a response body.
pub(crate) fn string(body: &Value, member: &str, case: &str) -> String {
    body[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string {member}, got {body}"))
        .to_string()
}
