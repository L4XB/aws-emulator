// SPDX-License-Identifier: CC0-1.0

//! What a client WATCHING a `COGNITO_USER_POOLS`-gated method reads about its backend, through
//! the NARROWED log read such a watch is made with.
//!
//! THE RULE UNDER TEST, one level above the recorded case:
//!
//! > The evidence a deployed method whose `authorizationType` is `COGNITO_USER_POOLS` leaves in
//! > its `AWS_PROXY` function's own log group is a function of the requests the gate ADMITTED
//! > and of nothing else, and it is readable through the SELECTIVE read a client watching for
//! > one run makes — `FilterLogEvents` on `/aws/lambda/<function name>` narrowed by a
//! > `filterPattern` naming the line that run prints. A value at the authorizer's
//! > `Authorizer$identitySource` that is not a token one of the pools its `providerARNs` name
//! > signed authorized nobody, so the request is answered `401` `{"message":"Unauthorized"}` and
//! > that read reports NOTHING for it — before any run, when the group does not exist at all,
//! > and again after other requests have run; a token such a pool minted is admitted, and that
//! > same read reports exactly ONE event, the admitted run's own line. Neither looking again nor
//! > a later refusal changes what any of those reads answers, so over any sequence of requests
//! > the group holds one run per admitted request and none per refused one.
//!
//! Why the NARROWED read is its own level, beside the suites that read the group whole
//! ([`crate::stage_cognito_gate_on_the_served_wire`] and
//! [`crate::stage_proxy_run_logs`]): a client proving "the refused request did not reach the
//! backend" does not list a group and read it — it asks CloudWatch Logs for the events matching
//! the line the backend prints, repeatedly, and believes the absence only because that query is
//! the same one that finds the admitted run's line. Under that reading two defects an
//! unnarrowed read cannot see become visible: a selection that answers events it was not asked
//! for (so every absence is vacuous, and an admitted run is indistinguishable from a refused
//! one), and a selection that answers nothing whatever ran (so the presence half can never
//! become true and a watch on it never ends). The negative-control term below — a word the
//! handler never prints — is what tells those two apart from a working selection.
//!
//! The rows differ along what the rule generalises over: WHAT the request presents at the
//! identity source (nothing at all, the header carrying nothing, a value that is no token, that
//! value under the RFC 6750 bearer scheme, three segments that are not the base64url JSON of a
//! compact JWS, a well-formed JWS whose `iss` names no pool, the pool's own identity token, and
//! that token under the bearer scheme), and WHERE in the sequence the request sits — refusals
//! before anything has ever run, where the group does not exist; the admitted call that brings
//! it into being; refusals after it, where the group exists and holds another request's line;
//! and a second admitted call after those.
//!
//! `Method$authorizationType` gives `COGNITO_USER_POOLS` "for using a Cognito user pool",
//! `Authorizer$providerARNs` is "a list of the Amazon Cognito user pool ARNs for the
//! `COGNITO_USER_POOLS` authorizer", `Authorizer$identitySource` "specifies the request header
//! mapping expression for the custom header holding the authorization token", "By default,
//! Lambda functions send logs to a default log group named `/aws/lambda/<function name>`"
//! (`LoggingConfig$LogGroup`) is what makes a run of the backend readable, and
//! `FilterLogEvents$filterPattern` is "the filter pattern to use. If not provided, all the
//! events are matched" — a `"…"` term of that syntax being the text a matching event carries.
//!
//! Only a cross-service suite can pin this: the pool that mints and signs the token and
//! publishes the key set it is checked against is Amazon Cognito's, the function behind the
//! method and the grant that admits its invocation are AWS Lambda's, the group its runs land in
//! and the selection over it are CloudWatch Logs', and the api, the authorizer and the stage are
//! API Gateway's — all on ONE engine, as `core/router/src/lib.rs` mounts them.

use std::io::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// The Region every request below is signed for and every ARN names.
const REGION: &str = "us-east-1";

/// The stage the api is deployed to, and the resource path of its one gated method.
const STAGE: &str = "prod";
const RESOURCE_PATH: &str = "secure";

/// The function the gated method's `AWS_PROXY` integration names.
const FUNCTION: &str = "cognito-watched-backend";

/// The role the created function names. No IAM store is mounted here, so it is a value the
/// create carries rather than a record this suite relies on.
const ROLE: &str = "arn:aws:iam::000000000000:role/lambda-exec";

/// The handler the deployment package declares.
const HANDLER: &str = "lambda_function.lambda_handler";

/// How long one invocation is given, as the function's own `Timeout`: well past what a run
/// needs on any host, because what is under test is the gate's decision and the evidence it
/// leaves rather than how fast an interpreter gets through the handler.
const FUNCTION_TIMEOUT: u64 = 60;

/// The header the authorizer declares as its identity source.
const TOKEN_HEADER: &str = "Authorization";

/// The permanent password this suite's fixture user signs in with — a value written for this
/// test and used nowhere else. It satisfies a pool's default password policy.
const GOOD_PASSWORD: &str = "Str0ng-Passw0rd!";

/// What the gate owes a request that authorized nobody: the status and the body's one fixed
/// sentence, which has no variable part.
const UNAUTHORIZED: u16 = 401;
const UNAUTHORIZED_MESSAGE: &str = "Unauthorized";

/// The line the backend prints, which is what a client watching the function's group looks
/// for, and a term the handler never prints — the negative control that makes an absence
/// read here mean "this query selects" rather than "this query answers nothing".
const BACKEND_MARKER: &str = "BACKEND-INVOKED";
const NEVER_PRINTED: &str = "BACKEND-REFUSED";

/// The query parameter every request carries its own marker in, so one logged line names the
/// row that produced it.
const MARKER_PARAMETER: &str = "marker";

/// How long the delivery of an admitted run's line is waited for, and how often it is looked
/// for. Generous, and a wait on the CONDITION: the delivery is another service's work and
/// nothing here is graded on how fast the host runs.
const BUDGET: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// How long a created function is given to reach `Active`, which is Lambda's own clock-owed
/// transition, and how often that is looked at.
const ACTIVE_BUDGET: Duration = Duration::from_secs(30);

/// How many times one row's reads are repeated: a look, and the looks after it that must
/// answer exactly the same, which is what makes a WATCH rather than a single read.
const LOOKS: usize = 3;

/// The handler behind the gated method: it prints the one line a watcher looks for, naming the
/// marker the request carried, and answers the proxy envelope the client is served.
const HANDLER_SOURCE: &str = r#"
import json


def lambda_handler(event, context):
    marker = (event.get("queryStringParameters") or {}).get("marker", "NONE")
    print("BACKEND-INVOKED " + marker)
    return {
        "statusCode": 200,
        "headers": {"Content-Type": "application/json"},
        "body": json.dumps({"marker": marker}),
    }
"#;

/// One answered request: its status and its body verbatim.
struct Answered {
    status: u16,
    body: Bytes,
}

impl Answered {
    /// The body as text.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    /// The body as JSON, `Null` when it is not JSON at all.
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn summary(&self) -> String {
        format!("{} {:?}", self.status, self.text())
    }
}

/// The four services this rule spans, over ONE engine, as `core/router/src/lib.rs` mounts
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
    router.register_service(cognito_idp::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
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

/// Dispatch one request as it arrives on the wire.
async fn dispatch(
    router: &MultiServiceRouter,
    method: &str,
    host: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Bytes,
) -> Answered {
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
    Answered {
        status: parts.status.as_u16(),
        body,
    }
}

/// One API Gateway control-plane call that has to be accepted with `expected`.
async fn apigw(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
    expected: u16,
) -> Value {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let answered = dispatch(
        router,
        method,
        &format!("apigateway.{REGION}.amazonaws.com"),
        path,
        &[
            ("content-type", "application/json"),
            ("authorization", &authorization("apigateway")),
        ],
        Bytes::from(payload),
    )
    .await;
    assert_eq!(
        answered.status,
        expected,
        "setup {case:?}: expected HTTP {expected} from {method} {path}, got {}",
        answered.summary()
    );
    answered.json()
}

/// One awsJson1_1 call to the user pools service, which must succeed.
async fn cognito(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let answered = dispatch(
        router,
        "POST",
        &format!("cognito-idp.{REGION}.amazonaws.com"),
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1"),
            ("authorization", &authorization("cognito-idp")),
            (
                "x-amz-target",
                &format!("AWSCognitoIdentityProviderService.{operation}"),
            ),
        ],
        Bytes::from(body.to_string()),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "setup {operation}: expected HTTP 200, got {}",
        answered.summary()
    );
    answered.json()
}

/// One AWS Lambda call over its `restJson1` wire, answering its status and parsed body.
async fn lambda(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let answered = dispatch(
        router,
        method,
        &format!("lambda.{REGION}.amazonaws.com"),
        path,
        &[
            ("content-type", "application/json"),
            ("authorization", &authorization("lambda")),
        ],
        Bytes::from(payload),
    )
    .await;
    (answered.status, answered.json())
}

/// One CloudWatch Logs call over its `awsJson1_1` wire, answering its status and parsed body.
async fn logs(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let answered = dispatch(
        router,
        "POST",
        &format!("logs.{REGION}.amazonaws.com"),
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1"),
            ("authorization", &authorization("logs")),
            ("x-amz-target", &format!("Logs_20140328.{operation}")),
        ],
        Bytes::from(body.to_string()),
    )
    .await;
    (answered.status, answered.json())
}

/// A required non-empty string member of a response body.
fn member(case: &str, body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| panic!("setup {case:?}: no {name:?} in {body}"))
        .to_string()
}

/// `bytes` as one base64url segment of a compact JWS: "base64url without padding"
/// (RFC 7515 §2).
fn segment(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// A well-formed compact JWS over `claims` that NO pool signed — its signature segment is a
/// value written here — which is what the row presenting a token of an issuer this authorizer
/// does not list needs.
fn unsigned_jws(claims: &Value) -> String {
    format!(
        "{}.{}.{}",
        segment(br#"{"alg":"RS256","kid":"k"}"#),
        segment(claims.to_string().as_bytes()),
        segment(b"this-is-no-signature")
    )
}

/// Seconds since the epoch, which is what a token's `exp` is (RFC 7519 §2 NumericDate).
fn now_seconds() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a clock after the epoch")
            .as_secs(),
    )
    .expect("an epoch second within i64")
}

/// A .zip deployment package holding `source` as the module the handler names, written in
/// memory the way a caller uploads one.
fn package(source: &str) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file("lambda_function.py", options)
            .expect("the entry starts");
        writer
            .write_all(source.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// What the fixture pool answers with: its ARN, and the identity token a sign-in of its one
/// user produced.
struct Pool {
    arn: String,
    id_token: String,
}

/// Mint one pool, one app client and one confirmed user, and sign that user in — the way a
/// client scripts the control token this gate admits.
async fn pool_with_signed_in_user(
    router: &MultiServiceRouter,
    pool_name: &str,
    username: &str,
) -> Pool {
    let created = cognito(router, "CreateUserPool", &json!({ "PoolName": pool_name })).await;
    let id = member("CreateUserPool", &created["UserPool"], "Id");
    let arn = member("CreateUserPool", &created["UserPool"], "Arn");
    let client = cognito(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": id,
            "ClientName": format!("{pool_name}-client"),
            // The flow the sign-in below uses, plus the refresh flow AWS requires beside any
            // other `ALLOW_` flow.
            "ExplicitAuthFlows": ["ALLOW_ADMIN_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await;
    let client_id = member("CreateUserPoolClient", &client["UserPoolClient"], "ClientId");
    cognito(
        router,
        "AdminCreateUser",
        &json!({ "UserPoolId": id, "Username": username }),
    )
    .await;
    cognito(
        router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": id,
            "Username": username,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    let signed_in = cognito(
        router,
        "AdminInitiateAuth",
        &json!({
            "UserPoolId": id,
            "ClientId": client_id,
            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": username, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await;
    let id_token = member(
        "AdminInitiateAuth",
        &signed_in["AuthenticationResult"],
        "IdToken",
    );
    Pool { arn, id_token }
}

/// Poll `GetFunctionConfiguration` until Lambda first reports the function `Active`, which is
/// that service's own clock-owed transition — a wait on the CONDITION, so nothing here sleeps
/// a fixed span on its behalf.
async fn wait_until_active(router: &MultiServiceRouter) {
    let deadline = Instant::now() + ACTIVE_BUDGET;
    loop {
        let (_, configuration) = lambda(
            router,
            "GET",
            &format!("/2015-03-31/functions/{FUNCTION}/configuration"),
            None,
        )
        .await;
        if configuration.get("State").and_then(Value::as_str) == Some("Active") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "setup CreateFunction: the function never became Active, last read {configuration}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The group the backend's runs log to: "By default, Lambda functions send logs to a default
/// log group named `/aws/lambda/<function name>`" (`LoggingConfig$LogGroup`).
fn backend_group() -> String {
    format!("/aws/lambda/{FUNCTION}")
}

/// The messages `FilterLogEvents` reports for the backend's own group NARROWED by `pattern`,
/// each as the record's own text — a record is delivered closed by the line break the write
/// that produced it ended with, which belongs to the record rather than to its text.
///
/// A group no run has created yet is REFUSED as the modelled `ResourceNotFoundException`
/// rather than served an empty page, which reads here as the no events it is; any other
/// refusal is a failure of the read itself and fails the case.
async fn matching(router: &MultiServiceRouter, case: &str, pattern: &str) -> Vec<String> {
    let group = backend_group();
    let (status, body) = logs(
        router,
        "FilterLogEvents",
        json!({ "logGroupName": group, "filterPattern": pattern }),
    )
    .await;
    if status != 200 {
        assert!(
            body.to_string().contains("ResourceNotFoundException"),
            "case {case:?}: expected FilterLogEvents on {group:?} for {pattern:?} to be served, \
             or refused as a group nothing has created yet, got {status} with {body}"
        );
        return Vec::new();
    }
    body.get("events")
        .and_then(Value::as_array)
        .map(|events| {
            events
                .iter()
                .map(|event| {
                    let message = event
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    message.strip_suffix('\n').unwrap_or(message).to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Look for `pattern` until the narrowed read reports an event, or until the budget passes.
///
/// A wait on the CONDITION — the delivery of a run's log is another service's work — and the
/// only wait in this suite: every absence below is read with nothing awaited.
async fn awaited(router: &MultiServiceRouter, case: &str, pattern: &str) -> Vec<String> {
    let deadline = Instant::now() + BUDGET;
    loop {
        let found = matching(router, case, pattern).await;
        if !found.is_empty() {
            return found;
        }
        if Instant::now() >= deadline {
            return Vec::new();
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// One request to the deployed stage, carrying its own marker and whatever the row presents at
/// the authorizer's identity source — addressed at the api's own `execute-api` host, which is
/// the endpoint `RestApi$disableExecuteApiEndpoint` documents, and carrying no credential at
/// all, as a client of a published invoke URL sends none.
async fn invoke(
    router: &MultiServiceRouter,
    api: &str,
    marker: &str,
    presented: Option<&str>,
) -> Answered {
    let mut headers: Vec<(&str, &str)> = Vec::new();
    if let Some(presented) = presented {
        headers.push((TOKEN_HEADER, presented));
    }
    dispatch(
        router,
        "GET",
        &format!("{api}.execute-api.{REGION}.amazonaws.com"),
        &format!("/{STAGE}/{RESOURCE_PATH}?{MARKER_PARAMETER}={marker}"),
        &headers,
        Bytes::new(),
    )
    .await
}

/// The whole wiring, as a client scripts it: the function and the grant that admits its
/// invocation, the api whose one `COGNITO_USER_POOLS`-gated `GET` is integrated with it over
/// `pool_arn`, and a deployment of it to the stage. Answers the api id.
async fn deployed(router: &MultiServiceRouter, pool_arn: &str) -> String {
    let (status, function) = lambda(
        router,
        "POST",
        "/2015-03-31/functions",
        Some(json!({
            "FunctionName": FUNCTION,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Timeout": FUNCTION_TIMEOUT,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(HANDLER_SOURCE)),
            },
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup CreateFunction: expected HTTP 201, got {status} with {function}"
    );
    let function_arn = member("CreateFunction", &function, "FunctionArn");

    let api = apigw(
        router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": "cognito-gate-watched-by-a-filtered-log-read" })),
        201,
    )
    .await;
    let api = member("CreateRestApi", &api, "id");
    let resources = apigw(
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

    let authorizer = apigw(
        router,
        "CreateAuthorizer",
        "POST",
        &format!("/restapis/{api}/authorizers"),
        Some(json!({
            "name": "pool-authorizer",
            "type": "COGNITO_USER_POOLS",
            // "A list of the Amazon Cognito user pool ARNs for the COGNITO_USER_POOLS
            // authorizer" (`Authorizer$providerARNs`): the one pool whose tokens this gate
            // accepts.
            "providerARNs": [pool_arn],
            "identitySource": format!("method.request.header.{TOKEN_HEADER}"),
            // "If it equals 0, authorization caching is disabled": every row's own value is
            // evaluated, so one row cannot be decided by another's held result.
            "authorizerResultTtlInSeconds": 0,
        })),
        201,
    )
    .await;
    let authorizer = member("CreateAuthorizer", &authorizer, "id");

    let resource = apigw(
        router,
        "CreateResource",
        "POST",
        &format!("/restapis/{api}/resources/{root}"),
        Some(json!({ "pathPart": RESOURCE_PATH })),
        201,
    )
    .await;
    let resource = member("CreateResource", &resource, "id");
    apigw(
        router,
        "PutMethod",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET"),
        Some(json!({
            "authorizationType": "COGNITO_USER_POOLS",
            "authorizerId": authorizer,
        })),
        201,
    )
    .await;
    apigw(
        router,
        "PutIntegration",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET/integration"),
        Some(json!({
            "type": "AWS_PROXY",
            "httpMethod": "POST",
            "uri": format!(
                "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/\
                 {function_arn}/invocations"
            ),
        })),
        201,
    )
    .await;

    // "Grants a principal permission to use a function" (`AddPermission`), scoped to the
    // methods of this api, as a client scripts it after wiring the integration.
    let (status, granted) = lambda(
        router,
        "POST",
        &format!("/2015-03-31/functions/{FUNCTION}/policy"),
        Some(json!({
            "StatementId": "apigateway-invoke-backend",
            "Action": "lambda:InvokeFunction",
            "Principal": "apigateway.amazonaws.com",
            "SourceArn": format!(
                "arn:aws:execute-api:{REGION}:{account}:{api}/*/*",
                account = engine::emulator_account_id(),
            ),
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup AddPermission: expected HTTP 201, got {status} with {granted}"
    );

    apigw(
        router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;
    wait_until_active(router).await;
    api
}

/// One row of the sequence: what it presents at the authorizer's identity source, and whether
/// the gate admits it.
struct Row {
    case: String,
    /// The value the `Authorization` header carries, or `None` to present nothing at all.
    presented: Option<String>,
    /// Whether the gate admits the request, so the backend runs for it.
    admitted: bool,
}

/// The narrowed read a watcher makes for one line: the `"…"` term of the CloudWatch Logs
/// filter syntax, which an event carrying that text matches.
fn quoted(term: &str) -> String {
    format!("\"{term}\"")
}

/// RULE: the evidence a `COGNITO_USER_POOLS`-gated method leaves in its backend's log group is
/// one run per ADMITTED request and none per refused one, and that is what the narrowed read a
/// watcher makes reports — nothing for a refused request, before any run and after other runs,
/// and exactly the admitted run's own line for an admitted one, however often it is read.
#[tokio::test]
async fn a_cognito_gates_backend_evidence_is_what_a_filtered_watch_reads() {
    let router = emulator();
    let pool = pool_with_signed_in_user(&router, "watched-pool", "alice").await;
    let api = deployed(&router, &pool.arn).await;

    // A compact JWS nothing signed whose `iss` names a pool id no pool of this emulator holds,
    // in the issuer form a pool publishes.
    let stranger = unsigned_jws(&json!({
        "iss": format!("https://cognito-idp.{REGION}.amazonaws.com/{REGION}_nosuchpool"),
        "token_use": "id",
        "sub": "someone",
        "exp": now_seconds() + 3_600,
    }));

    let rows: Vec<Row> = vec![
        Row {
            case: "nothing at the identity source, before anything has ever run".to_string(),
            presented: None,
            admitted: false,
        },
        Row {
            case: "the header carrying nothing, still before any run".to_string(),
            presented: Some(String::new()),
            admitted: false,
        },
        Row {
            case: "a value that is no token at all".to_string(),
            presented: Some("not-a-real-jwt.at.all".to_string()),
            admitted: false,
        },
        Row {
            case: "that same value under the RFC 6750 bearer scheme".to_string(),
            presented: Some("Bearer not-a-real-jwt.at.all".to_string()),
            admitted: false,
        },
        Row {
            case: "three segments that are not base64url JSON".to_string(),
            presented: Some("aaa.bbb.ccc".to_string()),
            admitted: false,
        },
        Row {
            case: "a compact JWS claiming an issuer that is no pool".to_string(),
            presented: Some(stranger),
            admitted: false,
        },
        Row {
            case: "the pool's own identity token, which brings the group into being".to_string(),
            presented: Some(pool.id_token.clone()),
            admitted: true,
        },
        Row {
            case: "nothing at the identity source, now that the group holds a run".to_string(),
            presented: None,
            admitted: false,
        },
        Row {
            case: "a value that is no token, after a run".to_string(),
            presented: Some("not-a-real-jwt.at.all".to_string()),
            admitted: false,
        },
        Row {
            case: "the same token under the bearer scheme, a second admitted call".to_string(),
            presented: Some(format!("Bearer {}", pool.id_token)),
            admitted: true,
        },
    ];

    // Every row's own marker, and whether its line is owed, as the sequence goes on: each is
    // read again on every later row, so an absence that holds only until the next run fails.
    let mut watched: Vec<(String, String, bool)> = Vec::new();
    let mut runs = 0usize;

    for (index, row) in rows.iter().enumerate() {
        let marker = format!("row-{index}");
        let case = row.case.clone();
        let answered = invoke(&router, &api, &marker, row.presented.as_deref()).await;
        let own_line = format!("{BACKEND_MARKER} {marker}");

        if row.admitted {
            assert_eq!(
                answered.status, 200,
                "case {case:?}: expected the admitted invocation's own HTTP 200, got {}",
                answered.summary()
            );
            assert_eq!(
                answered.json(),
                json!({ "marker": marker }),
                "case {case:?}: expected the function's own envelope body, got {}",
                answered.summary()
            );
            runs += 1;
            let found = awaited(&router, &case, &quoted(&own_line)).await;
            assert_eq!(
                found.len(),
                1,
                "case {case:?}: expected the admitted run's own line {own_line:?} to be the one \
                 event a read narrowed to it reports, got {found:?}"
            );
        } else {
            assert_eq!(
                answered.status, UNAUTHORIZED,
                "case {case:?}: expected HTTP {UNAUTHORIZED} from the gate, got {}",
                answered.summary()
            );
            assert_eq!(
                answered.json(),
                json!({ "message": UNAUTHORIZED_MESSAGE }),
                "case {case:?}: expected the UNAUTHORIZED gateway response body, got {}",
                answered.summary()
            );
        }
        watched.push((case.clone(), marker.clone(), row.admitted));

        // The watch: the same reads again, which must answer exactly what they answered the
        // first time — looking is not one of the events the group holds.
        for look in 1..=LOOKS {
            // Every row so far, by its OWN marker: the admitted ones' lines are there and the
            // refused ones' are not, whatever has run since.
            for (watched_case, watched_marker, owed) in &watched {
                let line = format!("{BACKEND_MARKER} {watched_marker}");
                let found = matching(&router, &case, &quoted(&line)).await;
                let expected = usize::from(*owed);
                assert_eq!(
                    found.len(),
                    expected,
                    "case {case:?} look {look}: expected the read narrowed to {line:?} to report \
                     {expected} event(s) for {watched_case:?}, got {found:?}"
                );
                for message in &found {
                    assert!(
                        message.contains(&line),
                        "case {case:?} look {look}: expected every event the read narrowed to \
                         {line:?} reports to carry it, got {message:?}"
                    );
                }
            }

            // One run per admitted request and no more, read by the term every run's line
            // carries: the evidence counts the requests the gate admitted.
            let every_run = matching(&router, &case, &quoted(BACKEND_MARKER)).await;
            assert_eq!(
                every_run.len(),
                runs,
                "case {case:?} look {look}: expected one {BACKEND_MARKER:?} line per admitted \
                 request ({runs}), got {every_run:?}"
            );

            // The negative control: a term the handler never prints selects nothing, so the
            // absences above are this read SELECTING rather than it answering nothing.
            let never = matching(&router, &case, &quoted(NEVER_PRINTED)).await;
            assert!(
                never.is_empty(),
                "case {case:?} look {look}: expected the read narrowed to {NEVER_PRINTED:?} to \
                 report nothing, got {never:?}"
            );
        }
    }

    // The sequence admitted exactly the two requests that presented the pool's own token, so
    // that is what the group holds at the end of it.
    let expected_runs = rows.iter().filter(|row| row.admitted).count();
    let every_run = matching(&router, "the whole sequence", &quoted(BACKEND_MARKER)).await;
    assert_eq!(
        every_run.len(),
        expected_runs,
        "case \"the whole sequence\": expected one run per admitted request ({expected_runs}), \
         got {every_run:?}"
    );
}
