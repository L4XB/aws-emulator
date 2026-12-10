// SPDX-License-Identifier: CC0-1.0

//! The in-process emulator a unit test of this crate drives: the production
//! `MultiServiceRouter` with this service mounted on one shared engine, and the
//! request forms a case sends through it.
//!
//! One harness for every unit test of this crate, so no two of them mount the
//! service differently or read an answer differently. A case dispatches a real
//! `restJson1` request, so what it pins is the HTTP behaviour and the response
//! BODY rather than a handler called directly.

use std::sync::Arc;

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

/// One emulator: the production router with this service mounted on a shared
/// engine.
pub(crate) fn emulator() -> MultiServiceRouter {
    let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signatures are the emulator core's business, not this service's; off here
    // so a case asserts the service's behaviour rather than its signing.
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(engine));
    router
}

/// A buffered `restJson1` request whose SigV4 credential scope names `region`
/// and this service's signing name, which is how a request names both.
fn request(region: &str, method: &str, uri: &str, body: &str) -> ::http::Request<::bytes::Bytes> {
    ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{region}/macie2/\
                 aws4_request, SignedHeaders=host, Signature=0000"
            ),
        )
        .header("content-type", "application/json")
        .body(::bytes::Bytes::from(body.to_owned()))
        .expect("the harness request is well formed")
}

/// Dispatch a call signed for `region` and read back its status and JSON body.
pub(crate) async fn call(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: &str,
) -> (u16, Value) {
    let response = router.dispatch(request(region, method, uri, body)).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|e| {
            panic!(
                "{method} {uri}: the body must be JSON ({e}): {}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, parsed)
}

/// `__type` as the restJson1 error envelope carries it, with any `shapeId#`
/// prefix dropped.
pub(crate) fn error_code(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// `message` as the restJson1 error envelope carries it.
pub(crate) fn error_message(body: &Value) -> &str {
    body["message"].as_str().unwrap_or_default()
}

/// One value as a URI segment or a query value: a Macie ARN carries both `:`
/// and `/`, and the tagging operations' `resourceArn` is a non-greedy
/// `@httpLabel`, so neither may travel raw. Every character outside the
/// unreserved set is escaped, which is what the one encoder this tree depends on
/// does for `NON_ALPHANUMERIC`.
pub(crate) fn encoded(value: &str) -> String {
    ::percent_encoding::utf8_percent_encode(value, ::percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// Enable Macie in `region`, requiring the documented 200.
pub(crate) async fn enable(router: &MultiServiceRouter, region: &str) {
    let (status, reply) = call(router, region, "POST", "/macie", "{}").await;
    assert_eq!(
        status, 200,
        "case {region:?}: EnableMacie must answer 200, got {status} with {reply:?}"
    );
}
