// SPDX-License-Identifier: CC0-1.0

//! What an exported OpenAPI definition states about the AUTHORIZERS an api's routes are behind,
//! and what re-importing that document rebuilds.
//!
//! The rule these cases assert:
//!
//! > `ExportApi` projects the authorizer each exported route is BOUND to into the document: the
//! > operation states a `security` requirement naming that authorizer, whose value is the
//! > route's own `AuthorizationScopes`, and `components.securitySchemes` declares the
//! > authorizer once under its `Name` — as the scheme kind its `AuthorizerType` travels as
//! > (`oauth2` for `JWT`, `apiKey` for `REQUEST`) and, unless `IncludeExtensions` turns the
//! > extensions off, with that authorizer's own configuration under
//! > `x-amazon-apigateway-authorizer`. `ImportApi` reads the same projection back, so the
//! > authorizers and the route wiring an export states are the ones a re-import rebuilds; a
//! > route no authorizer decides states no requirement at all.
//!
//! Why it matters: an export is the PORTABLE artifact. A document that states no requirement
//! for an authorized route describes an OPEN route, so a client that exports an api and
//! re-imports it (promotion between stages or accounts, an IaC round trip) would silently lose
//! every authorizer binding and come back with routes AWS would have kept protected.
//!
//! The rows span what the rule generalises over: WHICH kind of authorizer the route is behind
//! (a `JWT` one, whose scheme carries its issuer and audience, and a `REQUEST` one, whose
//! scheme carries the Lambda it calls), WHETHER the route configures authorization scopes,
//! WHETHER the route is behind an authorizer at all, and WHETHER the export includes the API
//! Gateway extensions.
//!
//! What this suite does not own: the rest of the exported document (`api_export.rs`) and what
//! an import warns about for a scheme it can build no authorizer from
//! (`api_import_security_warnings.rs`).

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_export::{export_text, OAS30};
use crate::api_import::import;
use crate::api_lifecycle::{as_str, call, emulator, REGION};

/// The two authorizers of the api under test, by the `Name` every requirement of the document
/// names them under.
const JWT_AUTHORIZER: &str = "orders-jwt";
const REQUEST_AUTHORIZER: &str = "orders-lambda";

/// The identity source each one extracts its material from: the header
/// `Authorizer$IdentitySource` names in its own example, and another header for the Lambda
/// authorizer, so the `apiKey` scheme's `name` is read off the expression rather than assumed.
const JWT_IDENTITY_SOURCE: &str = "$request.header.Authorization";
const REQUEST_IDENTITY_SOURCE: &str = "$request.header.X-Order-Token";
const REQUEST_IDENTITY_HEADER: &str = "X-Order-Token";

/// The provider the JWT authorizer trusts, in the form `JWTConfiguration$Issuer` documents, and
/// the one client id its `Audience` names.
const ISSUER: &str = "https://cognito-idp.eu-west-1.amazonaws.com/eu-west-1_abc123def";
const AUDIENCE: &str = "orders-client";

/// The scope the JWT-authorized route configures: "the scopes are used with a JWT authorizer to
/// authorize the method invocation" (`Route$AuthorizationScopes`).
const SCOPE: &str = "orders/read";

/// The Lambda the `REQUEST` authorizer calls, and the payload format version an HTTP api's
/// Lambda authorizer requires.
const AUTHORIZER_URI: &str =
    "arn:aws:apigateway:eu-west-1:lambda:path/2015-03-31/functions/arn:aws:lambda:eu-west-1:000000000000:function:authorize/invocations";
const PAYLOAD_FORMAT_VERSION: &str = "2.0";

/// The extension one security scheme carries its API Gateway authorizer in.
const AUTHORIZER_EXTENSION: &str = "x-amazon-apigateway-authorizer";

/// What the api under test is, once it is stood up.
struct Secured {
    api_id: String,
    /// The `AuthorizerId` each authorizer was minted, by name.
    authorizers: BTreeMap<String, String>,
}

/// Stand up an HTTP api with a CORS configuration, both kinds of authorizer an HTTP api may
/// hold, and three routes: one behind the JWT authorizer with a scope, one behind the Lambda
/// authorizer with none, and one open to everyone.
async fn given_api(emulator: &MultiServiceRouter) -> Secured {
    let (status, api) = call(
        emulator,
        "POST",
        "/v2/apis",
        Some(json!({
            "name": "orders-api",
            "protocolType": "HTTP",
            "corsConfiguration": {
                "allowOrigins": ["https://app.example.com"],
                "allowMethods": ["GET", "POST"],
                "allowHeaders": ["authorization"],
                "maxAge": 600
            }
        })),
    )
    .await;
    assert_eq!(status, 201, "expected 201 from CreateApi, got {status} {api}");
    let api_id = as_str(&api, "apiId");

    let mut authorizers = BTreeMap::new();
    for request in [
        json!({
            "name": JWT_AUTHORIZER,
            "authorizerType": "JWT",
            "identitySource": [JWT_IDENTITY_SOURCE],
            "jwtConfiguration": { "issuer": ISSUER, "audience": [AUDIENCE] }
        }),
        json!({
            "name": REQUEST_AUTHORIZER,
            "authorizerType": "REQUEST",
            "identitySource": [REQUEST_IDENTITY_SOURCE],
            "authorizerUri": AUTHORIZER_URI,
            "authorizerPayloadFormatVersion": PAYLOAD_FORMAT_VERSION,
            "enableSimpleResponses": true,
            "authorizerResultTtlInSeconds": 300
        }),
    ] {
        let name = as_str(&request, "name");
        let (status, created) = call(
            emulator,
            "POST",
            &format!("/v2/apis/{api_id}/authorizers"),
            Some(request),
        )
        .await;
        assert_eq!(
            status, 201,
            "expected 201 from CreateAuthorizer for {name:?}, got {status} {created}"
        );
        authorizers.insert(name, as_str(&created, "authorizerId"));
    }

    let (status, integration) = call(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/integrations"),
        Some(json!({
            "integrationType": "AWS_PROXY",
            "integrationUri": format!("arn:aws:lambda:{REGION}:000000000000:function:orders"),
            "payloadFormatVersion": PAYLOAD_FORMAT_VERSION
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "expected 201 from CreateIntegration, got {status} {integration}"
    );
    let target = format!("integrations/{}", as_str(&integration, "integrationId"));

    for route in [
        json!({
            "routeKey": "GET /orders",
            "target": target.clone(),
            "authorizationType": "JWT",
            "authorizerId": authorizers[JWT_AUTHORIZER],
            "authorizationScopes": [SCOPE]
        }),
        json!({
            "routeKey": "POST /orders",
            "target": target.clone(),
            "authorizationType": "CUSTOM",
            "authorizerId": authorizers[REQUEST_AUTHORIZER]
        }),
        json!({ "routeKey": "GET /public", "target": target.clone() }),
    ] {
        let key = as_str(&route, "routeKey");
        let (status, created) = call(
            emulator,
            "POST",
            &format!("/v2/apis/{api_id}/routes"),
            Some(route),
        )
        .await;
        assert_eq!(
            status, 201,
            "expected 201 from CreateRoute for {key:?}, got {status} {created}"
        );
    }

    Secured {
        api_id,
        authorizers,
    }
}

/// The exported JSON document of `api_id`, asserted to have been served.
async fn exported(emulator: &MultiServiceRouter, case: &str, api_id: &str, query: &str) -> Value {
    let (status, text) = export_text(emulator, api_id, OAS30, query).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from ExportApi, got {status} {text}"
    );
    serde_json::from_str(&text).unwrap_or_else(|error| {
        panic!("case {case:?}: the exported document must parse as JSON, got {error}: {text}")
    })
}

/// One row: the operation the document declares, and the requirement it has to state for it.
struct Row {
    case: &'static str,
    /// The JSON pointer of the operation within the document.
    operation: &'static str,
    /// The `security` the operation states, or `None` for a route no authorizer decides.
    security: Option<Value>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a route behind a JWT authorizer, with one authorization scope",
            operation: "/paths/~1orders/get",
            security: Some(json!([{ JWT_AUTHORIZER: [SCOPE] }])),
        },
        Row {
            case: "a route behind a REQUEST authorizer, configuring no scope",
            operation: "/paths/~1orders/post",
            security: Some(json!([{ REQUEST_AUTHORIZER: [] }])),
        },
        Row {
            case: "a route open to everyone, which no authorizer decides",
            operation: "/paths/~1public/get",
            security: None,
        },
    ]
}

/// RULE: every exported operation states the authorizer that decides it, and only the
/// operations an authorizer decides state one — with the route's own authorization scopes as
/// the requirement's value. The requirement is no extension, so it is stated whether or not
/// `IncludeExtensions` is on.
#[tokio::test]
async fn an_exported_operation_states_the_authorizer_that_decides_it() {
    let emulator = emulator();
    let secured = given_api(&emulator).await;

    for extensions in [true, false] {
        let query = format!("outputType=JSON&includeExtensions={extensions}");
        let document = exported(
            &emulator,
            "the api's own configuration",
            &secured.api_id,
            &query,
        )
        .await;
        for row in rows() {
            let case = format!("{} [includeExtensions={extensions}]", row.case);
            let operation = document.pointer(row.operation).unwrap_or_else(|| {
                panic!("case {case:?}: expected the document to declare {}", row.operation)
            });
            assert_eq!(
                operation.get("security"),
                row.security.as_ref(),
                "case {case:?}: expected the security {:?}, got {operation}",
                row.security
            );
        }
    }
}

/// RULE: the document declares each authorizer an exported route is behind ONCE, under the
/// authorizer's own `Name`: a `JWT` authorizer as an `oauth2` scheme whose flows are the
/// provider's, a `REQUEST` authorizer as an `apiKey` scheme naming the request parameter its
/// identity source names — and, with the extensions included, each one's own configuration
/// under `x-amazon-apigateway-authorizer`, which `IncludeExtensions=false` leaves out while the
/// scheme itself stays (a requirement naming a scheme the document does not declare describes
/// nothing).
#[tokio::test]
async fn the_document_declares_each_authorizer_the_routes_are_behind() {
    let emulator = emulator();
    let secured = given_api(&emulator).await;

    let with_extensions = exported(
        &emulator,
        "an export including the extensions",
        &secured.api_id,
        "outputType=JSON&includeExtensions=true",
    )
    .await;
    let schemes = with_extensions
        .pointer("/components/securitySchemes")
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        schemes,
        json!({
            JWT_AUTHORIZER: {
                "type": "oauth2",
                "flows": {},
                AUTHORIZER_EXTENSION: {
                    "type": "jwt",
                    "identitySource": JWT_IDENTITY_SOURCE,
                    "jwtConfiguration": { "issuer": ISSUER, "audience": [AUDIENCE] }
                }
            },
            REQUEST_AUTHORIZER: {
                "type": "apiKey",
                "name": REQUEST_IDENTITY_HEADER,
                "in": "header",
                AUTHORIZER_EXTENSION: {
                    "type": "request",
                    "identitySource": REQUEST_IDENTITY_SOURCE,
                    "authorizerUri": AUTHORIZER_URI,
                    "authorizerPayloadFormatVersion": PAYLOAD_FORMAT_VERSION,
                    "authorizerResultTtlInSeconds": 300,
                    "enableSimpleResponses": true
                }
            }
        }),
        "case \"an export including the extensions\": expected both authorizers declared, got \
         {schemes}"
    );

    let without = exported(
        &emulator,
        "an export with the extensions turned off",
        &secured.api_id,
        "outputType=JSON&includeExtensions=false",
    )
    .await;
    let schemes = without
        .pointer("/components/securitySchemes")
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        schemes,
        json!({
            JWT_AUTHORIZER: { "type": "oauth2", "flows": {} },
            REQUEST_AUTHORIZER: {
                "type": "apiKey",
                "name": REQUEST_IDENTITY_HEADER,
                "in": "header"
            }
        }),
        "case \"an export with the extensions turned off\": expected the schemes without the \
         authorizer extension, got {schemes}"
    );
}

/// RULE: re-importing an exported document rebuilds what it states — the api's CORS
/// configuration, both authorizers with the configuration each was created with, and each
/// route's own authorization wiring (its `AuthorizationType`, the `AuthorizerId` of the
/// authorizer its requirement named, and its `AuthorizationScopes`) — so the artifact an export
/// produces describes the api a reader of it builds.
#[tokio::test]
async fn re_importing_an_export_rebuilds_the_authorizers_and_the_route_wiring() {
    let emulator = emulator();
    let secured = given_api(&emulator).await;
    let (_status, document) = export_text(
        &emulator,
        &secured.api_id,
        OAS30,
        "outputType=JSON&includeExtensions=true",
    )
    .await;

    let (status, imported) = import(&emulator, "", &document).await;
    assert_eq!(
        status, 200,
        "expected 200 from ImportApi of the exported document, got {status} {imported}"
    );
    let rebuilt = as_str(&imported, "apiId");

    // The api's own CORS configuration, which travels in the document's own extension.
    let cors = json!({
        "allowHeaders": ["authorization"],
        "allowMethods": ["GET", "POST"],
        "allowOrigins": ["https://app.example.com"],
        "maxAge": 600
    });
    assert_eq!(
        imported.get("corsConfiguration"),
        Some(&cors),
        "expected the re-imported api to carry the CORS configuration the document states \
         ({cors}), got {imported}"
    );

    // The authorizers: one per scheme the document declared, with the configuration the
    // extension stated.
    let (status, listed) = call(
        &emulator,
        "GET",
        &format!("/v2/apis/{rebuilt}/authorizers"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "expected 200 from GetAuthorizers, got {status} {listed}"
    );
    let rebuilt_authorizers: BTreeMap<String, Value> = listed["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|authorizer| (as_str(&authorizer, "name"), authorizer))
        .collect();
    let jwt = rebuilt_authorizers
        .get(JWT_AUTHORIZER)
        .unwrap_or_else(|| panic!("expected the re-import to hold {JWT_AUTHORIZER:?}, got {listed}"));
    assert_eq!(
        (
            jwt.get("authorizerType").and_then(Value::as_str),
            jwt.get("identitySource").cloned(),
            jwt.get("jwtConfiguration").cloned(),
        ),
        (
            Some("JWT"),
            Some(json!([JWT_IDENTITY_SOURCE])),
            Some(json!({ "issuer": ISSUER, "audience": [AUDIENCE] })),
        ),
        "expected the rebuilt JWT authorizer to carry the configuration the document states, \
         got {jwt}"
    );
    let request = rebuilt_authorizers.get(REQUEST_AUTHORIZER).unwrap_or_else(|| {
        panic!("expected the re-import to hold {REQUEST_AUTHORIZER:?}, got {listed}")
    });
    assert_eq!(
        (
            request.get("authorizerType").and_then(Value::as_str),
            request.get("identitySource").cloned(),
            request.get("authorizerUri").and_then(Value::as_str),
            request
                .get("authorizerPayloadFormatVersion")
                .and_then(Value::as_str),
            request.get("enableSimpleResponses").and_then(Value::as_bool),
            request
                .get("authorizerResultTtlInSeconds")
                .and_then(Value::as_i64),
        ),
        (
            Some("REQUEST"),
            Some(json!([REQUEST_IDENTITY_SOURCE])),
            Some(AUTHORIZER_URI),
            Some(PAYLOAD_FORMAT_VERSION),
            Some(true),
            Some(300),
        ),
        "expected the rebuilt REQUEST authorizer to carry the configuration the document \
         states, got {request}"
    );

    // And each route's own wiring, named by the authorizer the document's requirement named.
    let (status, routes) = call(&emulator, "GET", &format!("/v2/apis/{rebuilt}/routes"), None).await;
    assert_eq!(status, 200, "expected 200 from GetRoutes, got {status} {routes}");
    let rebuilt_routes: BTreeMap<String, Value> = routes["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|route| (as_str(&route, "routeKey"), route))
        .collect();
    let expected: &[(&str, &str, Option<&str>, Value)] = &[
        (
            "GET /orders",
            "JWT",
            Some(JWT_AUTHORIZER),
            json!([SCOPE]),
        ),
        (
            "POST /orders",
            "CUSTOM",
            Some(REQUEST_AUTHORIZER),
            json!([]),
        ),
        ("GET /public", "NONE", None, json!([])),
    ];
    for (route_key, authorization_type, authorizer, scopes) in expected {
        let route = rebuilt_routes.get(*route_key).unwrap_or_else(|| {
            panic!("case {route_key:?}: expected the re-import to hold the route, got {routes}")
        });
        let bound = authorizer.map(|name| {
            as_str(
                rebuilt_authorizers
                    .get(name)
                    .unwrap_or_else(|| panic!("case {route_key:?}: {name:?} must exist")),
                "authorizerId",
            )
        });
        assert_eq!(
            (
                route.get("authorizationType").and_then(Value::as_str),
                route
                    .get("authorizerId")
                    .and_then(Value::as_str)
                    .map(ToString::to_string),
                route.get("authorizationScopes").cloned(),
            ),
            (
                Some(*authorization_type),
                bound,
                Some(scopes.clone()),
            ),
            "case {route_key:?}: expected the wiring the document states, got {route}"
        );
    }

    // The ids the ORIGINAL api minted are its own: a re-import is a new api, so nothing of it
    // is asserted to carry them.
    assert_ne!(
        rebuilt, secured.api_id,
        "expected the re-import to mint an api of its own, got the exported api's id"
    );
    assert_eq!(
        secured.authorizers.len(),
        2,
        "expected the exported api to hold both authorizers, got {:?}",
        secured.authorizers
    );
}

/// The most scopes of ONE security requirement an import reads, and the most authorizers an
/// api may hold — the two bounds the definition reader holds a document's security to, read
/// from the service's own constants so a row states the bound rather than a copy of it.
const MAX_SCOPES_READ: usize =
    service_com_amazonaws_apigatewayv2_apigatewayv2::state::MAX_IDENTITY_SOURCES_PER_AUTHORIZER;
const MAX_AUTHORIZERS: usize =
    service_com_amazonaws_apigatewayv2_apigatewayv2::state::MAX_AUTHORIZERS_PER_API;

/// One definition declaring `schemes` JWT authorizers and one `GET /orders` secured by the
/// first of them with `scopes` scopes.
fn definition_declaring(schemes: usize, scopes: usize) -> String {
    let listed: Vec<Value> = (0..scopes)
        .map(|at| Value::String(format!("orders/scope-{at}")))
        .collect();
    let declared: serde_json::Map<String, Value> = (0..schemes)
        .map(|at| {
            (
                format!("authorizer-{at}"),
                json!({
                    "type": "oauth2",
                    "flows": {},
                    AUTHORIZER_EXTENSION: {
                        "type": "jwt",
                        "identitySource": JWT_IDENTITY_SOURCE,
                        "jwtConfiguration": { "issuer": ISSUER, "audience": [AUDIENCE] }
                    }
                }),
            )
        })
        .collect();
    json!({
        "openapi": "3.0.1",
        "info": { "title": "bounded-security-api" },
        "components": { "securitySchemes": Value::Object(declared) },
        "paths": {
            "/orders": {
                "get": {
                    "security": [{ "authorizer-0": Value::Array(listed) }],
                    "x-amazon-apigateway-integration": {
                        "type": "http_proxy",
                        "httpMethod": "GET",
                        "uri": "https://orders.example.test/orders",
                        "payloadFormatVersion": "1.0"
                    }
                }
            }
        }
    })
    .to_string()
}

/// RULE: what a definition's security may grow is bounded by the api it describes — a document
/// declaring more authorizers than an api may hold is refused rather than imported with some of
/// them dropped (a route whose authorizer was dropped would come back OPEN), and the scopes one
/// requirement carries onto the route it secures are read up to the bound the reader states, so
/// one body cannot be multiplied into the api's stored state by the paths it declares.
///
/// The rows are the bound itself and one past it, for each of the two counts.
#[tokio::test]
async fn a_definitions_security_is_bounded_by_the_api_it_describes() {
    let emulator = emulator();

    // At the authorizer quota the definition is imported; past it the whole import is refused,
    // because an authorizer the import dropped is a route imported with nothing in front of it.
    let (status, imported) = import(&emulator, "", &definition_declaring(MAX_AUTHORIZERS, 1)).await;
    assert_eq!(
        status, 200,
        "case \"as many authorizers as an api may hold\": expected 200 from ImportApi, got \
         {status} {imported}"
    );
    let (status, refused) =
        import(&emulator, "", &definition_declaring(MAX_AUTHORIZERS + 1, 1)).await;
    assert_eq!(
        status, 429,
        "case \"one authorizer past the quota\": expected the limit refusal, got {status} \
         {refused}"
    );

    // And the scopes: a requirement listing more than the reader takes is imported with the
    // bound, rather than with everything a body can pack into one list.
    for (case, listed, expected) in [
        ("as many scopes as the reader takes", MAX_SCOPES_READ, MAX_SCOPES_READ),
        ("ten scopes past that bound", MAX_SCOPES_READ + 10, MAX_SCOPES_READ),
        ("one scope", 1, 1),
    ] {
        let (status, imported) = import(&emulator, "", &definition_declaring(1, listed)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from ImportApi, got {status} {imported}"
        );
        let api_id = as_str(&imported, "apiId");
        let (status, routes) =
            call(&emulator, "GET", &format!("/v2/apis/{api_id}/routes"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetRoutes, got {status} {routes}"
        );
        let scopes = routes["items"]
            .as_array()
            .and_then(|items| items.first())
            .and_then(|route| route.get("authorizationScopes"))
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or_default();
        assert_eq!(
            scopes, expected,
            "case {case:?}: expected the route to carry {expected} scopes, got {scopes} in \
             {routes}"
        );
    }
}
