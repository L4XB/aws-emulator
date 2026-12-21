// SPDX-License-Identifier: CC0-1.0

//! The SIZE a deployed REST stage reports for the answer it sent, for the refusals it renders
//! itself as much as for the answers its integration authored.
//!
//! THE RULE UNDER TEST, one level above any one refusal:
//!
//! > The body the `execute-api` data plane serves for a refusal it renders from a gateway
//! > response type's own default template is exactly that document — the endpoint appends no
//! > byte of its own to it, and in particular no line terminator — and every count the stage
//! > reports of that answer is that document's own byte count: `$context.responseLength`, the
//! > variable the stage's access-log format renders the size of the answer through, equals the
//! > bytes the caller received.
//!
//! Why it matters: a client that compares a refusal body byte for byte, hashes it, or sizes it
//! from what the service reported cannot take back a byte the service never sent — and an
//! operator reading the stage's access log is reading that same count, so a terminator appended
//! anywhere on the path would be visible in both places at once.
//!
//! The sibling suites assert the body and the `Content-Length` of one answer
//! ([`crate::gateway_response_wire_rendering`],
//! [`crate::served_refusal_body_terminator_by_class`]); the rows here add the count the STAGE
//! ITSELF publishes, which no other suite reads, and span the refusal classes a stage renders a
//! body for: the `401` a `TOKEN` authorizer's own `identityValidationExpression` takes before
//! anything is invoked (each way one token can fail one expression, and a request carrying no
//! identity source at all), the `403` of a route the deployment holds no method for, the `403`
//! of a key-required method reached with no key, and the `200` of a method that IS served —
//! four distinct byte counts, so no row's expected size can stand in for another's.
//!
//! Each row asserts the BODY beside the count, and that is load-bearing rather than duplicated
//! coverage: the count is only a count of something if the bytes it is compared against are the
//! bytes the rule owes the caller, so without the body assertion the record check would be
//! comparing the serving against itself.
//!
//! Recorded behaviour of the `execute-api` data plane, which no Smithy model covers: the gateway
//! response SURFACE is modelled (`smithy_query(query="shape",
//! shape="com.amazonaws.apigateway#GatewayResponseType")` lists the types) but none of the
//! bodies is. `$context.responseLength` is the stage's own access-log variable, named in the
//! format `AccessLogSettings$format` carries.
//!
//! Only a cross-service suite can pin this: the api, its authorizer and the stage are API
//! Gateway's, and the group the records land in is CloudWatch Logs'. The harness is the
//! `stage_access_logging` suite's, reused rather than stood up a second way.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::proxy_binary_media_types::member;
use crate::stage_access_logging::{
    apigw, configure_access_logging, create_log_group, delivered, emulator, install_account_role,
    invoke_presenting,
};
use crate::stage_internal_error_class::not_a_function_uri;

/// The stage the api is deployed to.
const STAGE: &str = "sized";

/// The destination the stage's access logging names.
const GROUP: &str = "/apigw/access/sized";

/// The format the stage renders each record by: the request's own id, the status it was
/// answered with, and the size the stage reports for that answer. `AccessLogSettings$format`
/// requires `$context.requestId`, which also ties a record to the request that earned it.
const FORMAT: &str = "$context.requestId $context.status $context.responseLength";

/// The header the authorizer declares as its identity source, and the expression it validates
/// the presented token against: one scheme, a space, and one or more unaccented alphanumerics,
/// anchored at both ends.
const IDENTITY_HEADER: &str = "Authorization";
const EXPRESSION: &str = "^Bearer [A-Za-z0-9]+$";

/// The media type the methods declare a template for.
const JSON: &str = "application/json";

/// The routes the rows address: the served method, the one behind the validating authorizer,
/// and the one that requires an api key.
const SERVED_ROUTE: &str = "open";
const GATED_ROUTE: &str = "gated";
const KEYED_ROUTE: &str = "keyed";

/// The document the served `MOCK` method answers from its own response template.
const SERVED_DOCUMENT: &str = r#"{"served":"open"}"#;

/// The documents the refusals of this suite carry, each the whole body of its answer.
const UNAUTHORIZED_DOCUMENT: &str = r#"{"message":"Unauthorized"}"#;
const NO_ROUTE_DOCUMENT: &str = r#"{"message":"Missing Authentication Token"}"#;
const FORBIDDEN_DOCUMENT: &str = r#"{"message":"Forbidden"}"#;

/// One request this suite sends to the deployed stage, and the whole answer the rule owes it.
struct Row {
    case: &'static str,
    /// The path within the stage, with its leading separator.
    path: &'static str,
    /// The headers the request presents beside the media type.
    headers: &'static [(&'static str, &'static str)],
    status: u16,
    /// The body VERBATIM: the document the answer's rendering produced, which is the whole
    /// body — nothing follows it — and whose byte count the stage has to report.
    document: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a token the authorizer's validation expression rejects by its scheme",
        path: "/gated",
        headers: &[(IDENTITY_HEADER, "Basic abc123")],
        status: 401,
        document: UNAUTHORIZED_DOCUMENT,
    },
    Row {
        case: "a token the expression rejects by the case of its scheme",
        path: "/gated",
        headers: &[(IDENTITY_HEADER, "bearer abc123")],
        status: 401,
        document: UNAUTHORIZED_DOCUMENT,
    },
    Row {
        case: "a token carrying a character the expression's class excludes",
        path: "/gated",
        headers: &[(IDENTITY_HEADER, "Bearer abc 123")],
        status: 401,
        document: UNAUTHORIZED_DOCUMENT,
    },
    Row {
        case: "a request carrying no identity source at all",
        path: "/gated",
        headers: &[],
        status: 401,
        document: UNAUTHORIZED_DOCUMENT,
    },
    Row {
        case: "a route the deployment holds no method for",
        path: "/nowhere",
        headers: &[],
        status: 403,
        document: NO_ROUTE_DOCUMENT,
    },
    Row {
        case: "a key-required method reached with no key",
        path: "/keyed",
        headers: &[],
        status: 403,
        document: FORBIDDEN_DOCUMENT,
    },
    Row {
        case: "the method the stage serves",
        path: "/open",
        headers: &[],
        status: 200,
        document: SERVED_DOCUMENT,
    },
];

/// RULE: the body of an answer the stage renders itself is the rendered document and no byte
/// more, and the size the stage reports for it — its access log's `$context.responseLength` —
/// is that document's own byte count.
#[tokio::test]
async fn the_reported_response_length_is_the_served_body_s_own_byte_count() {
    let router = emulator();
    let api = deployed(&router).await;
    install_account_role(&router).await;
    create_log_group(&router, GROUP).await;
    configure_access_logging(&router, &api, STAGE, GROUP, FORMAT).await;

    for row in ROWS {
        let case = row.case;
        let answered =
            invoke_presenting(&router, &api, STAGE, "GET", row.path, row.headers).await;
        assert_eq!(
            answered.status, row.status,
            "case {case:?}: expected HTTP {}, got {} with {:?}",
            row.status,
            answered.status,
            answered.text()
        );
        let served = answered.text();
        assert_eq!(
            served, row.document,
            "case {case:?}: expected the body {:?} byte for byte, got {served:?}",
            row.document
        );
        let request_id = answered
            .request_id
            .clone()
            .unwrap_or_else(|| panic!("case {case:?}: the answer named no request id"));

        let records = delivered(&router, GROUP)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: no group {GROUP:?} at all"));
        let record = records
            .iter()
            .find(|record| record.starts_with(&request_id))
            .unwrap_or_else(|| {
                panic!("case {case:?}: no record for the request {request_id:?} in {records:?}")
            });
        // The size the stage reports is the body's own byte count, which is the count the
        // caller measured on the bytes it received.
        let expected = format!(
            "{request_id} {status} {length}",
            status = row.status,
            length = served.len()
        );
        assert_eq!(
            record, &expected,
            "case {case:?}: expected the record {expected:?} for a {} byte body, got {record:?}",
            served.len()
        );
    }
}

/// The api every row addresses: the served `MOCK` method, the method behind a `TOKEN`
/// authorizer that validates the presented token first, and the method that requires an api
/// key — deployed to [`STAGE`]. Answers the api id.
async fn deployed(router: &MultiServiceRouter) -> String {
    let created = apigw(
        router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": "access-log-response-length" })),
        201,
    )
    .await;
    let api = member("CreateRestApi", &created, "id");
    let root = member("CreateRestApi", &created, "rootResourceId");

    // "It will invoke the authorizer's Lambda function when there is a match. Otherwise, it
    // will return a 401 Unauthorized response without calling the Lambda function"
    // (`smithy_query(query="doc", shape="Authorizer",
    // member="identityValidationExpression")`): no row below presents a token the expression
    // matches, so the authorizer names no function to invoke.
    let authorizer = apigw(
        router,
        "CreateAuthorizer",
        "POST",
        &format!("/restapis/{api}/authorizers"),
        Some(json!({
            "name": "validating",
            "type": "TOKEN",
            "identitySource": format!("method.request.header.{IDENTITY_HEADER}"),
            "identityValidationExpression": EXPRESSION,
            "authorizerUri": not_a_function_uri(),
        })),
        201,
    )
    .await;
    let authorizer = member("CreateAuthorizer", &authorizer, "id");

    for (route, request) in [
        (SERVED_ROUTE, json!({ "authorizationType": "NONE" })),
        (
            GATED_ROUTE,
            json!({ "authorizationType": "CUSTOM", "authorizerId": authorizer }),
        ),
        (
            KEYED_ROUTE,
            json!({ "authorizationType": "NONE", "apiKeyRequired": true }),
        ),
    ] {
        mock_route(router, &api, &root, route, request).await;
    }

    apigw(
        router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;
    api
}

/// A `GET` on a child of the root carrying `request` — the authorization or the key requirement
/// the row's refusal comes from — behind a `MOCK` integration answering [`SERVED_DOCUMENT`], so
/// a row that is refused is refused by the gate rather than by a method that answers nothing.
async fn mock_route(
    router: &MultiServiceRouter,
    api: &str,
    root: &str,
    route: &str,
    request: Value,
) {
    let resource = apigw(
        router,
        "CreateResource",
        "POST",
        &format!("/restapis/{api}/resources/{root}"),
        Some(json!({ "pathPart": route })),
        201,
    )
    .await;
    let resource = member("CreateResource", &resource, "id");
    apigw(
        router,
        "PutMethod",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET"),
        Some(request),
        201,
    )
    .await;
    apigw(
        router,
        "PutIntegration",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET/integration"),
        Some(json!({
            "type": "MOCK",
            "requestTemplates": { JSON: r#"{"statusCode": 200}"# },
        })),
        201,
    )
    .await;
    apigw(
        router,
        "PutMethodResponse",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET/responses/200"),
        Some(json!({})),
        201,
    )
    .await;
    apigw(
        router,
        "PutIntegrationResponse",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET/integration/responses/200"),
        Some(json!({ "responseTemplates": { JSON: SERVED_DOCUMENT } })),
        201,
    )
    .await;
}
