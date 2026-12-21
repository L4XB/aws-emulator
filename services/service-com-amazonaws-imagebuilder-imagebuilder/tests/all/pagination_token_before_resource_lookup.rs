// SPDX-License-Identifier: CC0-1.0

//! When a listing judges the continuation token it was handed, end to end over restJson1.
//!
//! The rule under test: a `nextToken` is OPAQUE — the only value that parameter admits is one
//! a page of that same listing handed back — so a value the service never issued is refused as
//! that parameter's value BEFORE the resource the request names is resolved. A request that
//! carries both an unusable token and an identifier naming nothing is answered with the token
//! refusal (HTTP 400 `InvalidParameterValueException`, "The value supplied for parameter
//! 'nextToken' is not valid. The provided token does not meet the required format."), not with
//! the missing-resource report the same request earns WITHOUT a token, so a caller replaying a
//! stale token learns that its token is unusable rather than that its resource disappeared.
//!
//! Where each clause comes from:
//! `smithy_query(query="operation",operation="ListWorkflowStepExecutions,ListImagePipelineImages")`
//! reports each listing's required identifier (`workflowExecutionId`, `imagePipelineArn`) and
//! its `nextToken` (`PaginationToken`, `@length` 1..65535), and
//! `smithy_query(query="shape",shape="InvalidParameterValueException,ResourceNotFoundException")`
//! the two errors below (a client error at `@httpError` 400 and one at 404, each carrying one
//! `message`).
//!
//! The rows differ along what the rule generalises over: which listing is asked (the two of
//! this service that report a missing resource for the identifier they require AND take a
//! continuation token), which kind of identifier addresses it (a run id, a pipeline ARN), and
//! which unusable token the request carries (a value of no such form, and one shaped like the
//! tokens this service issues). The control for each row is the same request with no token at
//! all, which is the one that reports the missing resource.

use std::sync::Arc;

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every case signs for.
const REGION: &str = "eu-west-1";

/// The account the ARNs below name, the one this emulator mints resources under.
const ACCOUNT: &str = "000000000000";

/// The error a refused parameter value carries.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The error a resource the request requires and the store does not hold carries.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The sentence a token this service did not issue is refused with.
const TOKEN_REFUSAL: &str = "The value supplied for parameter 'nextToken' is not valid. The \
                             provided token does not meet the required format.";

/// The tokens a case carries: a value of no form this service issues, and one shaped like the
/// opaque values it does issue but authenticated under nothing.
const UNISSUED_TOKENS: &[(&str, &str)] = &[
    ("a value of no form this service issues", "not-a-token"),
    (
        "a value shaped like a token this service issues",
        "00000000000000000000000000000000.6162",
    ),
];

/// One emulator with an empty store, mounted exactly as the router mounts it.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_imagebuilder_imagebuilder::EmulatedService::new(engine),
    );
    router
}

/// One listing: the operation asked, the member that addresses its resource and an identifier
/// of the modelled form naming no resource this store holds.
struct Listing {
    operation: &'static str,
    member: &'static str,
    identifier: fn() -> String,
}

/// The listings of this service that require a resource AND take a continuation token, which
/// are the ones the ordering is observable on: a listing that answers an empty page for an
/// identifier naming nothing has no second answer to confuse the token refusal with.
fn listings() -> Vec<Listing> {
    vec![
        Listing {
            operation: "ListWorkflowStepExecutions",
            member: "workflowExecutionId",
            identifier: || "wf-01234567-89ab-cdef-0123-456789abcdef".to_string(),
        },
        Listing {
            operation: "ListImagePipelineImages",
            member: "imagePipelineArn",
            identifier: || {
                format!("arn:aws:imagebuilder:{REGION}:{ACCOUNT}:image-pipeline/token-order")
            },
        },
    ]
}

/// Ask `listing` for a page, with `token` as its `nextToken` when one is given.
async fn listed(
    router: &MultiServiceRouter,
    listing: &Listing,
    token: Option<&str>,
) -> (u16, Value) {
    let mut body = Map::new();
    body.insert(
        listing.member.to_string(),
        json!((listing.identifier)().as_str()),
    );
    if let Some(token) = token {
        body.insert("nextToken".to_string(), json!(token));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("/{}", listing.operation))
        .header("host", format!("imagebuilder.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDIMAGEBUILDER/20260101/{REGION}/imagebuilder/\
                 aws4_request, SignedHeaders=host, Signature=0000"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&Value::Object(body)).expect("serialize the request body"),
        ))
        .expect("a well-formed test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let raw = response.into_body();
    let mut parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    if let (Some(error_type), Value::Object(map)) = (error_type, &mut parsed) {
        map.entry("__type")
            .or_insert_with(|| Value::String(error_type));
    }
    (status, parsed)
}

/// The error code a refusal carries, from `__type` (restJson1 renders the shape there,
/// optionally namespace-qualified).
fn error_code(case: &str, body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected an error shape, got {body}"))
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The `message` a response carries, or the empty string when it carries none.
fn message(body: &Value) -> &str {
    body.get("message").and_then(Value::as_str).unwrap_or("")
}

#[tokio::test]
async fn an_unissued_token_is_refused_before_the_resource_is_resolved() {
    let router = emulator();

    for listing in listings() {
        for (token_case, token) in UNISSUED_TOKENS {
            let case = format!("{} carrying {token_case}", listing.operation);
            let (status, body) = listed(&router, &listing, Some(token)).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the token refusal's HTTP 400, got {status} with {body}"
            );
            let code = error_code(&case, &body);
            assert_eq!(
                code, INVALID_PARAMETER_VALUE,
                "case {case:?}: expected {INVALID_PARAMETER_VALUE}, got {code:?} in {body}"
            );
            let actual = message(&body);
            assert_eq!(
                actual, TOKEN_REFUSAL,
                "case {case:?}: expected {TOKEN_REFUSAL:?}, got {actual:?}"
            );
            assert!(
                !actual.contains(token),
                "case {case:?}: expected the refused token withheld, got {actual:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_same_request_without_a_token_reports_the_missing_resource() {
    let router = emulator();

    // The control: the identifier names nothing either way, so what the token refusal above
    // takes precedence OVER is this answer — which the request still earns once no token is
    // carried.
    for listing in listings() {
        let case = format!("{} with no token at all", listing.operation);
        let (status, body) = listed(&router, &listing, None).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the missing resource's HTTP 404, got {status} with {body}"
        );
        let code = error_code(&case, &body);
        assert_eq!(
            code, RESOURCE_NOT_FOUND,
            "case {case:?}: expected {RESOURCE_NOT_FOUND}, got {code:?} in {body}"
        );
        let actual = message(&body);
        assert!(
            actual.contains(&(listing.identifier)()),
            "case {case:?}: expected the identifier the request named reported missing, got \
             {actual:?}"
        );
    }
}
