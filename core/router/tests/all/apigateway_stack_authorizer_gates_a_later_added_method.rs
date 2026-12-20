// SPDX-License-Identifier: CC0-1.0

//! A `TOKEN` Lambda authorizer that a CloudFormation stack created, gating a method that was
//! attached to the api AFTER the stack settled and reached by a redeploy of the stack's own
//! stage — over the router this test process assembles, with request authentication off.
//!
//! RULE UNDER TEST, one level above the recorded case: **a method whose `authorizationType` is
//! `CUSTOM` is gated by the `Authorizer` its `authorizerId` names WHATEVER created that
//! authorizer and whenever the method itself was attached, so every call on it is ANSWERED
//! with a terminal status: a call to the deployed stage carrying nothing at the authorizer's
//! `identitySource` is refused `401` without the function running, one carrying a value whose
//! returned policy explicitly denies the invoked method is refused `403`, and one whose policy
//! allows it reaches the method's integration and is answered `200` with the integration
//! response's own body — while `TestInvokeMethod`, which addresses the method directly rather
//! than through a stage, BYPASSES that authorizer and answers `200` with the integration body
//! whether or not the identity source is presented.**
//!
//! `Method$authorizationType` gives `CUSTOM` "for using a custom authorizer";
//! `Authorizer$authorizerUri` is "the authorizer's Uniform Resource Identifier (URI) … For
//! `TOKEN` or `REQUEST` authorizers, this must be a well-formed Lambda function URI", so the
//! decision is that function's RETURN VALUE; `Authorizer$identitySource` is "the identity
//! source for which authorization is requested", so a request carrying nothing there has no
//! identity for the authorizer to decide; `Authorizer$authorizerResultTtlInSeconds` "if it
//! equals 0, authorization caching is disabled", so every request's own value reaches the
//! function. `TestInvokeMethod` is modelled as `POST
//! /restapis/{restApiId}/resources/{resourceId}/methods/{httpMethod}` answering
//! `status`/`body`/`headers`/`multiValueHeaders`/`log`/`latency` at HTTP `200`
//! (`smithy_query(query="operation", operation="TestInvokeMethod")`) and takes no authorizer
//! input at all — it simulates the method request, so the gate a stage applies is not applied
//! to it.
//!
//! The rows differ along what the rule generalises over: the HTTP method the gated method is
//! attached under, the path part it sits on, the stage it is redeployed to, the token the
//! row's own handler accepts and the content its integration response renders — so no row's
//! gate can stand in for another's. Each row drives every class of call: the three simulated
//! ones and the three the deployed stage answers.
//!
//! Beside this suite,
//! [`crate::apigateway_started_stack_authorizer_gates_a_later_added_method`] drove the same
//! trajectory on the emulator a customer STARTS — over a real TLS connection, with that
//! process's own request-signature verification on, and at every address that process
//! publishes the stage at — until it was retired to keep this crate's one test binary inside
//! the link budget; what THIS suite reaches is the assembled router with
//! authentication off, which is where a refusal that comes from the front door rather than
//! from the api's own records would show up as a difference between the two.
//!
//! Four crates have to agree for the rule to hold, which is why this suite lives here: IAM
//! holds the execution role, AWS Lambda holds and runs the authorizer function,
//! CloudFormation expands the template and makes every create call it declares, and API
//! Gateway holds the authorizer, the method attached afterwards and the stage the redeploy
//! points at.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudformation_firehose_stream_stabilisation::wait_for_stack_status;
use crate::query_wire::{elements, form_encode, outputs_of, physical_ids_of};
use crate::rds_docdb_neptune_signing_name_routing::authorization;

/// The Region every request here is signed for, and so the Region of the stack's resources.
const REGION: &str = "us-east-1";

/// The `StackStatus` every row is waited for.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// How often the waits below look again, and how long they give up after. Generous: what is
/// waited on is a CONDITION another service owns, never an elapsed time this suite asserts on.
const LOOK: Duration = Duration::from_millis(25);
const DEADLINE: Duration = Duration::from_secs(120);

/// The deadline one call of this suite is given to come back with an answer AT ALL, so a leg
/// that answers nothing fails its case instead of holding the suite open. Generous for the
/// same reason: what is pinned is that an answer arrives, never how fast this host is.
const ANSWERED_WITHIN: Duration = Duration::from_secs(60);

/// The identity source every authorizer below declares, and the request header it names.
const IDENTITY_SOURCE: &str = "method.request.header.Authorization";
const IDENTITY_HEADER: &str = "Authorization";

/// The logical ids the template declares its function, its execution role and its api under.
const FUNCTION_ID: &str = "AuthorizerFunction";
const ROLE_ID: &str = "LambdaExecutionRole";
const API_ID: &str = "RestApi";
const AUTHORIZER_ID: &str = "TokenAuthorizer";
const GATED_RESOURCE_ID: &str = "GatedResource";

/// AWS's own managed execution-role policy for a function.
const BASIC_EXECUTION_POLICY: &str =
    "arn:aws:iam::aws:policy/service-role/AWSLambdaBasicExecutionRole";

/// The fixed envelope a call presenting nothing at the identity source is refused with — the
/// authorizer never runs, so nothing of the request is in it either.
const UNAUTHORIZED: (u16, &str) = (401, r#"{"message":"Unauthorized"}"#);

/// The fixed sentence API Gateway refuses a call the returned policy explicitly denies with,
/// and the status it refuses it at. Entirely fixed text: no part is taken from the request,
/// the api, the authorizer or any state.
const EXPLICIT_DENY: (u16, &str) = (
    403,
    concat!(
        r#"{"Message":"User is not authorized to access this resource with an explicit deny "#,
        r#"in an identity-based policy"}"#
    ),
);

/// The authorizer handler each row deploys. It allows exactly the token the row accepts and
/// explicitly denies every other, so each leg a client sees is this function's own answer.
fn authorizer_source(accepted: &str) -> String {
    format!(
        r#"
def lambda_handler(event, context):
    token = event.get("authorizationToken") or ""
    effect = "Allow" if token == "{accepted}" else "Deny"
    return {{
        "principalId": "principal-" + token,
        "policyDocument": {{
            "Version": "2012-10-17",
            "Statement": [
                {{
                    "Action": "execute-api:Invoke",
                    "Effect": effect,
                    "Resource": event["methodArn"],
                }}
            ],
        }},
    }}
"#
    )
}

/// One row: the method the gate is attached under, where it sits, which stage the redeploy
/// points at, the token its authorizer accepts and the body its integration answers.
struct Row {
    case: &'static str,
    /// The `httpMethod` the gated method is attached under by `PutMethod`.
    verb: &'static str,
    /// The `PathPart` of the resource the stack creates and the gated method sits on.
    path_part: &'static str,
    /// The stage the stack deploys and the later `CreateDeployment` redeploys.
    stage: &'static str,
    /// The token this row's authorizer function answers an `Allow` for.
    accepted: &'static str,
    /// A token it answers an explicit `Deny` for.
    refused: &'static str,
    /// The content this row's integration response template renders — the caller's own.
    body: &'static str,
}

/// The rows: two gates, differing in every value the rule is indifferent to.
const ROWS: &[Row] = &[
    Row {
        case: "a GET gate on /echo, redeployed to the stack's stage",
        verb: "GET",
        path_part: "echo",
        stage: "sim2real",
        accepted: "sim2real-accepted-token",
        refused: "not-the-right-token",
        body: r#"{"message": "authorized"}"#,
    },
    Row {
        case: "a POST gate on /relay accepting a different token, on another stage",
        verb: "POST",
        path_part: "relay",
        stage: "prod",
        accepted: "second-token",
        refused: "third-token",
        body: r#"{"relayed": true}"#,
    },
];

/// The template one row deploys: the authorizer function with its execution role, the api, the
/// resource the gate will sit on, the `TOKEN` authorizer, the grant that lets this api invoke
/// its function SCOPED to that authorizer, a placeholder unauthenticated root method so the
/// api can be deployed at all, the deployment and the stage.
fn template(row: &Row) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            ROLE_ID: {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "Service": "lambda.amazonaws.com" },
                            "Action": "sts:AssumeRole"
                        }]
                    },
                    "ManagedPolicyArns": [BASIC_EXECUTION_POLICY]
                }
            },
            FUNCTION_ID: {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "Runtime": "python3.12",
                    "Handler": "index.lambda_handler",
                    "Role": { "Fn::GetAtt": [ROLE_ID, "Arn"] },
                    "Code": { "ZipFile": authorizer_source(row.accepted) }
                }
            },
            API_ID: {
                "Type": "AWS::ApiGateway::RestApi",
                "Properties": {
                    "Name": format!("stack-authorizer-{}", row.path_part),
                    "EndpointConfiguration": { "Types": ["REGIONAL"] }
                }
            },
            GATED_RESOURCE_ID: {
                "Type": "AWS::ApiGateway::Resource",
                "Properties": {
                    "RestApiId": { "Ref": API_ID },
                    "ParentId": { "Fn::GetAtt": [API_ID, "RootResourceId"] },
                    "PathPart": row.path_part
                }
            },
            AUTHORIZER_ID: {
                "Type": "AWS::ApiGateway::Authorizer",
                "Properties": {
                    "RestApiId": { "Ref": API_ID },
                    "Name": format!("{}-gate", row.path_part),
                    "Type": "TOKEN",
                    "IdentitySource": IDENTITY_SOURCE,
                    "AuthorizerResultTtlInSeconds": 0,
                    "AuthorizerUri": {
                        "Fn::Sub": format!(
                            "arn:aws:apigateway:${{AWS::Region}}:lambda:path/2015-03-31/\
                             functions/${{{FUNCTION_ID}.Arn}}/invocations"
                        )
                    }
                }
            },
            "AuthorizerPermission": {
                "Type": "AWS::Lambda::Permission",
                "Properties": {
                    "Action": "lambda:InvokeFunction",
                    "FunctionName": { "Fn::GetAtt": [FUNCTION_ID, "Arn"] },
                    "Principal": "apigateway.amazonaws.com",
                    "SourceArn": {
                        "Fn::Sub": format!(
                            "arn:aws:execute-api:${{AWS::Region}}:${{AWS::AccountId}}:\
                             ${{{API_ID}}}/authorizers/${{{AUTHORIZER_ID}}}"
                        )
                    }
                }
            },
            "RootMethod": {
                "Type": "AWS::ApiGateway::Method",
                "Properties": {
                    "RestApiId": { "Ref": API_ID },
                    "ResourceId": { "Fn::GetAtt": [API_ID, "RootResourceId"] },
                    "HttpMethod": "GET",
                    "AuthorizationType": "NONE",
                    "MethodResponses": [{ "StatusCode": "200" }],
                    "Integration": {
                        "Type": "MOCK",
                        "RequestTemplates": { "application/json": r#"{"statusCode": 200}"# },
                        "IntegrationResponses": [{ "StatusCode": "200" }]
                    }
                }
            },
            "ApiDeployment": {
                "Type": "AWS::ApiGateway::Deployment",
                "DependsOn": ["RootMethod", "AuthorizerPermission"],
                "Properties": {
                    "RestApiId": { "Ref": API_ID },
                    "Description": "the placeholder deployment"
                }
            },
            "ApiStage": {
                "Type": "AWS::ApiGateway::Stage",
                "Properties": {
                    "RestApiId": { "Ref": API_ID },
                    "DeploymentId": { "Ref": "ApiDeployment" },
                    "StageName": row.stage
                }
            }
        },
        "Outputs": {
            "RestApiId": { "Value": { "Ref": API_ID } },
            "ResourceId": { "Value": { "Ref": GATED_RESOURCE_ID } },
            "AuthorizerId": { "Value": { "Ref": AUTHORIZER_ID } },
            "StageName": { "Value": row.stage },
            "InvokeUrl": {
                "Value": {
                    "Fn::Sub": format!(
                        "https://${{{API_ID}}}.execute-api.${{AWS::Region}}.amazonaws.com/{}/{}",
                        row.stage, row.path_part
                    )
                }
            }
        }
    })
    .to_string()
}

/// The emulator as it is ASSEMBLED, on one engine: the api CloudFormation creates is the api
/// this suite then invokes, the role IAM answers for is the one the function runs as, and the
/// authorizer behind the method is the function AWS Lambda runs.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    // The signature is never checked here, as in every other suite of this crate; the
    // credential scope is what routes a request.
    router.set_request_authentication(false);
    router
}

/// Call one CloudFormation operation over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one API Gateway control-plane operation over its restJson1 wire.
async fn apigateway(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .map(|body| Bytes::from(body.to_string()))
        .unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("apigateway.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("apigateway"))
        .body(payload)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, answered)
}

/// One Lambda `restJson1` read, for the wait below.
async fn lambda(router: &MultiServiceRouter, uri: &str) -> Value {
    let request = http::Request::builder()
        .method("GET")
        .uri(uri)
        .header("host", format!("lambda.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("lambda"))
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    serde_json::from_slice(response.body()).unwrap_or(Value::Null)
}

/// Poll `GetFunctionConfiguration` until Lambda first reports the function `Active`.
///
/// The span a created function spends coming up is that service's own, so no fixed sleep names
/// the instant it ends: the wait is on the CONDITION, looking again until it holds.
async fn wait_until_active(router: &MultiServiceRouter, name: &str) -> String {
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let configuration =
            lambda(router, &format!("/2015-03-31/functions/{name}/configuration")).await;
        let state = configuration
            .get("State")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if state == "Active" || Instant::now() >= giving_up_at {
            return state;
        }
        tokio::time::sleep(LOOK).await;
    }
}

/// Invoke the deployed stage at the invoke URL the stack published, presenting `token` at the
/// authorizer's identity source when the leg presents one.
///
/// The URL is taken apart rather than rebuilt, so what is driven is the value the stack told
/// the caller to use.
async fn invoke(
    router: &MultiServiceRouter,
    verb: &str,
    invoke_url: &str,
    token: Option<&str>,
) -> (u16, String) {
    let without_scheme = invoke_url
        .strip_prefix("https://")
        .or_else(|| invoke_url.strip_prefix("http://"))
        .unwrap_or(invoke_url);
    let (host, path) = match without_scheme.split_once('/') {
        Some((host, path)) => (host.to_string(), format!("/{path}")),
        None => (without_scheme.to_string(), "/".to_string()),
    };
    let mut builder = http::Request::builder()
        .method(verb)
        .uri(path)
        .header("host", host);
    if let Some(token) = token {
        builder = builder.header(IDENTITY_HEADER, token);
    }
    let request = builder.body(Bytes::new()).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// The compact JSON of a data-plane answer, so a body is compared by its CONTENT rather than by
/// the whitespace one renderer happened to use. A body that is not JSON is its own text.
fn compact(body: &str) -> String {
    serde_json::from_str::<Value>(body).map_or_else(|_| body.to_string(), |value| value.to_string())
}

/// Deploy one row's stack and return what it published: the api id, the gated resource's id,
/// the authorizer's id, the stage name and the stage's invoke URL.
async fn deployed(router: &MultiServiceRouter, row: &Row, stack: &str) -> BTreeMap<String, String> {
    let case = row.case;
    let body = template(row);
    let (status, answered) = cloudformation(
        router,
        "CreateStack",
        &[
            ("StackName", stack),
            ("TemplateBody", &body),
            // The template declares a role, which is what CAPABILITY_IAM acknowledges.
            ("Capabilities.member.1", "CAPABILITY_IAM"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {answered}"
    );

    let (settled, described) = wait_for_stack_status(router, stack, CREATE_COMPLETE).await;
    let failures = if settled == CREATE_COMPLETE {
        Vec::new()
    } else {
        let (_, events) =
            cloudformation(router, "DescribeStackEvents", &[("StackName", stack)]).await;
        elements(&events, "ResourceStatusReason")
    };
    assert_eq!(
        settled, CREATE_COMPLETE,
        "case {case:?}: expected the stack to reach {CREATE_COMPLETE}, got {described} with \
         resource failures {failures:?}"
    );

    let published = outputs_of(&described);
    for wanted in [
        "RestApiId",
        "ResourceId",
        "AuthorizerId",
        "StageName",
        "InvokeUrl",
    ] {
        assert!(
            published.contains_key(wanted),
            "case {case:?}: no {wanted} output in {described}"
        );
    }

    let (_, stack_resources) =
        cloudformation(router, "DescribeStackResources", &[("StackName", stack)]).await;
    let physical: BTreeMap<String, String> = physical_ids_of(&stack_resources);
    let function = physical.get(FUNCTION_ID).cloned().unwrap_or_else(|| {
        panic!("case {case:?}: no physical id for {FUNCTION_ID} in {stack_resources}")
    });
    let state = wait_until_active(router, &function).await;
    assert_eq!(
        state, "Active",
        "case {case:?}: expected Lambda to report {function} Active before the invoke, got \
         {state:?}"
    );

    published
}

/// Attach the gated method to the stack's resource AFTER the stack settled, give it a `MOCK`
/// integration answering the row's own body, and redeploy the stack's stage so the stage
/// serves it.
async fn attach_and_redeploy(
    router: &MultiServiceRouter,
    row: &Row,
    published: &BTreeMap<String, String>,
) {
    let case = row.case;
    let api = &published["RestApiId"];
    let resource = &published["ResourceId"];
    let authorizer = &published["AuthorizerId"];
    let stage = &published["StageName"];
    let verb = row.verb;
    let methods = format!("/restapis/{api}/resources/{resource}/methods/{verb}");

    let calls: [(&str, &str, String, Value, u16); 4] = [
        (
            "PutMethod",
            "PUT",
            methods.clone(),
            json!({ "authorizationType": "CUSTOM", "authorizerId": authorizer }),
            201,
        ),
        (
            "PutIntegration",
            "PUT",
            format!("{methods}/integration"),
            json!({
                "type": "MOCK",
                "requestTemplates": { "application/json": r#"{"statusCode": 200}"# }
            }),
            201,
        ),
        (
            "PutMethodResponse",
            "PUT",
            format!("{methods}/responses/200"),
            json!({}),
            201,
        ),
        (
            "PutIntegrationResponse",
            "PUT",
            format!("{methods}/integration/responses/200"),
            json!({ "responseTemplates": { "application/json": row.body } }),
            201,
        ),
    ];
    for (name, http_method, uri, payload, expected) in calls {
        let (status, answered) = apigateway(router, http_method, &uri, Some(payload)).await;
        assert_eq!(
            status, expected,
            "case {case:?}: expected HTTP {expected} from {name}, got {status} with body \
             {answered}"
        );
    }

    let (status, answered) = apigateway(
        router,
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": stage })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected HTTP 201 from CreateDeployment redeploying {stage:?}, got \
         {status} with body {answered}"
    );
}

/// RULE: every class of call on a stack-created gate over a later-attached method is answered
/// terminally — the simulated ones bypass the gate, and the three the stage answers are the
/// authorizer's own decision.
#[tokio::test]
async fn a_stack_created_token_authorizer_answers_every_call_on_a_later_attached_method() {
    let router = build_router();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let stack = format!("stack-authorizer-gate-{index}");
        let published = deployed(&router, row, &stack).await;
        attach_and_redeploy(&router, row, &published).await;

        let api = &published["RestApiId"];
        let resource = &published["ResourceId"];
        let invoke_url = &published["InvokeUrl"];
        let verb = row.verb;

        // TestInvokeMethod addresses the method directly, so the CUSTOM gate is bypassed
        // whatever the call states.
        let simulations: [(&str, Value); 3] = [
            (
                "no headers at all",
                json!({ "pathWithQueryString": format!("/{}", row.path_part) }),
            ),
            (
                "the accepted token at the identity source",
                json!({
                    "pathWithQueryString": format!("/{}", row.path_part),
                    "headers": { IDENTITY_HEADER: row.accepted },
                }),
            ),
            (
                "a token the authorizer would deny",
                json!({
                    "pathWithQueryString": format!("/{}", row.path_part),
                    "headers": { IDENTITY_HEADER: row.refused },
                }),
            ),
        ];
        for (which, body) in simulations {
            let (status, envelope) = tokio::time::timeout(
                ANSWERED_WITHIN,
                apigateway(
                    &router,
                    "POST",
                    &format!("/restapis/{api}/resources/{resource}/methods/{verb}"),
                    Some(body),
                ),
            )
            .await
            .unwrap_or_else(|_elapsed| {
                panic!(
                    "case {case:?} / TestInvokeMethod with {which}: expected the modelled \
                     envelope, got no answer at all"
                )
            });
            assert_eq!(
                status, 200,
                "case {case:?} / TestInvokeMethod with {which}: expected the modelled HTTP 200, \
                 got {status} with body {envelope}"
            );
            assert_eq!(
                envelope.get("status").and_then(Value::as_i64),
                Some(200),
                "case {case:?} / TestInvokeMethod with {which}: expected the simulation to \
                 report status 200, got {envelope}"
            );
            let reported = envelope
                .get("body")
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert_eq!(
                compact(reported),
                compact(row.body),
                "case {case:?} / TestInvokeMethod with {which}: expected the integration body \
                 {:?}, got {envelope}",
                row.body
            );
        }

        // The deployed stage enforces the gate end to end, and answers each class terminally.
        let legs: [(&str, Option<&str>, u16, String); 3] = [
            (
                "nothing at the identity source",
                None,
                UNAUTHORIZED.0,
                compact(UNAUTHORIZED.1),
            ),
            (
                "a token the returned policy explicitly denies",
                Some(row.refused),
                EXPLICIT_DENY.0,
                compact(EXPLICIT_DENY.1),
            ),
            (
                "the token the returned policy allows",
                Some(row.accepted),
                200,
                compact(row.body),
            ),
        ];
        for (which, token, expected_status, expected_body) in legs {
            let (status, answered) =
                tokio::time::timeout(ANSWERED_WITHIN, invoke(&router, verb, invoke_url, token))
                    .await
                    .unwrap_or_else(|_elapsed| {
                        panic!(
                            "case {case:?} / the stage with {which}: expected a terminal answer \
                             at {invoke_url}, got none at all"
                        )
                    });
            assert_eq!(
                status, expected_status,
                "case {case:?} / the stage with {which}: expected HTTP {expected_status} at \
                 {invoke_url}, got {status} with body {answered:?}"
            );
            assert_eq!(
                compact(&answered),
                expected_body,
                "case {case:?} / the stage with {which}: expected {expected_body:?}, got \
                 {answered:?}"
            );
        }
    }
}
