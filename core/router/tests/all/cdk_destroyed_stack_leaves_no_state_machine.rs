// SPDX-License-Identifier: CC0-1.0

//! What an IaC app's `destroy` half leaves of the AWS Step Functions state machines its stack
//! declared, driven over both services' own wires on one assembled engine.
//!
//! RULE: a stack's resource is reported deleted only once the service that OWNS it no longer
//! holds it, so a stack that has settled `DELETE_COMPLETE` has nothing left in any owning
//! service — the FIRST call addressed to the handle the stack published already reports the
//! resource absent, and the identifier it held is free for a redeployment. For an
//! `AWS::StepFunctions::StateMachine` that means `DescribeStateMachine` on the ARN the stack
//! published is refused HTTP 400 `StateMachineDoesNotExist` carrying `State Machine Does Not
//! Exist: '<stateMachineArn>'`, the ARN is in no listing of that service, and
//! `CreateStateMachine` for the same name is served again.
//!
//! No wait of this suite's own stands between the settled teardown and that read: waiting for
//! the record to go after the stack already said it had is exactly the leak the rule forbids —
//! a client that confirmed a teardown through CloudFormation would still be served the
//! workflow, so its wait-for-absence step never returns and its name stays taken.
//!
//! The rows differ along what the rule generalises over: the path the client deployed the
//! stack by (`CreateStack`, and the `CreateChangeSet(ChangeSetType=CREATE)` +
//! `ExecuteChangeSet` pair an IaC tool's deploy makes), how many machines the one stack
//! declares, and whether a run of a machine has not finished when the stack is destroyed —
//! which is what the OWNING service's own deletion has to wait for before the record goes.
//!
//! Every expected value is computed here from what the row declares plus the ARN the stack
//! published, never read back out of the answer being checked.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery form encoder and the XML readers this crate writes ONCE
// (`tests/all/query_wire.rs`): "Nothing new should write another one — call this module."
use super::query_wire::{elements, form_encode, opt_element, outputs_of};

/// The Region every call below is addressed in, and the one every minted ARN carries.
const REGION: &str = "us-east-1";

/// The role every declared machine runs its executions as, which the type requires. Nothing
/// resolves it here, so no case depends on the account holding it.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/StatesExecutionRole";

/// The error code Step Functions refuses a call naming a state machine it does not hold with
/// (its own modelled refusal, HTTP 400).
const STATE_MACHINE_DOES_NOT_EXIST: &str = "StateMachineDoesNotExist";

/// The status `DescribeStateMachine` reports a usable state machine in
/// (`StateMachineStatus`: ACTIVE | DELETING).
const ACTIVE: &str = "ACTIVE";

/// The status a run that has not finished is reported in (`ExecutionStatus`).
const RUNNING: &str = "RUNNING";

/// The name of the change set the plan-then-execute rows deploy through.
const CHANGE_SET: &str = "iac-deploy";

/// The terminal statuses of the two stack operations each row drives.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// How long a case lets a stack operation or a change set settle, and how often it looks
/// again. Generous next to every span the emulator holds one open for, because what ends each
/// wait is the STATUS APPEARING and never the clock.
const SETTLE_DEADLINE: Duration = Duration::from_secs(90);
/// See [`SETTLE_DEADLINE`].
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// A workflow that finishes by itself, so a machine carrying it has nothing for its deletion
/// to wait for.
const QUICK_DEFINITION: &str =
    r#"{"StartAt":"Done","States":{"Done":{"Type":"Pass","End":true}}}"#;

/// A workflow whose run waits for far longer than this suite runs, so a run started on it is
/// one the machine's deletion still has to deal with when the stack is destroyed.
const HELD_DEFINITION: &str =
    r#"{"StartAt":"Hold","States":{"Hold":{"Type":"Wait","Seconds":1200,"End":true}}}"#;

/// One state machine a row's stack declares.
struct Machine {
    /// The logical id the template declares it under, which also names its output.
    logical_id: &'static str,
    /// The name the declaration states, which is what the machine's ARN is built from.
    name: &'static str,
    /// The `StateMachineType` the declaration states.
    machine_type: &'static str,
    /// The workflow the declaration states.
    definition: &'static str,
    /// Whether a run is started on it before the teardown, and so has not finished when the
    /// stack is destroyed.
    start_a_run: bool,
}

/// How the client deployed the stack.
enum Deploy {
    /// One `CreateStack` carrying the template.
    CreateStack,
    /// `CreateChangeSet(ChangeSetType=CREATE)`, a wait for the plan, then `ExecuteChangeSet` —
    /// the pair an IaC tool's deploy makes.
    ChangeSetPair,
}

/// One row: a stack, the path it was deployed by, and the machines it declares.
struct Row {
    case: &'static str,
    stack: &'static str,
    deploy: Deploy,
    machines: Vec<Machine>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The simplest shape: one machine with nothing running on it, so the owning
            // service's deletion has nothing at all to wait for.
            case: "one idle machine, deployed by CreateStack",
            stack: "iac-sfn-create-stack",
            deploy: Deploy::CreateStack,
            machines: vec![Machine {
                logical_id: "Workflow",
                name: "iac-create-stack-workflow",
                machine_type: "STANDARD",
                definition: QUICK_DEFINITION,
                start_a_run: false,
            }],
        },
        Row {
            // The deploy path an IaC app takes, over a machine still running a workflow: "a
            // state machine is deleted only when all its executions are completed", so the
            // owning service holds the record past the call the stack made and the stack's own
            // teardown is not finished either.
            case: "one machine still running a workflow, deployed by the change-set pair",
            stack: "iac-sfn-change-set",
            deploy: Deploy::ChangeSetPair,
            machines: vec![Machine {
                logical_id: "Workflow",
                name: "iac-change-set-workflow",
                machine_type: "STANDARD",
                definition: HELD_DEFINITION,
                start_a_run: true,
            }],
        },
        Row {
            // Two machines in ONE stack, only one of them busy: the one whose deletion has to
            // wait must not leave the other behind, and neither may outlive the stack.
            case: "two machines in one stack, one of them busy, deployed by the change-set pair",
            stack: "iac-sfn-two-machines",
            deploy: Deploy::ChangeSetPair,
            machines: vec![
                Machine {
                    logical_id: "Extract",
                    name: "iac-two-machines-extract",
                    machine_type: "STANDARD",
                    definition: HELD_DEFINITION,
                    start_a_run: true,
                },
                Machine {
                    logical_id: "Load",
                    name: "iac-two-machines-load",
                    machine_type: "STANDARD",
                    definition: QUICK_DEFINITION,
                    start_a_run: false,
                },
            ],
        },
    ]
}

/// The template of a row: one state machine per declared machine, each publishing its ARN as
/// an output — "Ref returns the ARN of the state machine", which is the handle every Step
/// Functions call takes.
fn template(row: &Row) -> String {
    let mut resources = Map::new();
    let mut outputs = Map::new();
    for machine in &row.machines {
        resources.insert(
            machine.logical_id.to_string(),
            json!({
                "Type": "AWS::StepFunctions::StateMachine",
                "Properties": {
                    "StateMachineName": machine.name,
                    "DefinitionString": machine.definition,
                    "RoleArn": ROLE_ARN,
                    "StateMachineType": machine.machine_type,
                },
            }),
        );
        outputs.insert(
            arn_output(machine.logical_id),
            json!({"Value": {"Ref": machine.logical_id}}),
        );
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": Value::Object(resources),
        "Outputs": Value::Object(outputs),
    })
    .to_string()
}

/// The output key a machine's ARN is published under.
fn arn_output(logical_id: &str) -> String {
    format!("{logical_id}Arn")
}

/// The ARN a state machine called `name` carries: the total function of the Region, the
/// account and the name both services compute it from.
fn state_machine_arn(name: &str) -> String {
    format!(
        "arn:aws:states:{REGION}:{}:stateMachine:{name}",
        engine::emulator_account_id()
    )
}

/// The sentence the refusal carries: the condition the error shape names, then the ARN the
/// request asked about.
fn expected_missing_message(arn: &str) -> String {
    format!("State Machine Does Not Exist: '{arn}'")
}

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them. Request authentication is off, as in the other
/// CloudFormation suites here; the in-process callback CloudFormation makes signs its own
/// request either way.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_sfn_awsstepfunctions::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service` in [`REGION`], which
/// is what routes the request and what each handler reads its Region from. The signature is
/// never checked: this router runs with request authentication off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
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

/// Call one Step Functions operation (`sigv4Name: states`, service shape `AWSStepFunctions`,
/// `awsJson1_0`).
async fn sfn(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("states.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("AWSStepFunctions.{operation}"))
        .header("authorization", authorization("states"))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// The error code a refusal of an awsJson service carries, read off `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .map(|code| code.rsplit('#').next().unwrap_or(code).to_string())
        .unwrap_or_default()
}

/// A required string member of an answer.
fn text(case: &str, answered: &Value, member: &str) -> String {
    answered
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no {member} in {answered}"))
        .to_string()
}

/// Poll `DescribeStacks` the way a client's waiter does and answer the body that reported the
/// status the stack SETTLED on — the first status that is not an operation in flight. `stack`
/// is a name or a stack id; a destroyed stack is still described under its id.
async fn settled_stack(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks({stack:?}), got {status} with \
             {body}"
        );
        if !opt_element(&body, "StackStatus")
            .unwrap_or_default()
            .ends_with("_IN_PROGRESS")
        {
            return body;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: the stack operation of {stack:?} never settled: {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Poll `DescribeChangeSet` the way a deploying tool's waiter does and answer the status the
/// creation settled on, with the body it was read from.
async fn settled_change_set(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> (String, String) {
    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = cloudformation(
            router,
            "DescribeChangeSet",
            &[("StackName", stack), ("ChangeSetName", CHANGE_SET)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeChangeSet, got {status} with {body}"
        );
        let settled = opt_element(&body, "Status").unwrap_or_default();
        if settled == "CREATE_COMPLETE" || settled == "FAILED" {
            return (settled, body);
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: the change set of {stack:?} never settled: {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Deploy `row`'s template by the path the row states, and answer the `DescribeStacks` body of
/// the create's terminal status.
async fn deploy(router: &MultiServiceRouter, row: &Row) -> String {
    let case = row.case;
    let body = template(row);
    match row.deploy {
        Deploy::CreateStack => {
            let (status, created) = cloudformation(
                router,
                "CreateStack",
                &[("StackName", row.stack), ("TemplateBody", &body)],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {created}"
            );
        }
        Deploy::ChangeSetPair => {
            let (status, created) = cloudformation(
                router,
                "CreateChangeSet",
                &[
                    ("StackName", row.stack),
                    ("ChangeSetName", CHANGE_SET),
                    ("ChangeSetType", "CREATE"),
                    ("TemplateBody", &body),
                ],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from CreateChangeSet, got {status} with \
                 {created}"
            );
            let (settled, described) = settled_change_set(router, case, row.stack).await;
            assert_eq!(
                settled, "CREATE_COMPLETE",
                "case {case:?}: the plan must be offered for execution, got {described}"
            );
            let (status, executed) = cloudformation(
                router,
                "ExecuteChangeSet",
                &[("StackName", row.stack), ("ChangeSetName", CHANGE_SET)],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from ExecuteChangeSet, got {status} with \
                 {executed}"
            );
        }
    }
    settled_stack(router, case, row.stack).await
}

/// Every state machine ARN Step Functions lists right now.
async fn listed_machines(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, listed) = sfn(router, "ListStateMachines", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListStateMachines, got {status} with {listed}"
    );
    listed
        .get("stateMachines")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|machine| machine.get("stateMachineArn").and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

#[tokio::test]
async fn a_destroyed_stack_leaves_no_state_machine_in_step_functions() {
    for row in rows() {
        let case = row.case;
        // A router of its own per row: each row deploys into the one account and Region its
        // engine holds, and what it asserts is about a stack nothing else has acted on.
        let router = build_router();

        let described = deploy(&router, &row).await;
        assert_eq!(
            opt_element(&described, "StackStatus").as_deref(),
            Some(CREATE_COMPLETE),
            "case {case:?}: expected the deploy to settle {CREATE_COMPLETE}, got {described}"
        );
        let stack_id = opt_element(&described, "StackId").unwrap_or_default();
        assert!(
            !stack_id.is_empty(),
            "case {case:?}: the stack must be described under an id, got {described}"
        );
        let published: BTreeMap<String, String> = outputs_of(&described);

        // The handle the stack published for each machine is the ARN that service answers to,
        // which is the name the declaration stated in the Region and account the stack
        // deployed in.
        let mut arns: Vec<(&Machine, String)> = Vec::new();
        for machine in &row.machines {
            let arn = published
                .get(&arn_output(machine.logical_id))
                .cloned()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: the stack published no ARN for {}: {described}",
                        machine.logical_id
                    )
                });
            assert_eq!(
                arn,
                state_machine_arn(machine.name),
                "case {case:?}: expected the published handle of {} to be the machine's ARN",
                machine.logical_id
            );
            arns.push((machine, arn));
        }

        // Before the teardown each machine really is there, in the type its row declared...
        for (machine, arn) in &arns {
            let (status, answered) =
                sfn(&router, "DescribeStateMachine", &json!({"stateMachineArn": arn})).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected Step Functions to hold {arn:?}, got {status} with \
                 {answered}"
            );
            assert_eq!(
                (
                    text(case, &answered, "name"),
                    text(case, &answered, "status"),
                    text(case, &answered, "type"),
                ),
                (
                    machine.name.to_string(),
                    ACTIVE.to_string(),
                    machine.machine_type.to_string(),
                ),
                "case {case:?}: expected the created machine to be the declared one, {ACTIVE} \
                 and {}, got {answered}",
                machine.machine_type
            );
        }

        // ...and the machines the row says are busy are running a workflow that has not
        // finished, which is what the owning service's deletion then has to deal with.
        for (machine, arn) in arns.iter().filter(|(machine, _)| machine.start_a_run) {
            let (status, started) = sfn(
                &router,
                "StartExecution",
                &json!({"stateMachineArn": arn, "name": "held", "input": "{}"}),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected StartExecution on {} to answer 200, got {status} with \
                 {started}",
                machine.logical_id
            );
            let execution = text(case, &started, "executionArn");
            let (status, running) = sfn(
                &router,
                "DescribeExecution",
                &json!({"executionArn": execution}),
            )
            .await;
            assert_eq!(
                (status, text(case, &running, "status")),
                (200, RUNNING.to_string()),
                "case {case:?}: the run of {} the deletion has to deal with must still be \
                 going, got {status} with {running}",
                machine.logical_id
            );
        }

        // The teardown, waited out on the STACK's own status — the condition a client waits
        // for — read by stack id, which a deleted stack is still described under.
        let (status, deleted) =
            cloudformation(&router, "DeleteStack", &[("StackName", row.stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with {deleted}"
        );
        let described = settled_stack(&router, case, &stack_id).await;
        let reasons = elements(&described, "StackStatusReason");
        assert_eq!(
            opt_element(&described, "StackStatus").as_deref(),
            Some(DELETE_COMPLETE),
            "case {case:?}: expected the teardown to reach {DELETE_COMPLETE}, got {described} \
             with {reasons:?}"
        );

        // The rule, with no wait of this suite's own in between: the owning service reports
        // every one of the stack's machines absent — the refusal, its code and its message.
        for (machine, arn) in &arns {
            let (status, refused) =
                sfn(&router, "DescribeStateMachine", &json!({"stateMachineArn": arn})).await;
            assert_eq!(
                (status, error_code(&refused)),
                (400, STATE_MACHINE_DOES_NOT_EXIST.to_string()),
                "case {case:?}: expected DescribeStateMachine({arn:?}) on the destroyed stack's \
                 {} to be refused {STATE_MACHINE_DOES_NOT_EXIST}, got {status} with {refused}",
                machine.logical_id
            );
            let expected = expected_missing_message(arn);
            assert_eq!(
                refused.get("message").and_then(Value::as_str),
                Some(expected.as_str()),
                "case {case:?}: expected the refusal to state {expected:?}, got {refused}"
            );
        }

        // ...it lists none of them...
        let listed = listed_machines(&router, case).await;
        for (machine, arn) in &arns {
            assert!(
                !listed.contains(arn),
                "case {case:?}: expected the destroyed stack's {} ({arn:?}) to be listed no \
                 more, got {listed:?}",
                machine.logical_id
            );
        }

        // ...and the name each machine held is free again: a redeployment gets the same ARN
        // back rather than a conflict with a record the teardown should have taken away.
        for (machine, arn) in &arns {
            let (status, recreated) = sfn(
                &router,
                "CreateStateMachine",
                &json!({
                    "name": machine.name,
                    "definition": QUICK_DEFINITION,
                    "roleArn": ROLE_ARN,
                    "type": machine.machine_type,
                }),
            )
            .await;
            assert_eq!(
                (status, text(case, &recreated, "stateMachineArn")),
                (200, arn.clone()),
                "case {case:?}: expected the name {:?} to be free for a redeployment, got \
                 {status} with {recreated}",
                machine.name
            );
        }
    }
}
