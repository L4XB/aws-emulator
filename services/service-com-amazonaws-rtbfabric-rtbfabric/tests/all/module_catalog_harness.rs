// SPDX-License-Identifier: CC0-1.0

//! The one harness the module-catalog suites drive the four catalog reads through.
//!
//! The catalog reads are plain restJson1 GETs with no setup to do, so every suite
//! about them needs the same three things: the emulated service behind the same
//! `MultiServiceRouter` the production router assembles, one `GET` that answers with
//! the status, the wire error code and the parsed body, and a walk of a paginated
//! listing to exhaustion. They live here once rather than once per suite, so the two
//! suites cannot drift into paging or reading the catalog differently.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::Value;
use service_com_amazonaws_rtbfabric_rtbfabric::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region the catalog suites sign for, and therefore the Region the ARNs they
/// read back name.
pub(crate) const REGION: &str = "us-west-2";

/// The text of a reported string member, empty when the member is absent.
pub(crate) fn text(body: &Value, member: &str) -> String {
    body[member].as_str().unwrap_or_default().to_string()
}

/// The entries of a reported list member, empty when the member is absent.
pub(crate) fn entries(body: &Value, member: &str) -> Vec<Value> {
    body[member].as_array().cloned().unwrap_or_default()
}

/// The one emulated service, behind the same `MultiServiceRouter` the production
/// router assembles, so these calls take the real deserialize -> validate -> handle
/// -> serialize path.
pub(crate) struct Fabric {
    router: MultiServiceRouter,
}

impl Fabric {
    pub(crate) fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// Send one restJson1 GET and return `(status, the wire error code, body)`.
    pub(crate) async fn get(&self, path: &str) -> (u16, String, Value) {
        let request = ::http::Request::builder()
            .method("GET")
            .uri(format!("https://rtbfabric.{REGION}.amazonaws.com{path}"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/rtbfabric/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
            )
            .body(Bytes::new())
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, code, parsed)
    }

    /// Walk a paginated listing to exhaustion, `per_page` entries at a time, and
    /// answer with every entry it reported in the order it reported them.
    pub(crate) async fn walk(
        &self,
        case: &str,
        path: &str,
        member: &str,
        per_page: usize,
    ) -> Vec<Value> {
        let joiner = if path.contains('?') { '&' } else { '?' };
        let mut reported: Vec<Value> = Vec::new();
        let mut next_token: Option<String> = None;
        let mut pages = 0usize;
        loop {
            let page_path = match &next_token {
                Some(token) => format!("{path}{joiner}maxResults={per_page}&nextToken={token}"),
                None => format!("{path}{joiner}maxResults={per_page}"),
            };
            let (status, _, body) = self.get(&page_path).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected {page_path:?} to answer 200, got {status} {body:?}"
            );
            let page = entries(&body, member);
            assert!(
                page.len() <= per_page,
                "case {case:?}: expected at most {per_page} entries on a page, got {page:?}"
            );
            reported.extend(page);
            pages += 1;
            assert!(
                pages <= 64,
                "case {case:?}: the walk of {path:?} did not terminate, {reported:?} so far"
            );
            match body["nextToken"].as_str() {
                Some(token) => next_token = Some(token.to_string()),
                None => return reported,
            }
        }
    }
}
