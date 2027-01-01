// SPDX-License-Identifier: CC0-1.0

//! The refusal a browser-profile deletion gets for the `clientToken` it DID carry: a token
//! present on the query string but blank, too short, too long, or spelled with characters the
//! member does not admit.
//!
//! The companion of `browser_profile_delete_client_token.rs`, which is the suite for a
//! deletion carrying NO token at all — this operation's own requirement, worded in its own
//! sentence. A token the request carried is measured against the member's modelled
//! constraints instead (`smithy_query(query="operation", operation="DeleteBrowserProfile")`
//! gives `clientToken` -> `ClientToken`, `@httpQuery("clientToken")`, `@length` 33..256,
//! `@pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,256}$`), and the boundary walk states that
//! refusal as the framework's aggregate report over the member's broken rules — still the
//! modelled `ValidationException` (HTTP 400), and still a refusal that leaves the profile it
//! addressed exactly as it was.
//!
//! Every test drives the service the way the router does: an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the wire protocol (`restJson1`), the boundary
//! constraint validation and the handlers are all exercised.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The region the rows sign for.
const REGION: &str = "us-east-1";

/// `ClientToken`'s modelled `@length` bounds (`smithy_query(query="operation",
/// operation="DeleteBrowserProfile")`).
const CLIENT_TOKEN_MIN: usize = 33;
const CLIENT_TOKEN_MAX: usize = 256;

/// The `BrowserProfileStatus` a living profile holds (`smithy_query(query="shape",
/// shape="BrowserProfileStatus")` gives `READY | DELETING | DELETED | SAVING`).
const READY: &str = "READY";

/// A `clientToken` of `length` characters, spelled with characters the member's `@pattern`
/// admits.
fn token_of_length(seed: &str, length: usize) -> String {
    let padded = format!("{seed}{}", "0".repeat(length));
    padded[..length].to_string()
}

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    crate::authorized_signing_identity::given_authorized_caller(&engine);
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service in `region`. It is what the router routes
/// on, and the identity it names.
fn authorization(region: &str) -> String {
    let key = crate::authorized_signing_identity::AUTHORIZED_KEY_ID;
    format!(
        "AWS4-HMAC-SHA256 Credential={key}/20240101/{region}/bedrock-agentcore/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization(REGION))
        .header("host", "bedrock-agentcore-control.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The error code `restJson1` puts in `__type` / `x-amzn-errortype`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// RULE: a `clientToken` the deletion carried that the member's own constraints reject is
/// refused as the modelled `ValidationException` (HTTP 400), stated in the framework's
/// aggregate report naming that member — and the profile addressed is left exactly as it was.
///
/// The rows differ along how the token breaks the member: an empty value, blank characters, a
/// value one character under the `@length` floor, one character over the ceiling, and values
/// whose characters the `@pattern` does not admit at either end.
#[tokio::test]
async fn a_client_token_the_member_rejects_refuses_the_deletion_and_changes_nothing() {
    let router = router();

    let (status, created) = send(
        &router,
        "PUT",
        "/browser-profiles",
        Some(&json!({"name": "carriedTokenProfile"})),
    )
    .await;
    assert_eq!(
        status, 200,
        "the profile the refusals are measured against is created, got {status} ({created})"
    );
    let profile_id = text(&created, "profileId");
    let read_uri = format!("/browser-profiles/{profile_id}");
    let (status, baseline) = send(&router, "GET", &read_uri, None).await;
    assert_eq!(
        (status, text(&baseline, "status")),
        (200, READY.to_string()),
        "the profile reads back READY before the refusals, got {status} ({baseline})"
    );

    // (case, the clientToken the query string carries, as sent on the wire)
    let rows: [(&str, String); 6] = [
        ("an empty value", String::new()),
        ("blank characters", "%20%20".to_string()),
        (
            "one character under the length floor",
            token_of_length("short", CLIENT_TOKEN_MIN - 1),
        ),
        (
            "one character over the length ceiling",
            token_of_length("long", CLIENT_TOKEN_MAX + 1),
        ),
        (
            "a leading character the pattern does not admit",
            format!("${}", "0".repeat(CLIENT_TOKEN_MIN)),
        ),
        (
            "an inner character the pattern does not admit",
            format!("a{}.{}", "0".repeat(CLIENT_TOKEN_MIN), "0".repeat(8)),
        ),
    ];

    for (case, token) in rows {
        let (status, answered) = send(
            &router,
            "DELETE",
            &format!("{read_uri}?clientToken={token}"),
            None,
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 from DeleteBrowserProfile, got {status} \
             ({answered})"
        );
        assert_eq!(
            error_code(&answered),
            "ValidationException",
            "case {case:?}: expected the modelled ValidationException, got {} ({answered})",
            error_code(&answered)
        );
        let message = text(&answered, "message");
        assert!(
            message.contains("validation error") && message.contains("'clientToken'"),
            "case {case:?}: expected the aggregate report naming clientToken, got {message:?}"
        );

        // Nothing of the refusal reached the store: the profile reads back exactly as it did.
        let (status, fetched) = send(&router, "GET", &read_uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a refused deletion leaves the profile readable, got {status} \
             ({fetched})"
        );
        assert_eq!(
            fetched, baseline,
            "case {case:?}: a refused deletion changes nothing of the profile, got {fetched} \
             against {baseline}"
        );
    }
}
