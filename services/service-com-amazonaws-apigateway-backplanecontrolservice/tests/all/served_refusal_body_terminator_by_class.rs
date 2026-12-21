// SPDX-License-Identifier: CC0-1.0

//! Where the body of a served refusal ENDS, across the refusal CLASSES one deployed REST stage
//! answers through.
//!
//! RULE under test, one level above any one response type:
//!
//! > The body a deployed `execute-api` stage serves for a refusal it renders ITSELF is exactly
//! > the document that rendering produced — the endpoint appends no byte of its own to it, and
//! > in particular no line terminator — whichever gateway response type the refusal is answered
//! > through and whichever of the two renderings that type's body carries (the compact document
//! > a response type's own default template renders, and the envelope the service serializes
//! > itself, which carries a space after the member separator). The `content-length` the answer
//! > announces is that document's own byte count, and an answer the integration authored is sent
//! > the same way.
//!
//! Why it matters: a refusal body is a requirement of the api's contract, so a client that
//! compares it byte for byte, hashes it, or trusts the length the answer announced — and the
//! stage's own access log, whose `$context.responseLength` is that byte count — cannot take back
//! a byte the service never sent.
//!
//! The sibling `default_gateway_response_body_terminator` suite spans what the API DECLARES for
//! one response type, and `gateway_response_body_ends_at_the_document` spans what about the
//! REQUEST earned one refusal. The rows here span the dimension neither does: WHICH refusal
//! class the body comes from, and so which status and which of the two renderings — a 403 whose
//! route cannot be placed, a 403 whose key is missing, a 401 that authenticated nobody, a 500
//! whose class the gateway sets NO sentence for (the JSON `null` its own template renders), a
//! 429 the stage's throttle shed, and the 415 of a content type the integration maps no template
//! for, whose envelope the service writes itself — beside the 200 of a method that IS served.
//!
//! Recorded behaviour of the `execute-api` data plane, which no Smithy model covers: the gateway
//! response SURFACE is modelled (`smithy_query(query="shape",
//! shape="com.amazonaws.apigateway#GatewayResponseType")` lists the types, and
//! `PutGatewayResponse$statusCode` the status a developer may choose) but none of the bodies is.

use bytes::Bytes;
use serde_json::json;

use crate::execute_api_data_plane::{
    deploy, integration_response, json_template, method_response, mock_resource, put_integration,
    put_method,
};
use crate::rest_api_lifecycle::{create_api, resource_under, Gateway};
use crate::stage_edge_admission::{invoke_bytes, Answered};
use crate::stage_internal_error_class::{
    authorizer, not_a_function_uri, IDENTITY_HEADER, IDENTITY_VALUE,
};

/// The stage the api of this suite is deployed to.
const STAGE: &str = "classes";

/// The media type the mapped method declares a request template for.
const JSON: &str = "application/json";

/// The routes the rows address: one served `MOCK` method, one requiring an api key, one behind
/// a `CUSTOM` authorizer, one the stage's own throttle closes, and one whose integration maps a
/// template for `application/json` alone.
const SERVED_ROUTE: &str = "open";
const KEYED_ROUTE: &str = "keyed";
const GATED_ROUTE: &str = "gated";
const SHED_ROUTE: &str = "shed";
const MAPPED_ROUTE: &str = "mapped";

/// The document the served `MOCK` method answers from its own response template, which reaches
/// the caller exactly as the template wrote it.
const SERVED_DOCUMENT: &str = r#"{"served":"open"}"#;

/// One request this suite sends to the deployed stage, and the whole answer the rule owes it.
struct Row {
    case: &'static str,
    verb: &'static str,
    /// The path within the stage, with no leading separator.
    path: &'static str,
    headers: &'static [(&'static str, &'static str)],
    payload: &'static str,
    status: u16,
    /// The body VERBATIM: the document the refusal's rendering produces, which is the whole
    /// body — nothing follows it.
    document: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a route the deployment holds no method for",
        verb: "GET",
        path: "nowhere",
        headers: &[],
        payload: "",
        status: 403,
        document: "{\"message\":\"Missing Authentication Token\"}",
    },
    Row {
        case: "a key-required method reached with no key",
        verb: "GET",
        path: KEYED_ROUTE,
        headers: &[],
        payload: "",
        status: 403,
        document: "{\"message\":\"Forbidden\"}",
    },
    Row {
        case: "a CUSTOM-authorized method carrying nothing at its identity source",
        verb: "GET",
        path: GATED_ROUTE,
        headers: &[],
        payload: "",
        status: 401,
        document: "{\"message\":\"Unauthorized\"}",
    },
    Row {
        // The one class the gateway sets NO sentence for: its own default template renders the
        // quoted value of nothing, which is JSON `null`, and that document is the whole body.
        case: "a CUSTOM-authorized method whose authorizer produced no decision",
        verb: "GET",
        path: GATED_ROUTE,
        headers: &[(IDENTITY_HEADER, IDENTITY_VALUE)],
        payload: "",
        status: 500,
        document: "{\"message\":null}",
    },
    Row {
        case: "a method the stage's own throttle admits nothing for",
        verb: "GET",
        path: SHED_ROUTE,
        headers: &[],
        payload: "",
        status: 429,
        document: "{\"message\":\"Too Many Requests\"}",
    },
    Row {
        // The rendering the service writes ITSELF, whose member separator carries a SPACE — and
        // which ends at its document just as the compact one does.
        case: "a content type the integration maps no template for",
        verb: "POST",
        path: MAPPED_ROUTE,
        headers: &[("content-type", "text/plain")],
        payload: "not json at all",
        status: 415,
        document: "{\"message\": \"Unsupported Media Type\"}",
    },
    Row {
        case: "the open method of the same deployment",
        verb: "GET",
        path: SERVED_ROUTE,
        headers: &[],
        payload: "",
        status: 200,
        document: SERVED_DOCUMENT,
    },
];

#[tokio::test]
async fn a_served_refusal_body_ends_at_the_document_whatever_class_it_is() {
    let gateway = Gateway::new();
    let api = deployed_api(&gateway).await;
    for row in ROWS {
        let answered = invoke_bytes(
            &gateway,
            &api,
            row.verb,
            &format!("/{STAGE}/{}", row.path),
            row.headers,
            Bytes::from(row.payload),
        )
        .await;
        assert_framed(row.case, &answered, row.status, row.document);
    }
}

/// Assert the status, the body byte for byte, and that the length the answer ANNOUNCES is that
/// body's own byte count — which a byte appended past the rendered document would overstate.
fn assert_framed(case: &str, answered: &Answered, status: u16, document: &str) {
    assert_eq!(
        answered.status, status,
        "case {case:?}: expected HTTP {status}, got {} with {:?}",
        answered.status,
        answered.text()
    );
    assert_eq!(
        answered.body,
        document.as_bytes(),
        "case {case:?}: expected the body {document:?} byte for byte, got {:?}",
        answered.text()
    );
    assert_eq!(
        answered.header("content-length"),
        Some(document.len().to_string().as_str()),
        "case {case:?}: expected the announced length {}, got {:?} for the body {:?}",
        document.len(),
        answered.header("content-length"),
        answered.text()
    );
}

/// The api every row addresses: the four routes the refusals come from and the served one,
/// deployed to [`STAGE`], with the throttle that closes [`SHED_ROUTE`] patched onto the stage
/// afterwards — a `methodSettings` entry is read per request, so it is in force for the stage the
/// deployment released.
async fn deployed_api(gateway: &Gateway) -> String {
    let (api, root) = create_api(gateway, "served-refusal-body-terminator").await;
    // The served route and the throttled one are both `MOCK` methods that WOULD answer, so a
    // refusal is the gate's rather than a method that answers nothing.
    mock_resource(
        gateway,
        &api,
        &root,
        SERVED_ROUTE,
        "GET",
        "200",
        json_template(SERVED_DOCUMENT),
    )
    .await;
    mock_resource(
        gateway,
        &api,
        &root,
        SHED_ROUTE,
        "GET",
        "200",
        json_template(SERVED_DOCUMENT),
    )
    .await;
    guarded_route(
        gateway,
        &api,
        &root,
        KEYED_ROUTE,
        json!({ "authorizationType": "NONE", "apiKeyRequired": true }),
    )
    .await;
    // The `CUSTOM` gate: a `TOKEN` authorizer reading one request header, naming an invocation
    // path that is no function — so a call carrying the header earns the undecided class, and one
    // carrying none is refused before the authorizer is reached at all.
    let gate = authorizer(
        gateway,
        &api,
        "terminator-gate",
        "TOKEN",
        &not_a_function_uri(),
    )
    .await;
    guarded_route(
        gateway,
        &api,
        &root,
        GATED_ROUTE,
        json!({ "authorizationType": "CUSTOM", "authorizerId": gate }),
    )
    .await;
    mapped_route(gateway, &api, &root).await;
    deploy(gateway, &api, STAGE).await;
    // A burst of no requests admits nothing, which closes that one method of the stage while
    // leaving every other row's route served.
    let answer = gateway
        .call(
            "PATCH",
            &format!("/restapis/{api}/stages/{STAGE}"),
            Some(json!({
                "patchOperations": [
                    {
                        "op": "replace",
                        "path": format!("/~1{SHED_ROUTE}/GET/throttling/rateLimit"),
                        "value": "0",
                    },
                    {
                        "op": "replace",
                        "path": format!("/~1{SHED_ROUTE}/GET/throttling/burstLimit"),
                        "value": "0",
                    },
                ],
            })),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case UpdateStage(throttle {SHED_ROUTE}): expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    api
}

/// A `GET` under `root` whose method carries `request` — the key requirement or the authorizer
/// the row's refusal comes from — behind a `MOCK` integration that would answer
/// [`SERVED_DOCUMENT`] if the gate let the call through.
async fn guarded_route(
    gateway: &Gateway,
    api: &str,
    root: &str,
    route: &str,
    request: serde_json::Value,
) {
    let resource = resource_under(gateway, api, root, route).await;
    put_method(gateway, api, &resource, "GET", request).await;
    put_integration(gateway, api, &resource, "GET", json!({ "type": "MOCK" })).await;
    method_response(gateway, api, &resource, "GET", "200", json!({})).await;
    integration_response(
        gateway,
        api,
        &resource,
        "GET",
        "200",
        json!({ "responseTemplates": json_template(SERVED_DOCUMENT) }),
    )
    .await;
}

/// A `POST` under `root` whose `MOCK` integration maps a request template for
/// [`JSON`] alone and passes nothing through where no template matches, so a request of another
/// content type is refused with the unsupported-media-type class.
async fn mapped_route(gateway: &Gateway, api: &str, root: &str) {
    let resource = resource_under(gateway, api, root, MAPPED_ROUTE).await;
    put_method(
        gateway,
        api,
        &resource,
        "POST",
        json!({ "authorizationType": "NONE" }),
    )
    .await;
    put_integration(
        gateway,
        api,
        &resource,
        "POST",
        json!({
            "type": "MOCK",
            "requestTemplates": { JSON: r#"{"statusCode": 200}"# },
            "passthroughBehavior": "NEVER",
        }),
    )
    .await;
    method_response(gateway, api, &resource, "POST", "200", json!({})).await;
    integration_response(
        gateway,
        api,
        &resource,
        "POST",
        "200",
        json!({ "responseTemplates": json_template(SERVED_DOCUMENT) }),
    )
    .await;
}
