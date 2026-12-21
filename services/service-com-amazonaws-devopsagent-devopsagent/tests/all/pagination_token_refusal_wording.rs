// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for HOW this service words its refusal of a pagination
//! token it never issued.
//!
//! The rule under test: a `nextToken` within its modelled length that this service
//! never issued is refused, by every listing of this service outside the asset
//! plane, with HTTP 400, error code `ValidationException` and one fixed message
//! (see [`REFUSAL_MESSAGE`]) that echoes neither the offending token nor any
//! other request value and reports no `fieldList`. The asset plane words the
//! same refusal its own way, which is why one of its listings rides along as a
//! contrast row rather than as a row of the same table.
//!
//! Each table spans its class rather than one row: every non-asset listing of the
//! service (control plane and data plane, token in the query string and token in the
//! request body) is crossed with tokens that differ in form, in length and in how
//! they fail to be a token this service issued — opaque text, base64 nothing issued,
//! the version marker alone, the marker over a non-hexadecimal body, an unknown
//! marker, hexadecimal with no marker, and tokens sitting exactly on either
//! published bound of the member's length.
//!
//! The refusal is also checked not to disturb the pagination contract: a token the
//! service DID issue still resumes the walk after a forged one was refused.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service's signing name (`aidevops`), which is
/// how the router resolves which service claims a request. Signature verification is
/// switched off for these tests, so the signature is a placeholder.
const AUTHORIZATION: &str = concat!(
    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-west-2/aidevops/aws4_request, ",
    "SignedHeaders=host, Signature=0123456789abcdef"
);

/// The words every listing of this service outside the asset plane refuses a
/// `nextToken` it never issued in: wholly fixed text, written out here so the suite
/// pins the wording itself rather than whatever the service's constant happens to
/// hold.
const REFUSAL_MESSAGE: &str = "Invalid pagination token format";

/// The words the asset plane's catalogue listing refuses such a token in, which is
/// NOT the message above — the contrast row keeps the two apart.
const ASSET_TYPE_REFUSAL_MESSAGE: &str = "Invalid pagination token";

/// The published bounds of `NextToken` (`@length(min: 1, max: 2048)`), from
/// `smithy_query(query="operation", operation="ListAgentSpaces")`.
const NEXT_TOKEN_MIN_LEN: usize = 1;
const NEXT_TOKEN_MAX_LEN: usize = 2048;

/// One emulator: a single shared engine behind the production router.
fn new_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_devopsagent_devopsagent::EmulatedService::new(engine),
    );
    router
}

/// Send one request and return its status and parsed body (`Value::Null` for an empty
/// body).
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .as_ref()
        .map(|b| Bytes::from(serde_json::to_vec(b).expect("serialize request body")))
        .unwrap_or_default();
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "aidevops.us-west-2.amazonaws.com")
        .header("authorization", AUTHORIZATION);
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("build request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            panic!(
                "response body is not JSON ({e}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// The wire error code (`__type`) of an error response.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The `message` of an error response.
fn error_message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// Create an agent space and return its id.
async fn create_space(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(router, "POST", "/v1/agentspaces", Some(json!({"name": name}))).await;
    assert_eq!(
        status, 201,
        "case create {name:?}: expected 201, got {status} with {body}"
    );
    body["agentSpace"]["agentSpaceId"]
        .as_str()
        .unwrap_or_else(|| panic!("case create {name:?}: no agentSpaceId in {body}"))
        .to_string()
}

/// One listing of this service, addressed as its HTTP binding lays it out: the
/// request body it needs (`None` when the token rides in the query string, as the
/// model's `httpQuery` on `nextToken` puts it there).
struct Listing {
    operation: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
}

/// Every listing of this service that words this refusal the service's general way,
/// addressed inside `space` where the binding names an agent space — from
/// `smithy_query(query="operation", operation="ListAgentSpaces,ListGoals,ListChats,\
/// ListBacklogTasks,ListAssociations,ListTriggers,ListJournalRecords")`.
fn non_asset_listings(space: &str) -> Vec<Listing> {
    vec![
        Listing {
            operation: "ListAgentSpaces",
            method: "POST",
            path: "/v1/agentspaces/list".to_string(),
            body: None,
        },
        Listing {
            operation: "ListAssociations",
            method: "POST",
            path: format!("/v1/agentspaces/{space}/associations/list"),
            body: None,
        },
        Listing {
            operation: "ListTriggers",
            method: "GET",
            path: format!("/trigger/agent-space/{space}/triggers"),
            body: None,
        },
        Listing {
            operation: "ListChats",
            method: "GET",
            path: format!("/agents/agent-space/{space}/chat/list"),
            body: None,
        },
        Listing {
            operation: "ListGoals",
            method: "POST",
            path: format!("/backlog/agent-space/{space}/goals/list"),
            body: Some(json!({})),
        },
        Listing {
            operation: "ListBacklogTasks",
            method: "POST",
            path: format!("/backlog/agent-space/{space}/tasks/list"),
            body: Some(json!({})),
        },
        Listing {
            operation: "ListJournalRecords",
            method: "POST",
            path: format!("/journal/agent-space/{space}/journalRecords"),
            // `executionId` is required and constrained to `^[a-zA-Z0-9_.-]+$`; the
            // journal of an execution nothing recorded under is simply empty, so this
            // value reaches the token check rather than being refused ahead of it.
            body: Some(json!({"executionId": "execution-not-recorded"})),
        },
    ]
}

/// Call `listing` with `token` as its `nextToken`, where the binding puts it.
async fn list_with_token(
    router: &MultiServiceRouter,
    listing: &Listing,
    token: &str,
) -> (u16, Value) {
    match &listing.body {
        None => {
            let uri = format!("{}?nextToken={token}", listing.path);
            call(router, listing.method, &uri, None).await
        }
        Some(base) => {
            let mut body = base.clone();
            body["nextToken"] = json!(token);
            call(router, listing.method, &listing.path, Some(body)).await
        }
    }
}

/// The tokens a client can present that this service never issued, differing in form
/// and in length: each satisfies the modelled length of `nextToken`, so the boundary
/// validator passes it and the handler is what refuses it.
fn forged_tokens(space: &str) -> Vec<(&'static str, String)> {
    vec![
        ("opaque text", "not-a-token".to_string()),
        (
            "base64 of a marker nothing issued",
            "Zm9yZ2VkLXBhZ2UtbWFya2VyLTAwMDE".to_string(),
        ),
        ("the version marker alone", "v1:".to_string()),
        ("the marker over a non-hex body", "v1:zzzz".to_string()),
        (
            "an unknown marker over valid hex",
            format!("v2:{}", hex::encode(space.as_bytes())),
        ),
        (
            "hex of a real cursor with no marker",
            hex::encode(space.as_bytes()),
        ),
        (
            "a token on the lower length bound",
            "a".repeat(NEXT_TOKEN_MIN_LEN),
        ),
        (
            "a token on the upper length bound",
            format!("v1:{}", "a".repeat(NEXT_TOKEN_MAX_LEN - "v1:".len())),
        ),
    ]
}

#[tokio::test]
async fn a_token_this_service_never_issued_is_refused_in_one_fixed_wording() {
    let router = new_router();
    let space = create_space(&router, "pagination-token-wording").await;

    for listing in non_asset_listings(&space) {
        for (form, token) in forged_tokens(&space) {
            let case = format!("{} / {form}", listing.operation);
            let (status, body) = list_with_token(&router, &listing, &token).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status} with {body}"
            );
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {body}"
            );
            assert_eq!(
                error_message(&body),
                REFUSAL_MESSAGE,
                "case {case:?}: expected the refusal message {REFUSAL_MESSAGE:?}, got {:?}",
                error_message(&body)
            );
            assert!(
                body.get("fieldList").is_none_or(Value::is_null),
                "case {case:?}: a token that violates no modelled constraint reports no fieldList, got {body}"
            );
        }
    }

    // The asset plane words the same refusal its own way, so its catalogue listing is
    // the contrast: the same forged tokens there are refused in ITS words.
    for (form, token) in forged_tokens(&space) {
        let case = format!("ListAssetTypes / {form}");
        let (status, body) = call(
            &router,
            "GET",
            &format!("/asset/types?nextToken={token}"),
            None,
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {body}"
        );
        assert_eq!(
            error_message(&body),
            ASSET_TYPE_REFUSAL_MESSAGE,
            "case {case:?}: expected the asset plane's own wording {ASSET_TYPE_REFUSAL_MESSAGE:?}, got {:?}",
            error_message(&body)
        );
    }
}

#[tokio::test]
async fn refusing_a_forged_token_leaves_an_issued_one_resuming() {
    let router = new_router();
    let first = create_space(&router, "pagination-token-wording-one").await;
    let second = create_space(&router, "pagination-token-wording-two").await;
    let mut created = [first, second];
    // The listing is ordered by `agentSpaceId`, so that is the order the walk serves.
    created.sort();

    let (status, page) = call(&router, "POST", "/v1/agentspaces/list?maxResults=1", None).await;
    assert_eq!(
        status, 200,
        "case first page: expected 200, got {status} with {page}"
    );
    assert_eq!(
        page["agentSpaces"][0]["agentSpaceId"],
        json!(created[0]),
        "case first page: expected the first space of the order, got {page}"
    );
    let issued = page["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case first page: a page with more to follow offers a token: {page}"))
        .to_string();

    // A forged token between the pages is refused, and refusing it is not a step in
    // the walk: the issued token still resumes where it left off.
    let (status, refused) = call(
        &router,
        "POST",
        "/v1/agentspaces/list?maxResults=1&nextToken=forged-page-marker-0001",
        None,
    )
    .await;
    assert_eq!(
        status, 400,
        "case forged token mid-walk: expected 400, got {status} with {refused}"
    );
    assert_eq!(
        error_message(&refused),
        REFUSAL_MESSAGE,
        "case forged token mid-walk: expected {REFUSAL_MESSAGE:?}, got {:?}",
        error_message(&refused)
    );

    for attempt in ["first resume", "second resume"] {
        let (status, resumed) = call(
            &router,
            "POST",
            &format!("/v1/agentspaces/list?maxResults=1&nextToken={issued}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {attempt}: expected 200, got {status} with {resumed}"
        );
        assert_eq!(
            resumed["agentSpaces"][0]["agentSpaceId"],
            json!(created[1]),
            "case {attempt}: the issued token resumes after the space it names, got {resumed}"
        );
        assert!(
            resumed["nextToken"].is_null(),
            "case {attempt}: the last page carries no token, got {resumed}"
        );
    }
}
