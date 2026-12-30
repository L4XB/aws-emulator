// SPDX-License-Identifier: CC0-1.0

//! Explicit literal request selection on the public MOCK connection route.
//! The aws-samples/aws-apigw-websocket-delivery-workflow template uses a
//! literal template selector, a rendered status code and a matching response.

use serde_json::{json, Value};

use crate::api_lifecycle::emulator;
use crate::websocket_transport_data_plane::{
    create_integration, create_integration_response, create_route, create_selecting_api,
    create_stage, exchanged_reply, handshake_at,
};

#[tokio::test]
async fn explicit_mock_selector_drives_connection_and_message() {
    for (selector, status, response_key) in [("200", 200, "/200/"), ("ready", 201, "$default")] {
        let emulator = emulator();
        let api =
            create_selecting_api(&emulator, selector, "literal-selection", "$request.body.op")
                .await;
        let integration = create_integration(
            &emulator,
            selector,
            &api.api_id,
            json!({
                "integrationType": "MOCK",
                "templateSelectionExpression": selector,
                "requestTemplates": {
                    (selector): json!({"statusCode": status}).to_string(),
                    "$default": "{\"statusCode\": 403}"
                }
            }),
        )
        .await;
        let body = json!({"selected": selector, "available": true});
        create_integration_response(
            &emulator, selector, &api.api_id, &integration,
            json!({
                "integrationResponseKey": response_key,
                "templateSelectionExpression": "reply",
                "responseTemplates": {"reply": body.to_string(), "$default": "{\"available\": false}"}
            }),
        ).await;
        create_route(
            &emulator,
            selector,
            &api.api_id,
            "$connect",
            &integration,
            false,
        )
        .await;
        create_route(
            &emulator,
            selector,
            &api.api_id,
            "inventory",
            &integration,
            true,
        )
        .await;
        create_stage(&emulator, selector, &api.api_id, "preview", true).await;
        let mut socket = handshake_at(selector, &api.authority, "/preview")
            .await
            .expect("selected 2xx");
        let text = exchanged_reply(selector, &mut socket, r#"{"op":"inventory"}"#).await;
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), body);
    }
}

#[tokio::test]
async fn mock_open_requires_a_selected_success_with_a_response() {
    for (case, selector, template, key) in [
        (
            "missing template",
            "other",
            r#"{"statusCode":200}"#,
            "$default",
        ),
        ("non-success", "open", r#"{"statusCode":403}"#, "$default"),
        ("missing status", "open", r#"{"text":"ok"}"#, "$default"),
        (
            "unmatched response",
            "open",
            r#"{"statusCode":200}"#,
            "/404/",
        ),
    ] {
        let emulator = emulator();
        let api =
            create_selecting_api(&emulator, case, "negative-selection", "$request.body.op").await;
        let integration = create_integration(
            &emulator,
            case,
            &api.api_id,
            json!({"integrationType":"MOCK", "templateSelectionExpression":selector,
                   "requestTemplates":{"open":template}}),
        )
        .await;
        create_integration_response(
            &emulator,
            case,
            &api.api_id,
            &integration,
            json!({"integrationResponseKey":key}),
        )
        .await;
        create_route(
            &emulator,
            case,
            &api.api_id,
            "$connect",
            &integration,
            false,
        )
        .await;
        create_stage(&emulator, case, &api.api_id, "preview", true).await;
        assert!(
            handshake_at(case, &api.authority, "/preview")
                .await
                .is_err(),
            "{case}"
        );
    }
}
