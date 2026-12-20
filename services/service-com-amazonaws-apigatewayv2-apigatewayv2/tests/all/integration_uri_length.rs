// SPDX-License-Identifier: CC0-1.0

//! The LENGTH window an `IntegrationUri` falls in, and what of it the writers enforce.
//!
//! The rule these cases assert: **`Integration$IntegrationUri` targets
//! `UriWithLengthBetween1And2048`, "a string representation of a URI with a length between
//! [1-2048]" (`smithy_query(query="shape", shape="UriWithLengthBetween1And2048")`), and the
//! shape carries no `@length` trait — so the window is the shape's DOCUMENTATION rather than a
//! constraint the operations that WRITE the member refuse a longer URI against: a URI at the
//! documented bound and one past it are both stored and read back whole.** The bound the data
//! plane resolves a stage variable into that URI under is its own
//! (`stage_variable_backend_selection.rs`), so a template cannot grow an upstream without
//! end.
//!
//! The rows span what the rule generalises over: the integration TYPE (an `HTTP_PROXY`
//! upstream, whose URI this service leaves in the form it came, and an `AWS_PROXY` Lambda
//! ARN, whose form is checked as well), the length relative to the window (the documented
//! bound, one character past it, and a short one), and the OPERATION that writes the member
//! (`CreateIntegration` and `UpdateIntegration`).
//!
//! Which URIs are refused for their SHAPE rather than their length — an `AWS_PROXY` URI that
//! is no ARN, a Lambda ARN naming no function — is `route_target_forms.rs`'s rule and is not
//! restated here.

use serde_json::{json, Value};
use service_com_amazonaws_apigatewayv2_apigatewayv2::state::INTEGRATION_URI_LEN;
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator, error_code};

/// Create an HTTP api and answer its `ApiId`.
async fn create_api(emulator: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, api) = call(
        emulator,
        "POST",
        "/v2/apis",
        Some(json!({ "name": name, "protocolType": "HTTP" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateApi, got {status} {api}"
    );
    as_str(&api, "apiId")
}

/// An `HTTP_PROXY` upstream whose URI is exactly `length` characters long: the scheme and
/// host, then as much path as the length asks for.
fn http_upstream_of_length(length: usize) -> String {
    let head = "https://backend.example/";
    format!("{head}{}", "a".repeat(length.saturating_sub(head.len())))
}

/// A Lambda invoking URI whose ARN is exactly `length` characters long, padded in the
/// function NAME so the ARN keeps the `function:<name>` resource this service requires of
/// one.
fn lambda_uri_of_length(length: usize) -> String {
    let head = "arn:aws:lambda:eu-west-1:000000000000:function:f";
    format!("{head}{}", "n".repeat(length.saturating_sub(head.len())))
}

/// One row: the case, the `CreateIntegration` body, and whether the write is accepted.
struct Row {
    case: String,
    request: Value,
    accepted: bool,
}

fn rows() -> Vec<Row> {
    let (_, max) = INTEGRATION_URI_LEN;
    vec![
        Row {
            case: "an HTTP_PROXY upstream well inside the window".to_string(),
            request: json!({
                "integrationType": "HTTP_PROXY",
                "integrationUri": "https://backend.example/items",
                "integrationMethod": "ANY",
                "payloadFormatVersion": "1.0"
            }),
            accepted: true,
        },
        Row {
            case: format!("an HTTP_PROXY upstream at the documented {max}-character bound"),
            request: json!({
                "integrationType": "HTTP_PROXY",
                "integrationUri": http_upstream_of_length(max),
                "integrationMethod": "ANY",
                "payloadFormatVersion": "1.0"
            }),
            accepted: true,
        },
        Row {
            case: "an HTTP_PROXY upstream one character past the documented bound".to_string(),
            request: json!({
                "integrationType": "HTTP_PROXY",
                "integrationUri": http_upstream_of_length(max + 1),
                "integrationMethod": "ANY",
                "payloadFormatVersion": "1.0"
            }),
            accepted: true,
        },
        Row {
            case: format!("a Lambda AWS_PROXY ARN at the documented {max}-character bound"),
            request: json!({
                "integrationType": "AWS_PROXY",
                "integrationUri": lambda_uri_of_length(max),
                "payloadFormatVersion": "2.0"
            }),
            accepted: true,
        },
        Row {
            case: "a Lambda AWS_PROXY ARN one character past the documented bound".to_string(),
            request: json!({
                "integrationType": "AWS_PROXY",
                "integrationUri": lambda_uri_of_length(max + 1),
                "payloadFormatVersion": "2.0"
            }),
            accepted: true,
        },
        Row {
            case: "an HTTP_PROXY upstream carrying no URI at all".to_string(),
            request: json!({
                "integrationType": "HTTP_PROXY",
                "integrationUri": "",
                "integrationMethod": "ANY",
                "payloadFormatVersion": "1.0"
            }),
            accepted: false,
        },
    ]
}

#[tokio::test]
async fn an_integration_uri_is_held_to_the_rule_its_own_shape_documents() {
    let emulator = emulator();

    for (index, row) in rows().into_iter().enumerate() {
        let case = &row.case;
        let api_id = create_api(&emulator, case, &format!("uri-length-{index}")).await;
        let (status, body) = call(
            &emulator,
            "POST",
            &format!("/v2/apis/{api_id}/integrations"),
            Some(row.request.clone()),
        )
        .await;

        if row.accepted {
            assert_eq!(
                status, 201,
                "case {case:?}: expected 201 from CreateIntegration, got {status} {body}"
            );
            // The whole URI is stored, not a truncation of it.
            let integration_id = as_str(&body, "integrationId");
            let (status, fetched) = call(
                &emulator,
                "GET",
                &format!("/v2/apis/{api_id}/integrations/{integration_id}"),
                None,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from GetIntegration, got {status} {fetched}"
            );
            assert_eq!(
                fetched.get("integrationUri"),
                row.request.get("integrationUri"),
                "case {case:?}: expected the URI the request named, got {fetched}"
            );
            continue;
        }

        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 from CreateIntegration, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "BadRequestException",
            "case {case:?}: expected BadRequestException, got {body}"
        );
        // The refusal is the one a member carrying NO value takes, worded in full: the
        // sentence names the member and the integration type it is required for.
        let integration_type = row
            .request
            .get("integrationType")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            as_str(&body, "message"),
            format!("IntegrationUri is required for an integration of type {integration_type}."),
            "case {case:?}: expected the required-member sentence, got {body}"
        );
        // Nothing was stored: the api holds no integration at all.
        let (status, listed) = call(
            &emulator,
            "GET",
            &format!("/v2/apis/{api_id}/integrations"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetIntegrations, got {status} {listed}"
        );
        assert_eq!(
            listed
                .get("items")
                .and_then(Value::as_array)
                .map_or(0, Vec::len),
            0,
            "case {case:?}: a refused create must store no integration, got {listed}"
        );
    }
}

#[tokio::test]
async fn updating_an_integration_uri_is_held_to_the_same_rule() {
    let emulator = emulator();
    let case = "an update past the documented window";
    let api_id = create_api(&emulator, case, "uri-length-update").await;
    let (status, created) = call(
        &emulator,
        "POST",
        &format!("/v2/apis/{api_id}/integrations"),
        Some(json!({
            "integrationType": "HTTP_PROXY",
            "integrationUri": "https://backend.example/items",
            "integrationMethod": "ANY",
            "payloadFormatVersion": "1.0"
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateIntegration, got {status} {created}"
    );
    let integration_id = as_str(&created, "integrationId");
    let uri = format!("/v2/apis/{api_id}/integrations/{integration_id}");

    let past_the_bound = http_upstream_of_length(INTEGRATION_URI_LEN.1 + 1);
    let (status, patched) = call(
        &emulator,
        "PATCH",
        &uri,
        Some(json!({ "integrationUri": past_the_bound })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from UpdateIntegration, got {status} {patched}"
    );
    assert_eq!(
        as_str(&patched, "integrationUri"),
        past_the_bound,
        "case {case:?}: expected the URI the request named, got {patched}"
    );

    // The stored record is what a later read reports, whole.
    let (status, read) = call(&emulator, "GET", &uri, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetIntegration, got {status} {read}"
    );
    assert_eq!(
        as_str(&read, "integrationUri"),
        past_the_bound,
        "case {case:?}: expected GetIntegration to report the stored URI, got {read}"
    );

    // And an update AT the bound is accepted and read back whole.
    let at_the_bound = http_upstream_of_length(INTEGRATION_URI_LEN.1);
    let (status, updated) = call(
        &emulator,
        "PATCH",
        &uri,
        Some(json!({ "integrationUri": at_the_bound })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"an update at the bound\": expected 200 from UpdateIntegration, got {status} \
         {updated}"
    );
    assert_eq!(
        as_str(&updated, "integrationUri"),
        at_the_bound,
        "case \"an update at the bound\": expected the URI the request named, got {updated}"
    );
}
