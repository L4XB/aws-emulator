// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the `RouteSelectionExpression` an HTTP api may carry.
//!
//! Every test drives the real `restJson1` request path — `MultiServiceRouter::dispatch` over a
//! signed `http::Request` — so what is asserted is the wire behaviour a client sees.
//!
//! The rule, one level above the recorded request
//! (`CreateApi(ProtocolType='HTTP', RouteSelectionExpression='$request.body.action')`):
//!
//! > **An HTTP api selects its route by the request's method and path, so that is the only
//! > route selection expression such an api may be stored with.** "For HTTP APIs, the
//! > routeSelectionExpression must be ${request.method} ${request.path}. If not provided, this
//! > will be the default for HTTP APIs"
//! > (`smithy_query(query="doc",shape="CreateApiRequest",member="RouteSelectionExpression")`).
//! > A create or a patch naming any other expression for an HTTP api is refused HTTP 400 /
//! > `BadRequestException` carrying the fixed sentence `Route selection expression is currently
//! > limited to "${request.method} ${request.path}"`, and nothing is written: the create mints
//! > no api and the patch leaves the stored expression as it was. A WEBSOCKET api is where the
//! > member is a choice, and it keeps every expression it accepts
//! > (`crate::route_selection_expression_validation`).
//!
//! The rows span what the rule generalises over: the spelling of the one expression an HTTP api
//! may carry (bare and braced, the two forms a variable reference is written in), expressions
//! naming the right namespaces in the wrong shape (one half of the pair, the two in the other
//! order, an extra reference), expressions naming another part of the request, and the request
//! that names the member not at all — which is given the api's own expression.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator, error_code};

/// The expression an HTTP api carries, as this service reports it.
const HTTP_EXPRESSION: &str = "$request.method $request.path";

/// API Gateway's refusal of any other expression on an HTTP api: fixed text quoting the one
/// expression in the braced form the member's documentation writes it in.
const LIMITED: &str =
    "Route selection expression is currently limited to \"${request.method} ${request.path}\"";

/// How many apis the account holds, through `GetApis`.
async fn api_count(emulator: &MultiServiceRouter) -> usize {
    let (status, body) = call(emulator, "GET", "/v2/apis", None).await;
    assert_eq!(status, 200, "GetApis must answer 200, got {status} {body}");
    body.get("items").and_then(Value::as_array).map_or(0, Vec::len)
}

/// One expression an HTTP api's create may name: the value, and what the api must carry
/// afterwards — `None` for an expression the service refuses.
fn rows() -> Vec<(&'static str, Option<&'static str>, Option<&'static str>)> {
    vec![
        (
            "the member named not at all, which takes the api's own expression",
            None,
            Some(HTTP_EXPRESSION),
        ),
        (
            "the expression as this service reports it",
            Some(HTTP_EXPRESSION),
            Some(HTTP_EXPRESSION),
        ),
        (
            "the braced form the documentation writes it in",
            Some("${request.method} ${request.path}"),
            Some("${request.method} ${request.path}"),
        ),
        (
            "one half braced and the other bare",
            Some("${request.method} $request.path"),
            Some("${request.method} $request.path"),
        ),
        (
            // The recorded request: a field of the request BODY, which is what a WebSocket api
            // selects on.
            "a field of the request body",
            Some("$request.body.action"),
            None,
        ),
        (
            "the method alone",
            Some("$request.method"),
            None,
        ),
        (
            "the path alone",
            Some("$request.path"),
            None,
        ),
        (
            "the two halves in the other order",
            Some("$request.path $request.method"),
            None,
        ),
        (
            "the pair with a third reference after it",
            Some("$request.method $request.path $request.header.x-key"),
            None,
        ),
        (
            "a request header",
            Some("$request.header.x-action"),
            None,
        ),
        (
            "a context key",
            Some("$context.routeKey"),
            None,
        ),
        (
            "a stage variable",
            Some("$stageVariables.action"),
            None,
        ),
    ]
}

#[tokio::test]
async fn an_http_api_is_created_only_with_the_expression_it_routes_on() {
    for (index, (case, expression, expected)) in rows().into_iter().enumerate() {
        // One emulator per row, so the api count below counts only this row's create.
        let emulator = emulator();
        let mut request = json!({
            "name": format!("http-selection-{index}"),
            "protocolType": "HTTP"
        });
        if let Some(expression) = expression {
            request["routeSelectionExpression"] = json!(expression);
        }
        let (status, answered) = call(&emulator, "POST", "/v2/apis", Some(request)).await;

        match expected {
            Some(carried) => {
                assert_eq!(
                    status, 201,
                    "case {case:?}: expected 201 from CreateApi, got {status} {answered}"
                );
                // Read it back through `GetApi`, so what the api carries is backed by state.
                let api_id = as_str(&answered, "apiId");
                let (status, fetched) =
                    call(&emulator, "GET", &format!("/v2/apis/{api_id}"), None).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected 200 from GetApi, got {status} {fetched}"
                );
                assert_eq!(
                    as_str(&fetched, "routeSelectionExpression"),
                    carried,
                    "case {case:?}: expected the api to carry {carried:?}, got {fetched}"
                );
            }
            None => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected 400 from CreateApi, got {status} {answered}"
                );
                assert_eq!(
                    error_code(&answered),
                    "BadRequestException",
                    "case {case:?}: expected BadRequestException, got {answered}"
                );
                assert_eq!(
                    as_str(&answered, "message"),
                    LIMITED,
                    "case {case:?}: expected the limited-expression refusal, got {answered}"
                );
                assert_eq!(
                    api_count(&emulator).await,
                    0,
                    "case {case:?}: a refused create must have minted no api"
                );
            }
        }
    }
}

/// The rule's other writer: `UpdateApi` weighs the expression the api would CARRY, so a patch
/// naming any other expression is refused and the stored one is left exactly as it was.
#[tokio::test]
async fn a_patch_cannot_move_an_http_api_off_the_expression_it_routes_on() {
    let emulator = emulator();

    for (index, (case, expression, expected)) in rows().into_iter().enumerate() {
        // A patch that names the member not at all is no patch of it: that row belongs to the
        // create alone.
        let Some(expression) = expression else {
            continue;
        };
        let (status, created) = call(
            &emulator,
            "POST",
            "/v2/apis",
            Some(json!({
                "name": format!("http-selection-patch-{index}"),
                "protocolType": "HTTP"
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: the api under patch must be created, got {status} {created}"
        );
        let api_id = as_str(&created, "apiId");

        let (status, answered) = call(
            &emulator,
            "PATCH",
            &format!("/v2/apis/{api_id}"),
            Some(json!({ "routeSelectionExpression": expression })),
        )
        .await;
        let carried = match expected {
            Some(carried) => {
                assert_eq!(
                    status, 201,
                    "case {case:?}: expected the patch to be taken, got {status} {answered}"
                );
                carried
            }
            None => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected 400 from UpdateApi, got {status} {answered}"
                );
                assert_eq!(
                    as_str(&answered, "message"),
                    LIMITED,
                    "case {case:?}: expected the limited-expression refusal, got {answered}"
                );
                HTTP_EXPRESSION
            }
        };

        let (status, fetched) = call(&emulator, "GET", &format!("/v2/apis/{api_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetApi, got {status} {fetched}"
        );
        assert_eq!(
            as_str(&fetched, "routeSelectionExpression"),
            carried,
            "case {case:?}: expected the api to carry {carried:?}, got {fetched}"
        );
    }
}

/// The contrast the rule rests on: the member is a CHOICE for a WebSocket api, which is the
/// protocol that selects a route by a field of each message — so the very expression the HTTP
/// api above refuses is stored there.
#[tokio::test]
async fn a_websocket_api_still_chooses_its_own_route_selection_expression() {
    let emulator = emulator();

    for (index, expression) in ["$request.body.action", "$request.body.meta.kind"]
        .into_iter()
        .enumerate()
    {
        let case = format!("a WebSocket api selecting on {expression:?}");
        let (status, created) = call(
            &emulator,
            "POST",
            "/v2/apis",
            Some(json!({
                "name": format!("socket-selection-{index}"),
                "protocolType": "WEBSOCKET",
                "routeSelectionExpression": expression
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateApi, got {status} {created}"
        );
        let api_id = as_str(&created, "apiId");
        let (status, fetched) = call(&emulator, "GET", &format!("/v2/apis/{api_id}"), None).await;
        assert_eq!(
            (status, as_str(&fetched, "routeSelectionExpression")),
            (200, expression.to_string()),
            "case {case:?}: expected the api to carry the expression it was created with, got \
             {status} {fetched}"
        );
    }
}
