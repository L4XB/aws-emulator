// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for what a route that names REQUEST MODELS has to carry beside them.
//!
//! Every test drives the real `restJson1` request path — `MultiServiceRouter::dispatch` over a
//! signed `http::Request` — so what is asserted is the wire behaviour a client sees.
//!
//! The rule, one level above the recorded request (`CreateRoute(RouteKey='order',
//! RequestModels={'$default': <model>})` on a WebSocket api):
//!
//! > **A route's request models are selected by its `ModelSelectionExpression`, so a route
//! > that names any model carries one.** `Route$RequestModels` is a map keyed by a selection
//! > key and `ModelSelectionExpression` is the expression whose "result is compared against one
//! > or more selection keys to find a matching key"
//! > (`smithy_query(query="shape",shape="SelectionExpression")`), so a record carrying models
//! > and no expression binds models nothing could ever select. Such a write is refused HTTP 400
//! > / `BadRequestException` carrying the fixed sentence `A model selection expression is
//! > empty, yet request models were provided. Please nullify both or provide at least a model
//! > selection expression`, and nothing is written. A map sent EMPTY names no model, so it
//! > needs nothing to select among. The requirement is about the RECORD, so both writers of a
//! > route hold it: the create, and a patch judged against the route it would leave behind.
//!
//! The rows span what the rule generalises over: how many entries the map carries and which
//! selection keys they are keyed on, whether an expression is carried and whether it is
//! carried empty, and which writer the request reached — the create, and the patch, including
//! the patch that would clear the expression of a route whose models stay.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator, error_code};

/// API Gateway's refusal of a route that names request models with no expression to select one
/// by: fixed text, naming neither the keys the map carries nor the models it names.
const MODEL_SELECTION_EXPRESSION_REQUIRED: &str =
    "A model selection expression is empty, yet request models were provided. Please nullify \
     both or provide at least a model selection expression";

/// The expression a route selects a request model with.
const SELECTION_EXPRESSION: &str = "$request.body.action";

/// Create the WebSocket api these routes belong to, with the model their maps name, and answer
/// its `ApiId`.
async fn websocket_api(emulator: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, created) = call(
        emulator,
        "POST",
        "/v2/apis",
        Some(json!({
            "name": name,
            "protocolType": "WEBSOCKET",
            "routeSelectionExpression": SELECTION_EXPRESSION
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateApi, got {status} {created}"
    );
    let api_id = as_str(&created, "apiId");
    for model in ["OrderBody", "Reply"] {
        let (status, minted) = call(
            emulator,
            "POST",
            &format!("/v2/apis/{api_id}/models"),
            Some(json!({
                "name": model,
                "contentType": "application/json",
                "schema": "{\"$schema\":\"http://json-schema.org/draft-04/schema#\",\
                           \"title\":\"Body\",\"type\":\"object\"}"
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateModel, got {status} {minted}"
        );
    }
    api_id
}

/// Every route of `api_id`, read back through `GetRoutes`.
async fn stored_routes(emulator: &MultiServiceRouter, case: &str, api_id: &str) -> Vec<Value> {
    let (status, listed) = call(emulator, "GET", &format!("/v2/apis/{api_id}/routes"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetRoutes, got {status} {listed}"
    );
    listed["items"].as_array().cloned().unwrap_or_default()
}

/// One create: the models the route names and the expression it carries beside them.
struct Row {
    case: &'static str,
    /// The `RequestModels` map, or `None` for a request that names the member not at all.
    request_models: Option<Value>,
    /// The `ModelSelectionExpression`, or `None` for a request that names it not at all.
    expression: Option<&'static str>,
    /// Whether the route is stored.
    stored: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The recorded request: one model keyed on the catch-all selection key, with no
            // expression to select it by.
            case: "the catch-all selection key with no expression",
            request_models: Some(json!({ "$default": "OrderBody" })),
            expression: None,
            stored: false,
        },
        Row {
            case: "several models keyed on content types, with no expression",
            request_models: Some(json!({
                "$default": "OrderBody",
                "application/json": "Reply"
            })),
            expression: None,
            stored: false,
        },
        Row {
            case: "a model beside an expression carried EMPTY, which selects nothing",
            request_models: Some(json!({ "$default": "OrderBody" })),
            expression: Some(""),
            stored: false,
        },
        Row {
            case: "the same models beside the expression that selects one of them",
            request_models: Some(json!({ "$default": "OrderBody" })),
            expression: Some(SELECTION_EXPRESSION),
            stored: true,
        },
        Row {
            case: "several models beside that expression",
            request_models: Some(json!({
                "$default": "OrderBody",
                "application/json": "Reply"
            })),
            expression: Some(SELECTION_EXPRESSION),
            stored: true,
        },
        Row {
            case: "a map sent empty, which names no model to select among",
            request_models: Some(json!({})),
            expression: None,
            stored: true,
        },
        Row {
            case: "a route naming no models and no expression at all",
            request_models: None,
            expression: None,
            stored: true,
        },
        Row {
            case: "an expression with no models, which selects among nothing",
            request_models: None,
            expression: Some(SELECTION_EXPRESSION),
            stored: true,
        },
    ]
}

#[tokio::test]
async fn a_route_naming_request_models_is_stored_only_beside_the_expression_that_selects_one() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        // One api per row, so what the api holds afterwards is this row's own create.
        let emulator = emulator();
        let api_id = websocket_api(&emulator, case, &format!("request-models-{index}")).await;

        let mut request = json!({ "routeKey": format!("order{index}") });
        if let Some(models) = row.request_models.clone() {
            request["requestModels"] = models;
        }
        if let Some(expression) = row.expression {
            request["modelSelectionExpression"] = json!(expression);
        }
        let (status, answered) = call(
            &emulator,
            "POST",
            &format!("/v2/apis/{api_id}/routes"),
            Some(request),
        )
        .await;

        if row.stored {
            assert_eq!(
                status, 201,
                "case {case:?}: expected 201 from CreateRoute, got {status} {answered}"
            );
            // Read the route back through its own reader, so the models are backed by state.
            let route_id = as_str(&answered, "routeId");
            let (status, fetched) = call(
                &emulator,
                "GET",
                &format!("/v2/apis/{api_id}/routes/{route_id}"),
                None,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from GetRoute, got {status} {fetched}"
            );
            let expected_models = row
                .request_models
                .as_ref()
                .filter(|models| models.as_object().is_some_and(|map| !map.is_empty()));
            assert_eq!(
                fetched.get("requestModels"),
                expected_models,
                "case {case:?}: expected GetRoute to report the models the create stored, got \
                 {fetched}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400 from CreateRoute, got {status} {answered}"
            );
            assert_eq!(
                error_code(&answered),
                "BadRequestException",
                "case {case:?}: expected BadRequestException, got {answered}"
            );
            assert_eq!(
                as_str(&answered, "message"),
                MODEL_SELECTION_EXPRESSION_REQUIRED,
                "case {case:?}: expected the model-selection-expression refusal, got {answered}"
            );
            assert_eq!(
                stored_routes(&emulator, case, &api_id).await,
                Vec::<Value>::new(),
                "case {case:?}: a refused create must leave the api holding no route"
            );
        }
    }
}

/// The rule's other writer: a patch is judged against the route it would LEAVE BEHIND, so
/// adding models to a route that selects none is refused, clearing the expression of a route
/// whose models stay is refused, and the route is left exactly as it was either way.
#[tokio::test]
async fn a_patch_is_judged_against_the_route_it_would_leave_behind() {
    let emulator = emulator();
    let api_id = websocket_api(&emulator, "the patched routes", "request-models-patch").await;

    // (case, the create, the patch, whether the patch is taken)
    let rows: Vec<(&str, Value, Value, bool)> = vec![
        (
            "models added to a route that selects none",
            json!({ "routeKey": "plain" }),
            json!({ "requestModels": { "$default": "OrderBody" } }),
            false,
        ),
        (
            "the expression cleared while the models stay",
            json!({
                "routeKey": "selected",
                "requestModels": { "$default": "OrderBody" },
                "modelSelectionExpression": SELECTION_EXPRESSION
            }),
            json!({ "modelSelectionExpression": "" }),
            false,
        ),
        (
            "models added beside the expression the same patch carries",
            json!({ "routeKey": "together" }),
            json!({
                "requestModels": { "$default": "OrderBody" },
                "modelSelectionExpression": SELECTION_EXPRESSION
            }),
            true,
        ),
        (
            "models added to a route that already selects one",
            json!({
                "routeKey": "already-selecting",
                "modelSelectionExpression": SELECTION_EXPRESSION
            }),
            json!({ "requestModels": { "application/json": "Reply" } }),
            true,
        ),
        (
            "the models cleared and the expression cleared together",
            json!({
                "routeKey": "cleared",
                "requestModels": { "$default": "OrderBody" },
                "modelSelectionExpression": SELECTION_EXPRESSION
            }),
            json!({ "requestModels": {}, "modelSelectionExpression": "" }),
            true,
        ),
    ];

    for (case, create, patch, taken) in rows {
        let (status, created) = call(
            &emulator,
            "POST",
            &format!("/v2/apis/{api_id}/routes"),
            Some(create),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateRoute, got {status} {created}"
        );
        let route_id = as_str(&created, "routeId");
        let route = format!("/v2/apis/{api_id}/routes/{route_id}");
        let (_, before) = call(&emulator, "GET", &route, None).await;

        let (status, answered) = call(&emulator, "PATCH", &route, Some(patch)).await;
        if taken {
            assert_eq!(
                status, 201,
                "case {case:?}: expected the patch to be taken, got {status} {answered}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400 from UpdateRoute, got {status} {answered}"
            );
            assert_eq!(
                as_str(&answered, "message"),
                MODEL_SELECTION_EXPRESSION_REQUIRED,
                "case {case:?}: expected the model-selection-expression refusal, got {answered}"
            );
            let (_, after) = call(&emulator, "GET", &route, None).await;
            assert_eq!(
                after, before,
                "case {case:?}: a refused patch must leave the route exactly as it was"
            );
        }
    }
}
