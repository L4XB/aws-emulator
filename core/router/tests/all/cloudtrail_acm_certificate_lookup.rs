// SPDX-License-Identifier: CC0-1.0

//! ACM's control-plane calls read back through CloudTrail's `LookupEvents`.
//!
//! RULE: every control-plane call of an account is a management event of event history, so a
//! call to AWS Certificate Manager — served or refused — is retrievable through
//! `cloudtrail:LookupEvents` by the `EventName` the operation is published under and by the
//! `ResourceName` of the certificate it acted on, carrying `eventSource acm.amazonaws.com`,
//! the certificate ARN, `readOnly` from the operation's own semantics and, for a refused call,
//! the fault's code and the caller's own sentence — with the secret material the serving API
//! withholds (the passphrase an export encrypts with) in no record at all.
//!
//! Only a cross-service suite can pin this: the calls are served by ACM and the records are
//! read back through CloudTrail, and the two meet in the one shared management-event log of
//! the engine `core/router/src/lib.rs` mounts them both on. What each ACM record CARRIES is
//! the ACM-side half, pinned by
//! `services/service-com-amazonaws-acm-certificatemanager/tests/all/management_event_recording.rs`.
//!
//! The rows span what the rule generalises over rather than one call: a write that MINTS the
//! certificate (whose ARN only the answer carries), a read addressing it, a refusal decided on
//! it, and a listing that addresses no certificate as the control.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request is signed for, which is the Region the records are filed in.
const REGION: &str = "us-east-1";

/// The event source of every record an ACM call makes: the model's own
/// `awsService.cloudTrailEventSource`.
const ACM_EVENT_SOURCE: &str = "acm.amazonaws.com";

/// The type CloudTrail names an ACM certificate by in a record's resource list.
const CERTIFICATE_RESOURCE_TYPE: &str = "AWS::CertificateManager::Certificate";

/// The passphrase the refused export carries, which no record may hold.
const PASSPHRASE: &str = "Sim2RealPass123";

/// How often, and for how long at most, a lookup is retried while event history has not yet
/// answered the record. The deadline is far above the span the emulator takes, so a loaded
/// host waits longer rather than failing.
const LOOK: Duration = Duration::from_millis(50);
const LOOKS: usize = 400;

/// How many pages of one lookup are read at most: a bound on this test, not on the API.
const MAX_PAGES: usize = 200;

/// ACM and CloudTrail over one shared engine, exactly as `core/router/src/lib.rs` mounts them.
/// No trail is created: event history holds an account's management calls whether or not a
/// trail exists.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signing is not the subject here, so requests are unauthenticated; the credential scope
    // is still carried, because it is what names the Region and the caller.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_acm_certificatemanager::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_cloudtrail_cloudtrail_20131101::EmulatedService::new(engine),
    );
    router
}

/// One `awsJson1_1` call to `signing_name`'s `<target_prefix>.<operation>`, answered as it
/// stands.
async fn call(
    router: &MultiServiceRouter,
    signing_name: &str,
    target: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", target)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=0000"
            ),
        )
        .body(Bytes::from(body.to_string().into_bytes()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, parsed)
}

/// One ACM call.
async fn acm(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    call(
        router,
        "acm",
        &format!("CertificateManager.{operation}"),
        body,
    )
    .await
}

/// One event a lookup served, as the client reads it.
struct Found {
    event_name: String,
    event_source: String,
    /// The `(ResourceType, ResourceName)` pairs the event reports.
    resources: Vec<(String, String)>,
    /// The record itself, parsed out of `CloudTrailEvent`.
    document: Value,
}

/// Every event of `attributes`, paging `NextToken` to exhaustion.
async fn looked_up(router: &MultiServiceRouter, case: &str, attributes: &Value) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    let mut next: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let mut request = json!({ "LookupAttributes": [attributes], "MaxResults": 1 });
        if let Some(token) = &next {
            request["NextToken"] = json!(token);
        }
        let (status, answered) =
            call(router, "cloudtrail", "CloudTrail_20131101.LookupEvents", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: LookupEvents must answer 200, got {status} {answered}"
        );
        for event in answered["Events"].as_array().unwrap_or(&Vec::new()) {
            let text = event["CloudTrailEvent"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: every event carries its CloudTrailEvent, got {event}")
            });
            let document: Value = serde_json::from_str(text).unwrap_or_else(|error| {
                panic!("case {case:?}: a CloudTrailEvent is JSON ({error}): {text}")
            });
            found.push(Found {
                event_name: event["EventName"].as_str().unwrap_or_default().to_string(),
                event_source: event["EventSource"].as_str().unwrap_or_default().to_string(),
                resources: event["Resources"]
                    .as_array()
                    .unwrap_or(&Vec::new())
                    .iter()
                    .map(|resource| {
                        (
                            resource["ResourceType"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string(),
                            resource["ResourceName"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string(),
                        )
                    })
                    .collect(),
                document,
            });
        }
        next = answered["NextToken"].as_str().map(ToString::to_string);
        if next.is_none() {
            return found;
        }
    }
    panic!(
        "case {case:?}: the lookup must page to exhaustion, got {} events",
        found.len()
    );
}

/// Look `attributes` up until it answers every one of `expected`, or a generous deadline
/// passes. Waits for the CONDITION — a record reaching event history — and never for a span.
async fn awaited(
    router: &MultiServiceRouter,
    case: &str,
    attributes: &Value,
    expected: &[&str],
) -> Vec<Found> {
    let mut seen: Vec<String> = Vec::new();
    for _ in 0..LOOKS {
        let found = looked_up(router, case, attributes).await;
        seen = found.iter().map(|one| one.event_name.clone()).collect();
        if expected.iter().all(|name| seen.iter().any(|got| got == name)) {
            return found;
        }
        tokio::time::sleep(LOOK).await;
    }
    panic!("case {case:?}: expected the records of {expected:?} in event history, got {seen:?}");
}

/// The one event of `events` published under `event_name`.
fn one<'a>(case: &str, events: &'a [Found], event_name: &str) -> &'a Found {
    let matching: Vec<&Found> = events
        .iter()
        .filter(|found| found.event_name == event_name)
        .collect();
    assert_eq!(
        matching.len(),
        1,
        "case {case:?}: expected exactly one {event_name} event, got {:?}",
        events
            .iter()
            .map(|found| found.event_name.as_str())
            .collect::<Vec<&str>>()
    );
    matching[0]
}

/// RULE: an ACM management call reaches CloudTrail event history and is answered by a lookup
/// over the certificate it acted on and by one over its own event name.
#[tokio::test]
async fn an_acm_management_call_is_found_in_cloudtrail_event_history() {
    let router = router();
    let account = engine::EMULATOR_ACCOUNT_ID;

    // A write that MINTS the certificate: nothing the request carries names it, so the record
    // can only name it from what the call answered.
    let (status, requested) = acm(
        &router,
        "RequestCertificate",
        &json!({
            "DomainName": "audited.lookup.example.com",
            "ValidationMethod": "DNS",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: RequestCertificate must answer 200, got {status} {requested}"
    );
    let arn = requested["CertificateArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: RequestCertificate names no certificate: {requested}"))
        .to_string();

    // A read addressing that certificate, and a refusal decided on it: a certificate whose
    // request named no export option cannot be exported, so this call carries a passphrase and
    // is refused.
    let (status, described) = acm(
        &router,
        "DescribeCertificate",
        &json!({ "CertificateArn": &arn }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: DescribeCertificate must answer 200, got {status} {described}"
    );
    let (status, refused) = acm(
        &router,
        "ExportCertificate",
        &json!({
            "CertificateArn": &arn,
            "Passphrase": aws_smithy_types::base64::encode(PASSPHRASE.as_bytes()),
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "setup: the export of a certificate export was never enabled for must be refused 400, \
         got {status} {refused}"
    );
    let refusal_message = refused["message"]
        .as_str()
        .or_else(|| refused["Message"].as_str())
        .unwrap_or_else(|| panic!("setup: the refusal carries a sentence: {refused}"))
        .to_string();

    // The control: a listing addresses no one certificate, so a lookup by this certificate
    // must not answer it.
    let (status, listed) = acm(&router, "ListCertificates", &json!({})).await;
    assert_eq!(
        status, 200,
        "setup: ListCertificates must answer 200, got {status} {listed}"
    );

    // Found by the RESOURCE the calls acted on.
    let case = "a lookup by the certificate's ARN";
    let by_resource = awaited(
        &router,
        case,
        &json!({ "AttributeKey": "ResourceName", "AttributeValue": &arn }),
        &["RequestCertificate", "DescribeCertificate", "ExportCertificate"],
    )
    .await;
    assert!(
        !by_resource
            .iter()
            .any(|found| found.event_name == "ListCertificates"),
        "case {case:?}: a call that addressed no certificate is not answered by a lookup over \
         one, got {:?}",
        by_resource
            .iter()
            .map(|found| found.event_name.as_str())
            .collect::<Vec<&str>>()
    );
    for (event_name, read_only, error) in [
        ("RequestCertificate", false, None),
        ("DescribeCertificate", true, None),
        (
            "ExportCertificate",
            false,
            Some(("ValidationException", refusal_message.as_str())),
        ),
    ] {
        let found = one(case, &by_resource, event_name);
        assert_eq!(
            found.event_source, ACM_EVENT_SOURCE,
            "case {case:?} {event_name}: expected eventSource {ACM_EVENT_SOURCE}, got {}",
            found.event_source
        );
        assert!(
            found
                .resources
                .contains(&(CERTIFICATE_RESOURCE_TYPE.to_string(), arn.clone())),
            "case {case:?} {event_name}: the event must name the certificate it acted on, got \
             {:?}",
            found.resources
        );
        assert_eq!(
            found.document.get("readOnly"),
            Some(&json!(read_only)),
            "case {case:?} {event_name}: expected readOnly {read_only}, got {}",
            found.document
        );
        assert_eq!(
            found.document.get("recipientAccountId"),
            Some(&json!(account)),
            "case {case:?} {event_name}: expected the account the call was served for, got {}",
            found.document
        );
        match error {
            None => assert_eq!(
                found.document.get("errorCode"),
                None,
                "case {case:?} {event_name}: a served call records no errorCode, got {}",
                found.document
            ),
            Some((code, message)) => {
                assert_eq!(
                    found.document.get("errorCode"),
                    Some(&json!(code)),
                    "case {case:?} {event_name}: expected errorCode {code}, got {}",
                    found.document
                );
                assert_eq!(
                    found.document.get("errorMessage"),
                    Some(&json!(message)),
                    "case {case:?} {event_name}: expected the caller's own sentence \
                     {message:?}, got {}",
                    found.document
                );
            }
        }
    }

    // And found by the EVENT NAME the operation is published under, which is the other
    // attribute a client audits a service's calls by.
    for event_name in [
        "RequestCertificate",
        "DescribeCertificate",
        "ExportCertificate",
        "ListCertificates",
    ] {
        let case = "a lookup by event name";
        let by_name = awaited(
            &router,
            case,
            &json!({ "AttributeKey": "EventName", "AttributeValue": event_name }),
            &[event_name],
        )
        .await;
        let found = one(case, &by_name, event_name);
        assert_eq!(
            found.event_source, ACM_EVENT_SOURCE,
            "case {case:?} {event_name}: expected eventSource {ACM_EVENT_SOURCE}, got {}",
            found.event_source
        );
    }

    // The passphrase the refused export carried is in no record a lookup serves.
    let every = looked_up(
        &router,
        "every record of this service",
        &json!({ "AttributeKey": "EventSource", "AttributeValue": ACM_EVENT_SOURCE }),
    )
    .await;
    let held = serde_json::to_string(
        &every
            .iter()
            .map(|found| found.document.clone())
            .collect::<Vec<Value>>(),
    )
    .expect("the records serialize");
    assert!(
        !held.contains(PASSPHRASE),
        "case \"the export passphrase\": no record may carry it, and event history holds {held}"
    );
    assert!(
        held.contains("HIDDEN_DUE_TO_SECURITY_REASONS"),
        "case \"the export passphrase\": the record still shows the member was carried, and \
         event history holds {held}"
    );
}
