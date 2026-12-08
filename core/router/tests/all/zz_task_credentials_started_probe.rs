// SPDX-License-Identifier: CC0-1.0

//! The same `Task`-`Credentials` rule as `all/sfn_task_credentials_assume_decides_the_invocation.rs`,
//! probed on the STARTED BINARY: the emulator a client launches, over its own TLS socket, with
//! every request signed and verified.
//!
//! RULE: a `Task` state carrying `Credentials` makes its integration call under the role
//! `RoleArn` names, and the assume of that role presents an external id — the value
//! `ExternalId` resolved to, or the state machine's own ARN where the member declares none —
//! so the target role's trust policy, judged against THAT value, decides whether the call
//! happens. An assume its trust admits runs the integration under that role and the run
//! reports the call's own answer; one its trust does not admit fails the task
//! (`States.TaskFailed` with this service's sentence for a target role it could not take on)
//! and makes no call; and a resolved external id outside the bound the token service's own
//! `AssumeRole$ExternalId` carries fails the state before the assume (`States.Runtime` with
//! this service's `Credentials` sentence).
//!
//! It lives beside the in-process suite rather than replacing it because the two answer
//! different questions: that one drives the rule over a TABLE of forms and bounds, this one
//! shows the same rule holding for the process a client really talks to — a credential the
//! started emulator's own verifier accepts, a deployment package CloudFormation archived, and
//! a `python3.12` handler the started process runs.
//!
//! The rows differ along what the rule generalises over: what the target role's trust narrows
//! the assume to (nothing, the state machine's own ARN, another value) and whether the state
//! declares an external id the token service's bound admits.

use serde_json::{json, Value};

// Starting the built binary, deploying a stack on it and reading a stack output are
// `crate::cfn_deployed_pipeline_on_a_started_emulator`'s; the `all` target is one crate root,
// so this suite borrows all three rather than carrying a second copy of each.
use crate::cfn_deployed_pipeline_on_a_started_emulator::{deployed, output, Started};
use crate::query_wire::opt_element;

/// The handler every row's task invokes: it reports a document computed from the event it was
/// handed, which is what a run that really reached the function puts out.
const WORKER_HANDLER: &str = r#"
def handler(event, context):
    return {"ok": True, "saw": sorted(event.keys())}
"#;

/// The stack the handler is deployed by, and the function's own name.
const FUNCTION_STACK: &str = "xsvc-started-task-credentials";
const FUNCTION_NAME: &str = "xsvc-started-task-credentials-worker";

/// The optimized Lambda invocation every row's `Task` names.
const INVOKE_RESOURCE: &str = "arn:aws:states:::lambda:invoke";

/// The action the assume Step Functions makes for a `Task` state's `Credentials` is subject
/// to, which the target role's trust has to cover.
const ASSUME_ACTION: &str = "sts:AssumeRole";

/// The action an invocation is subject to: the one Lambda PUBLISHES for `Invoke`, which is not
/// the operation's own name.
const INVOKE_ACTION: &str = "lambda:InvokeFunction";

/// The condition key a trust policy narrows an assume's external id by.
const EXTERNAL_ID_KEY: &str = "sts:ExternalId";

/// The statuses and ASL errors the rows read.
const SUCCEEDED: &str = "SUCCEEDED";
const FAILED: &str = "FAILED";
const TASK_FAILED_ERROR: &str = "States.TaskFailed";
const RUNTIME_ERROR: &str = "States.Runtime";

/// The one state every definition declares, and the history event it is ENTERED at in a run of
/// a one-state definition: the run's own `ExecutionStarted` is #1, so the state is entered at
/// #2.
const STATE_NAME: &str = "Invoke";
const ENTERED_EVENT_ID: i64 = 2;

/// What the token service states about an `ExternalId` outside its own bound
/// (`AssumeRole$ExternalId`: `@length 2..1224`, `@pattern ^[\w+=,.@:\/-]*$`), which is what the
/// task's failure quotes — the whole sentence fixed, echoing no value.
const EXTERNAL_ID_CONSTRAINT: &str =
    "'ExternalId' must be between 2 and 1224 characters, containing only letters, numbers, \
     plus (+), equals (=), comma (,), period (.), at (@), colon (:), forward slash (/), and \
     hyphen (-)";

/// A role trusting `trust` and carrying `statements` as its one inline document, by the ARN
/// IAM's own `CreateRole` reported for it.
fn given_role(emulator: &Started, case: &str, name: &str, trust: &Value, statements: Value) -> String {
    let (status, body) = emulator.form_call(
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", name),
            ("AssumeRolePolicyDocument", &trust.to_string()),
        ],
    );
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole({name:?}) must answer 200, got {status} with {body}"
    );
    let arn = opt_element(&body, "Arn")
        .unwrap_or_else(|| panic!("case {case:?}: CreateRole({name:?}) must answer an ARN"));
    let document = json!({ "Version": "2012-10-17", "Statement": statements }).to_string();
    let (status, body) = emulator.form_call(
        "iam",
        "2010-05-08",
        "PutRolePolicy",
        &[
            ("RoleName", name),
            ("PolicyName", "inline"),
            ("PolicyDocument", &document),
        ],
    );
    assert_eq!(
        status, 200,
        "case {case:?}: PutRolePolicy({name:?}) must answer 200, got {status} with {body}"
    );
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

/// The trust document a role a `Task` state's `Credentials` names carries: the execution role is
/// the identity the assume is made as, so it is the principal that role has to trust — narrowed,
/// where `external_id` is given, to the external id that assume has to present.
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

/// One Step Functions call, requiring a 200, answered as its parsed body.
fn sfn(emulator: &Started, case: &str, operation: &str, body: &Value) -> Value {
    let (status, answered) = emulator.rpc(
        "states",
        &format!("AWSStepFunctions.{operation}"),
        "application/x-amz-json-1.0",
        body,
    );
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must answer 200, got {status} with {answered}"
    );
    serde_json::from_str(&answered)
        .unwrap_or_else(|why| panic!("case {case:?}: {operation} must answer JSON ({why})"))
}

/// The definition a row runs: ONE `Task` state making the optimized invocation under the role
/// the execution's own input names, with the `Credentials` block the row carries.
fn definition(function_arn: &str, declares_external_id: bool) -> String {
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
                "Parameters": { "FunctionName": function_arn, "Payload.$": "$" },
                "End": true,
            },
        },
    })
    .to_string()
}

/// An EXPRESS state machine over `definition`; answers its ARN.
fn given_machine(
    emulator: &Started,
    case: &str,
    name: &str,
    definition: &str,
    role_arn: &str,
) -> String {
    let created = sfn(
        emulator,
        case,
        "CreateStateMachine",
        &json!({
            "name": name,
            "definition": definition,
            "roleArn": role_arn,
            "type": "EXPRESS",
        }),
    );
    created["stateMachineArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateStateMachine must answer an ARN"))
        .to_string()
}

/// The sentence this service fails a `Task` state with when the execution role may not take on
/// the role that state's `Credentials` named: every word fixed, the two roles its own.
fn unassumable_cause(execution_role: &str, target: &str) -> String {
    format!(
        "The role {execution_role} is not authorized to assume the task state's role, {target}."
    )
}

/// The sentence this service fails a `Task` state with when the `Credentials` it resolved could
/// not be used to start the task: the state names itself around the resolved members, stated as
/// JSON in name order, and the constraint they broke.
fn unusable_credentials_cause(external_id: &str, role_arn: &str) -> String {
    let resolved = json!({ "ExternalId": external_id, "RoleArn": role_arn });
    format!(
        "An error occurred while executing the state '{STATE_NAME}' (entered at the event id \
         #{ENTERED_EVENT_ID}). The Credentials '{resolved}' could not be used to start the \
         Task: [{EXTERNAL_ID_CONSTRAINT}]"
    )
}

/// What a row expects of the run.
enum Expected {
    /// The invocation happened: the run's output carries the function's own answer.
    Invoked,
    /// The assume was refused: the task failed and no call was made.
    AssumeRefused,
    /// The resolved external id is outside the token service's own bound, so the state failed
    /// before the assume.
    UnusableCredentials,
}

/// The stand-in a row uses for the state machine's own ARN, which a row cannot spell: it is
/// minted by the create.
const MACHINE_ARN: &str = "<the state machine's own ARN>";

/// One row: what the state declares as its external id, what the target role's trust narrows the
/// assume to, and what the run must then do.
struct Row {
    case: &'static str,
    declared: Option<&'static str>,
    trusted: Option<&'static str>,
    expected: Expected,
}

/// The three phases of this rule, plus the default-external-id row that shows WHICH value the
/// assume presents when the state declares none.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no ExternalId declared, against a trust that narrows the assume to nothing",
            declared: None,
            trusted: None,
            expected: Expected::Invoked,
        },
        Row {
            case: "no ExternalId declared, against a trust narrowed to the state machine's own \
                   ARN, which is the default the assume presents",
            declared: None,
            trusted: Some(MACHINE_ARN),
            expected: Expected::Invoked,
        },
        Row {
            case: "no ExternalId declared, against a trust narrowed to another value",
            declared: None,
            trusted: Some("some-other-guard"),
            expected: Expected::AssumeRefused,
        },
        Row {
            case: "a declared ExternalId of one character, under the minimum of the bound",
            declared: Some("a"),
            trusted: None,
            expected: Expected::UnusableCredentials,
        },
    ]
}

/// RULE: on the emulator a client starts, a `Task` state's `Credentials` assume presents its
/// external id, the target role's trust decides the call against that value, and a resolved
/// value outside the token service's own bound fails the state before any assume.
#[test]
fn a_started_emulator_decides_a_task_credentials_assume_by_its_external_id() {
    let setup = "the function, the roles and the machines every row shares";
    let emulator = Started::start();

    let function_role = given_role(
        &emulator,
        setup,
        "xsvc-started-credentials-handler-role",
        &trusts_the_service("lambda.amazonaws.com"),
        json!([{
            "Effect": "Allow",
            "Action": ["logs:CreateLogGroup", "logs:CreateLogStream", "logs:PutLogEvents"],
            "Resource": "*",
        }]),
    );
    let template = json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "Worker": {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "FunctionName": FUNCTION_NAME,
                    "Runtime": "python3.12",
                    "Handler": "index.handler",
                    "Role": function_role,
                    // Generous, because what is under test is the identity the call was made
                    // under and not how fast a host runs the handler.
                    "Timeout": 120,
                    "Code": { "ZipFile": WORKER_HANDLER },
                },
            },
        },
        "Outputs": { "FunctionArn": { "Value": { "Fn::GetAtt": ["Worker", "Arn"] } } },
    })
    .to_string();
    let outputs = deployed(&emulator, setup, FUNCTION_STACK, &template);
    let function_arn = output(&outputs, setup, "FunctionArn");

    // The EXECUTION role may assume a task role and write its logs. It carries NO invocation
    // grant at all, so every invocation below happens only under the TASK role.
    let execution_role = given_role(
        &emulator,
        setup,
        "xsvc-started-credentials-execution-role",
        &trusts_the_service("states.amazonaws.com"),
        json!([
            {
                "Effect": "Allow",
                "Action": ["logs:CreateLogGroup", "logs:CreateLogStream", "logs:PutLogEvents"],
                "Resource": "*",
            },
            { "Effect": "Allow", "Action": ASSUME_ACTION, "Resource": "*" },
        ]),
    );
    // One machine per FORM of the member: the row that declares an external id reads it out of
    // the execution's input, the rest leave the default.
    let plain = given_machine(
        &emulator,
        setup,
        "xsvc-started-credentials-plain",
        &definition(&function_arn, false),
        &execution_role,
    );
    let with_external_id = given_machine(
        &emulator,
        setup,
        "xsvc-started-credentials-external-id",
        &definition(&function_arn, true),
        &execution_role,
    );

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let machine = match row.declared.is_some() {
            true => with_external_id.as_str(),
            false => plain.as_str(),
        };
        let trusted = row.trusted.map(|value| match value {
            MACHINE_ARN => machine.to_string(),
            other => other.to_string(),
        });
        let task_role = given_role(
            &emulator,
            case,
            &format!("xsvc-started-credentials-target-{index}"),
            &trusts_the_role(&execution_role, trusted.as_deref()),
            json!([{
                "Effect": "Allow",
                "Action": INVOKE_ACTION,
                "Resource": function_arn.clone(),
            }]),
        );
        let mut input = json!({ "roleArn": task_role });
        if let Some(declared) = row.declared {
            input["extid"] = json!(declared);
        }
        let answered = sfn(
            &emulator,
            case,
            "StartSyncExecution",
            &json!({
                "stateMachineArn": machine,
                "input": input.to_string(),
            }),
        );

        match row.expected {
            Expected::Invoked => {
                assert_eq!(
                    answered["status"].as_str(),
                    Some(SUCCEEDED),
                    "case {case:?}: an assume the trust admits must run the invocation under the \
                     task role, got {answered}; the log:\n{}",
                    emulator.log()
                );
                let output: Value = answered["output"]
                    .as_str()
                    .map(|text| {
                        serde_json::from_str(text).unwrap_or_else(|why| {
                            panic!("case {case:?}: the output must be JSON, got {text:?} ({why})")
                        })
                    })
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: a run that invoked must report its output, got \
                             {answered}"
                        )
                    });
                assert_eq!(
                    output["Payload"]["ok"].as_bool(),
                    Some(true),
                    "case {case:?}: the output must carry the function's own answer, got {output}"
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
                    "case {case:?}: a state that failed before the assume reports no output, got \
                     {answered}"
                );
            }
        }
    }
}
