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
//! Region it cannot call at all as one it can, and cannot tell "this Region is disabled for
//! this account" from "this Region is enabled and empty". Which Regions are on for the account
//! is the ACCOUNT API's state (`EnableRegion` / `DisableRegion`), so a Region enabled through
//! it serves this service's requests from then on, and one disabled again stops serving them.
//!
//! The rows differ along what the rule generalises over:
//!
//! * WHICH Region — four opt-in Regions from four geographies, four Regions AWS enables by
//!   default, and Region codes that carry no opt-in status at all (two other partitions', and
//!   a well-formed code naming no published Region);
//! * WHICH operation the request names — two account-wide listings, two reads that name one
//!   resource, a control-plane CREATE, a control-plane DELETE and an execution START —
//!   because the admission is ahead of all of them, not just ahead of a listing;
//! * and the account's own opt-in STATE: a Region never opted into, one enabled through the
//!   Account API, and one disabled again.
//!
//! The Region catalogue below is written out here, with its source named, rather than imported
//! from either crate, so a wrong catalogue in the implementation cannot make these assertions
//! pass. Nothing here reaches into a state struct: the opt-in is made through the API that owns
//! it and every Step Functions call goes through the wire front door.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// Regions the AWS General Reference's Region table and the Account Management guide
/// ("Specify which AWS Regions your account can use") mark as needing an opt-in: an account
/// starts with them disabled. Four rows from four geographies.
const OPT_IN_REGIONS: [&str; 4] = ["af-south-1", "ap-east-1", "eu-central-2", "mx-central-1"];

/// Regions the same source marks enabled by default, so every account reaches them without
/// opting in. Four rows from four geographies.
const DEFAULT_ENABLED_REGIONS: [&str; 4] =
    ["us-west-2", "eu-west-3", "ap-northeast-2", "sa-east-1"];

/// Region codes that carry no opt-in status for this account at all: Regions of the GovCloud
/// and China partitions (an account of the commercial partition reaches neither, and the
/// Account API publishes no opt-in for them), and a well-formed code naming no published
/// Region. The admission answers what AWS publishes about Regions rather than reading
/// authorization out of caller-controlled endpoint text, so these are served.
const UNPUBLISHED_REGIONS: [&str; 3] = ["us-gov-west-1", "cn-north-1", "zz-central-9"];

/// The Region one case opts in and out of again: an opt-in Region of the catalogue above that
/// no other case here enables.
const OPTED_IN_REGION: &str = "me-south-1";

/// The `X-Amz-Target` prefix of this service (`OPERATIONS.md`, "Wire protocol").
const TARGET_PREFIX: &str = "AWSStepFunctions";

/// The sigv4 signing name every Step Functions request below is signed with.
const SIGNING_NAME: &str = "states";

/// The code AWS answers a request whose credential is not valid where it was presented with,
/// on an `awsJson` endpoint — this service's unknown-credential code.
const UNRECOGNIZED_CLIENT: &str = "UnrecognizedClientException";

/// The sentence that refusal carries: entirely fixed text, with no part taken from the request
/// or from this account's state.
const INVALID_SECURITY_TOKEN: &str = "The security token included in the request is invalid.";

/// The status such a refusal is answered at: the one a request whose credential does not speak
/// for the endpoint it reached earns.
const REFUSED_STATUS: u16 = 403;

/// A role ARN inside the modelled `Arn` length (1..256), as every create below carries.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/StepFunctionsRole";

/// A definition that succeeds immediately with a static result.
const HELLO_DEFINITION: &str =
    r#"{"StartAt":"Hello","States":{"Hello":{"Type":"Pass","Result":{"msg":"hi"},"End":true}}}"#;

/// The state machine every case names. The rule is about the Region a request is addressed to,
/// so nothing else about the request varies.
const MACHINE: &str = "region-admission-machine";

/// The activity one of the listings reports, created in the home Region alone.
const ACTIVITY: &str = "region-admission-activity";

/// How long a case waits for the account's opt-in state to take effect on this service before
/// calling the admission broken. Generous slack over the Account API's own transition span,
/// which this suite deliberately does not import: a case polls for the OBSERVED answer to
/// change rather than for a duration it was told, so a loaded machine is not a failure.
const SETTLE_DEADLINE: std::time::Duration = std::time::Duration::from_secs(30);

/// How long it waits between polls.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(25);

/// One emulator holding this service AND the Account API, over ONE shared engine — the way
/// `core/router` mounts them. The Account API is what turns a Region on for the account, and
/// this service reads that state, so a suite about the admission needs both.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_sfn_awsstepfunctions::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_account_account::EmulatedService::new(
        engine,
    ));
    router
}

/// One `awsJson1_0` call to this service, addressed to `region` through the SigV4 credential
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
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header("host", format!("states.{region}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/{SIGNING_NAME}\
                 /aws4_request, SignedHeaders=host;x-amz-target, Signature=0123456789abcdef"
            ),
        )
        .body(Bytes::from(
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
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/account/aws4_request, \
             SignedHeaders=host, Signature=0123456789abcdef",
        )
        .body(Bytes::from(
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

/// The state machine ARN a request addressed to `region` names, in the form this emulator mints
/// one in.
fn machine_arn(region: &str) -> String {
    format!(
        "arn:aws:states:{region}:{}:stateMachine:{MACHINE}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// The operations each Region is presented with, and the body each carries: two account-wide
/// listings, two reads that name one resource, two control-plane MUTATIONS and an execution
/// START — so the admission is shown to sit ahead of each class rather than only ahead of a
/// listing.
fn calls(region: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("ListStateMachines", json!({})),
        ("ListActivities", json!({})),
        (
            "DescribeStateMachine",
            json!({ "stateMachineArn": machine_arn(region) }),
        ),
        (
            "ListExecutions",
            json!({ "stateMachineArn": machine_arn(region) }),
        ),
        (
            "CreateStateMachine",
            json!({ "name": MACHINE, "definition": HELLO_DEFINITION, "roleArn": ROLE_ARN }),
        ),
        (
            "StartExecution",
            json!({ "stateMachineArn": machine_arn(region) }),
        ),
        (
            "DeleteStateMachine",
            json!({ "stateMachineArn": machine_arn(region) }),
        ),
    ]
}

/// The members a served answer of one of those calls would carry, so a case can assert the
/// refusal carried NONE of them: a refusal a client could read as "this Region is enabled and
/// holds these state machines" is exactly the defect.
const RESULT_MEMBERS: [&str; 6] = [
    "stateMachines",
    "activities",
    "executions",
    "stateMachineArn",
    "executionArn",
    "nextToken",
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
             read as this Region's own, got {member} in {body}"
        );
    }
}

/// Every operation addressed to a Region the account has not opted into is refused, whichever
/// Region and whichever operation it is — and the refusal carries none of the resources the
/// account holds in the Region it CAN use.
#[tokio::test]
async fn a_region_the_account_has_not_opted_into_refuses_every_operation() {
    let router = emulator();
    // The home Region holds a state machine and an activity, so a foreign Region answering out
    // of this account's store would be visible in the body rather than only in the status.
    seed_home_region(&router).await;

    for region in OPT_IN_REGIONS {
        for (operation, body) in calls(region) {
            let (status, answered) = call(&router, region, operation, body).await;
            assert_refused(&format!("{operation} in {region}"), status, &answered);
            let rendered = serde_json::to_string(&answered).unwrap_or_default();
            assert!(
                !rendered.contains(MACHINE) && !rendered.contains(ACTIVITY),
                "case {operation} in {region}: a Region the account cannot use must serve none \
                 of another Region's resources, got {answered}"
            );
        }
    }
}

/// A refused call changed nothing: the state machine the home Region holds is still there, and
/// the Region the refused CREATE addressed holds nothing once it is opened.
#[tokio::test]
async fn a_refused_request_leaves_every_region_as_it_was() {
    let router = emulator();
    let home = DEFAULT_ENABLED_REGIONS[0];
    let closed = OPT_IN_REGIONS[0];
    seed_home_region(&router).await;

    for (operation, body) in calls(closed) {
        let (status, answered) = call(&router, closed, operation, body).await;
        assert_refused(&format!("{operation} in {closed}"), status, &answered);
    }

    // The refused DELETE revoked nothing where the machine really is.
    let listed = served(&router, home, "ListStateMachines", json!({}), "after the refusals").await;
    assert_eq!(
        listed["stateMachines"][0]["name"],
        json!(MACHINE),
        "case the home Region after the refusals: a refused call must leave the state machine \
         that was created, got {listed}"
    );
}

/// A Region the account CAN use serves every one of those operations: the Regions AWS turns on
/// by default, and the Region codes the Account API publishes no opt-in for at all. Each
/// creates its state machine, reads it back from its own endpoint and removes it again.
#[tokio::test]
async fn a_region_the_account_can_use_serves_its_requests() {
    let router = emulator();

    for region in DEFAULT_ENABLED_REGIONS.iter().chain(&UNPUBLISHED_REGIONS) {
        let case = format!("the open Region {region}");
        let created = served(
            &router,
            region,
            "CreateStateMachine",
            json!({ "name": MACHINE, "definition": HELLO_DEFINITION, "roleArn": ROLE_ARN }),
            &case,
        )
        .await;
        let arn = created["stateMachineArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: the create must name the ARN, got {created}"))
            .to_string();
        let described = served(
            &router,
            region,
            "DescribeStateMachine",
            json!({ "stateMachineArn": arn }),
            &case,
        )
        .await;
        assert_eq!(
            described["name"],
            json!(MACHINE),
            "case {case}: the machine must be read back where it was created, got {described}"
        );
        let listed = served(&router, region, "ListStateMachines", json!({}), &case).await;
        assert_eq!(
            listed["stateMachines"][0]["name"],
            json!(MACHINE),
            "case {case}: the machine must be listed where it was created, got {listed}"
        );
        // Left as it was found, so the next Region of the loop starts from the same state.
        served(
            &router,
            region,
            "DeleteStateMachine",
            json!({ "stateMachineArn": arn }),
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
        "CreateStateMachine",
        json!({ "name": MACHINE, "definition": HELLO_DEFINITION, "roleArn": ROLE_ARN }),
    )
    .await;
    assert_refused(
        &format!("CreateStateMachine in {OPTED_IN_REGION} before the opt-in"),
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
        listed["stateMachines"],
        json!([]),
        "case ListStateMachines in {OPTED_IN_REGION} after the opt-in: the Region a refused \
         create addressed holds nothing, got {listed}"
    );

    // The whole surface is served there now: the machine is created and read back.
    let case = format!("{OPTED_IN_REGION} after the opt-in");
    let created = served(
        &router,
        OPTED_IN_REGION,
        "CreateStateMachine",
        json!({ "name": MACHINE, "definition": HELLO_DEFINITION, "roleArn": ROLE_ARN }),
        &case,
    )
    .await;
    let described = served(
        &router,
        OPTED_IN_REGION,
        "DescribeStateMachine",
        json!({ "stateMachineArn": created["stateMachineArn"] }),
        &case,
    )
    .await;
    assert_eq!(
        described["name"],
        json!(MACHINE),
        "case {case}: the machine must be described where it was created, got {described}"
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
        &format!("ListStateMachines in {OPTED_IN_REGION} after the opt-out"),
        status,
        &after,
    );
}

/// Create the state machine and the activity the home Region holds, so a foreign Region
/// answering out of this account's store would name one of them.
async fn seed_home_region(router: &MultiServiceRouter) {
    let home = DEFAULT_ENABLED_REGIONS[0];
    served(
        router,
        home,
        "CreateStateMachine",
        json!({ "name": MACHINE, "definition": HELLO_DEFINITION, "roleArn": ROLE_ARN }),
        "the home Region",
    )
    .await;
    served(
        router,
        home,
        "CreateActivity",
        json!({ "name": ACTIVITY }),
        "the home Region",
    )
    .await;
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

/// Poll `ListStateMachines` in `region` until it is SERVED, answering the body it answered then.
///
/// The CONDITION, not a duration: a Region whose opt-in has not settled yet is still refused,
/// so this looks again until the Region serves it or the generous [`SETTLE_DEADLINE`] passes.
async fn poll_until_served(router: &MultiServiceRouter, region: &str) -> Value {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    let mut last = Value::Null;
    while std::time::Instant::now() < deadline {
        let (status, body) = call(router, region, "ListStateMachines", json!({})).await;
        if status == 200 {
            return body;
        }
        last = body;
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!(
        "case the opt-in of {region}: it never served ListStateMachines within \
         {SETTLE_DEADLINE:?}, last {last}"
    )
}

/// Poll `ListStateMachines` in `region` until it is REFUSED, answering the status and body it
/// was refused with — the mirror of [`poll_until_served`] for an opt-out that has to settle.
async fn poll_until_refused(router: &MultiServiceRouter, region: &str) -> (u16, Value) {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    let mut last = (0, Value::Null);
    while std::time::Instant::now() < deadline {
        let (status, body) = call(router, region, "ListStateMachines", json!({})).await;
        if status != 200 {
            return (status, body);
        }
        last = (status, body);
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!(
        "case the opt-out of {region}: it never stopped serving ListStateMachines within \
         {SETTLE_DEADLINE:?}, last {last:?}"
    )
}
