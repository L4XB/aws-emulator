// SPDX-License-Identifier: CC0-1.0

//! What a deployed REST API stage ANSWERS a request its Lambda authorizer decided, and which
//! of the stage's own CloudWatch counters that answer lands in.
//!
//! The rule this suite pins, one level above the recorded case:
//!
//! > **A request a `CUSTOM` authorizer decided is answered by the outcome the evaluation of the
//! > returned policy reached, and the ANSWER alone attributes it to the stage's series: a call
//! > an explicit `Deny` matched is `403` with the gateway's whole sentence for that outcome —
//! > `User is not authorized to access this resource with an explicit deny in an
//! > identity-based policy`, every word of it fixed text — a call no statement of the document
//! > allows is `403` with the clause naming the action nothing granted instead, a call whose
//! > authorizer produced no decision at all is `500`, and a call the document allows is served
//! > by the method's integration; each of them is then one observation of the stage's `Count`
//! > and of each error counter, which is 1 in `4XXError` and 0 in `5XXError` for an answer in
//! > the client-error class and the other way round for one in the server-error class.**
//!
//! The clause is what separates the two `403`s, and the counter is what separates the refusal
//! an authorizer's document decided (the caller's own fault) from the fault of an authorizer
//! that answered nothing (the operator's): a refusal whose sentence is truncated, or one
//! counted as a server error, is read as the other class by every client, log pipeline and
//! alarm that keys off them.
//!
//! The rows differ along what the rule generalises over: WHAT the authorizer answered — an
//! explicit deny written three ways (the invoked method's own ARN, the api's own wildcard, a
//! deny beside an allow of the same method), a document that allows another method only, a
//! function that raised the documented refusal, a return value that is no authorizer output,
//! and an allow of the invoked method — which together span both status classes and the served
//! call.
//!
//! Only a suite spanning three services can pin it: the authorizer's function is AWS Lambda's,
//! the api, its authorizer record, the method and the refusal are API Gateway's, and the
//! series the answer is counted in live in the CloudWatch emulator's OWN metric store — the
//! one `GetMetricStatistics` reads — all three on ONE engine, as `core/router/src/lib.rs`
//! mounts them. The control-plane and Lambda halves of the harness are the sibling permission
//! suite's ([`crate::test_invoke_method_lambda_permission`]), reused rather than written
//! again.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::test_invoke_method_lambda_permission::{
    accepted, lambda, member, package, wait_until_active, REGION,
};

/// The api's NAME, which is the value the `ApiName` dimension of its series carries, and the
/// stage it is deployed to.
const API_NAME: &str = "authorizer-refusal-counters";
const STAGE: &str = "live";

/// The path segment the custom-authorized method sits on, and the path a client addresses it
/// by under the stage.
const PATH_PART: &str = "secure";

/// The authorizer's function, the role its create names and the handler its package declares.
const FUNCTION: &str = "authorizer-refusal-counters";
const ROLE: &str = "arn:aws:iam::000000000000:role/lambda-exec";
const HANDLER: &str = "lambda_function.lambda_handler";

/// The header the authorizer declares as its identity source, whose value every row presents
/// as its token.
const IDENTITY_HEADER: &str = "authorization";

/// The body the `MOCK` integration behind the method answers an admitted call with, so what a
/// served call gets is the api's own records and nothing else.
const ADMITTED_BODY: &str = r#"{"pong":true}"#;

/// The body a call an explicit `Deny` of the returned document matched is refused with,
/// written out in full rather than taken from the implementation's constants, so the BYTES a
/// client reads are pinned — the document and the one LF the endpoint terminates it with.
const EXPLICIT_DENY_BODY: &str = "{\"Message\":\"User is not authorized to access this resource with an explicit deny in an identity-based policy\"}\n";

/// The body a call NO statement of the returned document allows is refused with: the same
/// opening sentence closed by the clause naming the action nothing granted, which is what
/// tells this outcome from the one above.
const NO_MATCHING_ALLOW_BODY: &str = "{\"Message\":\"User is not authorized to access this resource because no identity-based policy allows the execute-api:Invoke action\"}\n";

/// The body a call whose `TOKEN` authorizer raised the documented refusal earns.
const UNAUTHORIZED_BODY: &str = "{\"message\":\"Unauthorized\"}\n";

/// The body a call whose authorizer produced no decision at all earns: the gateway sets no
/// error message for that class, so its response type's default template renders the quoted
/// value of nothing.
const NO_DECISION_BODY: &str = "{\"message\":null}\n";

/// CloudWatch's `X-Amz-Target` prefix and its signing name (`sigv4Name: monitoring`), which is
/// what routes a read of the series to it.
const CLOUDWATCH_TARGET_PREFIX: &str = "GraniteServiceVersion20100801";
const CLOUDWATCH_SIGNING_NAME: &str = "monitoring";

/// The namespace API Gateway publishes a stage's own series in, the two dimensions that
/// identify the stage's series together, and the three counters this rule is about.
const NAMESPACE: &str = "AWS/ApiGateway";
const API_NAME_DIMENSION: &str = "ApiName";
const STAGE_DIMENSION: &str = "Stage";
const COUNT_METRIC: &str = "Count";
const CLIENT_ERROR_METRIC: &str = "4XXError";
const SERVER_ERROR_METRIC: &str = "5XXError";

/// The period the series are read at, in seconds.
const PERIOD: i64 = 60;

/// How far either side of this suite's own traffic a read of a series reaches. Generous: the
/// only thing that decides which window a datapoint falls in is the instant the request was
/// answered at, and nothing here asserts on how long anything took.
const WINDOW_SECONDS: f64 = 1_800.0;

/// How long ONE request to the deployed stage is given to be answered. A request still open
/// after this was never going to be answered at all, which is asserted rather than waited out.
const ANSWER_DEADLINE: Duration = Duration::from_secs(60);

/// The authorizer's function: it chooses what to answer from the token it was handed, so one
/// function covers every outcome the rows span. The resources it names are built from the
/// event's own `methodArn`, the ARN of the method the request addressed.
const AUTHORIZER_SOURCE: &str = r#"
def lambda_handler(event, context):
    token = event.get("authorizationToken") or ""
    if token == "raise-unauthorized":
        raise Exception("Unauthorized")
    if token == "not-an-authorizer-output":
        return {"decision": "yes"}
    arn = event["methodArn"]
    other = arn.rsplit("/", 1)[0] + "/elsewhere"
    api_wildcard = arn.rsplit("/", 2)[0] + "/*/*"
    invoke = "execute-api:Invoke"
    statements = {
        "allow-the-method": [{"Action": invoke, "Effect": "Allow", "Resource": arn}],
        "allow-another-method": [{"Action": invoke, "Effect": "Allow", "Resource": other}],
        "deny-the-method": [{"Action": invoke, "Effect": "Deny", "Resource": arn}],
        "deny-the-api": [{"Action": invoke, "Effect": "Deny", "Resource": api_wildcard}],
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

/// One row: the token the request presents, and what the stage must answer it with — the
/// status, the body verbatim, and which error counter the answer belongs to.
struct Row {
    case: &'static str,
    token: &'static str,
    status: u16,
    body: &'static str,
    /// Whether the answer is in the client-error class, and whether it is in the server-error
    /// class — at most one of which a status is in.
    client_error: bool,
    server_error: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "an explicit deny of the invoked method's own ARN",
        token: "deny-the-method",
        status: 403,
        body: EXPLICIT_DENY_BODY,
        client_error: true,
        server_error: false,
    },
    Row {
        case: "an explicit deny reaching the method through the api's own wildcard",
        token: "deny-the-api",
        status: 403,
        body: EXPLICIT_DENY_BODY,
        client_error: true,
        server_error: false,
    },
    Row {
        case: "an explicit deny beside an allow of the same method",
        token: "deny-over-allow",
        status: 403,
        body: EXPLICIT_DENY_BODY,
        client_error: true,
        server_error: false,
    },
    Row {
        case: "a document allowing another method only, which matched no deny",
        token: "allow-another-method",
        status: 403,
        body: NO_MATCHING_ALLOW_BODY,
        client_error: true,
        server_error: false,
    },
    Row {
        case: "a function raising the documented Unauthorized refusal",
        token: "raise-unauthorized",
        status: 401,
        body: UNAUTHORIZED_BODY,
        client_error: true,
        server_error: false,
    },
    Row {
        case: "a return value that is no authorizer output at all",
        token: "not-an-authorizer-output",
        status: 500,
        body: NO_DECISION_BODY,
        client_error: false,
        server_error: true,
    },
    Row {
        case: "an allow of the invoked method, which the integration serves",
        token: "allow-the-method",
        status: 200,
        body: ADMITTED_BODY,
        client_error: false,
        server_error: false,
    },
];

/// The three services this rule spans, over ONE engine, as `core/router/src/lib.rs` mounts
/// them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite exercises the services, not SigV4: the control-plane calls carry a credential
    // scope so the router can name the target service, and the invokes carry no credential at
    // all, as a client of a published invoke URL sends none.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_apigateway_backplanecontrolservice::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` whose credential scope names `signing_name`, which is what routes
/// the request. The signature itself is never checked here.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// Dispatch one request exactly as it arrives on the wire, carrying only the headers named.
async fn dispatch(
    router: &MultiServiceRouter,
    method: &str,
    host: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Bytes,
) -> (u16, String) {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let response = router
        .dispatch(builder.body(body).expect("a well-formed request"))
        .await;
    let (parts, body) = response.into_parts();
    (
        parts.status.as_u16(),
        String::from_utf8_lossy(&body).to_string(),
    )
}

/// One CloudWatch call (`awsJson1_0`) that has to succeed.
async fn cloudwatch(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: Value,
) -> Value {
    let (status, text) = dispatch(
        router,
        "POST",
        &format!("{CLOUDWATCH_SIGNING_NAME}.{REGION}.amazonaws.com"),
        "/",
        &[
            ("content-type", "application/x-amz-json-1.0"),
            ("authorization", &authorization(CLOUDWATCH_SIGNING_NAME)),
            (
                "x-amz-target",
                &format!("{CLOUDWATCH_TARGET_PREFIX}.{operation}"),
            ),
        ],
        Bytes::from(body.to_string()),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CloudWatch {operation}, got {status} with \
         {text:?}"
    );
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// One request to the api's own invoke endpoint, carrying the identity source the authorizer
/// declares and no credential, as a client of a custom-authorized method sends none.
///
/// The request must be ANSWERED: a stage that leaves it open fails the case here instead of
/// hanging the suite.
async fn invoke_as(
    router: &MultiServiceRouter,
    case: &str,
    api: &str,
    token: &str,
) -> (u16, String) {
    let host = format!("{api}.execute-api.{REGION}.amazonaws.com");
    let path = format!("/{STAGE}/{PATH_PART}");
    tokio::time::timeout(
        ANSWER_DEADLINE,
        dispatch(
            router,
            "GET",
            &host,
            &path,
            &[(IDENTITY_HEADER, token)],
            Bytes::new(),
        ),
    )
    .await
    .unwrap_or_else(|_elapsed| {
        panic!(
            "case {case:?}: GET {path} must be answered by the stage within \
             {ANSWER_DEADLINE:?}, got no HTTP response at all"
        )
    })
}

/// Wall-clock now as epoch seconds, the clock a series' window is measured against.
fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64())
}

/// What one series of the STAGE holds over the whole window: the total the datapoints sum to
/// and how many observations they are.
#[derive(Debug, Default)]
struct Held {
    sum: f64,
    samples: f64,
}

/// Read one of the stage's own series back through CloudWatch's reader and fold what it holds.
async fn held(router: &MultiServiceRouter, case: &str, metric: &str, since: f64) -> Held {
    let answered = cloudwatch(
        router,
        case,
        "GetMetricStatistics",
        json!({
            "Namespace": NAMESPACE,
            "MetricName": metric,
            "Dimensions": [
                { "Name": API_NAME_DIMENSION, "Value": API_NAME },
                { "Name": STAGE_DIMENSION, "Value": STAGE },
            ],
            "StartTime": since - WINDOW_SECONDS,
            "EndTime": now_secs() + WINDOW_SECONDS,
            "Period": PERIOD,
            "Statistics": ["Sum", "SampleCount"],
        }),
    )
    .await;
    let mut folded = Held::default();
    for datapoint in answered["Datapoints"]
        .as_array()
        .cloned()
        .unwrap_or_default()
    {
        folded.sum += datapoint["Sum"].as_f64().unwrap_or_default();
        folded.samples += datapoint["SampleCount"].as_f64().unwrap_or_default();
    }
    folded
}

/// Stand the function and the api up and deploy it to [`STAGE`]: one `CUSTOM` method behind a
/// `TOKEN` authorizer that holds no result, so every row is decided by its own invocation of
/// the function.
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

    let api = accepted(
        router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": API_NAME })),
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

    let authorizer = accepted(
        router,
        "CreateAuthorizer",
        "POST",
        &format!("/restapis/{api}/authorizers"),
        Some(json!({
            "name": "refusal-counter-authorizer",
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
    // "Grants a principal permission to use a function", scoped to the authorizer whose
    // function is invoked — without it the gateway obtains no decision at all.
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
            "requestTemplates": { "application/json": r#"{"statusCode": 200}"# },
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
        Some(json!({ "responseTemplates": { "application/json": ADMITTED_BODY } })),
        201,
    )
    .await;

    let deployment = accepted(
        router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "description": "the snapshot the stage serves" })),
        201,
    )
    .await;
    let deployment = member("CreateDeployment", &deployment, "id");
    accepted(
        router,
        "CreateStage",
        "POST",
        &format!("/restapis/{api}/stages"),
        Some(json!({ "stageName": STAGE, "deploymentId": deployment })),
        201,
    )
    .await;

    wait_until_active(router, FUNCTION).await;
    api
}

/// RULE: the outcome the authorizer's document reached decides both the ANSWER and the counter
/// — every shape of explicit `Deny` earns the same whole `403` sentence, a document allowing
/// the invoke nowhere earns the other `403` sentence, a call no authorizer decided earns `500`,
/// an allowed call is served the integration's body, and each answer is counted in the stage's
/// series by its status class alone.
#[tokio::test]
async fn an_authorizer_refusal_is_answered_in_full_and_counted_by_its_status_class() {
    let router = emulator();
    let api = deployed(&router).await;
    let since = now_secs();

    let mut answered = 0.0;
    let mut client_errors = 0.0;
    let mut server_errors = 0.0;
    for row in ROWS {
        let case = row.case;
        let (status, body) = invoke_as(&router, case, &api, row.token).await;
        assert_eq!(
            status, row.status,
            "case {case:?}: expected HTTP {}, got {status} with {body:?}",
            row.status
        );
        assert_eq!(
            body, row.body,
            "case {case:?}: expected the body {:?}, got {body:?}",
            row.body
        );

        answered += 1.0;
        if row.client_error {
            client_errors += 1.0;
        }
        if row.server_error {
            server_errors += 1.0;
        }

        let counted = held(&router, case, COUNT_METRIC, since).await;
        assert_eq!(
            counted.sum, answered,
            "case {case:?}: expected the {COUNT_METRIC} series to sum to {answered}, got \
             {counted:?}"
        );
        assert_eq!(
            counted.samples, answered,
            "case {case:?}: expected {answered} observations of {COUNT_METRIC}, got {counted:?}"
        );

        let client = held(&router, case, CLIENT_ERROR_METRIC, since).await;
        assert_eq!(
            client.sum, client_errors,
            "case {case:?}: expected the {CLIENT_ERROR_METRIC} series to sum to \
             {client_errors}, got {client:?}"
        );
        assert_eq!(
            client.samples, answered,
            "case {case:?}: expected {CLIENT_ERROR_METRIC} to carry one observation per \
             answered request ({answered}), got {client:?}"
        );

        let server = held(&router, case, SERVER_ERROR_METRIC, since).await;
        assert_eq!(
            server.sum, server_errors,
            "case {case:?}: expected the {SERVER_ERROR_METRIC} series to sum to \
             {server_errors}, got {server:?}"
        );
        assert_eq!(
            server.samples, answered,
            "case {case:?}: expected {SERVER_ERROR_METRIC} to carry one observation per \
             answered request ({answered}), got {server:?}"
        );
    }
}
