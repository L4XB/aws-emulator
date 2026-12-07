// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ANSWER CloudWatch Logs gives a request its authentication layer
//! refused: which class the refusal is, the code and sentence that class carries, and the
//! status it is answered at.
//!
//! The rule under test: an authentication failure is not an authorization denial, and the three
//! ways a credential fails are three different answers —
//!
//! * a SigV4 credential the account does not hold never named a caller to authorize, so the
//!   request is refused as the unknown credential it presented:
//!   `UnrecognizedClientException` with the fixed sentence AWS's credential-resolution stage
//!   carries, at HTTP 400, which is what makes an SDK re-resolve its credential chain;
//! * a credential that DOES resolve, whose signature does not verify under its secret, is
//!   refused for the signature — the key id is known, so the fault is the secret half of the
//!   pair — at the status that class carries;
//! * a request presenting NO credential at all presented nothing that could be unknown, and
//!   keeps the answer the emulator's own front door gives it.
//!
//! The table spans what the rule generalises over: which of SigV4's two presentations the
//! credential arrives in (the `Authorization` header and the presigned query), a credential
//! that resolves against one that does not, and a request presenting no SigV4 credential at
//! all — under a bearer token and under nothing.
//!
//! Every case drives the service the way a client does, through a router with request
//! AUTHENTICATION ON, unlike the shared harness: what these cases are about is the answer that
//! layer's refusal is rendered with.

use std::sync::Arc;

use serde_json::Value;

/// The operation every request below addresses — one the generated routing table serves, so
//. the credential is what decides the answer rather than the endpoint.
const TARGET: &str = "Logs_20140328.DescribeLogGroups";

/// The Region the credential scopes below name.
const REGION: &str = "us-west-2";

/// What this service calls a credential the account does not hold, and what it calls a
/// signature that did not verify under one it does. Stated here independently of the crate
/// under test.
const UNRECOGNIZED_CLIENT: &str = "UnrecognizedClientException";
const INVALID_SIGNATURE: &str = "InvalidSignatureException";

/// The fixed sentences AWS's SigV4 layer answers those two classes with.
const UNKNOWN_CREDENTIAL_MESSAGE: &str = "The security token included in the request is invalid.";
const SIGNATURE_MISMATCH_MESSAGE: &str =
    "The request signature we calculated does not match the signature you provided. Check your \
     AWS Secret Access Key and signing method. Consult the service documentation for details.";

/// A SigV4 `Authorization` header naming `access_key_id` in its credential scope, with a
/// signature that is not the one over this request.
fn signed_with(access_key_id: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/logs/aws4_request, \
         SignedHeaders=host;x-amz-target, Signature=0123456789abcdef"
    )
}

/// The instant a signing client stamps a request with, in the format SigV4 states it in: the
/// signature is verified against a stamp inside the clock skew AWS allows, so a request that
/// reaches the SIGNATURE stage at all has to carry one.
fn signed_now() -> String {
    ::chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string()
}

/// The `(status, code, message)` the router answers one request with: the credential it
/// presents in its `Authorization` header, the query string it carries, and whether it stamps
/// the instant it was signed at.
async fn answered(
    router: &smithy_server_runtime::MultiServiceRouter,
    credential: Option<&str>,
    query: &str,
    stamped: bool,
) -> (u16, String, String) {
    let mut request = http::Request::builder()
        .method("POST")
        .uri(format!("/{query}"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", TARGET);
    if let Some(credential) = credential {
        request = request.header("authorization", credential);
    }
    if stamped {
        request = request.header("x-amz-date", signed_now());
    }
    let request = request
        .body(bytes::Bytes::from("{}"))
        .expect("a valid request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body: Value = serde_json::from_slice(&response.into_body()).unwrap_or(Value::Null);
    let code = body
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string();
    let message = body
        .get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    (status, code, message)
}

/// One row of the refusal table: the case, the `Authorization` header the caller presents, the
/// query string it carries, whether it stamps the instant it was signed at, and the
/// `(status, code, message)` it is answered with.
type Row<'a> = (
    &'a str,
    Option<&'a str>,
    &'a str,
    bool,
    (u16, &'a str, &'a str),
);

/// RULE: the three ways a credential fails are three answers, and only a credential the
/// account does not hold is the unknown-credential class at HTTP 400.
#[tokio::test]
async fn an_unknown_credential_is_refused_as_the_credential_it_presented() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let mut router = smithy_server_runtime::MultiServiceRouter::new();
    // Authentication ON, unlike the shared harness: the subject is the answer this layer's
    // refusal carries.
    router.set_request_authentication(true);
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    // The key pair this emulator process publishes, which is the one credential that RESOLVES:
    // a request naming it with a signature that is not the one over the request fails on the
    // signature rather than on the key id.
    let held = emulator_server::request_authentication::SigV4Authenticator::for_this_process();
    let unknown = signed_with("AKIDTHEACCOUNTNEVERISSUED");
    let resolves = signed_with(&held.access_key_id);
    let presigned = format!(
        "?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=AKIDTHEACCOUNTNEVERISSUED%2F20260101\
         %2F{REGION}%2Flogs%2Faws4_request&X-Amz-Date=20260101T000000Z&X-Amz-Expires=300\
         &X-Amz-SignedHeaders=host&X-Amz-Signature=0123456789abcdef"
    );

    // (case, the Authorization header, the query string, whether the request is stamped, the
    // answer)
    let rows: Vec<Row<'_>> = vec![
        (
            "a credential the account does not hold, in the Authorization header",
            Some(unknown.as_str()),
            "",
            true,
            (400, UNRECOGNIZED_CLIENT, UNKNOWN_CREDENTIAL_MESSAGE),
        ),
        (
            "a credential the account does not hold, presigned in the query",
            None,
            presigned.as_str(),
            false,
            (400, UNRECOGNIZED_CLIENT, UNKNOWN_CREDENTIAL_MESSAGE),
        ),
        (
            "a credential the account does not hold, stamping no instant at all",
            Some(unknown.as_str()),
            "",
            false,
            (400, UNRECOGNIZED_CLIENT, UNKNOWN_CREDENTIAL_MESSAGE),
        ),
        (
            "a credential that resolves, with a signature that does not verify",
            Some(resolves.as_str()),
            "",
            true,
            (403, INVALID_SIGNATURE, SIGNATURE_MISMATCH_MESSAGE),
        ),
    ];
    for (case, credential, query, stamped, expected) in rows {
        let (status, code, message) = answered(&router, credential, query, stamped).await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            expected,
            "case {case:?}: expected {expected:?}, got ({status}, {code:?}, {message:?})"
        );
    }

    // A request presenting NO SigV4 credential presented nothing that could be unknown, so it
    // is neither of the classes above: it keeps the front door's own answer, at its own status.
    for (case, credential) in [
        ("no credential at all", None),
        ("a bearer token", Some("Bearer not-a-sigv4-credential")),
        ("a basic credential", Some("Basic dXNlcjpwYXNzd29yZA==")),
    ] {
        let (status, code, message) = answered(&router, credential, "", true).await;
        assert_eq!(
            status, 403,
            "case {case:?}: a request presenting no credential keeps the front door's status, \
             got {status} ({code}, {message:?})"
        );
        assert_ne!(
            code, UNRECOGNIZED_CLIENT,
            "case {case:?}: nothing was presented, so nothing could be unknown, got \
             {code} ({message:?})"
        );
    }
}
