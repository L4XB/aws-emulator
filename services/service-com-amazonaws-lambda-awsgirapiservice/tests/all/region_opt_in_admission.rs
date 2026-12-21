// SPDX-License-Identifier: CC0-1.0

//! The Region OPT-IN admission ahead of every operation this service's API front door serves,
//! driven end to end over the wire.
//!
//! RULE: an account reaches a Region only once that Region is turned on for it — the Regions AWS
//! turns on for every account, plus the opt-in Regions the account has enabled through the
//! Account API. A request whose signed Region the account has NOT turned on is REFUSED, with the
//! status, the code and the sentence AWS answers a credential that is not valid where it was
//! presented; it is never served, and in particular never answered out of this account's store,
//! because such an answer is indistinguishable from what an available Region holding the same
//! functions would answer — so a client sweeping the partition's Regions would read a Region it
//! cannot call at all as one it can, count one Region's functions once per Region swept, and be
//! handed ARNs naming a Region other than the endpoint they came from. Which Regions are on for
//! the account is the ACCOUNT API's state (`EnableRegion` / `DisableRegion`), so a Region
//! enabled through it serves this service's requests from then on, and one disabled again stops
//! serving them.
//!
//! And the half of the same rule about the STORE: a function belongs to the Region it was
//! created in, so a Region's listing only ever contains that Region's functions.
//!
//! The rows differ along what the rule generalises over:
//!
//! * WHICH Region — four opt-in Regions from four geographies, four Regions AWS enables by
//!   default, and Region codes that carry no opt-in status at all (three other partitions', and
//!   a well-formed code naming no published Region);
//! * WHICH operation the request names — an account-wide listing of functions, a read of one
//!   function, a create, a delete, an invocation, an account-wide listing of layers and the
//!   account settings — because the admission is ahead of all of them, not just ahead of a
//!   listing;
//! * and the account's own opt-in STATE: a Region never opted into, one enabled through the
//!   Account API, and one disabled again.
//!
//! The Region catalogue below is written out here, with its source named, rather than imported
//! from either crate, so a wrong catalogue in the implementation cannot make these assertions
//! pass. Nothing here reaches into a state struct: the opt-in is made through the API that owns
//! it and every Lambda call goes through the wire front door.

use std::io::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// Regions the AWS General Reference's Region table and the Account Management guide ("Specify
/// which AWS Regions your account can use") mark as needing an opt-in: an account starts with
/// them disabled. Four rows from four geographies.
const OPT_IN_REGIONS: [&str; 4] = ["af-south-1", "ap-east-1", "eu-central-2", "me-south-1"];

/// Regions the same source marks enabled by default, so every account reaches them without
/// opting in. Four rows from four geographies.
const DEFAULT_ENABLED_REGIONS: [&str; 4] =
    ["us-east-1", "eu-west-2", "ap-northeast-1", "sa-east-1"];

/// Region codes that carry no opt-in status for this account at all: Regions of the GovCloud,
/// China and isolated partitions (an account of the commercial partition reaches none of them,
/// and the Account API publishes no opt-in for them), and a well-formed code naming no published
/// Region. The admission answers what AWS publishes about Regions rather than reading
/// authorization out of caller-controlled endpoint text, so these are served.
const UNPUBLISHED_REGIONS: [&str; 4] =
    ["us-gov-west-1", "cn-north-1", "us-iso-east-1", "zz-central-9"];

/// The Region one case opts in and out of again: an opt-in Region of the catalogue above that no
/// other case here enables.
const OPTED_IN_REGION: &str = "il-central-1";

/// The Region the function every refusal case must not see is created in — one of the Regions
/// AWS turns on for every account.
const HOME_REGION: &str = "us-east-1";

/// The code AWS answers a request whose credential is not valid where it was presented with.
const UNRECOGNIZED_CLIENT: &str = "UnrecognizedClientException";

/// The sentence that refusal carries: entirely fixed text, with no part taken from the request
/// or from this account's state.
const INVALID_SECURITY_TOKEN: &str = "The security token included in the request is invalid.";

/// The status such a refusal is answered at: the one a request whose credential does not speak
/// for the endpoint it reached earns.
const REFUSED_STATUS: u16 = 403;

/// Where `CreateFunction` (`POST`) and `ListFunctions` (`GET`) are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where `ListLayers` is bound.
const LAYERS_URI: &str = "/2018-10-31/layers";

/// Where `GetAccountSettings` is bound.
const ACCOUNT_SETTINGS_URI: &str = "/2016-08-19/account-settings";

/// The function the home Region holds, which no Region the account cannot use may serve.
const HOME_FUNCTION: &str = "region-admission-home";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The module the handler of the package below lives in.
const HANDLER: &str = "lambda_function.lambda_handler";

/// A handler that answers the event it was handed.
const ECHO_SOURCE: &str = "def lambda_handler(event, context):\n    return event\n";

/// How long a case waits for the account's opt-in state to take effect on this service before
/// calling the admission broken. Generous slack over the Account API's own transition span,
/// which this suite deliberately does not import: a case polls for the OBSERVED answer to change
/// rather than for a duration it was told, so a loaded machine is not a failure.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);

/// How long it waits between polls.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// What a dispatched request answered.
struct Answer {
    status: u16,
    body: bytes::Bytes,
}

impl Answer {
    /// The answered body as JSON, or `Null` for a body that is empty or not JSON.
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    /// The error code the answer names, which `restJson1` carries in the body's `__type`.
    fn error_code(&self) -> String {
        self.json()
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .rsplit(['#', '/'])
            .next()
            .unwrap_or_default()
            .to_string()
    }

    /// The sentence the answer states.
    fn message(&self) -> String {
        let document = self.json();
        document
            .get("Message")
            .or_else(|| document.get("message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// One emulator holding this service AND the Account API, over ONE shared engine — the way
/// `core/router` mounts them. The Account API is what turns a Region on for the account, and
/// this service reads that state, so a suite about the admission needs both.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_account_account::EmulatedService::new(
        engine,
    ));
    router
}

/// Dispatch one Lambda request to `region`'s endpoint, signed for that Region's scope. Nothing
/// in the signature is verified: the harness turns request authentication off, and the scope is
/// read only for the Region the caller addressed.
async fn call(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: &[u8],
) -> Answer {
    let host = format!("lambda.{region}.amazonaws.com");
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=emulator-test-key/20260101/{region}/lambda/aws4_request, \
         SignedHeaders=host, Signature=not-verified"
    );
    let request = http::Request::builder()
        .method(method)
        .uri(format!("http://{host}{uri}"))
        .header("host", host)
        .header("authorization", authorization)
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body.to_vec()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        body,
    }
}

/// One ACCOUNT API call, answering the HTTP status and the parsed body. The credential scope
/// names that service, which is what routes it there.
async fn account_call(router: &MultiServiceRouter, uri: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("http://account.us-east-1.amazonaws.com{uri}"))
        .header("host", "account.us-east-1.amazonaws.com")
        .header("content-type", "application/json")
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=emulator-test-key/20260101/us-east-1/account\
             /aws4_request, SignedHeaders=host, Signature=not-verified",
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let (parts, payload) = response.into_parts();
    let parsed = if payload.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&payload).unwrap_or(Value::Null)
    };
    (parts.status.as_u16(), parsed)
}

/// A .zip deployment package holding `source` as `lambda_function.py`, written in memory the way
/// a caller uploads one.
fn package(source: &str) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file("lambda_function.py", options)
            .expect("the entry starts");
        writer
            .write_all(source.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// The body of a create of the function `name`.
fn create_body(name: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "FunctionName": name,
        "Role": ROLE,
        "Runtime": "python3.12",
        "Handler": HANDLER,
        "Timeout": 20,
        "MemorySize": 512,
        "Code": {
            "ZipFile": base64::engine::general_purpose::STANDARD.encode(package(ECHO_SOURCE)),
        },
    }))
    .expect("the create body serializes")
}

/// The operations each Region is presented with, as `(name, method, uri, body)`: an account-wide
/// listing of functions, a read of one function, a control-plane CREATE, a control-plane DELETE,
/// an INVOCATION, an account-wide listing of layers and the account settings — so the admission
/// is shown to sit ahead of each class rather than only ahead of a listing.
fn calls(function: &str) -> Vec<(String, &'static str, String, Vec<u8>)> {
    vec![
        (
            "ListFunctions".to_string(),
            "GET",
            FUNCTIONS_URI.to_string(),
            Vec::new(),
        ),
        (
            "GetFunction".to_string(),
            "GET",
            format!("{FUNCTIONS_URI}/{function}"),
            Vec::new(),
        ),
        (
            "CreateFunction".to_string(),
            "POST",
            FUNCTIONS_URI.to_string(),
            create_body("region-admission-created"),
        ),
        (
            "DeleteFunction".to_string(),
            "DELETE",
            format!("{FUNCTIONS_URI}/{function}"),
            Vec::new(),
        ),
        (
            "Invoke".to_string(),
            "POST",
            format!("{FUNCTIONS_URI}/{function}/invocations"),
            b"{}".to_vec(),
        ),
        (
            "ListLayers".to_string(),
            "GET",
            LAYERS_URI.to_string(),
            Vec::new(),
        ),
        (
            "GetAccountSettings".to_string(),
            "GET",
            ACCOUNT_SETTINGS_URI.to_string(),
            Vec::new(),
        ),
    ]
}

/// The members a served answer of one of those calls would carry, so a case can assert the
/// refusal carried NONE of them: a refusal a client could read as "this Region is enabled and
/// holds these functions" is exactly the defect.
const RESULT_MEMBERS: [&str; 6] = [
    "Functions",
    "Layers",
    "Configuration",
    "FunctionArn",
    "AccountLimit",
    "NextMarker",
];

/// Assert that `answered` is the refusal a Region the account has not turned on gives — the
/// status, the code and the sentence, which are the whole answer — and that it reports nothing of
/// this account.
fn assert_refused(case: &str, answered: &Answer) {
    assert_eq!(
        (
            answered.status,
            answered.error_code().as_str(),
            answered.message().as_str(),
        ),
        (REFUSED_STATUS, UNRECOGNIZED_CLIENT, INVALID_SECURITY_TOKEN),
        "case {case}: expected {REFUSED_STATUS} {UNRECOGNIZED_CLIENT} with AWS's own sentence, \
         got {} with {}",
        answered.status,
        answered.text()
    );
    let document = answered.json();
    for member in RESULT_MEMBERS {
        assert!(
            document.get(member).is_none(),
            "case {case}: a Region the account cannot use must answer no result a client could \
             read as this Region's own, got {member} in {}",
            answered.text()
        );
    }
    assert!(
        !answered.text().contains(HOME_FUNCTION),
        "case {case}: a Region the account cannot use must serve none of another Region's \
         functions, got {}",
        answered.text()
    );
}

/// One Lambda call to `region` that must be SERVED, answering what it answered.
async fn served(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: &[u8],
    case: &str,
) -> Answer {
    let answered = call(router, region, method, uri, body).await;
    assert!(
        (200..300).contains(&answered.status),
        "case {case}: a Region this account can use must serve {method} {uri}, got {} with {}",
        answered.status,
        answered.text()
    );
    answered
}

/// The function names `ListFunctions` reported, in the order it reported them.
fn listed_names(answered: &Answer) -> Vec<String> {
    answered
        .json()
        .get("Functions")
        .and_then(Value::as_array)
        .map(|functions| {
            functions
                .iter()
                .filter_map(|function| function.get("FunctionName"))
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Create the function the refusal cases must not see, in a Region the account can use.
async fn create_the_home_function(router: &MultiServiceRouter) {
    served(
        router,
        HOME_REGION,
        "POST",
        FUNCTIONS_URI,
        &create_body(HOME_FUNCTION),
        "the home Region's create",
    )
    .await;
    let listed = served(
        router,
        HOME_REGION,
        "GET",
        FUNCTIONS_URI,
        &[],
        "the home Region's listing",
    )
    .await;
    assert_eq!(
        listed_names(&listed),
        vec![HOME_FUNCTION.to_string()],
        "case the home Region's listing: the function just created must be listed there, got {}",
        listed.text()
    );
}

/// Every operation addressed to a Region the account has not opted into is refused, whichever
/// Region and whichever operation it is — and the refusal carries none of the functions the
/// account holds in the Region it CAN use.
#[tokio::test]
async fn a_region_the_account_has_not_opted_into_refuses_every_operation() {
    let router = emulator();
    create_the_home_function(&router).await;

    for region in OPT_IN_REGIONS {
        for (operation, method, uri, body) in calls(HOME_FUNCTION) {
            let answered = call(&router, region, method, &uri, &body).await;
            assert_refused(&format!("{operation} in {region}"), &answered);
        }
    }
}

/// A refused call changed nothing: the function the home Region holds is still there after a
/// refused delete, and the Region the refused create addressed holds nothing once it is opened.
#[tokio::test]
async fn a_refused_request_leaves_every_region_as_it_was() {
    let router = emulator();
    create_the_home_function(&router).await;
    let closed = OPT_IN_REGIONS[0];

    for (operation, method, uri, body) in calls(HOME_FUNCTION) {
        let answered = call(&router, closed, method, &uri, &body).await;
        assert_refused(&format!("{operation} in {closed}"), &answered);
    }

    let listed = served(
        &router,
        HOME_REGION,
        "GET",
        FUNCTIONS_URI,
        &[],
        "the home Region after the refusals",
    )
    .await;
    assert_eq!(
        listed_names(&listed),
        vec![HOME_FUNCTION.to_string()],
        "case the home Region after the refusals: a refused call must leave the function that \
         was created, got {}",
        listed.text()
    );

    // And the refused CREATE stored nothing where it was addressed: once that Region is opened,
    // it holds nothing at all.
    let (status, enabled) = account_call(&router, "/enableRegion", json!({ "RegionName": closed }))
        .await;
    assert_eq!(
        status, 200,
        "case EnableRegion {closed}: the opt-in must be accepted, got {status} with {enabled}"
    );
    let opened = poll_until_served(&router, closed).await;
    assert_eq!(
        listed_names(&opened),
        Vec::<String>::new(),
        "case {closed} after the opt-in: the Region a refused create addressed holds nothing, \
         got {}",
        opened.text()
    );
}

/// A Region the account CAN use serves every one of those operations, and serves only its OWN
/// functions: the Regions AWS turns on by default, and the Region codes the Account API
/// publishes no opt-in for at all. Each creates its own function and reads back exactly that
/// one.
#[tokio::test]
async fn a_region_the_account_can_use_serves_only_its_own_functions() {
    let router = emulator();
    create_the_home_function(&router).await;

    for region in DEFAULT_ENABLED_REGIONS.iter().chain(&UNPUBLISHED_REGIONS) {
        let case = format!("the open Region {region}");
        // The home Region already holds its own function; every other Region starts empty, which
        // is what makes the listing below a statement about this Region rather than about the
        // store as a whole.
        let name = format!("region-admission-{region}");
        let created = served(
            &router,
            region,
            "POST",
            FUNCTIONS_URI,
            &create_body(&name),
            &case,
        )
        .await;
        assert_eq!(
            created.json()["FunctionArn"],
            json!(format!(
                "arn:aws:lambda:{region}:000000000000:function:{name}"
            )),
            "case {case}: the created function's ARN names the Region it was created in, got {}",
            created.text()
        );

        let listed = served(&router, region, "GET", FUNCTIONS_URI, &[], &case).await;
        let expected = if *region == HOME_REGION {
            vec![HOME_FUNCTION.to_string(), name.clone()]
        } else {
            vec![name.clone()]
        };
        assert_eq!(
            listed_names(&listed),
            expected,
            "case {case}: a Region lists its own functions and no other Region's, got {}",
            listed.text()
        );

        // And the read of one function is served there too.
        let read = served(
            &router,
            region,
            "GET",
            &format!("{FUNCTIONS_URI}/{name}"),
            &[],
            &case,
        )
        .await;
        assert_eq!(
            read.json()["Configuration"]["FunctionName"],
            json!(name),
            "case {case}: the function must be read back where it was created, got {}",
            read.text()
        );
    }
}

/// Enabling an opt-in Region through the ACCOUNT API opens it for this service, and disabling it
/// again closes it: the admission reads the account's own opt-in state rather than a catalogue
/// copy of its own.
#[tokio::test]
async fn enabling_a_region_through_the_account_api_opens_it_for_this_service() {
    let router = emulator();
    create_the_home_function(&router).await;

    // Before any opt-in: refused, and the refused CREATE writes nothing.
    let refused = call(
        &router,
        OPTED_IN_REGION,
        "POST",
        FUNCTIONS_URI,
        &create_body("region-admission-opted-in"),
    )
    .await;
    assert_refused(
        &format!("CreateFunction in {OPTED_IN_REGION} before the opt-in"),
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
        listed_names(&listed),
        Vec::<String>::new(),
        "case ListFunctions in {OPTED_IN_REGION} after the opt-in: the Region a refused create \
         addressed holds nothing, got {}",
        listed.text()
    );

    // The whole surface is served there now: the function is created and read back.
    let case = format!("{OPTED_IN_REGION} after the opt-in");
    let name = "region-admission-opted-in";
    served(
        &router,
        OPTED_IN_REGION,
        "POST",
        FUNCTIONS_URI,
        &create_body(name),
        &case,
    )
    .await;
    let read = served(
        &router,
        OPTED_IN_REGION,
        "GET",
        &format!("{FUNCTIONS_URI}/{name}"),
        &[],
        &case,
    )
    .await;
    assert_eq!(
        read.json()["Configuration"]["FunctionName"],
        json!(name),
        "case {case}: the function must be read back where it was created, got {}",
        read.text()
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
    let after = poll_until_refused(&router, OPTED_IN_REGION).await;
    assert_refused(
        &format!("ListFunctions in {OPTED_IN_REGION} after the opt-out"),
        &after,
    );
}

/// Poll `ListFunctions` in `region` until it is SERVED, answering what it answered then.
///
/// The CONDITION, not a duration: a Region whose opt-in has not settled yet is still refused, so
/// this looks again until the Region serves it or the generous [`SETTLE_DEADLINE`] passes.
async fn poll_until_served(router: &MultiServiceRouter, region: &str) -> Answer {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let mut last = String::new();
    while Instant::now() < deadline {
        let answered = call(router, region, "GET", FUNCTIONS_URI, &[]).await;
        if answered.status == 200 {
            return answered;
        }
        last = answered.text();
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!(
        "case the opt-in of {region}: it never served ListFunctions within {SETTLE_DEADLINE:?}, \
         last {last}"
    )
}

/// Poll `ListFunctions` in `region` until it is REFUSED, answering what it was refused with — the
/// mirror of [`poll_until_served`] for an opt-out that has to settle.
async fn poll_until_refused(router: &MultiServiceRouter, region: &str) -> Answer {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let mut last = String::new();
    while Instant::now() < deadline {
        let answered = call(router, region, "GET", FUNCTIONS_URI, &[]).await;
        if answered.status != 200 {
            return answered;
        }
        last = answered.text();
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!(
        "case the opt-out of {region}: it never stopped serving ListFunctions within \
         {SETTLE_DEADLINE:?}, last {last}"
    )
}
