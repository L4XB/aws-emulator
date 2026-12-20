// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the exception CLASS a deployed stage names on every answer it
//! renders for a server-side fault of a call it could not pass on — across API Gateway and
//! AWS Lambda on one engine.
//!
//! THE RULE UNDER TEST, over a SET of such calls rather than one recorded request: every
//! answer the `execute-api` endpoint renders itself for a failure it classifies NAMES that
//! class in the `x-amzn-errortype` header a client classifies an answer by, whatever status
//! the answer carries and whether it is served through one of the api's gateway responses or
//! from the plane's own records. Which class it is follows what failed: a call its AUTHORIZER
//! produced no decision for is an `AuthorizerConfigurationException`, while the method's own
//! integration — one the stage cannot perform, and a backend answer it cannot read as a
//! response, which no gateway response type covers and which the plane answers `502` itself —
//! is an `InternalServerErrorException`. The BODY stays each class's own: the refusals the
//! service serializes itself carry the fixed `{"message": "Internal server error"}` envelope
//! with the space after the member separator, and the ones a gateway response's own default
//! template renders are compact.
//!
//! Why it matters: a client keys its retry and alarm handling off the class, and a 5xx left
//! without the header is an untyped failure it can read only as prose — the one answer the
//! plane renders outside the gateway-response catalog must not be the one that loses it.
//!
//! The rows span what the rule generalises over: WHICH part of the api failed (the authorizer
//! the method names, the backend behind the integration it names), HOW it failed (an
//! `authorizerUri` that names no Lambda invocation path, a `uri` naming a function Lambda
//! holds no record of, a function whose policy grants this authorizer no invocation, a
//! function answer that is no proxy response, and one whose envelope carries no status), WHICH
//! authorizer type gates the call (`TOKEN` and `REQUEST`), and therefore which STATUS the
//! answer carries (`500` for a decision the stage could not obtain, `502` for a backend answer
//! it cannot read). The sibling suite [`crate::stage_internal_error_class`] pins the same rule
//! over the ways an INTEGRATION cannot be performed at all, which need no function to run, so
//! those rows are not repeated here.
//!
//! The controls pin that the class is each answer's own: a call the same stage SERVES carries
//! the function's own body and no class at all, and a `4xx` of the same api carries its own
//! class and the COMPACT body its gateway response's own default template renders.
//!
//! Only a cross-service suite can pin this: the authorizer's function, the proxy
//! integration's function and the grants on them are AWS Lambda's, while the api, the
//! authorizer, the integration and the stage are API Gateway's. The harness is the sibling
//! permission suite's ([`crate::test_invoke_method_lambda_permission`]), reused rather than
//! written again.

use base64::Engine as _;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::test_invoke_method_lambda_permission::{
    accepted, emulator, lambda, member, package, wait_until_active, REGION,
};

/// The stage the api below is deployed to.
const STAGE: &str = "live";

/// The function every integration and every authorizer with a real function names, and the
/// role and handler a created function declares. No IAM store is mounted here, so the role is
/// a value the create carries rather than a record this suite relies on.
const FUNCTION: &str = "server-fault-backend";
const ROLE: &str = "arn:aws:iam::000000000000:role/lambda-exec";
const HANDLER: &str = "lambda_function.lambda_handler";

/// The header every authorizer below declares as its identity source, and the value the gated
/// rows present for it: a request carrying none is refused before the authorizer is reached,
/// which is a different refusal and not what these rows are about.
const IDENTITY_HEADER: &str = "Auth";
const IDENTITY_VALUE: &str = "a-token";

/// The header API Gateway names the exception class of a refused request in, lowercased as
/// HTTP field names compare.
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// The class the endpoint reports a call its AUTHORIZER produced no decision for.
const AUTHORIZER_CONFIGURATION_EXCEPTION: &str = "AuthorizerConfigurationException";

/// The class the endpoint reports every other SERVER-side fault of a call it could not pass
/// on: the method's own integration, and the backend behind it.
const INTERNAL_SERVER_ERROR_EXCEPTION: &str = "InternalServerErrorException";

/// The class a request the deployment holds no method for earns, which the control row reads.
const MISSING_TOKEN_EXCEPTION: &str = "MissingAuthenticationTokenException";

/// The envelope every answer the SERVICE serializes itself carries, byte for byte: API
/// Gateway's one fixed server-fault sentence, with a SPACE after the member separator.
const SERVER_FAULT_ENVELOPE: &str = r#"{"message": "Internal server error"}"#;

/// The body a call no authorizer decided carries instead: the gateway response's own default
/// template rendered for a class the gateway sets no error message for, so the `message`
/// member is the JSON literal `null` — pinned whole by
/// [`crate::stage_authorizer_failure_body`]; here it is what the class rows read, so the
/// header rule is asserted over an answer whose body is NOT the fixed envelope.
const NO_AUTHORIZER_DECISION: &str = "{\"message\":null}\n";

/// The body the `4xx` control carries: the same member, rendered by that gateway response's
/// own default template, which is COMPACT — so the two serializations are told apart here
/// rather than assumed — and terminated by its one LF.
const MISSING_TOKEN_BODY: &str = "{\"message\":\"Missing Authentication Token\"}\n";

/// The body the function returns for a call it serves, which is what an admitted,
/// well-answered call is served and therefore what no refusal may carry.
const SERVED_BODY: &str = r#"{"served": true}"#;

/// The ONE handler every function-backed row runs: it allows any call an authorizer event
/// asks about, and chooses what to return for a proxy event from the path the stage answered
/// at — so each row differs in the ANSWER the gateway has to read rather than in which
/// function produced it.
const HANDLER_SOURCE: &str = r#"
import json


def lambda_handler(event, context):
    if event.get("type") in ("REQUEST", "TOKEN"):
        return {
            "principalId": "caller",
            "policyDocument": {
                "Version": "2012-10-17",
                "Statement": [
                    {
                        "Action": "execute-api:Invoke",
                        "Effect": "Allow",
                        "Resource": event["methodArn"],
                    }
                ],
            },
        }
    path = event.get("path") or ""
    if path.endswith("/unreadable"):
        return {"nothing": "that is a proxy response"}
    if path.endswith("/no-status"):
        return {"headers": {}, "body": "an envelope with no statusCode"}
    return {
        "statusCode": 200,
        "headers": {"Content-Type": "application/json"},
        "body": json.dumps({"served": True}),
    }
"#;

/// One answered invoke: its status, its body verbatim and the exception class it named.
struct Answer {
    status: u16,
    body: String,
    class: Option<String>,
}

/// One request to the api's own invoke endpoint — the host
/// `{rest-api-id}.execute-api.{region}.amazonaws.com` — carrying `headers` and NO credential,
/// as a client of a public or custom-authorized method sends none.
async fn invoke(
    router: &MultiServiceRouter,
    api: &str,
    path: &str,
    headers: &[(&str, &str)],
) -> Answer {
    let host = format!("{api}.execute-api.{REGION}.amazonaws.com");
    let mut builder = http::Request::builder()
        .method("GET")
        .uri(format!("https://{host}/{STAGE}{path}"))
        .header("host", &host);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let response = router
        .dispatch(builder.body(Bytes::new()).expect("a well-formed request"))
        .await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        body: String::from_utf8_lossy(&body).to_string(),
        class: parts
            .headers
            .get(ERROR_TYPE_HEADER)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string),
    }
}

/// The `authorizerUri` naming `function_arn`'s invocation path, the form
/// `Authorizer$authorizerUri` documents for a `TOKEN` or `REQUEST` authorizer.
fn invocation_uri(function_arn: &str) -> String {
    format!(
        "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/{function_arn}/invocations"
    )
}

/// The ARN of a function this emulator holds no record of, which is what an authorizer naming
/// it cannot have invoked.
fn absent_function_arn() -> String {
    format!(
        "arn:aws:lambda:{REGION}:{account}:function:no-such-function",
        account = engine::emulator_account_id(),
    )
}

/// A `uri` of an `AWS` integration ARN naming an action other than the Lambda
/// function-invoking one, so it names no function to invoke at all: `Integration$uri` gives
/// the AWS form as `arn:aws:apigateway:{region}:{subdomain.service|service}:path|action/{path}`
/// and this one names the S3 subdomain's path form.
fn not_a_function_uri() -> String {
    format!("arn:aws:apigateway:{REGION}:s3:path/bucket/key")
}

/// Create the one function above and answer the ARN Lambda holds it under.
async fn created_function(router: &MultiServiceRouter) -> String {
    let (status, created) = lambda(
        router,
        "POST",
        "/2015-03-31/functions",
        Some(json!({
            "FunctionName": FUNCTION,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Timeout": 30,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(HANDLER_SOURCE)),
            },
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup CreateFunction: expected HTTP 201, got {status} with {created}"
    );
    let arn = member("CreateFunction", &created, "FunctionArn");
    wait_until_active(router, FUNCTION).await;
    arn
}

/// Grant `apigateway.amazonaws.com` `lambda:InvokeFunction` on the function for the method on
/// `path_part` of `api` alone — the `aws:SourceArn` such a grant is narrowed by. Granting one
/// path at a time is what leaves the authorizer rows' own invocations ungranted.
async fn granted(router: &MultiServiceRouter, api: &str, path_part: &str) {
    let source_arn = format!(
        "arn:aws:execute-api:{REGION}:{account}:{api}/*/*/{path_part}",
        account = engine::emulator_account_id(),
    );
    let (status, answered) = lambda(
        router,
        "POST",
        &format!("/2015-03-31/functions/{FUNCTION}/policy"),
        Some(json!({
            "StatementId": format!("invoke-{path_part}"),
            "Action": "lambda:InvokeFunction",
            "Principal": "apigateway.amazonaws.com",
            "SourceArn": source_arn,
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup AddPermission({path_part}): expected HTTP 201, got {status} with {answered}"
    );
}

/// Create the api and answer its id beside its root resource's id.
async fn created_api(router: &MultiServiceRouter) -> (String, String) {
    let api = accepted(
        router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": "server-fault-envelope" })),
        201,
    )
    .await;
    let api = member("CreateRestApi", &api, "id");
    let resources = accepted(
        router,
        "GetResources",
        "GET",
        &format!("/restapis/{api}/resources"),
        None,
        200,
    )
    .await;
    let root = resources
        .get("item")
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .map(|item| member("GetResources", item, "id"))
        .expect("the api's root resource");
    (api, root)
}

/// A resource under `root` on `path_part`, answering its id.
async fn resource(router: &MultiServiceRouter, api: &str, root: &str, path_part: &str) -> String {
    let created = accepted(
        router,
        "CreateResource",
        "POST",
        &format!("/restapis/{api}/resources/{root}"),
        Some(json!({ "pathPart": path_part })),
        201,
    )
    .await;
    member("CreateResource", &created, "id")
}

/// Put the `GET` method of `resource` and the integration `integration` on it, under the
/// authorization `authorizer` names (`None` for an open method).
async fn method(
    router: &MultiServiceRouter,
    api: &str,
    resource: &str,
    authorizer: Option<&str>,
    integration: Value,
) {
    let declared = match authorizer {
        Some(authorizer) => json!({
            "authorizationType": "CUSTOM",
            "authorizerId": authorizer,
        }),
        None => json!({ "authorizationType": "NONE" }),
    };
    accepted(
        router,
        "PutMethod",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET"),
        Some(declared),
        201,
    )
    .await;
    accepted(
        router,
        "PutIntegration",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET/integration"),
        Some(integration),
        201,
    )
    .await;
}

/// The `MOCK` integration the gated rows sit behind, which WOULD serve the call out of the
/// api's own records: a `500` on such a method is the authorizer's and never the backend's.
fn mock_integration() -> Value {
    json!({
        "type": "MOCK",
        "requestTemplates": { "application/json": r#"{"statusCode": 200}"# },
    })
}

/// The method response and integration response that make a `MOCK` method answer
/// [`SERVED_BODY`].
async fn mock_answer(router: &MultiServiceRouter, api: &str, resource: &str) {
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
        Some(json!({ "responseTemplates": { "application/json": SERVED_BODY } })),
        201,
    )
    .await;
}

/// An `Authorizer` of `api` of `kind` naming `uri`, answering its id.
async fn authorizer(
    router: &MultiServiceRouter,
    api: &str,
    name: &str,
    kind: &str,
    uri: &str,
) -> String {
    let created = accepted(
        router,
        "CreateAuthorizer",
        "POST",
        &format!("/restapis/{api}/authorizers"),
        Some(json!({
            "name": name,
            "type": kind,
            "identitySource": format!("method.request.header.{IDENTITY_HEADER}"),
            "authorizerUri": uri,
        })),
        201,
    )
    .await;
    member("CreateAuthorizer", &created, "id")
}

/// The whole api: the function, the proxy methods behind it, the gated methods behind each
/// authorizer, and a deployment released to the stage. Answers the api's id.
async fn deployed(router: &MultiServiceRouter) -> String {
    let function_arn = created_function(router).await;
    let (api, root) = created_api(router).await;

    // The integration half: the function's own answers, each on its own path, and one method
    // whose integration names no function at all.
    for part in ["served", "unreadable", "no-status"] {
        let resource = resource(router, &api, &root, part).await;
        method(
            router,
            &api,
            &resource,
            None,
            json!({
                "type": "AWS_PROXY",
                "httpMethod": "POST",
                "uri": invocation_uri(&function_arn),
            }),
        )
        .await;
        // Narrowed to this method alone, so the authorizer rows below are ungranted.
        granted(router, &api, part).await;
    }
    // The authorizer half: three ways the stage cannot obtain a decision at all, behind a
    // `MOCK` integration that would serve the call.
    let gates = [
        (
            "authorizer-uri",
            "no-invocation-path",
            "TOKEN",
            not_a_function_uri(),
        ),
        (
            "authorizer-absent",
            "absent-function",
            "REQUEST",
            invocation_uri(&absent_function_arn()),
        ),
        (
            "authorizer-ungranted",
            "ungranted-function",
            "TOKEN",
            invocation_uri(&function_arn),
        ),
    ];
    for (part, name, kind, uri) in gates {
        let gated = authorizer(router, &api, name, kind, &uri).await;
        let resource = resource(router, &api, &root, part).await;
        method(router, &api, &resource, Some(&gated), mock_integration()).await;
        mock_answer(router, &api, &resource).await;
    }

    accepted(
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

/// One answered call: what it asks for, and the status, body and class it owes.
struct Row {
    case: &'static str,
    path: &'static str,
    headers: &'static [(&'static str, &'static str)],
    status: u16,
    body: &'static str,
    class: Option<&'static str>,
}

#[tokio::test]
async fn every_server_fault_a_stage_answers_names_its_exception_class() {
    let router = emulator();
    let api = deployed(&router).await;

    let identity: &[(&str, &str)] = &[(IDENTITY_HEADER, IDENTITY_VALUE)];
    let rows: &[Row] = &[
        Row {
            case: "an authorizer whose authorizerUri names no Lambda invocation path",
            path: "/authorizer-uri",
            headers: identity,
            status: 500,
            body: NO_AUTHORIZER_DECISION,
            class: Some(AUTHORIZER_CONFIGURATION_EXCEPTION),
        },
        Row {
            case: "a REQUEST authorizer naming a function Lambda holds no record of",
            path: "/authorizer-absent",
            headers: identity,
            status: 500,
            body: NO_AUTHORIZER_DECISION,
            class: Some(AUTHORIZER_CONFIGURATION_EXCEPTION),
        },
        Row {
            case: "an authorizer the function's policy grants no invocation of",
            path: "/authorizer-ungranted",
            headers: identity,
            status: 500,
            body: NO_AUTHORIZER_DECISION,
            class: Some(AUTHORIZER_CONFIGURATION_EXCEPTION),
        },
        Row {
            case: "a function answer that is no proxy response at all",
            path: "/unreadable",
            headers: &[],
            status: 502,
            body: SERVER_FAULT_ENVELOPE,
            class: Some(INTERNAL_SERVER_ERROR_EXCEPTION),
        },
        Row {
            case: "a returned envelope carrying no statusCode",
            path: "/no-status",
            headers: &[],
            status: 502,
            body: SERVER_FAULT_ENVELOPE,
            class: Some(INTERNAL_SERVER_ERROR_EXCEPTION),
        },
        // The controls, from the same stage.
        Row {
            case: "a call the stage serves, which failed nothing",
            path: "/served",
            headers: &[],
            status: 200,
            body: SERVED_BODY,
            class: None,
        },
        Row {
            case: "a path the deployment holds no method for, a 4xx of the same api",
            path: "/nowhere",
            headers: &[],
            status: 403,
            body: MISSING_TOKEN_BODY,
            class: Some(MISSING_TOKEN_EXCEPTION),
        },
    ];

    for row in rows {
        let answered = invoke(&router, &api, row.path, row.headers).await;
        assert_eq!(
            answered.status, row.status,
            "case {:?}: expected HTTP {}, got {} with {:?}",
            row.case, row.status, answered.status, answered.body
        );
        assert_eq!(
            answered.body, row.body,
            "case {:?}: expected the body {:?} byte for byte, got {:?}",
            row.case, row.body, answered.body
        );
        assert_eq!(
            answered.class.as_deref(),
            row.class,
            "case {:?}: expected the class {:?}, got {:?}",
            row.case,
            row.class,
            answered.class
        );
    }
}
