// SPDX-License-Identifier: CC0-1.0

//! What a `REQUEST`-authorized method of a deployed stage answers when its authorizer's decision
//! is a function of a value another service HOLDS, and that value is replaced underneath it.
//!
//! THE RULE UNDER TEST, one level above the recorded case:
//!
//! > A request to a deployed method whose `authorizationType` is `CUSTOM` is decided by the policy
//! > the Lambda function of its `Authorizer` returned for THIS request, evaluated against the ARN
//! > of the method addressed — so where that function reads another service's current state, every
//! > request is decided against the state as it stands when the function runs, with no value the
//! > gateway carries over. A document whose `Deny` matches the method is refused `403` through the
//! > `ACCESS_DENIED` gateway response, whose body is the gateway's own fixed sentence for that
//! > class in full — `User is not authorized to access this resource with an explicit deny in an
//! > identity-based policy` — with no part of the request in it and nothing appended to it, and an
//! > `Allow` of that method hands the request to the method's integration.
//!
//! What grounds the clause: an authorizer "returns an IAM policy" with no `Principal` of its own,
//! so the document is evaluated as an IDENTITY-BASED one and a `Deny` matched in it is an explicit
//! deny in a document of that class, which is the class the clause names. The sentence is entirely
//! fixed text: the caller is whoever the authorizer's `principalId` says and the document is that
//! function's return value, so the refusal can name neither a principal, nor the action, nor a
//! document of the account — which is what tells this class from the request-authorization
//! sentence of an `AWS_IAM`-authorized method.
//!
//! The rows differ along what the rule generalises over: WHICH value the request presents at the
//! authorizer's `identitySource` (the one the secret's `AWSCURRENT` version holds, the one the
//! version before it held, the one two writes back, a value no version ever held, the current one
//! with its last character cut off, and the current one upper-cased) and HOW MANY writes the
//! secret has taken (the value the create staked, and the two values later writes staked, each of
//! which demotes the version `AWSCURRENT` was on to `AWSPREVIOUS`). The recorded case that filed
//! the issue — a wrong key, and a key that was accepted until the secret moved on — is two of
//! these rows. Nothing is HELD between requests (`authorizerResultTtlInSeconds` of 0, "if it
//! equals 0, authorization caching is disabled"), so each row is decided by its own run of the
//! function and a stale decision cannot be mistaken for a fresh one.
//!
//! Why it matters: the body is all a client of a gated stage gets. Half of the sentence does not
//! say which refusal class this is, so a client — or a rotation-sensitive test — cannot tell the
//! explicit deny of an authorizer's document from the gateway's other `403` texts.
//!
//! Only a cross-service suite can pin this: the api, the authorizer record, the method and the
//! stage are API Gateway's, the authorizer's function and the grant admitting its invocation are
//! AWS Lambda's, and the value the decision turns on is Secrets Manager's — all three on ONE
//! engine, as `core/router/src/lib.rs` mounts them.

use std::io::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for and every ARN names.
const REGION: &str = "us-east-1";

/// The stage the api is deployed to, and the resource path of its one protected method.
const STAGE: &str = "live";
const RESOURCE_PATH: &str = "secure";

/// The function the authorizer names, and the handler its package declares.
const FUNCTION: &str = "secret-key-authorizer";
const HANDLER: &str = "lambda_function.lambda_handler";

/// The role the created function names: a role of ANOTHER account, which this emulator's IAM is
/// not the one to answer about, so Lambda's own create serves it rather than a record this suite
/// would have to provision.
const ROLE: &str = "arn:aws:iam::123456789012:role/lambda-exec";

/// The secret the authorizer reads, and the member its JSON value holds the key under.
const SECRET_NAME: &str = "secret-key-authorizer/app-key";

/// The header the authorizer declares as its `identitySource`, which is also the member of the
/// secret's JSON document the accepted value lives under.
const IDENTITY_HEADER: &str = "x-app-key";

/// The environment variables the function is told WHICH secret and which header to read by, so
/// neither is written into its source.
const SECRET_VARIABLE: &str = "APP_KEY_SECRET_ID";
const HEADER_VARIABLE: &str = "APP_KEY_HEADER";

/// The three values the secret holds over this suite's life, in the order it holds them: the one
/// the create staked, and the ones the two later writes stake.
const STAKED_VALUES: &[&str] = &["first-app-key", "second-app-key", "third-app-key"];

/// A value no version of the secret ever holds.
const FOREIGN_VALUE: &str = "an-app-key-no-version-holds";

/// The staging labels Secrets Manager keeps the two readable versions under: "Secrets Manager
/// uses staging labels to keep track of different versions during the rotation process"
/// (`GetSecretValueRequest$VersionStage`).
const CURRENT: &str = "AWSCURRENT";
const PREVIOUS: &str = "AWSPREVIOUS";

/// How long this suite waits for another service's own clock-owed work to become observable (a
/// created function becoming `Active`), and how often it looks. Generous: the wait is on the
/// CONDITION, and nothing here is graded on how fast the host runs.
const WAIT: Duration = Duration::from_secs(30);
const LOOK: Duration = Duration::from_millis(50);

/// The body the `MOCK` integration behind the gated method answers an admitted call with.
const ADMITTED_BODY: &str = r#"{"admitted":true}"#;

/// The status API Gateway refuses an authorized-but-not-admitted call at.
const REFUSED_STATUS: u16 = 403;

/// The member an authorization refusal states its sentence under.
const MESSAGE_MEMBER: &str = "Message";

/// The WHOLE sentence a call the returned policy explicitly DENIES is refused with: the gateway's
/// own sentence for the class, closed by the clause naming the identity-based class of the
/// document the authorizer returned.
const EXPLICIT_DENY: &str = "User is not authorized to access this resource with an explicit deny \
                             in an identity-based policy";

/// Fragments of the OTHER `403` classes, none of which belongs to an authorizer's refusal: the
/// request-authorization sentence of an `AWS_IAM`-authorized method names the principal, the
/// action and the document that withheld it, and the bare gateway sentence is what a document
/// that merely fails to allow the invoke earns. Every refused row asserts their absence, so a
/// truncated sentence or one worded from a policy evaluator's vocabulary fails here.
const FOREIGN_FRAGMENTS: &[&str] = &[
    "is not authorized to perform",
    "on resource:",
    "resource-based policy",
    "permissions boundary",
    "session policy",
    "execute-api:Invoke",
    SECRET_NAME,
    IDENTITY_HEADER,
];

/// The authorizer's function: it reads the key the account currently holds — on every run, so a
/// write to the secret is seen by the next request rather than by the next cold start — and
/// returns a document that allows the invoked method exactly when the presented value equals it.
/// Every resource it names is built from the event's own `methodArn`, so no row carries an id of
/// this run.
const AUTHORIZER_SOURCE: &str = r#"
import json
import os

import boto3

SECRETS = boto3.client("secretsmanager")
SECRET_ID = os.environ["APP_KEY_SECRET_ID"]
HEADER = os.environ["APP_KEY_HEADER"]


def lambda_handler(event, context):
    presented = ""
    for name, value in (event.get("headers") or {}).items():
        if name.lower() == HEADER:
            presented = value
    held = json.loads(SECRETS.get_secret_value(SecretId=SECRET_ID)["SecretString"])
    effect = "Allow" if presented == held[HEADER] else "Deny"
    return {
        "principalId": "app-client",
        "policyDocument": {
            "Version": "2012-10-17",
            "Statement": [
                {
                    "Action": "execute-api:Invoke",
                    "Effect": effect,
                    "Resource": event["methodArn"],
                }
            ],
        },
    }
"#;

/// WHICH value a row presents at the identity source, resolved against the values the secret has
/// been given so far (oldest first).
#[derive(Debug, Clone, Copy)]
enum Presented {
    /// The value the secret's `AWSCURRENT` version holds.
    Current,
    /// The value the version `AWSCURRENT` was taken from holds — a key that was accepted until
    /// the last write.
    Superseded,
    /// The value the oldest version holds, which is two writes behind.
    Oldest,
    /// A value no version of the secret has ever held.
    Foreign,
    /// The current value with its last character cut off.
    TruncatedCurrent,
    /// The current value upper-cased.
    UpperCasedCurrent,
}

impl Presented {
    /// The header value a row sends, given the values staked so far, oldest first.
    fn value(self, staked: &[&str]) -> String {
        let current = *staked.last().expect("the create staked a value");
        match self {
            Self::Current => current.to_string(),
            Self::Superseded => staked[staked.len().saturating_sub(2)].to_string(),
            Self::Oldest => staked[0].to_string(),
            Self::Foreign => FOREIGN_VALUE.to_string(),
            Self::TruncatedCurrent => {
                let mut truncated = current.to_string();
                truncated.pop();
                truncated
            }
            Self::UpperCasedCurrent => current.to_uppercase(),
        }
    }
}

/// One request: what it presents, and whether the policy the function returns for it admits the
/// method.
struct Row {
    case: &'static str,
    presented: Presented,
    admitted: bool,
}

/// One beat of the secret's life: the write that opens it (`None` for the value the create
/// staked), and the requests made while it holds that value.
struct Beat {
    case: &'static str,
    /// Whether the beat opens with a `PutSecretValue` staking the next of [`STAKED_VALUES`].
    writes: bool,
    rows: &'static [Row],
}

const BEATS: &[Beat] = &[
    Beat {
        case: "the value the create staked",
        writes: false,
        rows: &[
            Row {
                case: "the key the account holds",
                presented: Presented::Current,
                admitted: true,
            },
            Row {
                case: "a key no version holds",
                presented: Presented::Foreign,
                admitted: false,
            },
            Row {
                case: "the held key with its last character cut off",
                presented: Presented::TruncatedCurrent,
                admitted: false,
            },
            Row {
                case: "the held key upper-cased",
                presented: Presented::UpperCasedCurrent,
                admitted: false,
            },
        ],
    },
    Beat {
        case: "one write later",
        writes: true,
        rows: &[
            Row {
                case: "the key the write staked",
                presented: Presented::Current,
                admitted: true,
            },
            Row {
                case: "the key that was accepted until the write",
                presented: Presented::Superseded,
                admitted: false,
            },
            Row {
                case: "a key no version holds, after one write",
                presented: Presented::Foreign,
                admitted: false,
            },
        ],
    },
    Beat {
        case: "two writes later",
        writes: true,
        rows: &[
            Row {
                case: "the key the second write staked",
                presented: Presented::Current,
                admitted: true,
            },
            Row {
                case: "the key that was accepted until the second write",
                presented: Presented::Superseded,
                admitted: false,
            },
            Row {
                case: "the key the create staked, two writes back",
                presented: Presented::Oldest,
                admitted: false,
            },
        ],
    },
];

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

    /// The sentence an authorization refusal states, empty when the body carries none.
    fn message(&self) -> String {
        self.json()
            .get(MESSAGE_MEMBER)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// The three services this rule spans, over ONE engine, as `core/router/src/lib.rs` mounts them.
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
        service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` whose credential scope names `signing_name`, which is what routes the
/// request. The signature itself is never checked here.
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
        "setup {case:?}: expected HTTP {expected} from {method} {path}, got {} with {:?}",
        answered.status,
        answered.text()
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

/// One Secrets Manager call over its `awsJson1_1` wire that has to be accepted, answering its
/// body — the same wire a client writes and reads the account's secrets over, so the value the
/// authorizer's function reads is the one this suite really stored.
async fn secrets(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    let answered = dispatch(
        router,
        "POST",
        &format!("secretsmanager.{REGION}.amazonaws.com"),
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1"),
            ("authorization", &authorization("secretsmanager")),
            ("x-amz-target", &format!("secretsmanager.{operation}")),
        ],
        Bytes::from(body.to_string()),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "setup {case:?}: expected HTTP 200 from Secrets Manager {operation}, got {} with {:?}",
        answered.status,
        answered.text()
    );
    answered.json()
}

/// The `ClientRequestToken` the `index`th write of the secret names the version it creates by: "you
/// must generate a ClientRequestToken and include it in the request"
/// (`CreateSecretRequest$ClientRequestToken`), and that token IS the version's id. Inside the
/// modelled 32..64 length bound of `ClientRequestTokenType`.
fn version_token(index: usize) -> String {
    format!("secret-key-authorizer-version-{index:0>6}")
}

/// The JSON document the secret holds `value` as — the shape a client keeps an application key
/// in, read back by the member the identity source is named after.
fn secret_document(value: &str) -> String {
    json!({ IDENTITY_HEADER: value }).to_string()
}

/// One request to the api's own invoke endpoint, presenting `key` at the identity source and no
/// credential, as a client of a custom-authorized method sends none.
async fn invoke(router: &MultiServiceRouter, api: &str, key: &str) -> Answered {
    dispatch(
        router,
        "GET",
        &format!("{api}.execute-api.{REGION}.amazonaws.com"),
        &format!("/{STAGE}/{RESOURCE_PATH}"),
        &[(IDENTITY_HEADER, key)],
        Bytes::new(),
    )
    .await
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

/// The member `name` of a JSON object, as text.
fn member(case: &str, body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("setup {case:?}: no {name:?} in {body}"))
        .to_string()
}

/// Create the secret with the first of [`STAKED_VALUES`] and answer its ARN.
async fn created_secret(router: &MultiServiceRouter) -> String {
    let created = secrets(
        router,
        "CreateSecret",
        "CreateSecret",
        json!({
            "Name": SECRET_NAME,
            "ClientRequestToken": version_token(0),
            "SecretString": secret_document(STAKED_VALUES[0]),
        }),
    )
    .await;
    member("CreateSecret", &created, "ARN")
}

/// Create the authorizer's function, with the secret it reads handed to it as its own
/// environment, and answer its ARN once Lambda reports it `Active`.
async fn created_function(router: &MultiServiceRouter, secret_arn: &str) -> String {
    let (status, created) = lambda(
        router,
        "POST",
        "/2015-03-31/functions",
        Some(json!({
            "FunctionName": FUNCTION,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Environment": {
                "Variables": {
                    SECRET_VARIABLE: secret_arn,
                    HEADER_VARIABLE: IDENTITY_HEADER,
                },
            },
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(AUTHORIZER_SOURCE)),
            },
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup CreateFunction: expected HTTP 201, got {status} with {created}"
    );
    let arn = member("CreateFunction", &created, "FunctionArn");
    let deadline = Instant::now() + WAIT;
    loop {
        let (_, configuration) = lambda(
            router,
            "GET",
            &format!("/2015-03-31/functions/{FUNCTION}/configuration"),
            None,
        )
        .await;
        if configuration.get("State").and_then(Value::as_str) == Some("Active") {
            return arn;
        }
        assert!(
            Instant::now() < deadline,
            "setup CreateFunction: the function never became Active, last read {configuration}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// Stand the whole wiring up: the secret, the authorizer's function and the grant admitting its
/// invocation, the api with one `CUSTOM`-authorized `GET` behind a `MOCK` integration, and the
/// deployment to [`STAGE`]. Answers the api's id.
async fn deployed(router: &MultiServiceRouter) -> String {
    let secret_arn = created_secret(router).await;
    let function_arn = created_function(router, &secret_arn).await;

    let api = apigw(
        router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": "secret-key-request-authorizer" })),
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
            "name": "app-key-authorizer",
            "type": "REQUEST",
            "authorizerUri": format!(
                "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/{function_arn}/\
                 invocations"
            ),
            "identitySource": format!("method.request.header.{IDENTITY_HEADER}"),
            // Nothing is HELD, so each row's own invocation decides it: the rows differ in what
            // the request presents and in what the account holds, not in what a cache kept.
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
            "StatementId": "apigateway-invoke-the-authorizer",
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
        Some(json!({ "authorizationType": "CUSTOM", "authorizerId": authorizer })),
        201,
    )
    .await;
    // A `MOCK` integration, so what an ADMITTED call is answered with is the api's own records
    // and nothing else: the decision is the only thing the rows vary.
    apigw(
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
        Some(json!({ "responseTemplates": { "application/json": ADMITTED_BODY } })),
        201,
    )
    .await;

    let deployment = apigw(
        router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "description": "the snapshot the stage serves" })),
        201,
    )
    .await;
    let deployment = member("CreateDeployment", &deployment, "id");
    apigw(
        router,
        "CreateStage",
        "POST",
        &format!("/restapis/{api}/stages"),
        Some(json!({ "stageName": STAGE, "deploymentId": deployment })),
        201,
    )
    .await;
    api
}

/// Stake the `index`th of [`STAKED_VALUES`] as the secret's new `AWSCURRENT` value, and read the
/// two labels back through Secrets Manager's own `GetSecretValue` — so the beat's rows are driven
/// against a secret whose owner reports the new value as current and the one it replaced as
/// previous, rather than against this suite's belief about the write.
async fn staked(router: &MultiServiceRouter, case: &str, index: usize) {
    secrets(
        router,
        case,
        "PutSecretValue",
        json!({
            "SecretId": SECRET_NAME,
            "ClientRequestToken": version_token(index),
            "SecretString": secret_document(STAKED_VALUES[index]),
        }),
    )
    .await;
    for (stage, expected) in [
        (CURRENT, STAKED_VALUES[index]),
        (PREVIOUS, STAKED_VALUES[index - 1]),
    ] {
        let held = secrets(
            router,
            case,
            "GetSecretValue",
            json!({ "SecretId": SECRET_NAME, "VersionStage": stage }),
        )
        .await;
        let held = member(case, &held, "SecretString");
        assert_eq!(
            held,
            secret_document(expected),
            "setup {case:?}: expected {stage} to hold {:?}, got {held:?}",
            secret_document(expected)
        );
    }
}

/// RULE: every request to the `CUSTOM`-authorized method is decided by the policy its authorizer's
/// function returns for THAT request — so the value the account currently holds decides it, and a
/// value the secret has moved on from is refused `403` with the gateway's explicit-deny sentence
/// in full, while the value it now holds is served by the method's integration.
#[tokio::test]
async fn an_authorizer_decides_each_request_against_the_held_key() {
    let router = emulator();
    let api = deployed(&router).await;
    // The document the refusal's own gateway response renders, under the one LF the endpoint
    // terminates a body it rendered itself with.
    let refused_body = format!("{}\n", json!({ MESSAGE_MEMBER: EXPLICIT_DENY }));

    // The values staked so far, oldest first: the create staked the first, and each writing beat
    // stakes the next.
    let mut staked_so_far = vec![STAKED_VALUES[0]];
    for beat in BEATS {
        if beat.writes {
            let index = staked_so_far.len();
            staked(&router, beat.case, index).await;
            staked_so_far.push(STAKED_VALUES[index]);
        }
        for row in beat.rows {
            let case = format!("{} / {}", beat.case, row.case);
            let presented = row.presented.value(&staked_so_far);
            let answered = invoke(&router, &api, &presented).await;
            let expected_status = if row.admitted { 200 } else { REFUSED_STATUS };
            assert_eq!(
                answered.status,
                expected_status,
                "case {case:?}: expected HTTP {expected_status} presenting {presented:?}, got {} \
                 with {:?}",
                answered.status,
                answered.text()
            );
            if row.admitted {
                assert_eq!(
                    answered.text(),
                    ADMITTED_BODY,
                    "case {case:?}: expected the integration's own body {ADMITTED_BODY:?}, got {:?}",
                    answered.text()
                );
                continue;
            }
            assert_eq!(
                answered.message(),
                EXPLICIT_DENY,
                "case {case:?}: expected the refusal {EXPLICIT_DENY:?}, got {:?}",
                answered.text()
            );
            assert_eq!(
                answered.text(),
                refused_body,
                "case {case:?}: expected the body {refused_body:?} exactly, got {:?}",
                answered.text()
            );
            for fragment in FOREIGN_FRAGMENTS {
                assert!(
                    !answered.text().contains(fragment),
                    "case {case:?}: an authorizer's explicit-deny refusal must carry no \
                     {fragment:?}, got {:?}",
                    answered.text()
                );
            }
        }
    }
}
