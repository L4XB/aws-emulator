// SPDX-License-Identifier: CC0-1.0

//! What the `execute-api` edge SENDS for a refused request: the gateway response's status,
//! its headers and the exact bytes of its body.
//!
//! A gateway response is the unit of customization for everything the api itself answers
//! (`PutGatewayResponse` takes a `responseType`), so these cases assert the rules by which
//! one reaches the wire, each over a table of inputs:
//!
//! * the `responseParameters` a customization declares are written on the response the type
//!   is served with, over a table spanning both mapping-expression spellings, the type's own
//!   customization and the class default standing in for it, and a mapping that names no
//!   static value;
//! * every refusal whose exception class is known names it in `x-amzn-ErrorType`;
//! * the default body a gateway response carries is the bytes API Gateway sends, which for
//!   the two responses the REQUEST VALIDATOR produces carry a space after the member
//!   separator and end at the document, and for the bodies rendered from a response type's own
//!   default template carry no space and are terminated by one LF — and the `Content-Length`
//!   the answer announces is that body's own byte length;
//! * a developer's own response template is served as written, over the forms a template
//!   takes — including one whose own text ends with a line terminator, which is carried as
//!   written, so the serializer neither appends a terminator to a developer's template nor
//!   strips one the template states;
//! * a served gateway response carries the ending of its own rendering for every refusal class
//!   the stage renders a body for — including the `401` a `TOKEN` authorizer's own
//!   `identityValidationExpression` takes before anything is invoked — whatever the sentence
//!   takes from the REQUEST (the route and the verb of the class that names what was looked
//!   for), under both renderings.

use bytes::Bytes;
use serde_json::{json, Value};

use crate::authorizer_lifecycle::created_authorizer;
use crate::execute_api_data_plane::{
    deploy, integration_response, method_response, put_integration, put_method,
};
use crate::rest_api_lifecycle::{create_api, resource_under, string_member, Gateway};
use crate::stage_edge_admission::invoke_bytes;
use crate::stage_internal_error_class::{
    authorizer, not_a_function_uri, IDENTITY_HEADER, IDENTITY_VALUE,
};
use crate::stage_invoke_identity_policy::{
    allow, credential, given_policy, given_session, Entity, SESSION_KEY_ID,
};
use crate::stage_request_validation::{create_validator, order_schema, create_model};

/// The stage every case deploys to.
///
/// `pub(crate)` with [`gated_route`] for the sibling `served_refusal_body_framing` suite, which
/// serves a refusal from a customization it round-trips first and stands its gated route up
/// through this harness rather than a second copy of it.
pub(crate) const STAGE: &str = "wire";

/// The media type the methods here declare and the requests send.
const JSON: &str = "application/json";

/// The response type a call its authorizer produced no decision for is answered through, whose
/// own default body is the one the gateway sets NO error message for.
const AUTHORIZER_CONFIGURATION_ERROR: &str = "AUTHORIZER_CONFIGURATION_ERROR";

/// `PutGatewayResponse` for `response_type`, carrying `members`, asserting the modelled
/// 201.
async fn customize(gateway: &Gateway, api: &str, response_type: &str, members: Value) {
    let answer = gateway
        .call(
            "PUT",
            &format!("/restapis/{api}/gatewayresponses/{response_type}"),
            Some(members),
        )
        .await;
    assert_eq!(
        answer.status, 201,
        "case PutGatewayResponse({response_type}): expected 201, got {} with {:?}",
        answer.status, answer.body
    );
}

/// A `POST` method on a child of the root with a `MOCK` integration answering 200, so a
/// case can address a route that EXISTS as well as one that does not.
async fn mock_route(gateway: &Gateway, api: &str, root: &str, route: &str, method: Value) {
    let resource = resource_under(gateway, api, root, route).await;
    put_method(gateway, api, &resource, "POST", method).await;
    put_integration(
        gateway,
        api,
        &resource,
        "POST",
        json!({
            "type": "MOCK",
            "requestTemplates": { JSON: r#"{"statusCode": 200}"# },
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
        json!({ "responseTemplates": { JSON: r#"{"integration":"ran"}"# } }),
    )
    .await;
}

#[tokio::test]
async fn a_gateway_responses_response_parameters_are_written_on_the_response_it_serves() {
    struct Case {
        name: &'static str,
        /// The response type the customization is stored under.
        response_type: &'static str,
        /// Its `responseParameters`.
        parameters: Value,
        /// The headers the answer is expected to carry, by lowercased name.
        expected: &'static [(&'static str, &'static str)],
        /// The header names the answer must NOT carry.
        absent: &'static [&'static str],
    }

    // Rows differ along what the rule generalises over: which mapping-expression spelling
    // the key uses, whether the customization is of the refusal's own type or of the class
    // default standing in for it, how many headers it declares, and whether the value is
    // the documented static literal.
    let cases = [
        Case {
            name: "the refusal's own response type",
            response_type: "MISSING_AUTHENTICATION_TOKEN",
            parameters: json!({ "gatewayresponse.header.X-Gw": "'own-type'" }),
            expected: &[("x-gw", "own-type")],
            absent: &[],
        },
        Case {
            name: "the class default standing in for it",
            response_type: "DEFAULT_4XX",
            parameters: json!({ "gatewayresponse.header.X-Gw": "'default4xx'" }),
            expected: &[("x-gw", "default4xx")],
            absent: &[],
        },
        Case {
            name: "the multi-value spelling of the mapping expression",
            response_type: "DEFAULT_4XX",
            parameters: json!({ "gatewayresponse.headers.X-Gw": "'multi'" }),
            expected: &[("x-gw", "multi")],
            absent: &[],
        },
        Case {
            name: "several headers at once",
            response_type: "DEFAULT_4XX",
            parameters: json!({
                "gatewayresponse.header.Access-Control-Allow-Origin": "'*'",
                "gatewayresponse.header.X-Gw": "'several'",
            }),
            expected: &[("access-control-allow-origin", "*"), ("x-gw", "several")],
            absent: &[],
        },
        Case {
            // A mapping that reads a value off the REQUEST names nothing on a response the
            // api itself produced, so no header is written rather than one guessed at.
            name: "a mapping that is no static value",
            response_type: "DEFAULT_4XX",
            parameters: json!({ "gatewayresponse.header.X-Gw": "method.request.header.Origin" }),
            expected: &[],
            absent: &["x-gw"],
        },
        Case {
            // A customization of a type the refusal is not answered through, and of the
            // OTHER class default, reaches nothing.
            name: "a customization of another class",
            response_type: "DEFAULT_5XX",
            parameters: json!({ "gatewayresponse.header.X-Gw": "'default5xx'" }),
            expected: &[],
            absent: &["x-gw"],
        },
    ];

    for case in cases {
        let gateway = Gateway::new();
        let (api, root) = create_api(&gateway, "gateway-response-parameters").await;
        mock_route(
            &gateway,
            &api,
            &root,
            "orders",
            json!({ "authorizationType": "NONE" }),
        )
        .await;
        customize(
            &gateway,
            &api,
            case.response_type,
            json!({ "responseParameters": case.parameters }),
        )
        .await;
        deploy(&gateway, &api, STAGE).await;

        // A route the deployment holds no method for: the refusal API Gateway answers with
        // `MISSING_AUTHENTICATION_TOKEN`, which is a 4xx and so is also covered by
        // `DEFAULT_4XX`.
        let answered = invoke_bytes(
            &gateway,
            &api,
            "GET",
            &format!("/{STAGE}/nowhere"),
            &[],
            Bytes::new(),
        )
        .await;
        assert_eq!(
            answered.status, 403,
            "case {:?}: expected 403 for an unmatched route, got {} with {:?}",
            case.name,
            answered.status,
            answered.text()
        );
        // The exception class the endpoint reports for this refusal, which is what an SDK
        // classifies a 403 by.
        assert_eq!(
            answered.header("x-amzn-errortype"),
            Some("MissingAuthenticationTokenException"),
            "case {:?}: expected the error type header, got {:?}",
            case.name,
            answered.header("x-amzn-errortype")
        );
        for (name, value) in case.expected {
            assert_eq!(
                answered.header(name),
                Some(*value),
                "case {:?}: expected the header {name}: {value}, got {:?}",
                case.name,
                answered.header(name)
            );
        }
        for name in case.absent {
            assert_eq!(
                answered.header(name),
                None,
                "case {:?}: expected no {name} header, got {:?}",
                case.name,
                answered.header(name)
            );
        }
    }
}

/// A `GET` method gated by an authorizer of `kind` that names no function to invoke, with a
/// `MOCK` integration behind it: a call reaching it is left with no authorizer decision, which
/// is the one refusal class the gateway sets NO error message for. Shared with the sibling
/// `served_refusal_body_framing` suite; see [`STAGE`].
pub(crate) async fn gated_route(gateway: &Gateway, api: &str, root: &str, route: &str, kind: &str) {
    let authorizer = authorizer(
        gateway,
        api,
        &format!("{route}-authorizer"),
        kind,
        &not_a_function_uri(),
    )
    .await;
    gate_route_with(gateway, api, root, route, &authorizer).await;
}

/// The `identityValidationExpression` the validated gate below declares: one scheme, a space
/// and one or more unaccented alphanumerics, anchored at both ends — which the identity value
/// the other gated rows present ([`IDENTITY_VALUE`]) does not match.
const VALIDATION_EXPRESSION: &str = "^Bearer [A-Za-z0-9]+$";

/// The same gated `GET`, behind a `TOKEN` authorizer that also declares
/// [`VALIDATION_EXPRESSION`] as its `identityValidationExpression`: "it will invoke the
/// authorizer's Lambda function when there is a match. Otherwise, it will return a 401
/// Unauthorized response without calling the Lambda function"
/// (`smithy_query(query="doc", shape="Authorizer", member="identityValidationExpression")`).
///
/// The authorizer names no function to invoke, so WHICH of the two refusals a row earns is
/// what tells the expression's own filter apart from the invocation behind it: a token it
/// rejects is answered the `401`, and a token it admits reaches the invocation and earns the
/// class that produced no decision.
async fn validated_gated_route(gateway: &Gateway, api: &str, root: &str, route: &str) {
    let created = created_authorizer(
        gateway,
        api,
        &format!("CreateAuthorizer({route}-authorizer)"),
        json!({
            "name": format!("{route}-authorizer"),
            "type": "TOKEN",
            "identitySource": format!("method.request.header.{IDENTITY_HEADER}"),
            "identityValidationExpression": VALIDATION_EXPRESSION,
            "authorizerUri": not_a_function_uri(),
        }),
    )
    .await;
    let authorizer = string_member(
        &created,
        "id",
        &format!("CreateAuthorizer({route}-authorizer)"),
    );
    gate_route_with(gateway, api, root, route, &authorizer).await;
}

/// The METHOD half of a gated route: a `GET` on `route` whose `authorizationType` is `CUSTOM`
/// and whose `authorizerId` is `authorizer`, with a `MOCK` integration behind it — so what a
/// call to it is answered with is decided by the authorizer alone.
async fn gate_route_with(
    gateway: &Gateway,
    api: &str,
    root: &str,
    route: &str,
    authorizer: &str,
) {
    let resource = resource_under(gateway, api, root, route).await;
    put_method(
        gateway,
        api,
        &resource,
        "GET",
        json!({ "authorizationType": "CUSTOM", "authorizerId": authorizer }),
    )
    .await;
    put_integration(
        gateway,
        api,
        &resource,
        "GET",
        json!({
            "type": "MOCK",
            "requestTemplates": { JSON: r#"{"statusCode": 200}"# },
        }),
    )
    .await;
    method_response(gateway, api, &resource, "GET", "200", json!({})).await;
    integration_response(
        gateway,
        api,
        &resource,
        "GET",
        "200",
        json!({ "responseTemplates": { JSON: r#"{"integration":"ran"}"# } }),
    )
    .await;
}

/// Assert the FRAMING of an answered refusal: its body verbatim, and that the length it
/// announces is that body's own byte count — which an appended byte would overstate.
fn assert_framed(case: &str, answered: &crate::stage_edge_admission::Answered, body: &str) {
    assert_eq!(
        answered.body,
        body.as_bytes(),
        "case {case:?}: expected the body {body:?} byte for byte, got {:?}",
        answered.text()
    );
    assert_eq!(
        answered.header("content-length"),
        Some(body.len().to_string().as_str()),
        "case {case:?}: expected the announced length {}, got {:?}",
        body.len(),
        answered.header("content-length")
    );
}

#[tokio::test]
async fn the_default_gateway_response_body_is_the_bytes_api_gateway_sends() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "gateway-response-bodies").await;
    gated_route(&gateway, &api, &root, "token-gate", "TOKEN").await;
    gated_route(&gateway, &api, &root, "request-gate", "REQUEST").await;
    create_model(&gateway, &api, "Order", order_schema()).await;
    let validator = create_validator(&gateway, &api, "both", true, true).await;
    mock_route(
        &gateway,
        &api,
        &root,
        "orders",
        json!({
            "authorizationType": "NONE",
            "requestValidatorId": validator,
            "requestModels": { JSON: "Order" },
            "requestParameters": { "method.request.header.X-Required": true },
        }),
    )
    .await;
    deploy(&gateway, &api, STAGE).await;

    struct Case {
        name: &'static str,
        /// The verb the request is sent with: the validated method's own `POST`, and the `GET`
        /// the authorizer-gated rows address.
        verb: &'static str,
        path: &'static str,
        headers: &'static [(&'static str, &'static str)],
        payload: &'static str,
        status: u16,
        /// The body VERBATIM, separator included.
        body: &'static str,
    }

    // Rows differ along which gateway response answers the request: the two the request
    // VALIDATOR produces, whose default body carries a space after the member separator and
    // ends at the document, the refusals the EDGE itself writes, whose bodies carry no space
    // and are terminated by one LF, and the class the gateway sets NO error message for, whose
    // body is the JSON literal `null` the response type's own default template renders.
    let cases = [
        Case {
            name: "a TOKEN authorizer that produced no decision",
            verb: "GET",
            path: "token-gate",
            headers: &[(IDENTITY_HEADER, IDENTITY_VALUE)],
            payload: "",
            status: 500,
            body: "{\"message\":null}\n",
        },
        Case {
            name: "a REQUEST authorizer that produced no decision",
            verb: "GET",
            path: "request-gate",
            headers: &[(IDENTITY_HEADER, IDENTITY_VALUE)],
            payload: "",
            status: 500,
            body: "{\"message\":null}\n",
        },
        Case {
            name: "a request missing a required header",
            verb: "POST",
            path: "orders",
            headers: &[("content-type", JSON)],
            payload: r#"{"id":"a1","qty":2}"#,
            status: 400,
            body: r#"{"message": "Missing required request parameters: [X-Required]"}"#,
        },
        Case {
            // The required header is matched case-insensitively, as a header name compares:
            // sent lowercased, it is carried, so the refusal below is the BODY one.
            name: "a payload the model does not admit",
            verb: "POST",
            path: "orders",
            headers: &[("content-type", JSON), ("x-required", "yes")],
            payload: r#"{"id":"a1"}"#,
            status: 400,
            body: r#"{"message": "Invalid request body"}"#,
        },
        Case {
            name: "a route the deployment holds no method for",
            verb: "POST",
            path: "nowhere",
            headers: &[],
            payload: "",
            status: 403,
            body: "{\"message\":\"Missing Authentication Token\"}\n",
        },
        Case {
            name: "a stage the api does not hold",
            verb: "POST",
            path: "orders",
            headers: &[("content-type", JSON)],
            payload: "",
            status: 403,
            body: "{\"message\":\"Forbidden\"}\n",
        },
    ];

    for case in cases {
        // The last row addresses a stage that was never created; every other row addresses
        // the deployed one.
        let stage = if case.name == "a stage the api does not hold" {
            "undeployed"
        } else {
            STAGE
        };
        let answered = invoke_bytes(
            &gateway,
            &api,
            case.verb,
            &format!("/{stage}/{}", case.path),
            case.headers,
            Bytes::from(case.payload.to_owned()),
        )
        .await;
        assert_eq!(
            answered.status, case.status,
            "case {:?}: expected {}, got {} with {:?}",
            case.name,
            case.status,
            answered.status,
            answered.text()
        );
        assert_framed(case.name, &answered, case.body);
    }
}

#[tokio::test]
async fn a_customized_gateway_responses_template_is_served_as_written() {
    struct Case {
        name: &'static str,
        /// The `application/json` response template the developer stores for the response type
        /// the refusal is answered through.
        template: &'static str,
        /// The bytes the stage serves for it, verbatim.
        expected: &'static str,
    }

    // Rows differ along the FORM of the template: a compact object, a document whose own text
    // ends with a line terminator, and a body that is not JSON at all. Each is rendered as
    // WRITTEN, so the serializer appends nothing to it and strips nothing from it, and the
    // unset message of this class reaches the template as JSON `null` wherever it is named.
    let cases = [
        Case {
            name: "a compact object template",
            template: "{\"m\":$context.error.messageString,\
                        \"t\":\"$context.error.responseType\"}",
            expected: r#"{"m":null,"t":"AUTHORIZER_CONFIGURATION_ERROR"}"#,
        },
        Case {
            name: "a template whose own text ends with a line terminator",
            template: "{\"m\":$context.error.messageString}\n",
            expected: "{\"m\":null}\n",
        },
        Case {
            name: "a template that is not a JSON document at all",
            template: "refused: $context.error.responseType",
            expected: "refused: AUTHORIZER_CONFIGURATION_ERROR",
        },
    ];

    for case in cases {
        let gateway = Gateway::new();
        let (api, root) = create_api(&gateway, "gateway-response-templates").await;
        gated_route(&gateway, &api, &root, "token-gate", "TOKEN").await;
        customize(
            &gateway,
            &api,
            AUTHORIZER_CONFIGURATION_ERROR,
            json!({ "responseTemplates": { JSON: case.template } }),
        )
        .await;
        deploy(&gateway, &api, STAGE).await;

        let answered = invoke_bytes(
            &gateway,
            &api,
            "GET",
            &format!("/{STAGE}/token-gate"),
            &[(IDENTITY_HEADER, IDENTITY_VALUE)],
            Bytes::new(),
        )
        .await;
        assert_eq!(
            answered.status, 500,
            "case {:?}: expected 500, got {} with {:?}",
            case.name,
            answered.status,
            answered.text()
        );
        assert_framed(case.name, &answered, case.expected);
    }
}

/// The Region the invoke host names and the api is created in, which is the Region of the
/// method ARN a grant has to name ([`invoke_bytes`] addresses that host).
const REGION: &str = "us-east-1";

/// The `application/json` template the second api below customizes the not-found response
/// type with: one member of its own, carrying the refusal's message in the unquoted spelling
/// the response type's own default template uses — so the rendered document is this template
/// with the sentence substituted into it and nothing else.
const CUSTOM_TEMPLATE: &str = r#"{"refused":$context.error.messageString}"#;

/// One row of the framing table below: the request, and the whole answer the rule owes it.
struct Framing {
    name: &'static str,
    /// Whether the request goes to the api that CUSTOMIZED its not-found response type,
    /// whose body the same writer renders from that template rather than from the response
    /// type's own default.
    customized: bool,
    /// The path WITHIN the stage the request addresses, with no leading separator — which is
    /// also the route the not-found sentence names.
    route: &'static str,
    /// The verb it uses, which is the method the not-found sentence names.
    verb: &'static str,
    /// Whether it carries a SigV4 credential: a route the deployment holds a resource for is
    /// authorized before a method is resolved, so only a signed call is told what is missing.
    signed: bool,
    /// Headers it carries beside that credential.
    extra: &'static [(&'static str, &'static str)],
    /// The status the refusal is answered with.
    status: u16,
    /// The body VERBATIM — the whole document the rule owes, with the ending its rendering
    /// states and nothing else.
    body: String,
}

/// The sentence a route the deployment holds a resource for but serves no method of is
/// refused with: fixed text but for the ROUTE and the VERB, both taken from the request.
fn no_method_sentence(route: &str, verb: &str) -> String {
    format!("No method found matching route {route} for http method {verb}.")
}

/// That sentence as the response type's OWN default template renders it, terminated the way
/// the endpoint terminates a body it rendered itself.
fn no_method_body(route: &str, verb: &str) -> String {
    format!("{{\"message\":\"{}\"}}\n", no_method_sentence(route, verb))
}

/// The same sentence as [`CUSTOM_TEMPLATE`] renders it.
fn customized_body(route: &str, verb: &str) -> String {
    format!(r#"{{"refused":"{}"}}"#, no_method_sentence(route, verb))
}

/// One api carrying a methodless parent, an item under it with ONE verb, a methodless
/// resource deeper still and a `CUSTOM`-authorized method whose authorizer names a Lambda
/// invocation path nothing here serves — deployed to [`STAGE`], and with its not-found
/// response type customized when `customized` is set.
async fn framing_api(gateway: &Gateway, name: &str, customized: bool) -> String {
    let (api, root) = create_api(gateway, name).await;
    let parent = resource_under(gateway, &api, &root, "library").await;
    let item = resource_under(gateway, &api, &parent, "one").await;
    put_method(
        gateway,
        &api,
        &item,
        "GET",
        json!({ "authorizationType": "NONE" }),
    )
    .await;
    put_integration(
        gateway,
        &api,
        &item,
        "GET",
        json!({
            "type": "MOCK",
            "requestTemplates": { JSON: r#"{"statusCode": 200}"# },
        }),
    )
    .await;
    method_response(gateway, &api, &item, "GET", "200", json!({})).await;
    integration_response(
        gateway,
        &api,
        &item,
        "GET",
        "200",
        json!({ "responseTemplates": { JSON: r#"{"integration":"ran"}"# } }),
    )
    .await;
    // One more resource under the item, carrying no method of its own: the deepest route a
    // row addresses.
    resource_under(gateway, &api, &item, "pages").await;
    // A `CUSTOM`-authorized route whose authorizer names no function to invoke, stood up
    // through the one helper the sibling tables use for it, and the same gate behind an
    // authorizer that validates the incoming token first.
    gated_route(gateway, &api, &root, "gated", "TOKEN").await;
    validated_gated_route(gateway, &api, &root, "validated-gate").await;
    if customized {
        customize(
            gateway,
            &api,
            "RESOURCE_NOT_FOUND",
            json!({ "responseTemplates": { JSON: CUSTOM_TEMPLATE } }),
        )
        .await;
    }
    deploy(gateway, &api, STAGE).await;
    api
}

/// RULE: the body a gateway response is served with is the rendered document under the ending
/// its serialization states — a body the response type's own default template rendered is
/// terminated by exactly one LF, a developer's own template is served as written — and the
/// length it announces is that body's own, for every refusal class the stage renders a body
/// for, whatever parts of the sentence come from the request.
///
/// What these rows add to the two tables above is the class whose sentence HAS variable parts
/// — the route and the verb looked for, read off the request — under both renderings, which no
/// other case asserts byte for byte. They span: the refusal class and status (404 for a route
/// the stage holds a resource but no method for, 401 for a call no authorizer admitted,
/// 500 for a call its authorizer produced no decision for), WHY the 401 was taken (an identity
/// source the request did not carry, and an identity the authorizer's own
/// `identityValidationExpression` rejects — each way one token can fail one expression), the
/// SHAPE of the rendered message (a sentence built from the request, a fixed sentence, and the
/// JSON literal `null` of a class the gateway sets no message for), which RENDERING produced
/// the body (the response type's own default template and a developer's customization of it),
/// and — across the not-found rows — the route's depth and the verb asked of it.
#[tokio::test]
async fn every_served_gateway_response_body_carries_the_ending_of_its_rendering() {
    let gateway = Gateway::new();
    let plain = framing_api(&gateway, "gateway-response-framing", false).await;
    let customized = framing_api(&gateway, "gateway-response-framing-customized", true).await;

    // The principal a signed row speaks for, and a grant covering every method of the
    // account's apis — so a route the stage holds no method for is answered what was looked
    // for rather than an authorization refusal.
    given_session(&gateway);
    given_policy(
        &gateway,
        Entity::Role,
        Some(&allow(
            "execute-api:Invoke",
            &format!(
                "arn:aws:execute-api:{REGION}:{account}:*",
                account = ::engine::emulator_account_id(),
            ),
        )),
    );
    let scope = credential(SESSION_KEY_ID);

    let rows: Vec<Framing> = vec![
        Framing {
            name: "the methodless parent of a served item",
            customized: false,
            route: "library",
            verb: "GET",
            signed: true,
            extra: &[],
            status: 404,
            body: no_method_body("library", "GET"),
        },
        Framing {
            name: "a verb the served resource does not define",
            customized: false,
            route: "library/one",
            verb: "DELETE",
            signed: true,
            extra: &[],
            status: 404,
            body: no_method_body("library/one", "DELETE"),
        },
        Framing {
            name: "a methodless resource deeper under it",
            customized: false,
            route: "library/one/pages",
            verb: "POST",
            signed: true,
            extra: &[],
            status: 404,
            body: no_method_body("library/one/pages", "POST"),
        },
        Framing {
            name: "a call whose identity source is absent",
            customized: false,
            route: "gated",
            verb: "GET",
            signed: false,
            extra: &[],
            status: 401,
            body: "{\"message\":\"Unauthorized\"}\n".to_string(),
        },
        Framing {
            // The authorizer's own FIRST filter: a token its `identityValidationExpression`
            // does not match is refused `401` with its function never asked — which is what
            // tells this row from the admitted one below, since the authorizer names no
            // function to invoke and a call that DID reach it earns the `500` instead.
            name: "a token the authorizer's validation expression rejects by its scheme",
            customized: false,
            route: "validated-gate",
            verb: "GET",
            signed: false,
            extra: &[(IDENTITY_HEADER, "Basic abc123")],
            status: 401,
            body: "{\"message\":\"Unauthorized\"}\n".to_string(),
        },
        Framing {
            name: "a token the expression rejects by the case of its scheme",
            customized: false,
            route: "validated-gate",
            verb: "GET",
            signed: false,
            extra: &[(IDENTITY_HEADER, "bearer abc123")],
            status: 401,
            body: "{\"message\":\"Unauthorized\"}\n".to_string(),
        },
        Framing {
            name: "a token carrying a character the expression's class excludes",
            customized: false,
            route: "validated-gate",
            verb: "GET",
            signed: false,
            extra: &[(IDENTITY_HEADER, "Bearer abc 123")],
            status: 401,
            body: "{\"message\":\"Unauthorized\"}\n".to_string(),
        },
        Framing {
            // A token the SAME expression admits: it reaches the invocation, which this
            // authorizer has no function for, so the body is that class's own.
            name: "a token the expression admits, which reaches the authorizer",
            customized: false,
            route: "validated-gate",
            verb: "GET",
            signed: false,
            extra: &[(IDENTITY_HEADER, "Bearer abc123")],
            status: 500,
            body: "{\"message\":null}\n".to_string(),
        },
        Framing {
            // The same writer, rendering the developer's template instead of the response
            // type's own: the body is that template with the sentence substituted, and
            // nothing after it either.
            name: "the customized not-found response type",
            customized: true,
            route: "library",
            verb: "GET",
            signed: true,
            extra: &[],
            status: 404,
            body: customized_body("library", "GET"),
        },
        Framing {
            name: "the customized not-found response type, deeper and another verb",
            customized: true,
            route: "library/one/pages",
            verb: "POST",
            signed: true,
            extra: &[],
            status: 404,
            body: customized_body("library/one/pages", "POST"),
        },
        Framing {
            // A class that api customized nothing for keeps the default rendering, under the
            // same rule: the customization of one response type reaches no other.
            name: "a class the customized api left alone",
            customized: true,
            route: "gated",
            verb: "GET",
            signed: false,
            extra: &[(IDENTITY_HEADER, IDENTITY_VALUE)],
            status: 500,
            body: "{\"message\":null}\n".to_string(),
        },
    ];

    for row in &rows {
        let api = if row.customized { &customized } else { &plain };
        let mut headers: Vec<(&str, &str)> = row.extra.to_vec();
        if row.signed {
            headers.push(("authorization", scope.as_str()));
        }
        let answered = invoke_bytes(
            &gateway,
            api,
            row.verb,
            &format!("/{STAGE}/{}", row.route),
            &headers,
            Bytes::new(),
        )
        .await;
        assert_eq!(
            answered.status, row.status,
            "case {:?}: expected {}, got {} with {:?}",
            row.name,
            row.status,
            answered.status,
            answered.text()
        );
        assert_framed(row.name, &answered, &row.body);
    }
}
