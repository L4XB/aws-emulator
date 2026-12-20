// SPDX-License-Identifier: CC0-1.0

//! The VALUE half a constraint clause states for the members the CERTIFICATE and POLICY planes
//! of AWS IoT are addressed by: none.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `iot` signing name — so what is asserted is what an AWS SDK client
//! would see, not an internal function's return value.
//!
//! The rule under test: which half of a constraint clause a member is stated with is a fact
//! about the MEMBER rather than about the request or the requirement, and the members a
//! certificate, a policy and a certificate provider are addressed by are stated with the
//! requirement ALONE — `Value at '<member>' failed to satisfy constraint: <requirement>` — at
//! every operation that carries them, in whatever binding, and whether the value broke the
//! member's `@pattern` or either end of its `@length`. The default is the other way round
//! (`tests/all/quoted_value_half_of_a_string_clause.rs` pins it), so the contrast rows below
//! drive a member of the same shape class that IS quoted.
//!
//! The rows differ along what the rule generalises over rather than reproducing one recorded
//! request: five operations across the two planes (a certificate's delete and its transfer
//! cancel, a policy's delete, a policy version's create and delete, and a certificate
//! provider's create), both constraint classes, and both the path-label and the body bindings.
//! Each bound and expression is the one the member's own type declares
//! (`smithy_query(query="shape",shape="CertificateId,PolicyName,CertificateProviderName")`:
//! `CertificateId` is `length 64..64, pattern ^(0x)?[a-fA-F0-9]+$`, `PolicyName` is
//! `length 1..128, pattern ^[\w+=,.@-]+$` and `CertificateProviderName` is
//! `length 1..128, pattern ^[\w=,@-]+$`).

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request in this suite is signed for. No refusal here is regional, so no
/// assertion depends on it.
const REGION: &str = "us-east-2";

/// A SigV4 `Authorization` header whose credential scope names the `iot` signing name: the
/// scope is how the router picks the claiming service. The signature itself is never checked
/// here — the harness turns request authentication off, exactly as an unauthenticated
/// emulator runs.
fn signed_for_iot() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTIOT/20260101/{REGION}/iot/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    )
}

/// The emulator under test: ONE shared engine with the IoT service mounted on it, reached the
/// way the production router reaches it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// One call, answered as the status it carried and the `message` its body states.
    async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> (u16, String) {
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(value).expect("a request body serializes")
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://iot.{REGION}.amazonaws.com{path}"))
            .header("authorization", signed_for_iot())
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed: Value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        let message = parsed
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        (status, message)
    }
}

/// The requirement half a clause states for a member outside its `@pattern`, whose expression
/// is quoted without the whole-value anchors the model wraps it in.
fn outside_the_pattern(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}

/// The requirement half a clause states for a member past its `@length` maximum.
fn past_the_maximum(maximum: usize) -> String {
    format!("Member must have length less than or equal to {maximum}")
}

/// A `certificateId` of the modelled form, for the rows that break a constraint on another
/// member of the same request.
fn well_formed_certificate_id() -> String {
    "a".repeat(64)
}

/// One refused request: what it is, how it is sent, the member its clause is about, the text
/// it sent for that member and the requirement the clause states.
struct Row {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    member: &'static str,
    rejected: String,
    requirement: String,
}

/// RULE: the members a certificate, a policy and a certificate provider are addressed by are
/// stated with the requirement alone, on every operation that carries them, in either binding
/// and in either constraint class.
#[tokio::test]
async fn the_certificate_and_policy_members_are_stated_without_the_rejected_value() {
    // A policy name outside its expression: `@`, `=` and `,` are admitted, `~` is not.
    let unpublished_policy_name = "iot-policy-ops@site=a,b.c~";
    // A certificate id outside its expression: `g` is no hexadecimal digit. 64 characters, so
    // the only clause is the expression one.
    let non_hex_certificate_id = format!("{}g", "a".repeat(63));
    // One character past `CertificateId`'s fixed length, every character a hexadecimal digit.
    let over_long_certificate_id = "a".repeat(65);
    // One character past `PolicyName`'s maximum, every character one its expression admits.
    let over_long_policy_name = "p".repeat(129);

    let rows = vec![
        Row {
            case: "DeleteCertificate with a certificate id outside its expression",
            method: "DELETE",
            path: format!("/certificates/{non_hex_certificate_id}"),
            body: None,
            member: "certificateId",
            rejected: non_hex_certificate_id.clone(),
            requirement: outside_the_pattern("(0x)?[a-fA-F0-9]+"),
        },
        Row {
            case: "CancelCertificateTransfer with a certificate id past its fixed length",
            method: "PATCH",
            path: format!("/cancel-certificate-transfer/{over_long_certificate_id}"),
            body: None,
            member: "certificateId",
            rejected: over_long_certificate_id.clone(),
            requirement: past_the_maximum(64),
        },
        Row {
            case: "DeleteCertificate with a certificate id past its fixed length",
            method: "DELETE",
            path: format!("/certificates/{over_long_certificate_id}"),
            body: None,
            member: "certificateId",
            rejected: over_long_certificate_id.clone(),
            requirement: past_the_maximum(64),
        },
        Row {
            case: "DeletePolicy with a policy name outside its expression",
            method: "DELETE",
            path: format!("/policies/{unpublished_policy_name}"),
            body: None,
            member: "policyName",
            rejected: unpublished_policy_name.to_string(),
            requirement: outside_the_pattern("[\\w+=,.@-]+"),
        },
        Row {
            case: "CreatePolicyVersion with a policy name past its maximum",
            method: "POST",
            path: format!("/policies/{over_long_policy_name}/version"),
            body: Some(json!({ "policyDocument": "{}" })),
            member: "policyName",
            rejected: over_long_policy_name.clone(),
            requirement: past_the_maximum(128),
        },
        Row {
            case: "DeletePolicyVersion with a policy name outside its expression",
            method: "DELETE",
            path: format!("/policies/{unpublished_policy_name}/version/2"),
            body: None,
            member: "policyName",
            rejected: unpublished_policy_name.to_string(),
            requirement: outside_the_pattern("[\\w+=,.@-]+"),
        },
        Row {
            case: "CreatePolicy with a policy name past its maximum",
            method: "POST",
            path: format!("/policies/{over_long_policy_name}"),
            body: Some(json!({ "policyDocument": "{}" })),
            member: "policyName",
            rejected: over_long_policy_name.clone(),
            requirement: past_the_maximum(128),
        },
        Row {
            case: "CreateCertificateProvider with a provider name outside its expression",
            method: "POST",
            path: "/certificate-providers/iot-cpp-probe!".to_string(),
            body: Some(json!({
                "lambdaFunctionArn": "arn:aws:lambda:us-east-2:000000000000:function:cpp",
                "accountDefaultForOperations": ["CreateCertificateFromCsr"],
            })),
            member: "certificateProviderName",
            rejected: "iot-cpp-probe!".to_string(),
            requirement: outside_the_pattern("[\\w=,@-]+"),
        },
    ];

    for row in rows {
        // A fresh emulator per row: a constraint refusal is decided by the REQUEST, so it must
        // not depend on what another row left behind.
        let emulator = Emulator::new();
        let (status, message) = emulator.call(row.method, &row.path, row.body.as_ref()).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected status 400, got {status} with {message:?}",
            row.case
        );
        let expected = format!(
            "1 validation error detected: Value at '{}' failed to satisfy constraint: {}",
            row.member, row.requirement
        );
        assert_eq!(
            message, expected,
            "case {:?}: expected message {expected:?}, got {message:?}",
            row.case
        );
        assert!(
            !message.contains(&format!("Value '{}'", row.rejected)),
            "case {:?}: expected the clause to state no value, got {message:?}",
            row.case
        );
    }
}

/// The other side of the same decision: a member of the SAME shape class that is not one of
/// those members is still stated with the text the request submitted, so the rows above are
/// about the member and not about the operation or the constraint class.
#[tokio::test]
async fn a_member_outside_those_classes_still_quotes_the_text_submitted() {
    let over_long_thing_name = "t".repeat(129);
    let rows = [
        (
            "CreateThing with a thing name past its maximum",
            "POST",
            format!("/things/{over_long_thing_name}"),
            Some(json!({})),
            "thingName",
            over_long_thing_name.clone(),
            past_the_maximum(128),
        ),
        (
            "DeleteJob with a job id outside its expression",
            "DELETE",
            "/jobs/job.1".to_string(),
            None,
            "jobId",
            "job.1".to_string(),
            outside_the_pattern("[a-zA-Z0-9_-]+"),
        ),
    ];

    for (case, method, path, body, member, rejected, requirement) in rows {
        let emulator = Emulator::new();
        let (status, message) = emulator.call(method, &path, body.as_ref()).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected status 400, got {status} with {message:?}"
        );
        let expected = format!(
            "1 validation error detected: Value '{rejected}' at '{member}' failed to satisfy \
             constraint: {requirement}"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected message {expected:?}, got {message:?}"
        );
    }
}

/// The other side of the table: a request whose every member satisfies its own constraints
/// draws no constraint envelope at all, so each clause above is about the value the request
/// sent rather than about the operation.
#[tokio::test]
async fn a_request_within_every_constraint_draws_no_constraint_clause() {
    let rows: Vec<(&str, &str, String, Option<Value>)> = vec![
        (
            "DeleteCertificate with a certificate id of the modelled form",
            "DELETE",
            format!("/certificates/{}", well_formed_certificate_id()),
            None,
        ),
        (
            "CancelCertificateTransfer with a certificate id of the modelled form",
            "PATCH",
            format!("/cancel-certificate-transfer/{}", well_formed_certificate_id()),
            None,
        ),
        (
            "DeletePolicy with a policy name at its maximum",
            "DELETE",
            format!("/policies/{}", "p".repeat(128)),
            None,
        ),
        (
            "CreateCertificateProvider with a provider name its expression admits",
            "POST",
            "/certificate-providers/iot-cpp_probe=1".to_string(),
            Some(json!({
                "lambdaFunctionArn": "arn:aws:lambda:us-east-2:000000000000:function:cpp",
                "accountDefaultForOperations": ["CreateCertificateFromCsr"],
            })),
        ),
    ];

    for (case, method, path, body) in rows {
        let emulator = Emulator::new();
        let (_status, message) = emulator.call(method, &path, body.as_ref()).await;
        assert!(
            !message.contains(" validation error"),
            "case {case:?}: expected no constraint clause, got {message:?}"
        );
    }
}
