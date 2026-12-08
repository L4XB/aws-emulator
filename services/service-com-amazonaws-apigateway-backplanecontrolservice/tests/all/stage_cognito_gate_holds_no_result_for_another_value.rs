// SPDX-License-Identifier: CC0-1.0

//! What a `COGNITO_USER_POOLS`-gated method answers a SEQUENCE of requests whose authorizer
//! holds its results — the configuration a client that never states
//! `Authorizer$authorizerResultTtlInSeconds` gets.
//!
//! THE RULE UNDER TEST:
//!
//! > A `COGNITO_USER_POOLS` authorizer decides every request from the value presented at its
//! > `Authorizer$identitySource` and from the user pools its `providerARNs` name, so a result
//! > it HOLDS is never the answer to a request that presented something else: with caching in
//! > force — "if it is greater than 0, API Gateway will cache authorizer responses. If this
//! > field is not set, the default value is 300. The maximum value is 3600, or 1 hour"
//! > (`Authorizer$authorizerResultTtlInSeconds`), the cached result being keyed by the identity
//! > source ("these parameters will be used to derive the authorization caching key",
//! > `Authorizer$identitySource`) — a request presenting a token one of those pools signed is
//! > admitted and served the integration's own envelope, and a request presenting anything else
//! > is answered `401` `{"message":"Unauthorized"}` with `UnauthorizedException` in
//! > `x-amzn-errortype` and the method's `AWS_PROXY` function never run, in EITHER ORDER and
//! > whatever TTL the authorizer carries.
//!
//! Why this suite exists beside its siblings: every other suite of this gate — this crate's
//! [`crate::stage_cognito_gate_spares_its_backend`],
//! [`crate::stage_cognito_gate_on_the_served_wire`] and
//! [`crate::stage_cognito_gate_watched_by_a_filtered_log_read`], and the assembled-router and
//! started-emulator ones beside them — creates its authorizer with
//! `authorizerResultTtlInSeconds` at `0`, "authorization caching is disabled", so that one row
//! cannot be decided by another's held result. That is the one configuration a client does NOT
//! get by default: a `CreateAuthorizer` that leaves the member out has the documented default of
//! 300 seconds in force, so every request of a client's session is a request made to an
//! authorizer that is allowed to hold results. The failure this suite exists to catch is
//! therefore the dangerous one for a private api: an admitted token's held result answering the
//! very next request, which presents no token at all. Nothing pinned that, and it is not
//! observable at all in a table whose caching is off.
//!
//! The rows differ along what the rule generalises over: the TTL the authorizer was created with
//! (the member left out, which is the documented default; `0`, which disables caching; `1`, the
//! shortest span that enables it; `300`, the default stated; and `3600`, "the maximum value"),
//! WHAT each request presents at the identity source (the pool's own identity token, nothing at
//! all, the header carrying nothing, a value that is no token behind the RFC 6750 bearer scheme,
//! and a verifiable identity token of a SECOND pool the authorizer does not name), and WHERE in
//! the sequence the request sits — every gate is driven admitted-first, so a held admission
//! would answer the four refusals that follow it, and admitted LAST again, so a held refusal
//! would answer that one. Whether the member itself is admitted at a value outside its published
//! range is the create's own question and belongs to the authorizer-write suites, not here.
//!
//! What the backend RAN is read where a client reads it: the function's own default log group,
//! "a default log group named `/aws/lambda/<function name>`" (`LoggingConfig$LogGroup`), through
//! `FilterLogEvents`. One line per admitted request and none for any refused one is what makes
//! "the integration was never performed" an observation rather than an assumption.

use std::io::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for and every ARN names.
const REGION: &str = "us-east-1";

/// The stage the api is deployed to.
const STAGE: &str = "live";

/// The function every gated method fronts, and the handler its package declares.
const FUNCTION: &str = "cognito-held-result-backend";
const HANDLER: &str = "lambda_function.lambda_handler";

/// The role the created function names. No IAM store is mounted here, so it is a value the
/// create carries rather than a record this suite relies on — and a role nothing is known about
/// withholds no log write.
const ROLE: &str = "arn:aws:iam::000000000000:role/lambda-exec";

/// How long one invocation is given, as the function's own `Timeout`: well past what a run needs
/// on any host, because what is under test is the gate's decision rather than how fast an
/// interpreter gets through the handler.
const FUNCTION_TIMEOUT: u64 = 120;

/// The pool whose tokens every authorizer here accepts, the second pool none of them names, the
/// user who signs in to each, and the permanent password those sign-ins use — a value written
/// for this suite and used nowhere else, which satisfies a pool's default password policy.
const ACCEPTED_POOL: &str = "cognito-held-result-pool";
const FOREIGN_POOL: &str = "cognito-held-result-other-pool";
const USERNAME: &str = "held-result-user";
const GOOD_PASSWORD: &str = "Str0ng-Passw0rd!";

/// The header every authorizer declares as its identity source, and the query parameter each
/// request carries its own marker in — which is what the handler prints, so one logged line
/// names the request that produced it.
const TOKEN_HEADER: &str = "Authorization";
const MARKER_PARAMETER: &str = "marker";

/// What the gate owes a request that authorized nobody: the status, the body's one member and
/// its fixed sentence, and the class the endpoint names it in.
const UNAUTHORIZED: u16 = 401;
const MESSAGE_MEMBER: &str = "message";
const UNAUTHORIZED_MESSAGE: &str = "Unauthorized";
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";
const UNAUTHORIZED_EXCEPTION: &str = "UnauthorizedException";

/// The sentence the `API_CONFIGURATION_ERROR` / `AUTHORIZER_CONFIGURATION_ERROR` gateway
/// responses carry: the `500` that must never answer a question about a presented token.
const CONFIGURATION_ERROR: &str = "Internal server error";

/// The line the backend prints, which is what a run of it leaves in its own log group, and the
/// record the runtime opens every run's log with.
const BACKEND_MARKER: &str = "BACKEND-INVOKED";
const START_RECORD: &str = "START RequestId: ";

/// A value that is no token at all, as a client presenting a string it took for one sends it.
const NOT_A_TOKEN: &str = "not-a-real-jwt.at.all";

/// How long work another service's clock owes — a created function reaching `Active`, a run's
/// log reaching its group — is waited for, and how long between two looks. Generous on purpose,
/// and on the CONDITION rather than on a span, so a loaded host never decides the outcome.
const BUDGET: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// The handler every gated method fronts. It PRINTS the marker the request carried — so a run of
/// it leaves that line in its own log group — and answers a proxy envelope naming that marker and
/// the subject the gate published for the admitted token, so an answer served from a HELD result
/// would be visible as an envelope naming another request's marker.
const BACKEND_HANDLER: &str = r#"
import json


def lambda_handler(event, context):
    marker = (event.get("queryStringParameters") or {}).get("marker") or "no-marker"
    print("BACKEND-INVOKED " + marker)
    authorizer = (event.get("requestContext") or {}).get("authorizer") or {}
    claims = authorizer.get("claims") or {}
    return {
        "statusCode": 200,
        "headers": {"Content-Type": "application/json"},
        "body": json.dumps({"ran": marker, "sub": claims.get("sub", "")}),
    }
"#;

/// One answered in-process request: its status, the class its headers named and its body.
struct Answered {
    status: u16,
    error_type: String,
    body: Value,
    text: String,
}

impl Answered {
    /// What an assertion reports about an answer: its status and the body verbatim.
    fn summary(&self) -> String {
        format!("HTTP {} with {:?}", self.status, self.text)
    }

    /// The `message` member of the body, or the empty string where there is none.
    fn message(&self) -> &str {
        self.body
            .get(MESSAGE_MEMBER)
            .and_then(Value::as_str)
            .unwrap_or_default()
    }
}

/// The four services this rule spans, over ONE engine, as `core/router/src/lib.rs` mounts them:
/// the pools whose key sets the gate reads are the pools this suite mints, the function the
/// admitted requests reach is the function it creates, and the group a run's log lands in is the
/// group it reads.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The fixture exercises the services, not SigV4: its control-plane calls carry a credential
    // scope so the router can name the target service, and an invoke of a deployed stage carries
    // no credential at all, as a client of a published invoke URL sends none.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_apigateway_backplanecontrolservice::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` whose credential scope names `signing_name`, which is what routes the
/// request while verification is off.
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
    let error_type = parts
        .headers
        .get(ERROR_TYPE_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let text = String::from_utf8_lossy(&body).to_string();
    Answered {
        status: parts.status.as_u16(),
        error_type,
        body: serde_json::from_slice(&body).unwrap_or(Value::Null),
        text,
    }
}

/// One API Gateway control-plane call that has to be accepted with `expected`.
async fn apigw(
    router: &MultiServiceRouter,
    what: &str,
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
        answered.status, expected,
        "setup {what:?}: expected HTTP {expected} from {method} {path}, got {}",
        answered.summary()
    );
    answered.body
}

/// One awsJson1_1 call to the Amazon Cognito user pools service, which must succeed.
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
        "setup cognito-idp {operation}: expected HTTP 200, got {}",
        answered.summary()
    );
    answered.body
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
    (answered.status, answered.body)
}

/// One CloudWatch Logs call over its `awsJson1_1` wire, answered as it arrived.
async fn logs(router: &MultiServiceRouter, operation: &str, body: Value) -> Answered {
    dispatch(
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
    .await
}

/// A required non-empty string member of a response body.
fn member(what: &str, body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| panic!("setup {what:?}: must carry a non-empty {name:?}, got {body}"))
}

/// A .zip deployment package holding `source` as the module the handler names, written in memory
/// the way a caller uploads one.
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

/// One pool's sign-in: the pool's ARN, the identity token of that sign-in and the subject the
/// pool holds for the user who signed in.
struct SignedIn {
    pool_arn: String,
    id_token: String,
    subject: String,
}

/// Mint the pool `pool_name`, an app client and one confirmed user, and sign that user in — so
/// the token the rows present is one the pool ITSELF minted and signed.
async fn signed_in_user(router: &MultiServiceRouter, pool_name: &str) -> SignedIn {
    let pool = cognito(router, "CreateUserPool", &json!({ "PoolName": pool_name })).await;
    let pool_id = member("CreateUserPool", &pool["UserPool"], "Id");
    let pool_arn = member("CreateUserPool", &pool["UserPool"], "Arn");
    let client = cognito(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": pool_id,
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
        &json!({ "UserPoolId": pool_id, "Username": USERNAME }),
    )
    .await;
    cognito(
        router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": pool_id,
            "Username": USERNAME,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    let authenticated = cognito(
        router,
        "AdminInitiateAuth",
        &json!({
            "UserPoolId": pool_id,
            "ClientId": client_id,
            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await;
    let id_token = member(
        "AdminInitiateAuth",
        &authenticated["AuthenticationResult"],
        "IdToken",
    );
    let user = cognito(
        router,
        "AdminGetUser",
        &json!({ "UserPoolId": pool_id, "Username": USERNAME }),
    )
    .await;
    let subject = user["UserAttributes"]
        .as_array()
        .and_then(|attributes| {
            attributes
                .iter()
                .find(|attribute| attribute.get("Name").and_then(Value::as_str) == Some("sub"))
        })
        .map(|attribute| member("AdminGetUser", attribute, "Value"))
        .expect("the created user's own subject attribute");
    SignedIn {
        pool_arn,
        id_token,
        subject,
    }
}

/// Poll `GetFunctionConfiguration` until Lambda first reports the function `Active`.
///
/// The span a created function spends `Pending` is that service's own, so nothing here sleeps a
/// fixed span on its behalf.
async fn wait_until_active(router: &MultiServiceRouter) {
    let deadline = Instant::now() + BUDGET;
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

/// The group a run of the backend logs to.
fn backend_group() -> String {
    format!("/aws/lambda/{FUNCTION}")
}

/// The modelled refusal CloudWatch Logs answers a read of a group it does not hold — the only
/// non-success this read may meet, because a group no run has created yet is not served at all.
const ABSENT_GROUP: &str = "ResourceNotFoundException";

/// Every message `FilterLogEvents` reports for the backend's own group, each as the RECORD's own
/// text.
///
/// A group no run has created yet is REFUSED as the missing group it is, which reads here as the
/// no messages it is; any OTHER non-success is a read this suite cannot draw an absence from, so
/// it fails the suite with the answer rather than passing it off as nothing logged.
async fn delivered(router: &MultiServiceRouter) -> Vec<String> {
    let group = backend_group();
    let answered = logs(router, "FilterLogEvents", json!({ "logGroupName": group })).await;
    if answered.status != 200 {
        // The class the answer named, however it named it: an `awsJson1_1` error body carries the
        // shape in `__type` and the answer names it in its own header too, either of which may
        // qualify the shape with a namespace or a trailing URL.
        let names_absent_group = |value: &str| {
            value
                .rsplit('#')
                .next()
                .is_some_and(|shape| shape.split(':').next() == Some(ABSENT_GROUP))
        };
        let in_body = answered
            .body
            .get("__type")
            .and_then(Value::as_str)
            .is_some_and(names_absent_group);
        assert!(
            in_body || names_absent_group(&answered.error_type),
            "expected a read of {group:?} to be answered, or refused as the group no run has \
             created yet, got {}",
            answered.summary()
        );
        return Vec::new();
    }
    answered
        .body
        .get("events")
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

/// Look at the backend's group until it holds `line`, or until the budget passes.
///
/// A wait on the CONDITION: the delivery of a run's log is another service's work, and this suite
/// is not graded on how fast it happens.
async fn awaited_line(router: &MultiServiceRouter, line: &str) -> bool {
    let deadline = Instant::now() + BUDGET;
    loop {
        if delivered(router)
            .await
            .iter()
            .any(|message| message.contains(line))
        {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// One gated method of the api: the result TTL its OWN authorizer carries, and the resource the
/// requests about it are addressed at.
struct Gate {
    case: &'static str,
    /// `authorizerResultTtlInSeconds` as the create states it, and `None` for a create that
    /// leaves the member out — the configuration whose TTL is the documented default of 300.
    ttl: Option<i64>,
    path: &'static str,
}

/// The gates, spanning the member's published values: left out (the default in force), `0`
/// ("authorization caching is disabled"), `1` (the shortest span that enables it), `300` (the
/// default, stated) and `3600` ("the maximum value").
const GATES: &[Gate] = &[
    Gate {
        case: "an authorizer created with no authorizerResultTtlInSeconds at all",
        ttl: None,
        path: "default-ttl",
    },
    Gate {
        case: "an authorizer whose caching is disabled",
        ttl: Some(0),
        path: "no-caching",
    },
    Gate {
        case: "an authorizer caching for the shortest span that caches at all",
        ttl: Some(1),
        path: "shortest-caching",
    },
    Gate {
        case: "an authorizer stating the documented default span",
        ttl: Some(300),
        path: "stated-default",
    },
    Gate {
        case: "an authorizer caching for the published maximum",
        ttl: Some(3600),
        path: "maximum-caching",
    },
];

/// WHICH value one request presents at the authorizer's identity source.
#[derive(Debug, Clone, Copy)]
enum Presented {
    /// The identity token the accepted pool minted.
    IdToken,
    /// No `Authorization` header at all.
    Nothing,
    /// The header, carrying nothing.
    Empty,
    /// A value that is no token, behind the RFC 6750 bearer scheme.
    BearerNotAToken,
    /// The identity token of the SECOND pool, which no authorizer here names: a token that
    /// verifies against its own issuer and authorizes nobody at this gate.
    ForeignIdToken,
}

/// One request of the sequence every gate is driven through: what it presents, and whether the
/// gate hands it to the integration.
struct Step {
    case: &'static str,
    presented: Presented,
    /// Whether the method's function RUNS for this request.
    runs: bool,
}

/// The sequence, in order. The admitted request comes FIRST, so a held admission would answer
/// each refusal after it, and LAST, so a held refusal would answer it.
const STEPS: &[Step] = &[
    Step {
        case: "the pool's own identity token, the first request of the sequence",
        presented: Presented::IdToken,
        runs: true,
    },
    Step {
        case: "no Authorization header at all, straight after an admitted token",
        presented: Presented::Nothing,
        runs: false,
    },
    Step {
        case: "an Authorization header carrying nothing",
        presented: Presented::Empty,
        runs: false,
    },
    Step {
        case: "a value that is no token, behind the bearer scheme",
        presented: Presented::BearerNotAToken,
        runs: false,
    },
    Step {
        case: "another pool's identity token, which this authorizer does not name",
        presented: Presented::ForeignIdToken,
        runs: false,
    },
    Step {
        case: "the pool's own identity token again, after four refusals",
        presented: Presented::IdToken,
        runs: true,
    },
];

/// The whole wiring, as a client scripts it: the function and the grant that admits its
/// invocation, one `COGNITO_USER_POOLS`-gated `GET` per gate in front of it, and a deployment
/// naming the stage. Answers the api id.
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
                    .encode(package(BACKEND_HANDLER)),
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
        Some(json!({ "name": "cognito-gate-holds-no-result" })),
        201,
    )
    .await;
    let root = member("CreateRestApi", &api, "rootResourceId");
    let api = member("CreateRestApi", &api, "id");

    for gate in GATES {
        let case = gate.case;
        let mut authorizer_body = json!({
            "name": format!("pool-gate-{}", gate.path),
            "type": "COGNITO_USER_POOLS",
            // "A list of the Amazon Cognito user pool ARNs for the COGNITO_USER_POOLS
            // authorizer" (`Authorizer$providerARNs`): the one pool whose tokens this gate
            // accepts.
            "providerARNs": [pool_arn],
            // "The identity source for which authorization is requested"
            // (`Authorizer$identitySource`): the request header the token travels in, and the
            // parameter a held result is keyed by.
            "identitySource": format!("method.request.header.{TOKEN_HEADER}"),
        });
        // A gate whose TTL is left out is the create a client makes when it never thinks about
        // caching at all, and the one whose default this suite is about.
        if let Some(ttl) = gate.ttl {
            authorizer_body["authorizerResultTtlInSeconds"] = json!(ttl);
        }
        let authorizer = apigw(
            router,
            "CreateAuthorizer",
            "POST",
            &format!("/restapis/{api}/authorizers"),
            Some(authorizer_body),
            201,
        )
        .await;
        let authorizer = member("CreateAuthorizer", &authorizer, "id");
        let resource = apigw(
            router,
            "CreateResource",
            "POST",
            &format!("/restapis/{api}/resources/{root}"),
            Some(json!({ "pathPart": gate.path })),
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
        // The gate's own authorizer is read back, so what the rows below are driven against is
        // the authorizer this emulator stored rather than the one the create asked for.
        let stored = apigw(
            router,
            "GetAuthorizer",
            "GET",
            &format!("/restapis/{api}/authorizers/{authorizer}"),
            None,
            200,
        )
        .await;
        assert_eq!(
            stored.get("type").and_then(Value::as_str),
            Some("COGNITO_USER_POOLS"),
            "setup {case:?}: expected the stored authorizer to be a user-pool one, got {stored}"
        );
    }

    // "Grants a principal permission to use a function" (`AddPermission`), scoped by the
    // `aws:SourceArn` a deployment of a WHOLE api is granted under: every stage and every method
    // of this api, which is every gate above.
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

/// RULE: a `COGNITO_USER_POOLS` authorizer decides every request from what that request presents
/// at its identity source, so no result it is allowed to hold — at the default TTL, at the
/// published maximum, or at any span between — answers a request presenting something else: the
/// admitted token is served the integration's own envelope, everything else is answered `401`
/// `{"message":"Unauthorized"}` with the backend never run, in either order.
#[tokio::test]
async fn a_held_authorizer_result_never_answers_a_request_presenting_another_value() {
    let router = emulator();

    // The pool every authorizer here lists, and a second pool none of them does: a token the
    // second minted is a verifiable token of an issuer these gates do not accept.
    let accepted = signed_in_user(&router, ACCEPTED_POOL).await;
    let foreign = signed_in_user(&router, FOREIGN_POOL).await;
    let api = deployed(&router, &accepted.pool_arn).await;

    let bearer_not_a_token = format!("Bearer {NOT_A_TOKEN}");
    let host = format!("{api}.execute-api.{REGION}.amazonaws.com");
    let mut ran: Vec<String> = Vec::new();
    let mut refused: Vec<String> = Vec::new();

    for gate in GATES {
        for (index, step) in STEPS.iter().enumerate() {
            let case = format!("{} \u{2014} {}", gate.case, step.case);
            // Each request carries its OWN marker, so a line in the group names the request that
            // produced it and an envelope naming another request's marker is an answer that was
            // not computed for this one.
            let marker = format!("{}-{index}", gate.path);
            let presented: Option<&str> = match step.presented {
                Presented::IdToken => Some(&accepted.id_token),
                Presented::Nothing => None,
                Presented::Empty => Some(""),
                Presented::BearerNotAToken => Some(&bearer_not_a_token),
                Presented::ForeignIdToken => Some(&foreign.id_token),
            };
            let mut headers: Vec<(&str, &str)> = Vec::new();
            if let Some(value) = presented {
                headers.push((TOKEN_HEADER, value));
            }
            let path = format!("/{STAGE}/{}?{MARKER_PARAMETER}={marker}", gate.path);
            let answered = dispatch(&router, "GET", &host, &path, &headers, Bytes::new()).await;

            // Whatever the gate decided, a question about a presented value is never answered as
            // a fault of the gate itself.
            assert!(
                !(500..600).contains(&answered.status),
                "case {case:?}: expected a decision about the presented value, got {}",
                answered.summary()
            );
            assert_ne!(
                answered.message(),
                CONFIGURATION_ERROR,
                "case {case:?}: expected no configuration-error sentence, got {}",
                answered.summary()
            );

            if step.runs {
                assert_eq!(
                    answered.status, 200,
                    "case {case:?}: expected the integration's own HTTP 200, got {}",
                    answered.summary()
                );
                assert_eq!(
                    answered.body,
                    json!({ "ran": marker, "sub": accepted.subject }),
                    "case {case:?}: expected the handler's envelope naming this request's \
                     marker {marker:?} and the admitted token's subject, got {}",
                    answered.summary()
                );
                ran.push(marker);
                continue;
            }
            assert_eq!(
                answered.status, UNAUTHORIZED,
                "case {case:?}: expected HTTP {UNAUTHORIZED}, got {}",
                answered.summary()
            );
            assert_eq!(
                answered.body,
                json!({ MESSAGE_MEMBER: UNAUTHORIZED_MESSAGE }),
                "case {case:?}: expected the fixed refusal body, got {}",
                answered.summary()
            );
            assert_eq!(
                answered.error_type, UNAUTHORIZED_EXCEPTION,
                "case {case:?}: expected {ERROR_TYPE_HEADER:?} to name \
                 {UNAUTHORIZED_EXCEPTION:?}, got {:?}",
                answered.error_type
            );
            refused.push(marker);
        }
    }

    // What the backend's own group holds once every request has been answered: the last admitted
    // run's line is waited for, which is what makes the absences below absences of a group that
    // is known to be taking lines.
    let last_admitted = ran
        .last()
        .map(|marker| format!("{BACKEND_MARKER} {marker}"))
        .expect("the table drives at least one admitted request");
    assert!(
        awaited_line(&router, &last_admitted).await,
        "expected the admitted request's own line {last_admitted:?} in {:?}, got {:?}",
        backend_group(),
        delivered(&router).await
    );

    let held = delivered(&router).await;
    let framed = held
        .iter()
        .filter(|message| message.starts_with(START_RECORD))
        .count();
    assert_eq!(
        framed,
        ran.len(),
        "expected one framed run in {:?} per admitted request ({}), got {framed} among {held:?}",
        backend_group(),
        ran.len()
    );
    for marker in &ran {
        let printed = format!("{BACKEND_MARKER} {marker}");
        let runs = held
            .iter()
            .filter(|message| message.contains(printed.as_str()))
            .count();
        assert_eq!(
            runs, 1,
            "case {marker:?}: expected exactly one run of the backend for an admitted request, \
             got {runs} line(s) among {held:?}"
        );
    }
    for marker in &refused {
        let printed = format!("{BACKEND_MARKER} {marker}");
        assert!(
            !held.iter().any(|message| message.contains(printed.as_str())),
            "case {marker:?}: a refused request must never reach the integration, yet {printed:?} \
             is in {:?}: {held:?}",
            backend_group()
        );
    }
}
