// SPDX-License-Identifier: CC0-1.0

//! The ASSUME a Step Functions `Task` state's own `Credentials` makes, and the EXTERNAL ID
//! that assume presents — driven across the services the question spans, mounted on ONE
//! engine exactly as `core/router/src/lib.rs` mounts them.
//!
//! RULE: a `Task` state carrying `Credentials` makes its integration call under the role
//! `RoleArn` names, and the assume of that role presents an external id — the value
//! `ExternalId` resolved to, or the state machine's own ARN where the member declares none
//! — so the target role's trust policy, judged against THAT value, decides whether the call
//! happens: an assume its trust admits runs the integration under that role and the
//! execution reaches its terminal success carrying the call's own answer, while one its
//! trust does not admit fails the task (`States.TaskFailed`, with this service's sentence
//! for a target role it could not take on) and makes no call at all. A resolved external id
//! outside the bound the token service's own `AssumeRole$ExternalId` carries (`@length`
//! 2..1224 with `@pattern ^[\w+=,.@:\/-]*$`) is a value no assume could be made with, so
//! the state fails BEFORE the assume with `States.Runtime` and this service's
//! `Credentials` sentence.
//!
//! Several crates have to agree for that to hold — Step Functions resolves the member,
//! assumes the role and makes the call, IAM holds the trust and identity documents both
//! roles are judged by, CloudFormation archives the handler into a deployment package, and
//! Lambda serves the invocation and runs it — so the suite lives here rather than in any of
//! them.
//!
//! The rows differ along what the rule generalises over: whether the state DECLARES an
//! external id or leaves the default, what the target role's trust narrows the assume to
//! (nothing, the state machine's own ARN, the declared value, another value), and — for the
//! bound — which end of `AssumeRole$ExternalId` the resolved value falls outside of.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use aws_credential_types::Credentials;
use aws_sigv4::http_request::{sign, SignableBody, SignableRequest, SigningSettings};
use aws_sigv4::sign::v4::SigningParams;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The reader of one element of an awsQuery answer and its percent-encoder: the `all` target
// is one crate root, so this suite borrows both rather than carrying a second copy of each.
use crate::query_wire::{form_encode, opt_element};

/// The Region every request here is signed for, and so the Region the function, the roles
/// and the state machines belong to.
const REGION: &str = "us-east-1";

/// The statuses a run and a stack reach.
const SUCCEEDED: &str = "SUCCEEDED";
const FAILED: &str = "FAILED";
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The `State` a function reports once it can be invoked (`FunctionConfiguration$State`:
/// "Active" once "the function is ready to be invoked").
const FUNCTION_ACTIVE: &str = "Active";

/// The stack the handler is deployed by, and the function's own name.
const FUNCTION_STACK: &str = "xsvc-task-credentials-stack";
const FUNCTION_NAME: &str = "xsvc-task-credentials-worker";

/// The optimized Lambda invocation every row's `Task` names.
const INVOKE_RESOURCE: &str = "arn:aws:states:::lambda:invoke";

/// The action the assume Step Functions makes for a `Task` state's `Credentials` is subject
/// to, which the target role's trust has to cover.
const ASSUME_ACTION: &str = "sts:AssumeRole";

/// The action an invocation is subject to: the one Lambda PUBLISHES for `Invoke`, which is
/// not the operation's own name.
const INVOKE_ACTION: &str = "lambda:InvokeFunction";

/// The condition key a trust policy narrows an assume's external id by.
const EXTERNAL_ID_KEY: &str = "sts:ExternalId";

/// The ASL errors the two refusals of this rule are classified by: the work the state named
/// is what did not happen, and a `Credentials` no assume could be made with is this
/// service's own run-time failure of the state.
const TASK_FAILED_ERROR: &str = "States.TaskFailed";
const RUNTIME_ERROR: &str = "States.Runtime";

/// The bound the token service's own `AssumeRole$ExternalId` carries, which a resolved
/// external id is held to before any assume is attempted: `@length 2..1224` with
/// `@pattern ^[\w+=,.@:\/-]*$`
/// (`smithy_query(query="shape",shape="externalIdType",model_path="services/
/// service-com-amazonaws-sts-awssecuritytokenservicev20110615/smithy-model/
/// com-amazonaws-sts-awssecuritytokenservicev20110615.json")`).
const EXTERNAL_ID_MIN: usize = 2;
const EXTERNAL_ID_MAX: usize = 1224;

/// What the token service states about an `ExternalId` outside that bound, which is what the
/// task's failure quotes — the whole sentence fixed, echoing no value.
const EXTERNAL_ID_CONSTRAINT: &str =
    "'ExternalId' must be between 2 and 1224 characters, containing only letters, numbers, \
     plus (+), equals (=), comma (,), period (.), at (@), colon (:), forward slash (/), and \
     hyphen (-)";

/// The one state every definition below declares, and the history event that state is
/// ENTERED at in a run of a one-state definition: the run's own `ExecutionStarted` is #1, so
/// the state is entered at #2.
const STATE_NAME: &str = "Invoke";
const ENTERED_EVENT_ID: i64 = 2;

/// How long one invocation is given, as the function's own `Timeout`: generous, because what
/// is under test is the identity the call was made under and not how fast a host runs the
/// handler.
const FUNCTION_TIMEOUT: u64 = 120;

/// How often to look while waiting for work another service's clock owes — a stack reaching
/// [`CREATE_COMPLETE`], a function reaching [`FUNCTION_ACTIVE`] — and how many looks to
/// take. The spans are those services' own, so no fixed sleep names the instant one ends,
/// and the deadline is generous so a loaded host cannot decide the outcome.
const LOOK: Duration = Duration::from_millis(50);
const LOOKS: usize = 6_000;

/// The handler every row's task invokes: it reports a document computed from the event it
/// was handed, which is what a run that really reached the function puts out.
const WORKER_HANDLER: &str = r#"
def handler(event, context):
    return {"ok": True, "saw": sorted(event.keys())}
"#;

/// The emulator as it is ASSEMBLED, on one engine, VERIFYING every request signature — the
/// way it serves a client.
///
/// The signature is part of this rule: the integration call a `Task` state's `Credentials`
/// asks for is made under a SESSION of the role it named, so what resolves that session when
/// the call is served is the emulator's own verifier.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    router.set_request_authentication(true);
    router
}

/// The key pair this process publishes once request authentication is on, which every call
/// below is signed with.
fn published() -> &'static (String, String) {
    static PUBLISHED: std::sync::OnceLock<(String, String)> = std::sync::OnceLock::new();
    PUBLISHED.get_or_init(|| {
        let minted = ::emulator_server::SigV4Authenticator::minted_credentials()
            .expect("turning request authentication on publishes this process's keys");
        (
            minted.access_key_id.clone(),
            minted.secret_access_key.clone(),
        )
    })
}

/// One request SIGNED for `signing_name` with that key pair the way an SDK signs it: the
/// signature covers the headers it declares, and the credential scope is also what routes the
/// request.
fn signed(
    method: &str,
    signing_name: &str,
    path: &str,
    headers: &[(&str, String)],
    body: Vec<u8>,
) -> http::Request<Bytes> {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host);
    for (name, value) in headers {
        builder = builder.header(*name, value);
    }
    let built = builder.body(body).expect("a well-formed request");
    let (key_id, secret) = published();
    let identity = Credentials::new(key_id, secret, None, None, "the published key pair").into();
    let params = SigningParams::builder()
        .identity(&identity)
        .region(REGION)
        .name(signing_name)
        .time(SystemTime::now())
        .settings(SigningSettings::default())
        .build()
        .expect("the signing parameters are complete")
        .into();
    let (verb, uri) = (built.method().to_string(), built.uri().to_string());
    let written: Vec<(String, String)> = built
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_string(),
                value.to_str().expect("a text header").to_string(),
            )
        })
        .collect();
    let signable = SignableRequest::new(
        &verb,
        &uri,
        written
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str())),
        SignableBody::Bytes(built.body()),
    )
    .expect("the request is signable");
    let (instructions, _) = sign(signable, &params)
        .expect("the request signs")
        .into_parts();
    let mut request = built;
    instructions.apply_to_request_http1x(&mut request);
    let (parts, body) = request.into_parts();
    http::Request::from_parts(parts, Bytes::from(body))
}

/// One Step Functions call, requiring a 200.
async fn sfn(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let request = signed(
        "POST",
        "states",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.0".to_string()),
            ("x-amz-target", format!("AWSStepFunctions.{operation}")),
        ],
        body.to_string().into_bytes(),
    );
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must answer 200, got {status} with {parsed}"
    );
    parsed
}

/// One awsQuery call of `service`, answered with its status and its XML body.
async fn query(
    router: &MultiServiceRouter,
    service: &str,
    version: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in members {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = signed(
        "POST",
        service,
        "/",
        &[(
            "content-type",
            "application/x-www-form-urlencoded".to_string(),
        )],
        body.into_bytes(),
    );
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// One IAM call, requiring a 200.
async fn iam(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    members: &[(&str, &str)],
) -> String {
    let (status, body) = query(router, "iam", "2010-05-08", action, members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must answer 200 from IAM, got {status} with {body}"
    );
    body
}

/// One Lambda `restJson1` read, as its parsed body.
async fn lambda_get(router: &MultiServiceRouter, uri: &str) -> Value {
    let request = signed(
        "GET",
        "lambda",
        uri,
        &[("content-type", "application/json".to_string())],
        Vec::new(),
    );
    let response = router.dispatch(request).await;
    let body = response.body();
    if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(body)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(body).to_string()))
    }
}

/// A role trusting `trust` and carrying `statements` as its one inline document; answers its
/// ARN.
async fn given_role(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    trust: &Value,
    statements: Value,
) -> String {
    let created = iam(
        router,
        case,
        "CreateRole",
        &[
            ("RoleName", name),
            ("AssumeRolePolicyDocument", &trust.to_string()),
        ],
    )
    .await;
    let arn = opt_element(&created, "Arn")
        .unwrap_or_else(|| panic!("case {case:?}: CreateRole({name:?}) must answer an ARN"));
    let document = json!({ "Version": "2012-10-17", "Statement": statements }).to_string();
    iam(
        router,
        case,
        "PutRolePolicy",
        &[
            ("RoleName", name),
            ("PolicyName", "inline"),
            ("PolicyDocument", &document),
        ],
    )
    .await;
    arn
}

/// The trust document a role a SERVICE takes on carries.
fn trusts_the_service(service: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": service },
            "Action": ASSUME_ACTION,
        }],
    })
}

/// The trust document a role a `Task` state's `Credentials` names carries: the execution role
/// is the identity the assume is made as, so it is the principal that role has to trust —
/// narrowed, where `external_id` is given, to the external id that assume has to present.
fn trusts_the_role(principal: &str, external_id: Option<&str>) -> Value {
    let mut statement = json!({
        "Effect": "Allow",
        "Principal": { "AWS": principal },
        "Action": ASSUME_ACTION,
    });
    if let Some(external_id) = external_id {
        statement["Condition"] = json!({ "StringEquals": { EXTERNAL_ID_KEY: external_id } });
    }
    json!({ "Version": "2012-10-17", "Statement": [statement] })
}

/// The `StackStatus` the stack reports right now, with the answer it was read from.
async fn stack_status(router: &MultiServiceRouter, stack: &str) -> (String, String) {
    let (status, body) = query(
        router,
        "cloudformation",
        "2010-05-15",
        "DescribeStacks",
        &[("StackName", stack)],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeStacks {stack:?}: expected 200, got {status} with {body}"
    );
    (opt_element(&body, "StackStatus").unwrap_or_default(), body)
}

/// Deploy the function every row invokes and answer its ARN, once Lambda reports it
/// [`FUNCTION_ACTIVE`].
///
/// The handler is declared as a stack's inline source, which CloudFormation archives into
/// the deployment package — the way a function whose handler is written out in a suite comes
/// to exist at all.
async fn given_function(router: &MultiServiceRouter, case: &str, role_arn: &str) -> String {
    let template = json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "Worker": {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "FunctionName": FUNCTION_NAME,
                    "Runtime": "python3.12",
                    "Handler": "index.handler",
                    "Role": role_arn,
                    "Timeout": FUNCTION_TIMEOUT,
                    "Code": { "ZipFile": WORKER_HANDLER },
                },
            },
        },
    })
    .to_string();
    let (status, answered) = query(
        router,
        "cloudformation",
        "2010-05-15",
        "CreateStack",
        &[("StackName", FUNCTION_STACK), ("TemplateBody", &template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack({FUNCTION_STACK:?}) must be accepted, got {status} with \
         {answered}"
    );
    let mut reported = stack_status(router, FUNCTION_STACK).await;
    for _ in 0..LOOKS {
        if reported.0 == CREATE_COMPLETE {
            break;
        }
        tokio::time::sleep(LOOK).await;
        reported = stack_status(router, FUNCTION_STACK).await;
    }
    assert_eq!(
        reported.0, CREATE_COMPLETE,
        "case {case:?}: the function's stack must reach {CREATE_COMPLETE}, last saw {}",
        reported.1
    );
    let mut configuration = Value::Null;
    for _ in 0..LOOKS {
        let uri = format!("/2015-03-31/functions/{FUNCTION_NAME}/configuration");
        configuration = lambda_get(router, &uri).await;
        if configuration["State"].as_str() == Some(FUNCTION_ACTIVE) {
            let arn = configuration["FunctionArn"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: the function must report its ARN, got {configuration}")
            });
            return arn.to_string();
        }
        tokio::time::sleep(LOOK).await;
    }
    panic!("case {case:?}: the function must reach {FUNCTION_ACTIVE}, last saw {configuration}");
}

/// The definition a row runs: ONE `Task` state making the optimized invocation under the
/// role the execution's own input names, with the `Credentials` block the row carries.
fn definition(function_arn: &str, declares_external_id: bool) -> Value {
    let mut credentials = json!({ "RoleArn.$": "$.roleArn" });
    if declares_external_id {
        credentials["ExternalId.$"] = json!("$.extid");
    }
    json!({
        "StartAt": STATE_NAME,
        "States": {
            STATE_NAME: {
                "Type": "Task",
                "Resource": INVOKE_RESOURCE,
                "Credentials": credentials,
                "Parameters": {
                    "FunctionName": function_arn,
                    "Payload.$": "$",
                },
                "End": true,
            },
        },
    })
}

/// An EXPRESS state machine over `definition`; answers its ARN.
async fn given_machine(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    definition: &Value,
    role_arn: &str,
) -> String {
    let created = sfn(
        router,
        case,
        "CreateStateMachine",
        &json!({
            "name": name,
            "definition": definition.to_string(),
            "roleArn": role_arn,
            "type": "EXPRESS",
        }),
    )
    .await;
    created["stateMachineArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateStateMachine must answer an ARN"))
        .to_string()
}

/// The sentence this service fails a `Task` state with when the execution role may not take
/// on the role that state's `Credentials` named: every word fixed, the two roles its own.
fn unassumable_cause(execution_role: &str, target: &str) -> String {
    format!(
        "The role {execution_role} is not authorized to assume the task state's role, {target}."
    )
}

/// The sentence this service fails a `Task` state with when the `Credentials` it resolved
/// could not be used to start the task: the state names itself around the resolved members,
/// stated as JSON in name order, and the constraint they broke.
fn unusable_credentials_cause(external_id: &str, role_arn: &str) -> String {
    let resolved = json!({ "ExternalId": external_id, "RoleArn": role_arn });
    format!(
        "An error occurred while executing the state '{STATE_NAME}' (entered at the event id \
         #{ENTERED_EVENT_ID}). The Credentials '{resolved}' could not be used to start the \
         Task: [{EXTERNAL_ID_CONSTRAINT}]"
    )
}

/// What a row expects of the run: the call was made under the task role, or the task failed
/// in one of the two ways this rule distinguishes.
enum Expected {
    /// The invocation happened: the run's output carries the function's own answer.
    Invoked,
    /// The assume was refused: the task failed and no call was made.
    AssumeRefused,
    /// The resolved external id is outside the token service's own bound, so the state failed
    /// before the assume.
    UnusableCredentials,
}

/// One row: what the state declares as its external id, what the target role's trust narrows
/// the assume to, and what the run must then do.
struct Row {
    case: &'static str,
    /// The `ExternalId` the state resolves, or `None` for a state that declares none — whose
    /// assume presents the state machine's own ARN.
    declared: Option<String>,
    /// What the target role's trust narrows the assume to: `None` for a trust that narrows it
    /// to nothing, and otherwise the value it demands — [`MACHINE_ARN`] standing for the
    /// state machine's own ARN, which is only known once the machine exists.
    trusted: Option<String>,
    expected: Expected,
}

/// The stand-in a row's `trusted` uses for the state machine's own ARN, which a row cannot
/// spell: it is minted by the create.
const MACHINE_ARN: &str = "<the state machine's own ARN>";

/// The rows: the two axes of the rule crossed — whether the state declares an external id,
/// and what the trust narrows the assume to — plus each end of the bound the resolved value
/// is held to.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no ExternalId declared, against a trust that narrows the assume to nothing",
            declared: None,
            trusted: None,
            expected: Expected::Invoked,
        },
        Row {
            case: "no ExternalId declared, against a trust narrowed to the state machine's \
                   own ARN, which is the default the assume presents",
            declared: None,
            trusted: Some(MACHINE_ARN.to_string()),
            expected: Expected::Invoked,
        },
        Row {
            case: "no ExternalId declared, against a trust narrowed to another value",
            declared: None,
            trusted: Some("some-other-guard".to_string()),
            expected: Expected::AssumeRefused,
        },
        Row {
            case: "a declared ExternalId the trust is narrowed to",
            declared: Some("tenant-7:guard".to_string()),
            trusted: Some("tenant-7:guard".to_string()),
            expected: Expected::Invoked,
        },
        Row {
            case: "a declared ExternalId REPLACES the default, so a trust narrowed to the \
                   state machine's own ARN no longer admits the assume",
            declared: Some("tenant-7:guard".to_string()),
            trusted: Some(MACHINE_ARN.to_string()),
            expected: Expected::AssumeRefused,
        },
        Row {
            case: "a declared ExternalId the trust narrows the assume to another value than",
            declared: Some("tenant-7:guard".to_string()),
            trusted: Some("some-other-guard".to_string()),
            expected: Expected::AssumeRefused,
        },
        Row {
            case: "the shortest ExternalId the bound admits",
            declared: Some("a".repeat(EXTERNAL_ID_MIN)),
            trusted: Some("a".repeat(EXTERNAL_ID_MIN)),
            expected: Expected::Invoked,
        },
        Row {
            case: "one character, under the minimum of the bound",
            declared: Some("a".to_string()),
            trusted: None,
            expected: Expected::UnusableCredentials,
        },
        Row {
            case: "the longest ExternalId the bound admits",
            declared: Some("a".repeat(EXTERNAL_ID_MAX)),
            trusted: Some("a".repeat(EXTERNAL_ID_MAX)),
            expected: Expected::Invoked,
        },
        Row {
            case: "one character past the maximum of the bound",
            declared: Some("a".repeat(EXTERNAL_ID_MAX + 1)),
            trusted: None,
            expected: Expected::UnusableCredentials,
        },
        Row {
            case: "a character the bound's own pattern does not admit",
            declared: Some("tenant 7".to_string()),
            trusted: None,
            expected: Expected::UnusableCredentials,
        },
    ]
}

/// RULE: a `Task` state's `Credentials` assume presents an external id — the declared value,
/// or the state machine's own ARN by default — the target role's trust decides the call
/// against THAT value, and a resolved value outside the token service's own bound fails the
/// state before any assume.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_task_credentials_assume_presents_its_external_id() {
    let setup = "the function, the roles and the machines every row shares";
    let router = build_router();

    let function_role = given_role(
        &router,
        setup,
        "xsvc-task-credentials-handler-role",
        &trusts_the_service("lambda.amazonaws.com"),
        json!([{
            "Effect": "Allow",
            "Action": ["logs:CreateLogGroup", "logs:CreateLogStream", "logs:PutLogEvents"],
            "Resource": "*",
        }]),
    )
    .await;
    let function_arn = given_function(&router, setup, &function_role).await;
    // The EXECUTION role may assume a task role and write its logs. It carries NO invocation
    // grant at all, so every invocation below happens only under the TASK role.
    let execution_role = given_role(
        &router,
        setup,
        "xsvc-task-credentials-execution-role",
        &trusts_the_service("states.amazonaws.com"),
        json!([
            {
                "Effect": "Allow",
                "Action": ["logs:CreateLogGroup", "logs:CreateLogStream", "logs:PutLogEvents"],
                "Resource": "*",
            },
            { "Effect": "Allow", "Action": ASSUME_ACTION, "Resource": "*" },
        ]),
    )
    .await;

    // One machine per FORM of the member: the rows that declare an external id read it out of
    // the execution's input, the rest leave the default.
    let plain = given_machine(
        &router,
        setup,
        "xsvc-task-credentials-plain",
        &definition(&function_arn, false),
        &execution_role,
    )
    .await;
    let with_external_id = given_machine(
        &router,
        setup,
        "xsvc-task-credentials-external-id",
        &definition(&function_arn, true),
        &execution_role,
    )
    .await;

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let machine = match row.declared.is_some() {
            true => with_external_id.as_str(),
            false => plain.as_str(),
        };
        // The value the trust narrows the assume to, with the stand-in for the machine's own
        // ARN resolved to the ARN of the machine this row runs.
        let trusted = row.trusted.as_deref().map(|value| match value {
            MACHINE_ARN => machine.to_string(),
            other => other.to_string(),
        });
        let task_role = given_role(
            &router,
            case,
            &format!("xsvc-task-credentials-target-{index}"),
            &trusts_the_role(&execution_role, trusted.as_deref()),
            json!([{
                "Effect": "Allow",
                "Action": INVOKE_ACTION,
                "Resource": function_arn.clone(),
            }]),
        )
        .await;

        let mut input = json!({ "roleArn": task_role });
        if let Some(declared) = row.declared.as_deref() {
            input["extid"] = json!(declared);
        }
        let answered = sfn(
            &router,
            case,
            "StartSyncExecution",
            &json!({ "stateMachineArn": machine, "input": input.to_string() }),
        )
        .await;

        match row.expected {
            Expected::Invoked => {
                assert_eq!(
                    answered["status"].as_str(),
                    Some(SUCCEEDED),
                    "case {case:?}: an assume the trust admits must run the invocation under \
                     the task role, got {answered}"
                );
                let output: Value = answered["output"]
                    .as_str()
                    .map(|text| {
                        serde_json::from_str(text).unwrap_or_else(|why| {
                            panic!("case {case:?}: the output must be JSON, got {text:?} ({why})")
                        })
                    })
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: a run that invoked must report its output, got \
                                {answered}")
                    });
                assert_eq!(
                    output["Payload"]["ok"].as_bool(),
                    Some(true),
                    "case {case:?}: the output must carry the function's own answer, got \
                     {output}"
                );
            }
            Expected::AssumeRefused => {
                assert_eq!(
                    (
                        answered["status"].as_str(),
                        answered["error"].as_str(),
                        answered["cause"].as_str(),
                    ),
                    (
                        Some(FAILED),
                        Some(TASK_FAILED_ERROR),
                        Some(unassumable_cause(&execution_role, &task_role).as_str()),
                    ),
                    "case {case:?}: an assume the trust does not admit must fail the task with \
                     this service's own sentence, got {answered}"
                );
                assert_eq!(
                    answered.get("output"),
                    None,
                    "case {case:?}: a call that was never made reports no output, got {answered}"
                );
            }
            Expected::UnusableCredentials => {
                let declared = row
                    .declared
                    .as_deref()
                    .expect("a row outside the bound declares the value it is outside of");
                assert_eq!(
                    (
                        answered["status"].as_str(),
                        answered["error"].as_str(),
                        answered["cause"].as_str(),
                    ),
                    (
                        Some(FAILED),
                        Some(RUNTIME_ERROR),
                        Some(unusable_credentials_cause(declared, &task_role).as_str()),
                    ),
                    "case {case:?}: an external id outside the token service's own bound must \
                     fail the state before the assume, got {answered}"
                );
                assert_eq!(
                    answered.get("output"),
                    None,
                    "case {case:?}: a state that failed before the assume reports no output, \
                     got {answered}"
                );
            }
        }
    }
}

/// RULE (the same assume, over the role's own LIFECYCLE): the credential a task's call is
/// made with speaks for the role the account holds under that name AT THE MOMENT of the call,
/// so a role replaced under the same name is assumed again rather than acted for by the
/// credential of the role it replaced — which no service would recognise.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_task_role_replaced_under_its_name_is_assumed_again() {
    let setup = "the function, the roles and the machine both runs share";
    let router = build_router();

    let function_role = given_role(
        &router,
        setup,
        "xsvc-replaced-handler-role",
        &trusts_the_service("lambda.amazonaws.com"),
        json!([{
            "Effect": "Allow",
            "Action": ["logs:CreateLogGroup", "logs:CreateLogStream", "logs:PutLogEvents"],
            "Resource": "*",
        }]),
    )
    .await;
    let function_arn = given_function(&router, setup, &function_role).await;
    let execution_role = given_role(
        &router,
        setup,
        "xsvc-replaced-execution-role",
        &trusts_the_service("states.amazonaws.com"),
        json!([{ "Effect": "Allow", "Action": ASSUME_ACTION, "Resource": "*" }]),
    )
    .await;
    let machine = given_machine(
        &router,
        setup,
        "xsvc-replaced-machine",
        &definition(&function_arn, false),
        &execution_role,
    )
    .await;

    let target = "xsvc-replaced-target-role";
    let grant = json!([{
        "Effect": "Allow",
        "Action": INVOKE_ACTION,
        "Resource": function_arn.clone(),
    }]);
    // (case, whether the role is created again under the same name first)
    let rows = [
        ("the role as first created", false),
        ("the role replaced under the same name", true),
    ];
    for (case, replaced) in rows {
        if replaced {
            iam(
                &router,
                case,
                "DeleteRolePolicy",
                &[("RoleName", target), ("PolicyName", "inline")],
            )
            .await;
            iam(&router, case, "DeleteRole", &[("RoleName", target)]).await;
        }
        let task_role = given_role(
            &router,
            case,
            target,
            &trusts_the_role(&execution_role, None),
            grant.clone(),
        )
        .await;
        let answered = sfn(
            &router,
            case,
            "StartSyncExecution",
            &json!({
                "stateMachineArn": machine,
                "input": json!({ "roleArn": task_role }).to_string(),
            }),
        )
        .await;
        assert_eq!(
            answered["status"].as_str(),
            Some(SUCCEEDED),
            "case {case:?}: the task must be made under the role the account holds under \
             {target:?} now, got {answered}"
        );
        let output: Value = answered["output"]
            .as_str()
            .map(|text| {
                serde_json::from_str(text).unwrap_or_else(|why| {
                    panic!("case {case:?}: the output must be JSON, got {text:?} ({why})")
                })
            })
            .unwrap_or_else(|| {
                panic!("case {case:?}: a run that invoked must report its output, got {answered}")
            });
        assert_eq!(
            output["Payload"]["ok"].as_bool(),
            Some(true),
            "case {case:?}: the output must carry the function's own answer, got {output}"
        );
    }
}
