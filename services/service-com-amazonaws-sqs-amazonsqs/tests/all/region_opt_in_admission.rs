// SPDX-License-Identifier: CC0-1.0

//! The Region OPT-IN admission in front of every Amazon SQS call, driven end to end over the
//! wire through the same `MultiServiceRouter` the emulator serves in production.
//!
//! RULE: an account reaches an AWS Region only once that Region is turned on for it — the
//! Regions AWS turns on for every account, plus the opt-in Regions the account has enabled
//! through the Account API. A request addressed to a Region the account has NOT turned on is
//! REFUSED, with the status, class and sentence AWS answers a credential that is not valid
//! where it was presented with; it is never served, and in particular never answered with an
//! empty listing, because an empty listing is byte-identical to what an available, empty
//! Region answers and a client sweeping the partition's Regions would then read a Region it
//! cannot use as one it can. Which Regions are on for the account is the ACCOUNT API's own
//! state (`EnableRegion` / `DisableRegion`), so a Region enabled through it serves this
//! service's calls from then on, and one disabled again stops serving them.
//!
//! The rows differ along what the rule generalises over:
//!
//! * WHICH Region — four opt-in Regions from four geographies, four Regions AWS enables for
//!   every account, and Region codes that carry no opt-in status at all (three other
//!   partitions'), none of them the Region the issue this suite was written for cited;
//! * WHICH action the request names — an account-wide listing, a name lookup, an attribute
//!   read, a control-plane MUTATION and a data-plane send — because the admission is ahead of
//!   all of them;
//! * WHICH request form the call arrives in — this endpoint's `awsJson1_0` wire and its AWS
//!   Query form — because the rule is about the endpoint a request reached rather than about
//!   one protocol;
//! * and the account's own opt-in STATE: a Region never opted into, one enabled through the
//!   Account API, and one disabled again.
//!
//! What the rule is about is a CLIENT's request at a regional front door, so the in-process
//! hop one emulated service makes into this one — a notification fanned out to a subscribed
//! queue, a poller reading a queue for a function — is not held to it; the last test here
//! pins both halves of that, since nothing a client sends can present itself as such a hop.
//!
//! The Region catalogue below is written out here, with its source named, rather than
//! imported from either crate, so a wrong catalogue in the implementation cannot make these
//! assertions pass.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_sqs_amazonsqs::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use super::support::{
    account, authorization_in, error_code, expected_url_in, form_encode, header_of, host_in,
    message_of, xml_element, FORM_CONTENT_TYPE, QUERY_API_VERSION, QUERY_ERROR_HEADER,
};

/// Regions the AWS General Reference's Region table and the Account Management Reference
/// Guide ("Specify which AWS Regions your account can use") mark as needing an opt-in: an
/// account starts with them disabled. Four rows from four geographies, and none of them the
/// Region the issue this suite was written for cited.
const OPT_IN_REGIONS: [&str; 4] = ["ap-east-1", "eu-central-2", "il-central-1", "me-south-1"];

/// Regions the same source lists as enabled by default, so every account reaches them without
/// opting in. Four rows from four geographies.
const DEFAULT_ENABLED_REGIONS: [&str; 4] =
    ["us-east-1", "eu-west-3", "ap-northeast-3", "sa-east-1"];

/// Region codes that carry no opt-in status for this account at all: Regions of the GovCloud,
/// China and isolated partitions (an account of the commercial partition reaches none of them,
/// and no opt-in is published for them). The admission answers what AWS publishes about
/// Regions rather than reading authorization out of caller-controlled endpoint text, so these
/// are served.
const UNPUBLISHED_REGIONS: [&str; 3] = ["us-gov-west-1", "cn-north-1", "us-iso-east-1"];

/// The Region a row opts in and out of again: an opt-in Region of the catalogue above that no
/// other test here enables.
const OPTED_IN_REGION: &str = "ap-southeast-4";

/// The class AWS answers a request addressed to a Region the account has not turned on with,
/// as the `awsJson` family NAMES it: the credential presented is not valid at the endpoint it
/// reached. Recorded evidence: a `ListQueues` addressed to a Region the account has not opted
/// into is answered `403`, and the body of that `application/x-amz-json-1.0` answer names this
/// class.
const UNRECOGNIZED_CLIENT: &str = "UnrecognizedClientException";

/// The name the AWS QUERY vocabulary gives the same class. This endpoint publishes one API in
/// two request forms and is `awsQueryCompatible`, so every error it answers is known by both
/// names: a JSON answer carries this one in its legacy query report beside the class its body
/// names — which is the code a query-compatible SDK reports to its caller — and the query
/// form's own document states it in `<Code>`.
const INVALID_CLIENT_TOKEN_ID: &str = "InvalidClientTokenId";

/// The fault side that report names for a refusal the CALLER caused.
const SENDER_FAULT: &str = "Sender";

/// The sentence that refusal carries, as AWS words it — fixed text, naming nothing of the
/// request.
const INVALID_TOKEN_SENTENCE: &str = "The security token included in the request is invalid.";

/// The status it carries.
const FORBIDDEN: u16 = 403;

/// How long a row waits for the account's opt-in state to take effect on this service before
/// calling the admission broken. Generous slack over the Account API's own transition span,
/// which this suite deliberately does not import: a row polls for the OBSERVED answer to
/// change rather than for a duration it was told, so a loaded machine is not a failure.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);

/// How long a row waits between polls.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The queue every row names. The rule is about the Region a request addresses, so nothing
/// else about the queue varies.
const QUEUE: &str = "region-opt-in-admission";

/// One answer as a client reads it off the wire.
struct Answer {
    status: u16,
    body: String,
    /// The legacy query report the answer carries, if any ([`QUERY_ERROR_HEADER`]).
    query_error: Option<String>,
}

impl Answer {
    /// The answer's body as JSON, or `Value::Null` for a body that is no JSON document.
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }

    /// The error class the answer's BODY names, read the way a client of either request form
    /// reads it: the JSON body's discriminator, or the `<Code>` of the query form's error
    /// document.
    fn code(&self) -> String {
        match xml_element(&self.body, "Code") {
            Some(code) => code,
            None => error_code(&self.json()),
        }
    }

    /// The sentence the answer states, from whichever member of the two documents carries it.
    fn message(&self) -> String {
        xml_element(&self.body, "Message").unwrap_or_else(|| message_of(&self.json()))
    }

    /// Whether the answer's body names `element` at all — the question "could a client read
    /// this as the answer of an available Region".
    fn names(&self, element: &str) -> bool {
        self.body.contains(element)
    }
}

/// Which request form a row sends its call in: the two forms this one endpoint serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    /// `awsJson1_0`: `POST /` with `X-Amz-Target: AmazonSQS.<Operation>` and a JSON body.
    Json,
    /// The AWS Query form: a form-encoded `POST /` whose `Action` field names the operation.
    Query,
}

/// Every form the rows span.
const FORMS: [Form; 2] = [Form::Json, Form::Query];

/// One Amazon SQS endpoint of this emulator, holding SQS and the Account API over ONE shared
/// engine — the way `core/router` mounts them. The Account API is what turns a Region on for
/// the account, and this service reads that state, so a suite about the admission needs both.
struct Endpoint {
    router: MultiServiceRouter,
}

impl Endpoint {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_account_account::EmulatedService::new(
            engine,
        ));
        Self { router }
    }

    /// Call `operation` in `region` in the request `form`, and answer what the endpoint
    /// answered.
    async fn call(&self, form: Form, region: &str, operation: &str, input: &Value) -> Answer {
        self.called(form, region, operation, input, false).await
    }

    /// The same call made as the IN-PROCESS hop one emulated service makes into this one: the
    /// chain-depth extension the framework stamps on every callback is what marks it, and an
    /// external request carries none of it.
    async fn called_in_process(&self, region: &str, operation: &str, input: &Value) -> Answer {
        self.called(Form::Json, region, operation, input, true).await
    }

    async fn called(
        &self,
        form: Form,
        region: &str,
        operation: &str,
        input: &Value,
        in_process: bool,
    ) -> Answer {
        let builder = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", host_in(region))
            .header("authorization", authorization_in(region));
        let (builder, body) = match form {
            Form::Json => (
                builder
                    .header("content-type", "application/x-amz-json-1.0")
                    .header("x-amz-target", format!("AmazonSQS.{operation}")),
                serde_json::to_vec(input).expect("the request body serializes"),
            ),
            Form::Query => (
                builder.header("content-type", FORM_CONTENT_TYPE),
                query_form(operation, input).into_bytes(),
            ),
        };
        let builder = if in_process {
            builder.extension(::smithy_server_runtime::CallbackRecursionDepth(1))
        } else {
            builder
        };
        let request = builder
            .body(Bytes::from(body))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        Answer {
            status: response.status().as_u16(),
            query_error: header_of(response.headers(), QUERY_ERROR_HEADER),
            body: String::from_utf8_lossy(response.body()).to_string(),
        }
    }

    /// Make one ACCOUNT API call (`restJson1`, one URI per operation), answering its HTTP
    /// status and body. The credential scope names that service, which is what routes it
    /// there.
    async fn account_call(&self, uri: &str, region_name: &str) -> (u16, String) {
        let request = ::http::Request::builder()
            .method("POST")
            .uri(uri)
            .header("host", "account.us-east-1.amazonaws.com")
            .header("content-type", "application/json")
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/us-east-1/account/aws4_request, \
                 SignedHeaders=host, Signature=0000",
            )
            .body(Bytes::from(format!(r#"{{"RegionName":"{region_name}"}}"#)))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        (
            response.status().as_u16(),
            String::from_utf8_lossy(response.body()).to_string(),
        )
    }
}

/// One JSON input as the AWS Query form spells the same call: the `Action`, this API's own
/// version, and one field per member of the input — which is all the inputs below carry.
fn query_form(operation: &str, input: &Value) -> String {
    let mut body = format!("Action={operation}&Version={QUERY_API_VERSION}");
    for (name, value) in input.as_object().into_iter().flatten() {
        let Some(text) = value.as_str() else {
            continue;
        };
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(text));
    }
    body
}

/// The calls a row presents to a Region: the account-wide listing the issue cited, the lookup
/// of a queue by name, an attribute read, a control-plane MUTATION and a data-plane send — so
/// the admission is shown to sit ahead of each class rather than only ahead of one listing.
///
/// Each one's answer names a member a client reads a served call by, which is what the rows
/// then assert is absent.
fn calls(region: &str) -> Vec<(&'static str, Value, &'static str)> {
    let url = expected_url_in(region, QUEUE);
    vec![
        ("ListQueues", json!({}), "QueueUrls"),
        ("CreateQueue", json!({"QueueName": QUEUE}), "QueueUrl"),
        ("GetQueueUrl", json!({"QueueName": QUEUE}), "QueueUrl"),
        (
            "GetQueueAttributes",
            json!({"QueueUrl": url}),
            "Attributes",
        ),
        (
            "SendMessage",
            json!({"QueueUrl": url, "MessageBody": "hello"}),
            "MessageId",
        ),
    ]
}

/// Assert that `answer` is the refusal a Region the account has not turned on answers with:
/// the status, the class and the sentence, which are the whole answer.
///
/// WHICH name the class is stated by is the request form's own vocabulary, and a JSON answer
/// of this `awsQueryCompatible` endpoint states BOTH — the `awsJson` class in its body and the
/// query code in its legacy report, which is the one a query-compatible SDK reports — so each
/// form's row asserts the names that form carries.
fn assert_refused(case: &str, form: Form, answer: &Answer) {
    let expected_class = match form {
        Form::Json => UNRECOGNIZED_CLIENT,
        Form::Query => INVALID_CLIENT_TOKEN_ID,
    };
    assert_eq!(
        (
            answer.status,
            answer.code().as_str(),
            answer.message().as_str()
        ),
        (FORBIDDEN, expected_class, INVALID_TOKEN_SENTENCE),
        "case {case}: expected {FORBIDDEN} {expected_class} with AWS's own sentence, got {} \
         with {:?}",
        answer.status,
        answer.body
    );
    if form == Form::Json {
        assert_eq!(
            answer.query_error.as_deref(),
            Some(format!("{INVALID_CLIENT_TOKEN_ID};{SENDER_FAULT}").as_str()),
            "case {case}: a JSON answer of this endpoint reports the same class by its query \
             code beside the fault side, got {:?}",
            answer.query_error
        );
    }
}

/// Every call addressed to a Region the account has not opted into is refused — in either
/// request form this endpoint serves, and whichever class of call it is.
#[tokio::test]
async fn a_region_the_account_has_not_opted_into_refuses_every_call() {
    let endpoint = Endpoint::new();

    for region in OPT_IN_REGIONS {
        for form in FORMS {
            for (operation, input, served_member) in calls(region) {
                let answer = endpoint.call(form, region, operation, &input).await;
                let case = format!("{operation} in {region} as {form:?}");
                assert_refused(&case, form, &answer);
                // ...and nothing a client could read as the answer of an available Region: no
                // listing, and no resource minted by the refused create.
                assert!(
                    !answer.names(served_member),
                    "case {case}: a Region the account cannot use must not answer a \
                     {served_member} a client could read as an available Region, got {:?}",
                    answer.body
                );
            }
        }
    }
}

/// A Region the account CAN use serves those calls: the Regions AWS turns on by default, and
/// the Region codes no opt-in is published for at all. The create is read back where it was
/// made, which is what a Region being open means.
#[tokio::test]
async fn a_region_the_account_can_use_serves_its_calls() {
    let endpoint = Endpoint::new();

    for region in DEFAULT_ENABLED_REGIONS.iter().chain(&UNPUBLISHED_REGIONS) {
        for form in FORMS {
            let answer = endpoint.call(form, region, "ListQueues", &json!({})).await;
            assert_eq!(
                answer.status,
                200,
                "case ListQueues in {region} as {form:?}: a Region this account can use serves \
                 its calls, got {} with {:?}",
                answer.status,
                answer.body
            );
        }
        assert_round_trip(&endpoint, region).await;
    }
}

/// Enabling an opt-in Region through the ACCOUNT API opens it for this service, and disabling
/// it again closes it — the admission reads the account's own opt-in state rather than a copy
/// of a catalogue.
#[tokio::test]
async fn enabling_a_region_through_the_account_api_opens_it_for_this_service() {
    let endpoint = Endpoint::new();

    // Before any opt-in: refused, and the refused create mints nothing.
    let created = endpoint
        .call(
            Form::Json,
            OPTED_IN_REGION,
            "CreateQueue",
            &json!({"QueueName": QUEUE}),
        )
        .await;
    assert_refused(
        &format!("CreateQueue in {OPTED_IN_REGION} before the opt-in"),
        Form::Json,
        &created,
    );

    // The opt-in itself, made through the API that owns it.
    let (status, body) = endpoint.account_call("/enableRegion", OPTED_IN_REGION).await;
    assert_eq!(
        status, 200,
        "case EnableRegion {OPTED_IN_REGION}: the opt-in must be accepted, got {status} with \
         {body:?}"
    );

    // The opt-in completes on the Account API's own schedule, so the row polls for the answer
    // to change rather than waiting out a span it was told.
    let listed = poll_until(&endpoint, OPTED_IN_REGION, Served::Yes).await;
    assert!(
        !listed.names("QueueUrls"),
        "case ListQueues in {OPTED_IN_REGION} after the opt-in: the Region a refused create \
         addressed holds nothing, got {:?}",
        listed.body
    );

    // An open Region serves the whole surface: the queue is created there and read back from
    // there.
    assert_round_trip(&endpoint, OPTED_IN_REGION).await;

    // Disabling it again closes the Region: the endpoint stops serving this account.
    let (status, body) = endpoint
        .account_call("/disableRegion", OPTED_IN_REGION)
        .await;
    assert_eq!(
        status, 200,
        "case DisableRegion {OPTED_IN_REGION}: the opt-out must be accepted, got {status} with \
         {body:?}"
    );
    let refused = poll_until(&endpoint, OPTED_IN_REGION, Served::No).await;
    assert_refused(
        &format!("ListQueues in {OPTED_IN_REGION} after the opt-out"),
        Form::Json,
        &refused,
    );
}

/// The IN-PROCESS hop one emulated service makes into this one is not a client's request at a
/// regional front door, so it is not held to the account's Region opt-in — while the very same
/// call made by a client in the same Region is. Both halves, over every opt-in Region of the
/// table, because the second is what keeps the first from being a way around the admission:
/// the marker is the chain-depth extension the framework stamps on a callback, which a
/// client's request carries none of.
#[tokio::test]
async fn the_in_process_hop_of_another_service_is_not_held_to_the_opt_in() {
    let endpoint = Endpoint::new();

    for region in OPT_IN_REGIONS {
        let name = format!("{QUEUE}-delivered");
        let created = endpoint
            .called_in_process(region, "CreateQueue", &json!({"QueueName": name}))
            .await;
        let url = expected_url_in(region, &name);
        assert_eq!(
            (created.status, created.json()["QueueUrl"].as_str()),
            (200, Some(url.as_str())),
            "case CreateQueue in {region} as the in-process hop: expected it served, got {} \
             with {:?}",
            created.status,
            created.body
        );
        let sent = endpoint
            .called_in_process(
                region,
                "SendMessage",
                &json!({"QueueUrl": url, "MessageBody": "hello"}),
            )
            .await;
        assert!(
            sent.status == 200 && sent.json()["MessageId"].is_string(),
            "case SendMessage in {region} as the in-process hop: the delivery reaches the \
             queue it addressed, got {} with {:?}",
            sent.status,
            sent.body
        );
        // The same two calls from a CLIENT are refused all the same.
        for (operation, input) in [
            ("CreateQueue", json!({"QueueName": name})),
            ("ListQueues", json!({})),
        ] {
            let answer = endpoint.call(Form::Json, region, operation, &input).await;
            assert_refused(
                &format!("{operation} in {region} from a client"),
                Form::Json,
                &answer,
            );
        }
    }
}

/// Create a queue in `region` and read it back from there: the create is served, mints the url
/// of that Region, and the listing of that Region reports it.
async fn assert_round_trip(endpoint: &Endpoint, region: &str) {
    let name = format!("{QUEUE}-roundtrip");
    let created = endpoint
        .call(
            Form::Json,
            region,
            "CreateQueue",
            &json!({"QueueName": name}),
        )
        .await;
    let url = expected_url_in(region, &name);
    assert_eq!(
        (created.status, created.json()["QueueUrl"].as_str()),
        (200, Some(url.as_str())),
        "case CreateQueue in {region}: an open Region creates the queue of this account \
         ({}), got {} with {:?}",
        account(),
        created.status,
        created.body
    );
    let listed = endpoint.call(Form::Json, region, "ListQueues", &json!({})).await;
    assert!(
        listed.status == 200 && listed.names(&url),
        "case ListQueues in {region} after the create: the queue is read back where it was \
         created ({url}), got {} with {:?}",
        listed.status,
        listed.body
    );
}

/// Whether a row is waiting for the Region to start or to stop serving its calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Served {
    Yes,
    No,
}

/// Poll `ListQueues` in `region` until it is served (or refused as a Region the account cannot
/// use), answering what it answered then.
///
/// The CONDITION, not a duration: a Region whose opt-in has not settled yet is still refused,
/// so the row looks again until the answer changes or the generous [`SETTLE_DEADLINE`] passes.
async fn poll_until(endpoint: &Endpoint, region: &str, wanted: Served) -> Answer {
    let started = Instant::now();
    let mut last = String::new();
    while started.elapsed() < SETTLE_DEADLINE {
        let answer = endpoint.call(Form::Json, region, "ListQueues", &json!({})).await;
        let served = match answer.status {
            200 => Served::Yes,
            _ if answer.code() == UNRECOGNIZED_CLIENT => Served::No,
            _ => {
                last = answer.body;
                tokio::time::sleep(POLL_INTERVAL).await;
                continue;
            }
        };
        if served == wanted {
            return answer;
        }
        last = answer.body;
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!(
        "case ListQueues in {region}: it never reached {wanted:?} within {SETTLE_DEADLINE:?}, \
         last {last:?}"
    )
}
