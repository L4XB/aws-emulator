// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the `RouteKey` of the route QUICK CREATE minted: whether
//! `UpdateApi` can change it.
//!
//! Every test drives the real `restJson1` request path — `MultiServiceRouter::dispatch` over a
//! signed `http::Request` — so what is asserted is the wire behaviour a client sees.
//!
//! The rule, one level above the recorded request (`UpdateApi(RouteKey='POST /orders')` on an
//! api quick-created against a URL):
//!
//! > **The route API Gateway manages for a quick-created api keeps the key it was created
//! > under.** An `UpdateApi` naming `RouteKey` for such an api is refused HTTP 400 /
//! > `BadRequestException` (`smithy_query(query="operation", operation="UpdateApi")`) carrying
//! > the fixed sentence `The RouteKey cannot be modified for an API created via quick create`,
//! > and the refusal is answered before anything is written — so the route still carries its
//! > key, the managed integration still carries its target, and the api still reports the
//! > members it did. An `UpdateApi` that names no `RouteKey` is taken, and the quick-create
//! > route is left exactly as it was.
//!
//! The rows span what the rule generalises over: the key the patch asks for (another method
//! and path, the same key the route already carries, a key with a path variable, the
//! catch-all), the key the api was quick-created under (the service's `$default` and one the
//! create named), and what else the patch carries beside the member (nothing, the api's own
//! members, quick create's other members).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator, error_code};

/// API Gateway's refusal of a patch that names `RouteKey` for a quick-created api: fixed text,
/// naming neither the key the request sent nor the one the route carries.
const ROUTE_KEY_CANNOT_BE_MODIFIED: &str =
    "The RouteKey cannot be modified for an API created via quick create";

/// The `Target` every api in this suite is quick-created against: a fully qualified URL, one of
/// the two forms quick create builds an integration from (`CreateApi$Target`).
const TARGET: &str = "https://orders.example.com/orders";

/// The catch-all `RouteKey` quick create uses when the create names none: "The $default route …
/// acts as a catch-all" (`CreateApi$RouteKey`).
const DEFAULT_ROUTE_KEY: &str = "$default";

/// Quick-create one HTTP api, under `route_key` when the row names one, and answer its `ApiId`.
async fn quick_created(
    emulator: &MultiServiceRouter,
    case: &str,
    name: &str,
    route_key: Option<&str>,
) -> String {
    let mut request = json!({ "name": name, "protocolType": "HTTP", "target": TARGET });
    if let Some(route_key) = route_key {
        request["routeKey"] = json!(route_key);
    }
    let (status, created) = call(emulator, "POST", "/v2/apis", Some(request)).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateApi, got {status} {created}"
    );
    as_str(&created, "apiId")
}

/// Every route of `api_id` as `RouteKey -> RouteId`, read back through `GetRoutes`.
async fn stored_routes(
    emulator: &MultiServiceRouter,
    case: &str,
    api_id: &str,
) -> Vec<(String, String)> {
    let (status, listed) = call(emulator, "GET", &format!("/v2/apis/{api_id}/routes"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetRoutes, got {status} {listed}"
    );
    listed["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|route| (as_str(route, "routeKey"), as_str(route, "routeId")))
        .collect()
}

/// The api as `GetApi` reports it.
async fn read_api(emulator: &MultiServiceRouter, case: &str, api_id: &str) -> Value {
    let (status, body) = call(emulator, "GET", &format!("/v2/apis/{api_id}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetApi, got {status} {body}"
    );
    body
}

/// One patch that names `RouteKey`: the key it asks for, the key the api was quick-created
/// under, and the other members the patch carries beside it.
struct Row {
    case: &'static str,
    created_under: Option<&'static str>,
    patched_to: &'static str,
    /// Members the patch carries beside `RouteKey`, none of which may be applied either.
    beside: fn() -> Value,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The recorded request: another method and path, on an api created under the
            // key the create named.
            case: "another method and path",
            created_under: Some("GET /orders"),
            patched_to: "POST /orders",
            beside: || json!({}),
        },
        Row {
            case: "the very key the route already carries",
            created_under: Some("GET /orders"),
            patched_to: "GET /orders",
            beside: || json!({}),
        },
        Row {
            case: "the catch-all key, on an api created under a literal one",
            created_under: Some("GET /orders"),
            patched_to: DEFAULT_ROUTE_KEY,
            beside: || json!({}),
        },
        Row {
            case: "a key with a path variable, on the service's own catch-all route",
            created_under: None,
            patched_to: "GET /orders/{orderId}",
            beside: || json!({}),
        },
        Row {
            case: "the catch-all key the route already carries",
            created_under: None,
            patched_to: DEFAULT_ROUTE_KEY,
            beside: || json!({}),
        },
        Row {
            case: "beside a member of the api itself, which is not applied either",
            created_under: None,
            patched_to: "ANY /everything",
            beside: || json!({ "description": "not applied", "version": "9.9" }),
        },
        Row {
            case: "beside quick create's other members, which are not applied either",
            created_under: None,
            patched_to: "POST /orders",
            beside: || {
                json!({
                    "target": "arn:aws:lambda:eu-west-1:000000000000:function:handler",
                    "credentialsArn": "arn:aws:iam::000000000000:role/apigw"
                })
            },
        },
    ]
}

#[tokio::test]
async fn a_patch_naming_a_route_key_is_refused_for_a_quick_created_api() {
    let emulator = emulator();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let api_id = quick_created(
            &emulator,
            case,
            &format!("quick-create-rekey-{index}"),
            row.created_under,
        )
        .await;
        let before_api = read_api(&emulator, case, &api_id).await;
        let before_routes = stored_routes(&emulator, case, &api_id).await;
        let (status, before_integrations) = call(
            &emulator,
            "GET",
            &format!("/v2/apis/{api_id}/integrations"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetIntegrations, got {status} {before_integrations}"
        );

        let mut patch = (row.beside)();
        patch["routeKey"] = json!(row.patched_to);
        let (status, refused) =
            call(&emulator, "PATCH", &format!("/v2/apis/{api_id}"), Some(patch)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 from UpdateApi, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "BadRequestException",
            "case {case:?}: expected BadRequestException, got {refused}"
        );
        assert_eq!(
            as_str(&refused, "message"),
            ROUTE_KEY_CANNOT_BE_MODIFIED,
            "case {case:?}: expected the quick-create route-key refusal, got {refused}"
        );

        // Nothing the patch carried was applied: the route keeps its key and its identity, the
        // managed integration keeps its target, and the api reports what it did before.
        assert_eq!(
            stored_routes(&emulator, case, &api_id).await,
            before_routes,
            "case {case:?}: a refused patch must leave the api's routes exactly as they were"
        );
        assert_eq!(
            read_api(&emulator, case, &api_id).await,
            before_api,
            "case {case:?}: a refused patch must leave the api exactly as it was"
        );
        let (_, after_integrations) = call(
            &emulator,
            "GET",
            &format!("/v2/apis/{api_id}/integrations"),
            None,
        )
        .await;
        assert_eq!(
            after_integrations, before_integrations,
            "case {case:?}: a refused patch must leave the api's integrations exactly as they \
             were"
        );
    }
}

/// The other half of the rule, and the recorded control: a patch that names NO `RouteKey` is
/// taken, and the route quick create minted is left exactly as it was — key, identity and
/// target.
#[tokio::test]
async fn a_patch_naming_no_route_key_keeps_the_quick_create_route() {
    let emulator = emulator();

    // The rows differ in what the accepted patch DOES carry, and in the key the api was
    // quick-created under.
    let rows: Vec<(&str, Option<&str>, Value)> = vec![
        (
            "a patch of the api's description",
            None,
            json!({ "description": "the patched api" }),
        ),
        (
            "a patch of the api's name, on an api created under a literal key",
            Some("GET /orders"),
            json!({ "name": "renamed-quick-create" }),
        ),
        (
            "a patch carrying quick create's Target",
            Some("GET /orders"),
            json!({ "target": "https://moved.example.com/orders" }),
        ),
    ];

    for (index, (case, created_under, patch)) in rows.into_iter().enumerate() {
        let api_id = quick_created(
            &emulator,
            case,
            &format!("quick-create-kept-{index}"),
            created_under,
        )
        .await;
        let before_routes = stored_routes(&emulator, case, &api_id).await;
        assert_eq!(
            before_routes.len(),
            1,
            "case {case:?}: quick create mints exactly one route, got {before_routes:?}"
        );

        let (status, patched) = call(
            &emulator,
            "PATCH",
            &format!("/v2/apis/{api_id}"),
            Some(patch),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected the patch to be taken, got {status} {patched}"
        );
        assert_eq!(
            stored_routes(&emulator, case, &api_id).await,
            before_routes,
            "case {case:?}: the quick-create route must be left exactly as it was"
        );
        assert_eq!(
            before_routes[0].0,
            created_under.unwrap_or(DEFAULT_ROUTE_KEY),
            "case {case:?}: the quick-create route must carry the key it was created under"
        );
    }
}
