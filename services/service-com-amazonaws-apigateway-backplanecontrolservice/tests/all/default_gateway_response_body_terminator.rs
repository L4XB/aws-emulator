// SPDX-License-Identifier: CC0-1.0

//! How a gateway-response body ENDS on the wire: what the `execute-api` data plane sends after
//! the rendered document.
//!
//! THE RULE UNDER TEST, one level above any one api:
//!
//! > The body of a refusal the endpoint rendered ITSELF from a gateway RESPONSE TYPE's own
//! > default template is that document terminated by exactly one LF, whichever type the refusal
//! > is answered through and whatever status the api answers that type under — while a body a
//! > `responseTemplates` entry the api declared rendered, and an integration's own answer, are
//! > sent exactly as written. The `Content-Length` the answer announces is the body's own byte
//! > count, terminator included, so a client that compares the bytes, hashes them or reads the
//! > length off the response sees what the endpoint sent.
//!
//! Why it matters: a refusal body is a requirement, and a client that compares it byte for
//! byte, appends to it, or trusts the length it announced cannot put back a byte the service
//! sent — and the stage's own access log reports that same byte count as
//! `$context.responseLength`.
//!
//! The rows span what the rule generalises over: HOW a refusal of the type a call carrying no
//! placeable credential or route earns is reached (an `AWS_IAM` method reached with no
//! credential at all, and a route the deployment holds no method for), the OTHER default
//! bodies a 403 of the same stage carries (a key-required method reached with no key, a stage
//! the api does not hold), the answer of a method that is SERVED, and — across three apis
//! standing the same routes up — what the api declares for that response type: nothing, a
//! `PutGatewayResponse` carrying a response template of its own, and one carrying a status code
//! ALONE, which leaves the type's own default body in force under a status the developer chose.
//!
//! The rows span what the rule generalises over: HOW a refusal of the type a call carrying no
//! placeable credential or route earns is reached (an `AWS_IAM` method reached with no
//! credential at all, and a route the deployment holds no method for), the OTHER default
//! bodies a 403 of the same stage carries (a key-required method reached with no key, a stage
//! the api does not hold), the answer of a method that is SERVED, and — across three apis
//! standing the same routes up — what the api declares for that response type: nothing, a
//! `PutGatewayResponse` carrying a response template of its own, and one carrying a status code
//! ALONE, which leaves the type's own default body in force under a status the developer chose.

use bytes::Bytes;
use serde_json::{json, Value};

use crate::execute_api_data_plane::{
    deploy, integration_response, json_template, method_response, mock_resource, put_integration,
    put_method,
};
use crate::rest_api_lifecycle::{create_api, resource_under, Gateway};
use crate::stage_edge_admission::{invoke_bytes, Answered};

/// The stage every api of this suite is deployed to.
const STAGE: &str = "term";

/// The gateway response type a request the endpoint could place no credential or no route for
/// is answered through.
const REFUSED_TYPE: &str = "MISSING_AUTHENTICATION_TOKEN";

/// The document that response type's own default template renders, which the endpoint serves
/// terminated by its one LF ([`TERMINATOR`]). Recorded behaviour of the `execute-api` data
/// plane, which no Smithy model covers (`smithy_query(query="shape",
/// shape="com.amazonaws.apigateway#GatewayResponseType")` carries the type's values only, and
/// nothing of any body).
const REFUSED_DOCUMENT: &str = "{\"message\":\"Missing Authentication Token\"}";

/// What the endpoint sends AFTER a body it rendered from a response type's own default
/// template: one LF, and nothing else.
const TERMINATOR: &str = "\n";

/// The document the endpoint answers the OTHER 403s of this suite with — a key-required method
/// reached with no key (`INVALID_API_KEY`) and a stage the api does not hold (`ACCESS_DENIED`)
/// — under the same compact rendering and the same terminator.
const FORBIDDEN_DOCUMENT: &str = "{\"message\":\"Forbidden\"}";

/// The body the served `MOCK` routes answer from their own response template.
const SERVED_DOCUMENT: &str = "{\"served\":\"open\"}";

/// The document a developer's own response template for the terminated type renders, which
/// reaches the caller as the template wrote it.
const CUSTOM_DOCUMENT: &str = "{\"refused\":\"no route\"}";

/// The status codes the two customizations answer the refused type under: a developer's own
/// choice either way, so the two are told apart by more than their bodies.
const TEMPLATED_STATUS: u16 = 404;
const STATUS_ONLY_STATUS: u16 = 451;

/// The status the refused type carries where the api declares none of its own, as the
/// Developer Guide's gateway response table lists it for this type.
const DEFAULT_STATUS: u16 = 403;

/// What an api of this suite declares for [`REFUSED_TYPE`].
#[derive(Debug, Clone, Copy)]
enum Declared {
    /// Nothing: the type keeps its own default body and status.
    Nothing,
    /// A `responseTemplates` entry of its own, under a status of its own.
    Template,
    /// A status code ALONE, which leaves the type's own default body in force.
    StatusOnly,
}

impl Declared {
    /// A spelling of this declaration for the api's name, which differs per api.
    fn name(self) -> &'static str {
        match self {
            Self::Nothing => "plain",
            Self::Template => "templated",
            Self::StatusOnly => "status-only",
        }
    }

    /// The `PutGatewayResponse` body this declaration stores, or `None` for the api that
    /// declares nothing.
    fn customization(self) -> Option<Value> {
        match self {
            Self::Nothing => None,
            Self::Template => Some(json!({
                "statusCode": TEMPLATED_STATUS.to_string(),
                "responseTemplates": { "application/json": CUSTOM_DOCUMENT },
            })),
            Self::StatusOnly => Some(json!({ "statusCode": STATUS_ONLY_STATUS.to_string() })),
        }
    }

    /// The status and body the refusals of that type earn under this declaration.
    fn refusal(self) -> (u16, String) {
        match self {
            Self::Nothing => (DEFAULT_STATUS, terminated(REFUSED_DOCUMENT)),
            // A developer's own template is rendered and NOTHING is appended to it.
            Self::Template => (TEMPLATED_STATUS, CUSTOM_DOCUMENT.to_string()),
            // A status alone leaves the type's own default body in force.
            Self::StatusOnly => (STATUS_ONLY_STATUS, terminated(REFUSED_DOCUMENT)),
        }
    }
}

/// `document` as the endpoint SENDS it where it rendered the body itself: the document and its
/// one terminator.
fn terminated(document: &str) -> String {
    format!("{document}{TERMINATOR}")
}

/// What a row expects.
enum Answer {
    /// The refusal of the response type the api customizes, whose status and body its own
    /// declaration decides ([`Declared::refusal`]).
    RefusedType,
    /// A refusal of a status and DEFAULT document of this row's own, which no declaration of
    /// that type changes: the endpoint renders it and terminates it.
    Refused(u16, &'static str),
    /// The answer of a method that is SERVED, which is the integration's own and reaches the
    /// caller exactly as it answered.
    Served(u16, &'static str),
}

/// One request this suite sends to a deployed stage.
struct Row {
    case: &'static str,
    verb: &'static str,
    /// The path within the stage.
    path: &'static str,
    answer: Answer,
}

const ROWS: &[Row] = &[
    Row {
        case: "the AWS_IAM method reached with no credential at all",
        verb: "GET",
        path: "signed",
        answer: Answer::RefusedType,
    },
    Row {
        case: "a route the deployment holds no method for",
        verb: "GET",
        path: "nowhere",
        answer: Answer::RefusedType,
    },
    Row {
        case: "a key-required method reached with no key",
        verb: "GET",
        path: "keyed",
        answer: Answer::Refused(403, FORBIDDEN_DOCUMENT),
    },
    Row {
        case: "the open method of the same deployment",
        verb: "GET",
        path: "open",
        answer: Answer::Served(200, SERVED_DOCUMENT),
    },
];

#[tokio::test]
async fn a_default_gateway_response_body_is_terminated_by_one_line_feed() {
    let gateway = Gateway::new();
    for declared in [Declared::Nothing, Declared::Template, Declared::StatusOnly] {
        let api = deployed_api(&gateway, declared).await;
        for row in ROWS {
            let case = format!("{} under a {} api", row.case, declared.name());
            let (status, expected) = match row.answer {
                Answer::RefusedType => declared.refusal(),
                Answer::Refused(status, document) => (status, terminated(document)),
                Answer::Served(status, body) => (status, body.to_string()),
            };
            let answered = invoke_bytes(
                &gateway,
                &api,
                row.verb,
                &format!("/{STAGE}/{}", row.path),
                &[],
                Bytes::new(),
            )
            .await;
            assert_framed(&case, &answered, status, &expected);
        }

        // A stage the api does not hold is refused with the api's records unread, so no
        // declaration of that response type reaches it: the same answer under all three.
        let answered = invoke_bytes(
            &gateway,
            &api,
            "GET",
            "/undeployed/open",
            &[],
            Bytes::new(),
        )
        .await;
        assert_framed(
            &format!("a stage the api does not hold, under a {} api", declared.name()),
            &answered,
            403,
            &terminated(FORBIDDEN_DOCUMENT),
        );
    }
}

/// Assert the status, the body byte for byte, and that the length the answer ANNOUNCES is that
/// body's own byte count — which a byte appended past the rendered document would overstate.
fn assert_framed(case: &str, answered: &Answered, status: u16, body: &str) {
    assert_eq!(
        answered.status, status,
        "case {case:?}: expected HTTP {status}, got {} with {:?}",
        answered.status,
        answered.text()
    );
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

/// An api carrying the three routes the rows address — the `AWS_IAM` method, the key-required
/// method and the open one — with `declared` stored for the refused response type BEFORE
/// the api is deployed, so the stage serves that declaration.
async fn deployed_api(gateway: &Gateway, declared: Declared) -> String {
    let (api, root) = create_api(
        gateway,
        &format!("gateway-response-framing-{}", declared.name()),
    )
    .await;
    // The served route: a `MOCK` integration, the one type that needs no backend.
    mock_resource(
        gateway,
        &api,
        &root,
        "open",
        "GET",
        "200",
        json_template(SERVED_DOCUMENT),
    )
    .await;
    guarded_route(
        gateway,
        &api,
        &root,
        "signed",
        json!({ "authorizationType": "AWS_IAM" }),
    )
    .await;
    guarded_route(
        gateway,
        &api,
        &root,
        "keyed",
        json!({ "authorizationType": "NONE", "apiKeyRequired": true }),
    )
    .await;
    if let Some(customization) = declared.customization() {
        let answer = gateway
            .call(
                "PUT",
                &format!("/restapis/{api}/gatewayresponses/{REFUSED_TYPE}"),
                Some(customization),
            )
            .await;
        assert_eq!(
            answer.status, 201,
            "case PutGatewayResponse({REFUSED_TYPE}, {}): expected 201, got {} with {:?}",
            declared.name(),
            answer.status,
            answer.body
        );
    }
    deploy(gateway, &api, STAGE).await;
    api
}

/// A `GET` under `root` whose method carries `request` — the authorization or the key
/// requirement the row's refusal comes from — behind a `MOCK` integration that would answer
/// [`SERVED_DOCUMENT`] if the gate let the call through, so a row that is refused is refused
/// by the gate rather than by a method that answers nothing.
async fn guarded_route(gateway: &Gateway, api: &str, root: &str, route: &str, request: Value) {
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
