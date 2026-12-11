// SPDX-License-Identifier: CC0-1.0

//! The Region OPT-IN admission in front of every operation of this service, driven end to end
//! over the wire.
//!
//! RULE: an account reaches a Region only once that Region is turned on for it — the Regions
//! AWS turns on for every account, plus the opt-in Regions the account has enabled through the
//! Account API. A request addressed to a Region the account has NOT turned on is REFUSED with
//! the code and the sentence AWS answers a credential that is not valid where it was presented
//! with; it is never served, and in particular never answered with an empty listing, because
//! an empty listing is byte-identical to what an enabled Region holding no secret answers — so
//! a client sweeping the partition to inventory or rotate its secrets would read a Region it
//! cannot reach at all as one it examined and found clean. Which Regions are on for the account
//! is the ACCOUNT API's state (`EnableRegion` / `DisableRegion`), so a Region enabled through
//! it serves this service's requests from then on, and one disabled again stops serving them.
//!
//! The rows differ along what the rule generalises over:
//!
//! * WHICH Region — four opt-in Regions from four geographies, four Regions AWS enables by
//!   default, and Region codes that carry no opt-in status at all (three other partitions', and
//!   a well-formed code naming no published Region);
//! * WHICH operation the request names — the account-wide listing, a call that mints a value
//!   and reads nothing, two reads that name a secret, and two control-plane MUTATIONS — because
//!   the admission sits ahead of all of them and not only ahead of a listing;
//! * and the account's own opt-in STATE: a Region never opted into, one enabled through the
//!   Account API, and one disabled again.
//!
//! The Region catalogue below is written out here, with its source named, rather than imported
//! from either crate, so a wrong catalogue in the implementation cannot make these assertions
//! pass. Nothing here reaches into a state struct: the opt-in is made through the API that owns
//! it and every Secrets Manager call goes through the wire front door.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// Regions the AWS General Reference's Region table and the Account Management Reference Guide
/// ("Specify which AWS Regions your account can use") mark as needing an opt-in: an account
/// starts with them disabled. Four rows from four geographies.
const OPT_IN_REGIONS: [&str; 4] = ["af-south-1", "ap-east-1", "eu-central-2", "me-south-1"];

/// Regions the same source lists as enabled by default, so every account reaches them without
/// opting in. Four rows from four geographies.
const DEFAULT_ENABLED_REGIONS: [&str; 4] =
    ["us-east-1", "eu-west-3", "ap-northeast-3", "sa-east-1"];

/// Region codes that carry no opt-in status for this account at all: Regions of the GovCloud,
/// China and isolated partitions (an account of the commercial partition reaches none of them,
/// and the Account API publishes no opt-in for them), and a well-formed code naming no
/// published Region. The admission answers what AWS publishes about Regions rather than reading
/// authorization out of caller-controlled endpoint text, so these are served.
const UNPUBLISHED_REGIONS: [&str; 4] =
    ["us-gov-west-1", "cn-north-1", "us-iso-east-1", "zz-central-9"];

/// The Region one case opts in and out of again: an opt-in Region of the catalogue above that
/// no other case here enables.
const OPTED_IN_REGION: &str = "ap-southeast-4";

/// The code AWS answers a request whose credential is not valid where it was presented with, on
/// an `awsJson` endpoint — this service's unknown-credential code.
const UNRECOGNIZED_CLIENT: &str = "UnrecognizedClientException";

/// The sentence that refusal carries: entirely fixed text, with no part of it taken from the
/// request or from this account's state.
const INVALID_SECURITY_TOKEN: &str = "The security token included in the request is invalid.";

/// The status such a refusal is answered with.
const REFUSED_STATUS: u16 = 403;

/// How long a case waits for the account's opt-in state to take effect on this service before
/// calling the admission broken. Generous slack over the Account API's own transition span,
/// which this suite deliberately does not import: a case polls for the OBSERVED answer to
/// change rather than for a duration it was told, so a loaded machine is not a failure.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);

/// How long it waits between polls.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The secret every case names. The rule is about the Region a request is addressed to, so
/// nothing else about the request varies.
const SECRET: &str = "region-admission/secret";

/// The value a create stores, so a round trip through this service reads something back.
const VALUE: &str = "the-stored-value";

/// One emulator holding this service AND the Account API, over ONE shared engine — the way
/// `core/router` mounts them. The Account API is what turns a Region on for the account, and
/// this service reads that state, so a suite about the admission needs both.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_account_account::EmulatedService::new(
        engine,
    ));
    router
}

/// One `awsJson1_1` call to this service, addressed to `region` through the SigV4 credential
/// scope — the field this endpoint reads which Region it is answering for from.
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
        .header("x-amz-target", format!("secretsmanager.{operation}"))
        .header("host", format!("secretsmanager.{region}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}\
                 /secretsmanager/aws4_request, SignedHeaders=host;x-amz-target, \
                 Signature=deadbeef"
            ),
        )
        .body(bytes::Bytes::from(
            // A write that stores a value names the version it creates; the helper the
            // suites share adds that token where the operation needs one.
            serde_json::to_vec(&crate::secret_client_request_token::with_staked_version(
                operation, &body,
            ))
            .expect("the request body is serializable"),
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
             SignedHeaders=host, Signature=deadbeef",
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body is serializable"),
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

/// The sentence such a body carries, under either spelling of the member an error envelope
/// states it in.
fn message(body: &Value) -> String {
    body["message"]
        .as_str()
        .or_else(|| body["Message"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// The operations each Region is presented with, and the body each carries: the account-wide
/// listing, the call that mints a value and reads nothing, two reads that name a secret, and
/// two MUTATIONS — so the admission is shown to sit ahead of each class rather than only ahead
/// of a listing.
fn calls() -> Vec<(&'static str, Value)> {
    vec![
        ("ListSecrets", json!({})),
        ("GetRandomPassword", json!({ "PasswordLength": 20 })),
        ("DescribeSecret", json!({ "SecretId": SECRET })),
        ("GetSecretValue", json!({ "SecretId": SECRET })),
        ("CreateSecret", json!({ "Name": SECRET, "SecretString": VALUE })),
        ("DeleteSecret", json!({ "SecretId": SECRET })),
    ]
}

/// The members a served answer of one of those calls would carry, so a case can assert the
/// refusal carried NONE of them: an answer a client could read as "this Region is enabled and
/// holds nothing" is exactly the defect.
const RESULT_MEMBERS: [&str; 6] = [
    "SecretList",
    "RandomPassword",
    "SecretString",
    "VersionId",
    "ARN",
    "Name",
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

/// The names `ListSecrets` reports in `region`.
async fn listed_names(router: &MultiServiceRouter, region: &str, case: &str) -> Vec<String> {
    let listed = served(router, region, "ListSecrets", json!({}), case).await;
    listed["SecretList"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .map(|entry| entry["Name"].as_str().unwrap_or_default().to_string())
        .collect()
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

/// A Region the account CAN use serves every one of those operations: the Regions AWS turns on
/// by default, and the Region codes the Account API publishes no opt-in for at all. Each stores
/// its secret and reads it back from its own endpoint.
#[tokio::test]
async fn a_region_the_account_can_use_serves_its_requests() {
    let router = emulator();

    for region in DEFAULT_ENABLED_REGIONS.iter().chain(&UNPUBLISHED_REGIONS) {
        let case = format!("the open Region {region}");
        let created = served(
            &router,
            region,
            "CreateSecret",
            json!({ "Name": SECRET, "SecretString": VALUE }),
            &case,
        )
        .await;
        let arn = created["ARN"].as_str().unwrap_or_default().to_string();
        assert!(
            arn.contains(&format!(":{region}:")),
            "case {case}: the create must answer an ARN of the Region that served it, got {arn:?}"
        );
        let read = served(
            &router,
            region,
            "GetSecretValue",
            json!({ "SecretId": SECRET }),
            &case,
        )
        .await;
        assert_eq!(
            read["SecretString"],
            json!(VALUE),
            "case {case}: the stored value must be read back where it was stored, got {read}"
        );
        let names = listed_names(&router, region, &case).await;
        assert_eq!(
            names,
            vec![SECRET.to_string()],
            "case {case}: the secret must be listed where it was created, got {names:?}"
        );
    }
}

/// Enabling an opt-in Region through the ACCOUNT API opens it for this service, and disabling it
/// again closes it: the admission reads the account's own opt-in state rather than a catalogue
/// copy of its own. The refused calls made before the opt-in stored nothing — neither in the
/// Region that refused them nor in one that was open all along.
#[tokio::test]
async fn enabling_a_region_through_the_account_api_opens_it_for_this_service() {
    let router = emulator();

    // Before any opt-in: refused, and the refused MUTATION writes nothing.
    for (operation, body) in calls() {
        let (status, answered) = call(&router, OPTED_IN_REGION, operation, body).await;
        assert_refused(
            &format!("{operation} in {OPTED_IN_REGION} before the opt-in"),
            status,
            &answered,
        );
    }

    // A Region that was open all along holds none of what those refused calls asked for.
    let open = DEFAULT_ENABLED_REGIONS[0];
    let names = listed_names(
        &router,
        open,
        &format!("{open} after the refusals in {OPTED_IN_REGION}"),
    )
    .await;
    assert!(
        names.is_empty(),
        "case {open} after the refusals in {OPTED_IN_REGION}: a refused create must store \
         nothing anywhere, got {names:?}"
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
        listed["SecretList"],
        json!([]),
        "case ListSecrets in {OPTED_IN_REGION} after the opt-in: the Region a refused create \
         addressed holds nothing, got {listed}"
    );

    // The whole surface is served there now: the secret is stored and read back.
    let case = format!("{OPTED_IN_REGION} after the opt-in");
    served(
        &router,
        OPTED_IN_REGION,
        "CreateSecret",
        json!({ "Name": SECRET, "SecretString": VALUE }),
        &case,
    )
    .await;
    let described = served(
        &router,
        OPTED_IN_REGION,
        "DescribeSecret",
        json!({ "SecretId": SECRET }),
        &case,
    )
    .await;
    assert_eq!(
        described["Name"],
        json!(SECRET),
        "case {case}: the secret must be described where it was created, got {described}"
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
        &format!("ListSecrets in {OPTED_IN_REGION} after the opt-out"),
        status,
        &after,
    );
}

/// Poll `ListSecrets` in `region` until it is SERVED, answering the body it answered then.
///
/// The CONDITION, not a duration: a Region whose opt-in has not settled yet is still refused,
/// so this looks again until the Region serves it or the generous [`SETTLE_DEADLINE`] passes.
async fn poll_until_served(router: &MultiServiceRouter, region: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let mut last = Value::Null;
    while Instant::now() < deadline {
        let (status, body) = call(router, region, "ListSecrets", json!({})).await;
        if status == 200 {
            return body;
        }
        last = body;
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!(
        "case the opt-in of {region}: it never served ListSecrets within {SETTLE_DEADLINE:?}, \
         last {last}"
    )
}

/// Poll `ListSecrets` in `region` until it is REFUSED, answering the status and body it was
/// refused with — the mirror of [`poll_until_served`] for an opt-out that has to settle.
async fn poll_until_refused(router: &MultiServiceRouter, region: &str) -> (u16, Value) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let mut last = (0, Value::Null);
    while Instant::now() < deadline {
        let (status, body) = call(router, region, "ListSecrets", json!({})).await;
        if status != 200 {
            return (status, body);
        }
        last = (status, body);
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!(
        "case the opt-out of {region}: it never stopped serving ListSecrets within \
         {SETTLE_DEADLINE:?}, last {last:?}"
    )
}
