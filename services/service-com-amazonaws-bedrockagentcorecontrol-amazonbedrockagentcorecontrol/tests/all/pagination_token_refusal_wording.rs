// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for how every paginated listing of this service refuses a
//! `nextToken` it did not issue.
//!
//! Every test drives the service the way the router does: an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the wire protocol (`restJson1`), the boundary
//! constraint validation and the handlers are all exercised.
//!
//! The rule under test: a `nextToken` is the cursor the listing itself minted, so one
//! outside that codec resumes nothing and is refused with the modelled
//! `ValidationException` (HTTP 400) carrying the plane's ONE fixed sentence — the same
//! sentence whichever collection was listed, carrying nothing of the request and nothing
//! of the state. A cursor this service never issued is a fault of the REQUEST, so it is
//! judged BEFORE the listing resolves the parent resource a nested page would be of: a
//! listing for a parent this account does not hold is still that refusal when it carries a
//! foreign cursor, and reports the absent parent (HTTP 404) only when the cursor it carried
//! is one this service could have issued (or none at all).
//!
//! The recorded wordings differ by plane: the listings whose cursor the model gives its
//! own gateway token shapes (`GatewayNextToken`, `TargetNextToken`,
//! `GatewayRuleNextToken`, `GatewayRateLimitNextToken`) word it one way and the rest of
//! the control plane another, so both are pinned here.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The region every request in this suite signs for.
const REGION: &str = "us-west-2";

/// A role ARN inside `RoleArn`'s pattern `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/GatewayRole";

/// The sentence the control plane's own listings answer with for a pagination token they
/// did not issue.
const CONTROL_PLANE_SENTENCE: &str = "The pagination token is invalid or expired. Please \
                                      start a new request without the token to get the \
                                      first page of results.";

/// The sentence the gateway plane's listings answer with for a pagination token they did
/// not issue.
const GATEWAY_SENTENCE: &str = "The nextToken value that you provided is invalid or has \
                                expired. Get a new nextToken value and retry your request \
                                with it.";

/// A `gatewayIdentifier` no create of this account minted, inside the member's modelled
/// pattern `^([0-9a-z][-]?){1,100}-[0-9a-z]{10}$`
/// (`smithy_query(query="operation", operation="ListGatewayTargets")`).
const ABSENT_GATEWAY: &str = "absentgateway-0123456789";

/// An `agentRuntimeId` no create of this account minted, inside the member's modelled
/// pattern `^[a-zA-Z][a-zA-Z0-9_]{0,99}-[a-zA-Z0-9]{10}$`
/// (`smithy_query(query="operation", operation="ListAgentRuntimeEndpoints")`).
const ABSENT_RUNTIME: &str = "absentRuntime-0123456789";

/// The longest `nextToken` the model admits: `@length` 1..2048 on every one of this
/// service's pagination members (`smithy_query(query="operation",
/// operation="ListBrowsers")`), so a token OF that length still reaches the handler and
/// is judged by it rather than by the boundary walk.
const MODELLED_TOKEN_MAX: usize = 2048;

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service, which is what the router routes on.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/bedrock-agentcore/aws4_request, \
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
        .header("authorization", authorization())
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

/// Create a gateway and hand back the `gatewayId` it minted.
async fn create_gateway(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = send(
        router,
        "POST",
        "/gateways/",
        Some(&json!({
            "name": name,
            "roleArn": ROLE_ARN,
            "authorizerType": "AWS_IAM",
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {name:?}: expected HTTP 202 from CreateGateway, got {status} ({created})"
    );
    text(&created, "gatewayId")
}

/// Create a browser and hand back the `browserId` it minted. `SandboxName` is
/// `^[a-zA-Z][a-zA-Z0-9_]{0,47}$`, so `name` must sit inside that.
async fn create_browser(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = send(
        router,
        "PUT",
        "/browsers",
        Some(&json!({
            "name": name,
            "networkConfiguration": {"networkMode": "PUBLIC"},
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {name:?}: expected HTTP 202 from CreateBrowser, got {status} ({created})"
    );
    text(&created, "browserId")
}

/// One listing this suite hands a foreign cursor to: how the model binds it
/// (`smithy_query(query="operation", operation=...)` for each) and the sentence its plane
/// answers with.
struct Listing {
    case: String,
    method: &'static str,
    path: String,
    /// `Some` for the operations the model binds to `POST`, which carry a JSON body.
    body: Option<Value>,
    expected: &'static str,
}

/// Every form of `nextToken` outside the codec this service issues, inside the member's
/// modelled `@length` 1..2048 and `@pattern ^\S*$` so each one reaches the handler.
fn foreign_tokens() -> Vec<(String, String)> {
    vec![
        (
            "a sentence of a token".to_string(),
            "not-a-token-this-service-issued".to_string(),
        ),
        ("no hex digit at all".to_string(), "zzzz".to_string()),
        ("an odd number of hex digits".to_string(), "0".to_string()),
        (
            "hex that decodes to no text".to_string(),
            "ffff".to_string(),
        ),
        (
            format!("the modelled maximum of {MODELLED_TOKEN_MAX} characters"),
            "z".repeat(MODELLED_TOKEN_MAX),
        ),
    ]
}

/// The listings under test: every listing whose parent (where it has one) this account
/// holds, so what each row shows is the WORDING its plane answers a foreign cursor with.
/// The listings nested under a parent this account does NOT hold are the sibling test's,
/// which pins the cursor check against the order of the parent lookup.
fn listings(gateway: &str) -> Vec<Listing> {
    let mut rows = vec![
        Listing {
            case: "ListBrowsers".to_string(),
            method: "POST",
            path: "/browsers".to_string(),
            body: Some(json!({})),
            expected: CONTROL_PLANE_SENTENCE,
        },
        Listing {
            case: "ListBrowserProfiles".to_string(),
            method: "POST",
            path: "/browser-profiles".to_string(),
            body: Some(json!({})),
            expected: CONTROL_PLANE_SENTENCE,
        },
        Listing {
            case: "ListAgentRuntimes".to_string(),
            method: "POST",
            path: "/runtimes/".to_string(),
            body: Some(json!({})),
            expected: CONTROL_PLANE_SENTENCE,
        },
        Listing {
            // This listing models no not-found and reports an absent runtime as an empty
            // page (`src/ops/list_agent_runtime_endpoints.rs`), so there is no parent
            // lookup for the cursor check to follow and a foreign cursor is still the
            // request-side refusal.
            case: "ListAgentRuntimeEndpoints of a runtime this account does not hold"
                .to_string(),
            method: "POST",
            path: format!("/runtimes/{ABSENT_RUNTIME}/runtime-endpoints/"),
            body: Some(json!({})),
            expected: CONTROL_PLANE_SENTENCE,
        },
        Listing {
            case: "ListGateways".to_string(),
            method: "GET",
            path: "/gateways/".to_string(),
            body: None,
            expected: GATEWAY_SENTENCE,
        },
    ];
    for (collection, path) in [
        ("targets", "targets/"),
        ("rules", "rules"),
        ("rate limits", "rate-limits"),
    ] {
        rows.push(Listing {
            case: format!("the {collection} of a gateway this account holds"),
            method: "GET",
            path: format!("/gateways/{gateway}/{path}"),
            body: None,
            expected: GATEWAY_SENTENCE,
        });
    }
    rows
}

/// A `nextToken` this service did not issue is the modelled 400 `ValidationException`
/// carrying that plane's one fixed sentence, whichever collection was listed and whatever
/// form the foreign token takes — for every listing whose parent, where it has one, this
/// account holds.
#[tokio::test]
async fn an_unissued_pagination_token_is_refused_with_its_planes_fixed_sentence() {
    let router = router();
    let gateway = create_gateway(&router, "cursorgateway").await;

    for listing in listings(&gateway) {
        for (form, token) in foreign_tokens() {
            let case = format!("{}, {form}", listing.case);
            let uri = format!("{}?nextToken={token}", listing.path);
            let (status, answered) =
                send(&router, listing.method, &uri, listing.body.as_ref()).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400 for a cursor this service never issued, \
                 got {status} ({answered})"
            );
            assert_eq!(
                error_code(&answered),
                "ValidationException",
                "case {case:?}: expected the modelled ValidationException, got {answered}"
            );
            assert_eq!(
                text(&answered, "message"),
                listing.expected,
                "case {case:?}: expected the plane's fixed sentence, got {}",
                text(&answered, "message")
            );
            assert_eq!(
                answered
                    .get("fieldList")
                    .and_then(Value::as_array)
                    .and_then(|fields| fields.first())
                    .map(|field| text(field, "name")),
                Some("nextToken".to_string()),
                "case {case:?}: expected the refusal to name nextToken, got {answered}"
            );
        }
    }
}

/// RULE: a listing NESTED under a parent judges the cursor it was handed BEFORE it resolves
/// that parent, so a listing for a parent this account does not hold is the modelled 400
/// `ValidationException` for each form of cursor this service never issued, and the modelled
/// 404 only where the request carried no cursor for it to refuse — while the same listing of
/// a parent it holds still answers the modelled success.
#[tokio::test]
async fn a_nested_listing_judges_the_cursor_before_it_resolves_its_parent() {
    let router = router();
    let gateway = create_gateway(&router, "presentgateway").await;

    for (collection, path) in [
        ("targets", "targets/"),
        ("rules", "rules"),
        ("rate limits", "rate-limits"),
    ] {
        // No cursor at all: nothing about the request is at fault, so the absent parent is
        // what the listing reports.
        let case = format!("the {collection} of an absent gateway with no cursor at all");
        let (status, answered) = send(
            &router,
            "GET",
            &format!("/gateways/{ABSENT_GATEWAY}/{path}"),
            None,
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404, got {status} ({answered})"
        );
        assert_eq!(
            error_code(&answered),
            "ResourceNotFoundException",
            "case {case:?}: expected the modelled ResourceNotFoundException, got {answered}"
        );

        for (form, token) in foreign_tokens() {
            let case = format!("the {collection} of an absent gateway with {form}");
            let (status, answered) = send(
                &router,
                "GET",
                &format!("/gateways/{ABSENT_GATEWAY}/{path}?nextToken={token}"),
                None,
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400 for a cursor this service never issued, \
                 got {status} ({answered})"
            );
            assert_eq!(
                error_code(&answered),
                "ValidationException",
                "case {case:?}: expected the modelled ValidationException, got {answered}"
            );
            assert_eq!(
                text(&answered, "message"),
                GATEWAY_SENTENCE,
                "case {case:?}: expected the plane's fixed sentence, got {}",
                text(&answered, "message")
            );
        }

        let (status, answered) =
            send(&router, "GET", &format!("/gateways/{gateway}/{path}"), None).await;
        assert_eq!(
            status, 200,
            "case {collection:?} of a held gateway: expected HTTP 200, got {status} \
             ({answered})"
        );
    }
}

/// A `nextToken` the service DID issue still resumes the listing it came from, on both
/// planes: refusing a foreign cursor is about the cursor's provenance, not about any
/// cursor at all.
#[tokio::test]
async fn a_cursor_this_service_issued_still_resumes_the_listing() {
    let router = router();
    let mut gateways = [
        create_gateway(&router, "pagedgatewayone").await,
        create_gateway(&router, "pagedgatewaytwo").await,
    ];
    gateways.sort();
    let mut browsers = [
        create_browser(&router, "pagedBrowserOne").await,
        create_browser(&router, "pagedBrowserTwo").await,
    ];
    browsers.sort();

    let (status, first) = send(&router, "GET", "/gateways/?maxResults=1", None).await;
    assert_eq!(
        status, 200,
        "case \"the first page of gateways\": expected HTTP 200, got {status} ({first})"
    );
    let token = text(&first, "nextToken");
    assert!(
        !token.is_empty(),
        "case \"the first page of gateways\": expected a nextToken while a gateway is \
         left, got {first}"
    );
    let (status, second) = send(
        &router,
        "GET",
        &format!("/gateways/?maxResults=1&nextToken={token}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the resumed page of gateways\": expected HTTP 200, got {status} ({second})"
    );
    let resumed: Vec<String> = second
        .get("items")
        .and_then(Value::as_array)
        .map(|items| items.iter().map(|item| text(item, "gatewayId")).collect())
        .unwrap_or_default();
    assert_eq!(
        resumed,
        vec![gateways[1].clone()],
        "case \"the resumed page of gateways\": expected the gateway after the first, got \
         {second}"
    );

    let (status, first) = send(
        &router,
        "POST",
        "/browsers?type=CUSTOM&maxResults=1",
        Some(&json!({})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the first page of browsers\": expected HTTP 200, got {status} ({first})"
    );
    let token = text(&first, "nextToken");
    assert!(
        !token.is_empty(),
        "case \"the first page of browsers\": expected a nextToken while a browser is \
         left, got {first}"
    );
    let (status, second) = send(
        &router,
        "POST",
        &format!("/browsers?type=CUSTOM&maxResults=1&nextToken={token}"),
        Some(&json!({})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the resumed page of browsers\": expected HTTP 200, got {status} ({second})"
    );
    let resumed: Vec<String> = second
        .get("browserSummaries")
        .and_then(Value::as_array)
        .map(|items| items.iter().map(|item| text(item, "browserId")).collect())
        .unwrap_or_default();
    assert_eq!(
        resumed,
        vec![browsers[1].clone()],
        "case \"the resumed page of browsers\": expected the browser after the first, got \
         {second}"
    );
}
