// SPDX-License-Identifier: CC0-1.0

//! Whether the backend of a `COGNITO_USER_POOLS`-gated method EXISTS as something to read at
//! all, which is the channel a client proving "the refused request never reached the backend"
//! reads that absence through.
//!
//! THE RULE UNDER TEST, one level above the recorded case:
//!
//! > A deployed method whose `authorizationType` is `COGNITO_USER_POOLS` performs its
//! > integration only for a request the gate ADMITTED, so the `AWS_PROXY` function's default
//! > log group `/aws/lambda/<function name>` is brought into being by a RUN of that function
//! > and by nothing else. Until one has run, that group is not there: a client listing groups
//! > by its name as a prefix is answered a page holding none of them, and a read of the group
//! > itself — `FilterLogEvents`, `DescribeLogStreams` — is refused
//! > `ResourceNotFoundException`, "The specified log group does not exist.", at that refusal's
//! > own status. A request the gate REFUSES changes none of that: it leaves the group as it
//! > found it, missing before the first run and holding exactly the earlier runs' records
//! > after it. The FIRST admitted request creates the group, with one stream and that run's own
//! > line in it, and each later admitted request adds exactly one more run.
//!
//! Why this is its own level, beside the suites that read what the group HOLDS
//! ([`crate::stage_cognito_gate_watched_by_a_filtered_log_read`] narrows the read to one line,
//! [`crate::stage_cognito_gate_spares_its_backend`] and
//! [`crate::stage_cognito_gate_on_the_served_wire`] read it whole): a client that watches for a
//! backend run before any run has happened is reading a group that does not exist, and what it
//! is answered THERE is what tells "the integration was never performed" from "the observation
//! channel is broken". A group served as an empty page when nothing created it, or listed by a
//! prefix read before any run, makes every such absence vacuous — the refusal is the evidence —
//! and a group a refused request brings into being, or adds a stream to, would report a run
//! that never happened. Neither is visible to a suite that only counts the events a group
//! already holds.
//!
//! The rows differ along what the request presents at the authorizer's identity source (nothing
//! at all, the header carrying nothing, a value that is no token, that value under the RFC 6750
//! bearer scheme, the pool's own identity token, that token under the bearer scheme) and WHERE
//! in the sequence it sits — refusals before anything has run, where the group is absent; the
//! admitted call that creates it; refusals after it, where it exists and holds another
//! request's run; and a second admitted call after those.
//!
//! `Method$authorizationType` gives `COGNITO_USER_POOLS` "for using a Cognito user pool",
//! `Authorizer$providerARNs` is "a list of the Amazon Cognito user pool ARNs for the
//! `COGNITO_USER_POOLS` authorizer", `Authorizer$identitySource` "specifies the request header
//! mapping expression for the custom header holding the authorization token", and "By default,
//! Lambda functions send logs to a default log group named `/aws/lambda/<function name>`"
//! (`LoggingConfig$LogGroup`) is what names the group a run lands in;
//! `ResourceNotFoundException` is documented "The specified resource does not exist." for every
//! CloudWatch Logs read, which is the sentence that refusal states the missing KIND in.
//!
//! Only a cross-service suite can pin this: the pool that mints and signs the token is Amazon
//! Cognito's, the function behind the method and the grant that admits its invocation are AWS
//! Lambda's, the group its runs create and the three reads over it are CloudWatch Logs', and the
//! api, the authorizer and the stage are API Gateway's — all on ONE engine, as
//! `core/router/src/lib.rs` mounts them.

use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

// The pool, app client, confirmed user and admin sign-in this gate's control token comes from,
// the .zip a deployment package is written as, the wire helpers every suite of this crate sends
// a control-plane call with, and the Region they are all stated in: this crate's existing suites
// already script each of those, so they are reached through their own declarations rather than
// written out a second time here.
use crate::proxy_event_call_facts::package;
use crate::stage_cognito_token_refusal_class::{
    apigw, as_str, authorization, dispatch, pool_with_signed_in_user, Answer, REGION,
};

/// The stage the api is deployed to, and the resource path of its one gated method.
const STAGE: &str = "prod";
const RESOURCE_PATH: &str = "secure";

/// The function the gated method's `AWS_PROXY` integration names.
const FUNCTION: &str = "cognito-unmade-group-backend";

/// The role the created function names. No IAM store is mounted here, so it is a value the
/// create carries rather than a record this suite relies on.
const ROLE: &str = "arn:aws:iam::000000000000:role/lambda-exec";

/// The handler the deployment package declares.
const HANDLER: &str = "lambda_function.lambda_handler";

/// How long one invocation is given, as the function's own `Timeout`: well past what a run
/// needs on any host, because what is under test is what a run creates rather than how fast an
/// interpreter gets through the handler.
const FUNCTION_TIMEOUT: u64 = 60;

/// The header the authorizer declares as its identity source.
const TOKEN_HEADER: &str = "Authorization";

/// What the gate owes a request that authorized nobody: the status and the body's one fixed
/// sentence, which has no variable part.
const UNAUTHORIZED: u16 = 401;
const UNAUTHORIZED_MESSAGE: &str = "Unauthorized";

/// The line every run of the backend prints, which is what a client watching the function looks
/// for.
const BACKEND_MARKER: &str = "BACKEND-INVOKED";

/// The query parameter every request carries its own marker in, so one logged line names the
/// row that produced it.
const MARKER_PARAMETER: &str = "marker";

/// The refusal class a CloudWatch Logs read of a group nothing has created is answered with,
/// its documented sentence for a missing log group, and the status that class carries.
const NOT_FOUND_CLASS: &str = "ResourceNotFoundException";
const NOT_FOUND_MESSAGE: &str = "The specified log group does not exist.";
const NOT_FOUND_STATUS: u16 = 400;

/// How long the delivery of an admitted run's record is waited for, and how often it is looked
/// for. Generous, and a wait on the CONDITION: the delivery is another service's work and
/// nothing here is graded on how fast the host runs.
const BUDGET: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// How long a created function is given to reach `Active`, which is Lambda's own clock-owed
/// transition.
const ACTIVE_BUDGET: Duration = Duration::from_secs(60);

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

/// The four services this rule spans, over ONE engine, as `core/router/src/lib.rs` mounts
/// them.
///
/// Its own, rather than the shared two-service one, because the function behind the method and
/// the group its runs create are this rule's whole subject: AWS Lambda and CloudWatch Logs are
/// mounted beside the api and the pool.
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
    (answered.status, answered.body)
}

/// Poll `GetFunctionConfiguration` until Lambda first reports the function `Active`, which is
/// that service's own clock-owed transition — a wait on the CONDITION, so nothing here sleeps a
/// fixed span on its behalf.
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

/// What the three reads of the backend's group answer at one moment: how many groups a prefix
/// listing of its own name reports, and what each read of the group ITSELF came to — `None`
/// for a read refused as a group nothing has created, `Some(count)` for one that was served,
/// with the records or the streams it reported.
struct Channel {
    listed: usize,
    events: Option<Vec<String>>,
    streams: Option<usize>,
}

/// Read all three, asserting of each refusal that it is the ONE class and sentence a read of a
/// missing log group is owed and nothing else.
async fn channel(router: &MultiServiceRouter, case: &str) -> Channel {
    let group = backend_group();

    let (status, listing) = logs(
        router,
        "DescribeLogGroups",
        json!({ "logGroupNamePrefix": group }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeLogGroups for {group:?}, got {status} \
         with {listing}"
    );
    let listed = listing
        .get("logGroups")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no logGroups array in {listing}"))
        .iter()
        .filter(|entry| entry.get("logGroupName").and_then(Value::as_str) == Some(group.as_str()))
        .count();

    let (status, filtered) = logs(
        router,
        "FilterLogEvents",
        json!({ "logGroupName": group }),
    )
    .await;
    let events = if status == 200 {
        Some(
            filtered
                .get("events")
                .and_then(Value::as_array)
                .unwrap_or_else(|| panic!("case {case:?}: no events array in {filtered}"))
                .iter()
                .map(|event| {
                    let message = event
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    message.strip_suffix('\n').unwrap_or(message).to_string()
                })
                .collect(),
        )
    } else {
        assert_missing_group(case, "FilterLogEvents", status, &filtered);
        None
    };

    let (status, described) = logs(
        router,
        "DescribeLogStreams",
        json!({ "logGroupName": group }),
    )
    .await;
    let streams = if status == 200 {
        Some(
            described
                .get("logStreams")
                .and_then(Value::as_array)
                .unwrap_or_else(|| panic!("case {case:?}: no logStreams array in {described}"))
                .len(),
        )
    } else {
        assert_missing_group(case, "DescribeLogStreams", status, &described);
        None
    };

    Channel {
        listed,
        events,
        streams,
    }
}

/// A read of the backend's group that was not served is refused as the ONE class and sentence
/// CloudWatch Logs owes a group that is not there, at that class's own status.
fn assert_missing_group(case: &str, operation: &str, status: u16, body: &Value) {
    let group = backend_group();
    let rendered = body.to_string();
    assert_eq!(
        status, NOT_FOUND_STATUS,
        "case {case:?}: expected {operation} on the unmade group {group:?} to be refused HTTP \
         {NOT_FOUND_STATUS}, got {status} with {rendered}"
    );
    assert!(
        rendered.contains(NOT_FOUND_CLASS),
        "case {case:?}: expected {operation} on the unmade group {group:?} to be refused \
         {NOT_FOUND_CLASS}, got {rendered}"
    );
    assert_eq!(
        body.get("message").and_then(Value::as_str),
        Some(NOT_FOUND_MESSAGE),
        "case {case:?}: expected {operation} on the unmade group {group:?} to state \
         {NOT_FOUND_MESSAGE:?}, got {rendered}"
    );
}

/// One request to the deployed stage, carrying its own marker and whatever the row presents at
/// the authorizer's identity source — addressed at the api's own `execute-api` host and
/// carrying no credential at all, as a client of a published invoke URL sends none.
async fn invoke(
    router: &MultiServiceRouter,
    api: &str,
    marker: &str,
    presented: Option<&str>,
) -> Answer {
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
/// `pool_arn`, and a deployment of it — a `CreateDeployment` naming no stage, with the stage
/// `CreateStage` makes over it, which is the other way a client stands a stage up. Answers the
/// api id.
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
    let function_arn = as_str("CreateFunction", &function, "FunctionArn");

    let api = apigw(
        router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": "cognito-gate-absence-is-an-unmade-log-group" })),
        201,
    )
    .await;
    let api = as_str("CreateRestApi", &api, "id");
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
        .map(|item| as_str("GetResources", item, "id"))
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
    let authorizer = as_str("CreateAuthorizer", &authorizer, "id");

    let resource = apigw(
        router,
        "CreateResource",
        "POST",
        &format!("/restapis/{api}/resources/{root}"),
        Some(json!({ "pathPart": RESOURCE_PATH })),
        201,
    )
    .await;
    let resource = as_str("CreateResource", &resource, "id");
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

    let deployment = apigw(
        router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        None,
        201,
    )
    .await;
    let deployment = as_str("CreateDeployment", &deployment, "id");
    apigw(
        router,
        "CreateStage",
        "POST",
        &format!("/restapis/{api}/stages"),
        Some(json!({ "stageName": STAGE, "deploymentId": deployment })),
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

/// Look at the channel until the group holds `owed` records of the backend, or until the budget
/// passes — a wait on the CONDITION, because the delivery of a run's log is another service's
/// work. Every absence below is read with nothing awaited.
async fn awaited_runs(router: &MultiServiceRouter, case: &str, owed: usize) -> Channel {
    let deadline = Instant::now() + BUDGET;
    loop {
        let read = channel(router, case).await;
        let delivered = read
            .events
            .as_ref()
            .map(|events| {
                events
                    .iter()
                    .filter(|message| message.contains(BACKEND_MARKER))
                    .count()
            })
            .unwrap_or_default();
        if delivered >= owed || Instant::now() >= deadline {
            return read;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// RULE: the `AWS_PROXY` function's default log group is created by a RUN of it and by nothing
/// else, so before the first request the gate ADMITS the group is not there to read at all —
/// listed by no prefix read, and every read of it refused `ResourceNotFoundException` with the
/// sentence for a missing log group — a refused request leaves it exactly as it found it, and
/// each admitted request adds exactly one run's own line to it.
#[tokio::test]
async fn a_refused_request_leaves_the_backends_log_group_unmade() {
    let router = emulator();
    let pool = pool_with_signed_in_user(&router, "unmade-group-pool", "alice").await;
    let api = deployed(&router, &pool.arn).await;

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
            case: "the pool's own identity token, which brings the group into being".to_string(),
            presented: Some(pool.id_token.clone()),
            admitted: true,
        },
        Row {
            case: "nothing at the identity source, now that the group exists".to_string(),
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

    // The channel BEFORE the sequence: a function that has never run has no group, which is
    // what makes the absences below the integration's own doing rather than a read that answers
    // nothing.
    let before = channel(&router, "before any request").await;
    assert_eq!(
        before.listed, 0,
        "case \"before any request\": expected the prefix listing to report no {:?} group \
         before any run, got {}",
        backend_group(),
        before.listed
    );
    assert!(
        before.events.is_none() && before.streams.is_none(),
        "case \"before any request\": expected both reads of the unmade group to be refused, got \
         events {:?} and streams {:?}",
        before.events,
        before.streams
    );

    // What the group is owed as the sequence goes on: one run per admitted request, and the
    // lines of exactly those requests.
    let mut runs = 0usize;
    let mut owed_lines: Vec<String> = Vec::new();
    let mut refused_lines: Vec<String> = Vec::new();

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
                answered.body,
                json!({ "marker": marker }),
                "case {case:?}: expected the function's own envelope body, got {}",
                answered.summary()
            );
            runs += 1;
            owed_lines.push(own_line);
        } else {
            assert_eq!(
                answered.status, UNAUTHORIZED,
                "case {case:?}: expected HTTP {UNAUTHORIZED} from the gate, got {}",
                answered.summary()
            );
            assert_eq!(
                answered.body,
                json!({ "message": UNAUTHORIZED_MESSAGE }),
                "case {case:?}: expected the UNAUTHORIZED gateway response body, got {}",
                answered.summary()
            );
            refused_lines.push(own_line);
        }

        let read = awaited_runs(&router, &case, runs).await;

        if runs == 0 {
            // Nothing has run, so there is still no group: the absence is the REFUSAL, not an
            // empty page, and the group is listed by no prefix read either.
            assert_eq!(
                read.listed, 0,
                "case {case:?}: expected the prefix listing to report no {:?} group while \
                 nothing has run, got {}",
                backend_group(),
                read.listed
            );
            assert!(
                read.events.is_none() && read.streams.is_none(),
                "case {case:?}: expected both reads of the unmade group to be refused, got events \
                 {:?} and streams {:?}",
                read.events,
                read.streams
            );
            continue;
        }

        // A run has happened, so the group exists: it is listed exactly once, it holds at least
        // the one stream the run opened, and the records it holds are one line per admitted
        // request and nothing for a refused one.
        assert_eq!(
            read.listed,
            1,
            "case {case:?}: expected the prefix listing to report the {:?} group exactly once \
             once a run has created it, got {}",
            backend_group(),
            read.listed
        );
        let streams = read
            .streams
            .unwrap_or_else(|| panic!("case {case:?}: DescribeLogStreams was refused after a run"));
        assert!(
            streams >= 1,
            "case {case:?}: expected the created group to hold at least the run's own stream, \
             got {streams}"
        );
        let events = read
            .events
            .unwrap_or_else(|| panic!("case {case:?}: FilterLogEvents was refused after a run"));
        let delivered: Vec<&String> = events
            .iter()
            .filter(|message| message.contains(BACKEND_MARKER))
            .collect();
        assert_eq!(
            delivered.len(),
            runs,
            "case {case:?}: expected one {BACKEND_MARKER:?} line per admitted request ({runs}), \
             got {delivered:?}"
        );
        for line in &owed_lines {
            assert!(
                events.iter().any(|message| message.contains(line)),
                "case {case:?}: expected the group to hold the admitted run's own line {line:?}, \
                 got {events:?}"
            );
        }
        assert!(
            events.iter().any(|message| message.contains("START")),
            "case {case:?}: expected the group to hold the run's own platform framing beside its \
             printed line, got {events:?}"
        );
    }

    // The sequence admitted exactly the requests that presented the pool's own token, so that
    // is what the group holds at the end of it — and the group itself exists because those runs
    // created it.
    let expected_runs = rows.iter().filter(|row| row.admitted).count();
    let read = channel(&router, "the whole sequence").await;
    assert_eq!(
        read.listed, 1,
        "case \"the whole sequence\": expected the backend's group to be listed exactly once, \
         got {}",
        read.listed
    );
    let events = read
        .events
        .expect("case \"the whole sequence\": FilterLogEvents was refused after the runs");
    let delivered = events
        .iter()
        .filter(|message| message.contains(BACKEND_MARKER))
        .count();
    assert_eq!(
        delivered, expected_runs,
        "case \"the whole sequence\": expected one run per admitted request ({expected_runs}), \
         got {events:?}"
    );
    // And read the refused requests' own markers once more, now that the LAST admitted request's
    // delivery has been awaited: a run a refusal had started would have been delivered by the
    // time a later run's record is there, so this absence cannot hold by being read too early.
    for line in &refused_lines {
        assert!(
            !events.iter().any(|message| message.contains(line)),
            "case \"the whole sequence\": expected no record of the refused request {line:?} in \
             the group, got {events:?}"
        );
    }
}
