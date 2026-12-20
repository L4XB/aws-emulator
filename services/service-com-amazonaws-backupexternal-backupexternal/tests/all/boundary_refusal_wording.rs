// SPDX-License-Identifier: CC0-1.0

//! The TEXT a request REFUSED AT THE BOUNDARY carries, end to end over the wire.
//!
//! Every case builds the production `MultiServiceRouter`, mounts this service on one shared
//! engine and dispatches real `restJson1` requests — the same path a socket-served SDK
//! request takes — so what is pinned is the HTTP behaviour, not a handler called directly.
//!
//! A value outside a constraint the model declares is refused before any handler runs, and
//! the sentence that refusal carries is part of the contract: a client reads the member and
//! the requirement back out of it. The rules under test, asserted over a SET of inputs rather
//! than one request:
//!
//! * the refusal is `400 ValidationException` carrying
//!   `N validation error(s) detected: Value at '<member path>' failed to satisfy constraint:
//!   <requirement>`, with the offending VALUE left out of every clause — this service echoes
//!   nothing a request sent back into an error body;
//! * a `@pattern` requirement is quoted WITHOUT the anchors a whole-value expression wraps it
//!   in — the requirement is the expression, not the anchoring;
//! * a constraint broken by the ELEMENTS of a collection is stated at that MEMBER, with every
//!   requirement the element shape declares nested inside
//!   `Member must satisfy constraint: [ … ]` — so one offending element, two offending
//!   elements and two broken constraints of one element are all ONE validation error about
//!   one member.
//!
//! `tests/all/create_appliance_contract.rs` owns the same envelope over the scalar classes a
//! create carries and over a tag MAP's keys; the rows below drive it over a list's own
//! `@length`, a list's ELEMENTS, a map's own `@length` and one scalar, so the two suites meet
//! at the same sentence.
//!
//! The rules hold for every operation of this service, so the rows below drive them through
//! the operations whose inputs carry a constrained collection, a constrained element and a
//! constrained scalar.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_backupexternal_backupexternal::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region the caller's SigV4 credential scope names.
const REGION: &str = "us-east-2";

/// An appliance ARN of the modelled form, which every row below addresses: these cases are
/// about the refusal of a VALUE, so the resource is never looked up.
fn appliance_arn() -> String {
    format!(
        "arn:aws:backup-external:{REGION}:{}:appliance:00000000-0000-4000-8000-000000000000",
        ::engine::emulator_account_id()
    )
}

/// The requirements `TagKey` declares, as the shape publishes them
/// (`smithy_query(query="shape",shape="TagKey")`: `@length(1, 128)` and the pattern
/// `^[\p{L}\p{Z}\p{N}_.:/=+\-@]*$`, stated without its anchors).
const TAG_KEY_REQUIREMENTS: &str = "Member must satisfy constraint: [Member must have length \
                                    less than or equal to 128, Member must have length \
                                    greater than or equal to 1, Member must satisfy regular \
                                    expression pattern: [\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*]";

/// Percent-encode the reserved characters an ARN bound to a URI label carries.
fn encoded(resource_arn: &str) -> String {
    resource_arn
        .replace('%', "%25")
        .replace(':', "%3A")
        .replace('/', "%2F")
}

/// A backup-external emulator and the one wire path into it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These cases exercise the modelled behaviour, not signature verification.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        // With the clock stopped no transition falls due, so nothing a case asserts can
        // depend on how fast the host ran the case before it.
        ::service_common::clock::stop(&*engine).expect("the in-memory engine holds a clock");
        Self { router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, String, String) {
        let payload = body
            .map(|value| serde_json::to_vec(&value).expect("a serializable request body"))
            .unwrap_or_default();
        let request = ::http::Request::builder()
            .method(method)
            .uri(format!(
                "https://backup-external.{REGION}.amazonaws.com{path}"
            ))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20260112/{REGION}/backup-external/aws4_request, \
                     SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .header("content-type", "application/json")
            .body(::bytes::Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let raw = response.body().clone();
        let document: Value = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(Value::Null)
        };
        let code = if error_type.is_empty() {
            document["__type"].as_str().unwrap_or_default().to_string()
        } else {
            error_type
        };
        let code = code
            .rsplit(['#', '/', ':'])
            .next()
            .unwrap_or_default()
            .to_string();
        let message = ["Message", "message"]
            .iter()
            .find_map(|key| document[*key].as_str())
            .unwrap_or_default()
            .to_string();
        (status, code, message)
    }
}

#[tokio::test]
async fn a_value_outside_a_modelled_constraint_is_refused_as_aws_words_it() {
    let emulator = Emulator::new();
    let arn = appliance_arn();
    let tags_path = format!("/tags/{}", encoded(&arn));

    // 201 keys: one past `TagKeyList`'s own `@length(max: 200)`.
    let too_many_keys: Vec<String> = (0..201).map(|index| format!("key-{index}")).collect();
    // A key one character past `TagKey`'s `@length(max: 128)`.
    let long_key = "k".repeat(129);
    // 201 tags: one past `AwsTagMap`'s own `@length(max: 200)`.
    let too_many_tags: serde_json::Map<String, Value> = (0..201)
        .map(|index| (format!("key-{index}"), Value::from("v")))
        .collect();

    let rows: Vec<(&str, &str, String, Option<Value>, String)> = vec![
        (
            // A LIST over its own maximum: stated with no value at all.
            "more tag keys than the modelled list admits",
            "POST",
            format!("{tags_path}/remove"),
            Some(json!({ "TagKeys": too_many_keys })),
            "1 validation error detected: Value at 'tagKeys' failed to satisfy constraint: \
             Member must have length less than or equal to 200"
                .to_string(),
        ),
        (
            // An ELEMENT outside its own pattern: stated at the member, with the element
            // shape's whole requirement set.
            "a tag key outside the modelled character class",
            "POST",
            format!("{tags_path}/remove"),
            Some(json!({ "TagKeys": ["cost#centre"] })),
            format!(
                "1 validation error detected: Value at 'tagKeys' failed to satisfy \
                 constraint: {TAG_KEY_REQUIREMENTS}"
            ),
        ),
        (
            // A second offending element, and a second broken requirement, are still ONE
            // validation error about the one member.
            "two tag keys outside the modelled bounds at once",
            "POST",
            format!("{tags_path}/remove"),
            Some(json!({ "TagKeys": [long_key.as_str(), "cost#centre"] })),
            format!(
                "1 validation error detected: Value at 'tagKeys' failed to satisfy \
                 constraint: {TAG_KEY_REQUIREMENTS}"
            ),
        ),
        (
            // A MAP over its own maximum: stated with no value either.
            "more tags than the modelled map admits",
            "POST",
            format!("{tags_path}/add"),
            Some(json!({ "Tags": Value::Object(too_many_tags) })),
            "1 validation error detected: Value at 'tags' failed to satisfy constraint: \
             Member must have length less than or equal to 200"
                .to_string(),
        ),
        (
            // A SCALAR outside its own pattern keeps its own clause: the value it submitted,
            // its own member path, and the expression without its anchors.
            "an IAM role ARN outside the modelled pattern",
            "POST",
            "/appliances/appliance".to_string(),
            Some(json!({
                "ApplianceName": "appliance-one",
                "EnvironmentType": "EC2",
                "ApplianceIamRoleArn": "not-a-role-arn",
                "NodeFaultTolerance": 1,
                "NetworkConfiguration": {
                    "SubnetGateway": "10.0.0.1",
                    "SubnetMask": "255.255.255.0",
                    "DnsServers": ["10.0.0.2"],
                    "NtpServers": ["10.0.0.3"],
                },
            })),
            "1 validation error detected: Value at 'applianceIamRoleArn' failed to satisfy \
             constraint: Member must satisfy regular expression pattern: \
             arn:aws[a-z0-9-]{0,30}:iam::[0-9]{12}:role/[a-zA-Z0-9+=,.@_/-]+"
                .to_string(),
        ),
    ];

    for (case, method, path, body, expected) in rows {
        let (status, code, message) = emulator.call(method, &path, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {message:?}"
        );
        assert_eq!(
            code, "ValidationException",
            "case {case:?}: got {code:?} with {message:?}"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}
