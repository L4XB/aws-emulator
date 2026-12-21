// SPDX-License-Identifier: CC0-1.0

//! Where the body of an AUTHORIZATION refusal ENDS, for the `403` a deployed REST stage answers
//! a call its `CUSTOM` authorizer's own policy did not admit.
//!
//! RULE under test, one level above any one decision:
//!
//! > The body a deployed `execute-api` stage serves for a refusal answered through the
//! > `ACCESS_DENIED` gateway response — the IAM-shaped envelope whose member is `Message` — is
//! > exactly the document that rendering produced: the endpoint appends no byte of its own to
//! > it, and in particular no line terminator, whichever outcome the evaluation of the
//! > authorizer's returned policy reached and however that policy was written. The
//! > `content-length` the answer announces is that document's own byte count, and the api's OWN
//! > customization of that response type is served as the template wrote it — a template that
//! > states no terminator keeps none and one that states a terminator keeps exactly that one,
//! > because the serializer neither appends one nor strips one.
//!
//! Why it matters: a client that compares a refusal body byte for byte, hashes it, or trusts the
//! length the answer announced cannot take back a byte the service never sent — and this is the
//! refusal class a caller keeps retrying against, so the extra byte is read as a different
//! document on every denied call.
//!
//! The sibling suites span the OTHER renderings and classes: `served_refusal_body_terminator_by_class`
//! and `served_refusal_on_a_socket` the classes carried under the `message` member and the
//! resource-policy denial, `gateway_response_body_ends_at_the_document` what about the request
//! earned one refusal. The rows here add the class none of them frames byte for byte beside its
//! announced length — the sentence an evaluation of an AUTHORIZER's policy worded, under the
//! `Message` member — and span what the rule generalises over: the shape of the denying statement
//! (the invoked method's own ARN, the api's own wildcard, a `Deny` beside an `Allow` of the same
//! method, a `Deny` of every resource), the OTHER outcome of the same evaluation (a document that
//! allows another method only, whose sentence closes with the clause naming the action nothing
//! granted), the admitted call of the same method, and both forms of a developer's own template
//! for that response type.
//!
//! Recorded behaviour of the `execute-api` data plane, which no Smithy model covers: the gateway
//! response SURFACE is modelled (`smithy_query(query="operation",
//! operation="PutGatewayResponse")` takes a `responseType` of
//! `com.amazonaws.apigateway#GatewayResponseType`, whose values include `ACCESS_DENIED`, and a
//! `statusCode`) but none of the bodies is.
//!
//! Only a suite spanning two services can pin it: the authorizer's function is AWS Lambda's, and
//! the api, its authorizer record, the method and the refusal are API Gateway's. The harness is
//! the sibling permission suite's ([`crate::test_invoke_method_lambda_permission`]), reused
//! rather than stood up a second way.

use std::collections::HashMap;

use base64::Engine as _;
use bytes::Bytes;
use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::test_invoke_method_lambda_permission::{
    accepted, emulator, lambda, member, package, wait_until_active, REGION,
};

/// The api's name, the stage it is deployed to and the path the gated method sits on.
const API_NAME: &str = "authorization-refusal-framing";
const STAGE: &str = "framed";
const PATH_PART: &str = "secure";

/// The authorizer's function, the role its create names and the handler its package declares.
const FUNCTION: &str = "authorization-refusal-framing";
const ROLE: &str = "arn:aws:iam::000000000000:role/lambda-exec";
const HANDLER: &str = "lambda_function.lambda_handler";

/// The header the authorizer declares as its identity source, whose value every row presents as
/// its token. A header of the request rather than `Authorization`, so what decides the call is
/// the authorizer's policy alone.
const IDENTITY_HEADER: &str = "x-auth-token";

/// The gateway response type an authorization refusal is answered through, and the status that
/// type documents.
const ACCESS_DENIED_TYPE: &str = "ACCESS_DENIED";
const REFUSED_STATUS: u16 = 403;

/// The media type a gateway-response customization declares its template under.
const JSON: &str = "application/json";

/// The document the `MOCK` integration behind the method answers an admitted call with, so a
/// served call carries the api's own records and nothing else.
const ADMITTED_DOCUMENT: &str = r#"{"pong":true}"#;

/// The body a call an explicit `Deny` of the returned document matched is refused with, written
/// out in full rather than taken from the implementation's constants: the member `Message`, the
/// gateway's whole sentence for that outcome, and the closing brace the document ENDS at.
const EXPLICIT_DENY_DOCUMENT: &str = "{\"Message\":\"User is not authorized to access this \
                                      resource with an explicit deny in an identity-based \
                                      policy\"}";

/// The body a call NO statement of the returned document allows is refused with: the same opening
/// sentence closed by the clause naming the action nothing granted, framed the same way.
const NO_MATCHING_ALLOW_DOCUMENT: &str = "{\"Message\":\"User is not authorized to access this \
                                          resource because no identity-based policy allows the \
                                          execute-api:Invoke action\"}";

/// The authorizer's function: it chooses the policy it returns from the token it was handed, so
/// one function covers every shape the rows span. The resources it names are built from the
/// event's own `methodArn`, the ARN of the method the request addressed.
const AUTHORIZER_SOURCE: &str = r#"
def lambda_handler(event, context):
    token = event.get("authorizationToken") or ""
    arn = event["methodArn"]
    other = arn.rsplit("/", 1)[0] + "/elsewhere"
    api_wildcard = arn.rsplit("/", 2)[0] + "/*/*"
    invoke = "execute-api:Invoke"
    statements = {
        "allow-the-method": [{"Action": invoke, "Effect": "Allow", "Resource": arn}],
        "allow-another-method": [{"Action": invoke, "Effect": "Allow", "Resource": other}],
        "deny-the-method": [{"Action": invoke, "Effect": "Deny", "Resource": arn}],
        "deny-the-api": [{"Action": invoke, "Effect": "Deny", "Resource": api_wildcard}],
        "deny-every-resource": [{"Action": invoke, "Effect": "Deny", "Resource": "*"}],
        "deny-over-allow": [
            {"Action": invoke, "Effect": "Allow", "Resource": arn},
            {"Action": invoke, "Effect": "Deny", "Resource": arn},
        ],
    }[token]
    return {
        "principalId": "principal-" + token,
        "policyDocument": {"Version": "2012-10-17", "Statement": statements},
    }
"#;

/// One row: the token the request presents, and the whole answer the rule owes it.
struct Row {
    case: &'static str,
    token: &'static str,
    status: u16,
    /// The body VERBATIM — every byte of it, so a byte appended past the document fails the row.
    document: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "an explicit deny of the invoked method's own ARN",
        token: "deny-the-method",
        status: REFUSED_STATUS,
        document: EXPLICIT_DENY_DOCUMENT,
    },
    Row {
        case: "an explicit deny reaching the method through the api's own wildcard",
        token: "deny-the-api",
        status: REFUSED_STATUS,
        document: EXPLICIT_DENY_DOCUMENT,
    },
    Row {
        case: "an explicit deny over every resource",
        token: "deny-every-resource",
        status: REFUSED_STATUS,
        document: EXPLICIT_DENY_DOCUMENT,
    },
    Row {
        case: "an explicit deny beside an allow of the same method",
        token: "deny-over-allow",
        status: REFUSED_STATUS,
        document: EXPLICIT_DENY_DOCUMENT,
    },
    Row {
        case: "a document allowing another method only, which matched no deny",
        token: "allow-another-method",
        status: REFUSED_STATUS,
        document: NO_MATCHING_ALLOW_DOCUMENT,
    },
    Row {
        case: "an allow of the invoked method, which the integration serves",
        token: "allow-the-method",
        status: 200,
        document: ADMITTED_DOCUMENT,
    },
];

/// One answered request: its status, the headers asserted on and its body verbatim.
struct Answered {
    status: u16,
    headers: HashMap<String, String>,
    body: Bytes,
}

impl Answered {
    /// The body as text.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    /// One response header, lowercased as HTTP names compare.
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(String::as_str)
    }
}

/// One request to the api's own invoke endpoint, carrying the identity source the authorizer
/// declares and no credential, as a client of a custom-authorized method sends none.
async fn invoke_presenting(router: &MultiServiceRouter, api: &str, token: &str) -> Answered {
    let host = format!("{api}.execute-api.{REGION}.amazonaws.com");
    let path = format!("/{STAGE}/{PATH_PART}");
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .header(IDENTITY_HEADER, token)
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    let headers = parts
        .headers
        .iter()
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|value| (name.as_str().to_ascii_lowercase(), value.to_owned()))
        })
        .collect();
    Answered {
        status: parts.status.as_u16(),
        headers,
        body,
    }
}

/// Assert the status, the body byte for byte, that nothing follows the document, and that the
/// length the answer ANNOUNCES is that document's own byte count — which a byte appended past the
/// rendering would overstate.
fn assert_framed(case: &str, answered: &Answered, status: u16, document: &str) {
    assert_eq!(
        answered.status,
        status,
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

/// RULE: every outcome of the evaluation of an authorizer's returned policy is answered with the
/// rendered document and no byte more, and the answer announces exactly those bytes.
#[tokio::test]
async fn an_authorization_refusal_ends_at_its_document_and_announces_its_length() {
    let router = emulator();
    let api = deployed(&router).await;

    for row in ROWS {
        let answered = invoke_presenting(&router, &api, row.token).await;
        assert_framed(row.case, &answered, row.status, row.document);
        // The document and no more: a line feed, a space or a carriage return would be
        // whitespace this endpoint never sends.
        let served = answered.text();
        assert_eq!(
            &served[served.trim_end().len()..],
            "",
            "case {:?}: expected the document and nothing after it, got {served:?}",
            row.case
        );
    }

    // The same refusal under the api's OWN customization of that response type, which is served
    // as the template wrote it: the serializer appends no terminator to a template that states
    // none, and strips none from a template that states one.
    //
    // (the case, the template the api declares for `ACCESS_DENIED`, the bytes the client is owed)
    let customizations: &[(&str, &str, &str)] = &[
        (
            "a customization stating no terminator of its own",
            "{\"refused\":$context.error.messageString,\"type\":\"$context.error.responseType\"}",
            "{\"refused\":\"User is not authorized to access this resource with an explicit deny \
             in an identity-based policy\",\"type\":\"ACCESS_DENIED\"}",
        ),
        (
            "a customization whose own text ends in a line terminator",
            "{\"refused\":$context.error.messageString}\n",
            "{\"refused\":\"User is not authorized to access this resource with an explicit deny \
             in an identity-based policy\"}\n",
        ),
    ];
    for (case, template, expected) in customizations {
        accepted(
            &router,
            "PutGatewayResponse",
            "PUT",
            &format!("/restapis/{api}/gatewayresponses/{ACCESS_DENIED_TYPE}"),
            Some(json!({ "responseTemplates": { JSON: template } })),
            201,
        )
        .await;
        // What a stage serves is read out of the DEPLOYMENT, so the customization reaches the
        // caller only once the api as it now stands is released again.
        released(&router, &api).await;

        let answered = invoke_presenting(&router, &api, "deny-the-method").await;
        assert_framed(case, &answered, REFUSED_STATUS, expected);
    }
}

/// Stand the function and the api up and release it to [`STAGE`]: one `CUSTOM` method behind a
/// `TOKEN` authorizer that holds no result, so every row is decided by its own invocation of the
/// function. Answers the api id.
async fn deployed(router: &MultiServiceRouter) -> String {
    let (status, function) = lambda(
        router,
        "POST",
        "/2015-03-31/functions",
        Some(json!({
            "FunctionName": FUNCTION,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(AUTHORIZER_SOURCE)),
            },
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup CreateFunction: expected HTTP 201, got {status} with {function}"
    );
    let function_arn = member("CreateFunction", &function, "FunctionArn");

    let created = accepted(
        router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": API_NAME })),
        201,
    )
    .await;
    let api = member("CreateRestApi", &created, "id");
    let root = member("CreateRestApi", &created, "rootResourceId");

    let authorizer = accepted(
        router,
        "CreateAuthorizer",
        "POST",
        &format!("/restapis/{api}/authorizers"),
        Some(json!({
            "name": "framing-authorizer",
            "type": "TOKEN",
            "authorizerUri": format!(
                "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/\
                 {function_arn}/invocations"
            ),
            "identitySource": format!("method.request.header.{IDENTITY_HEADER}"),
            // Nothing is HELD, so each row's own invocation decides it.
            "authorizerResultTtlInSeconds": 0,
        })),
        201,
    )
    .await;
    let authorizer = member("CreateAuthorizer", &authorizer, "id");
    // "Grants a principal permission to use a function", scoped to the authorizer whose function
    // is invoked — without it the gateway obtains no decision at all.
    let (status, granted) = lambda(
        router,
        "POST",
        &format!("/2015-03-31/functions/{FUNCTION}/policy"),
        Some(json!({
            "StatementId": "apigateway-invoke-authorizer",
            "Action": "lambda:InvokeFunction",
            "Principal": "apigateway.amazonaws.com",
            "SourceArn": format!(
                "arn:aws:execute-api:{REGION}:{account}:{api}/authorizers/{authorizer}",
                account = engine::emulator_account_id(),
            ),
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup AddPermission: expected HTTP 201, got {status} with {granted}"
    );

    let resource = accepted(
        router,
        "CreateResource",
        "POST",
        &format!("/restapis/{api}/resources/{root}"),
        Some(json!({ "pathPart": PATH_PART })),
        201,
    )
    .await;
    let resource = member("CreateResource", &resource, "id");
    accepted(
        router,
        "PutMethod",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET"),
        Some(json!({ "authorizationType": "CUSTOM", "authorizerId": authorizer })),
        201,
    )
    .await;
    // A `MOCK` integration, so an ADMITTED call is served from the api's own records and the
    // decision is the only thing the rows vary.
    accepted(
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
    accepted(
        router,
        "PutMethodResponse",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET/responses/200"),
        Some(json!({})),
        201,
    )
    .await;
    accepted(
        router,
        "PutIntegrationResponse",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET/integration/responses/200"),
        Some(json!({ "responseTemplates": { JSON: ADMITTED_DOCUMENT } })),
        201,
    )
    .await;

    released(router, &api).await;
    wait_until_active(router, FUNCTION).await;
    api
}

/// Release the api as it NOW stands to [`STAGE`]: `CreateDeployment` captures the snapshot the
/// stage serves, so every change above reaches a caller only through one of these.
async fn released(router: &MultiServiceRouter, api: &str) {
    accepted(
        router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;
}
