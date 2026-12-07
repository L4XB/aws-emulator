// SPDX-License-Identifier: CC0-1.0

//! What a DESTROYED stack leaves of the AWS Step Functions state machine it declared, end to
//! end over both services' own wires, with Step Functions mounted beside CloudFormation on one
//! engine.
//!
//! RULE: a stack's resource is reported deleted only once the service that OWNS it no longer
//! holds it, so a stack that has settled `DELETE_COMPLETE` has nothing left in any owning
//! service. For an `AWS::StepFunctions::StateMachine` that means the FIRST call addressed to
//! the ARN the stack published after the teardown settles already reports the machine absent:
//! `DescribeStateMachine` is refused HTTP 400 `StateMachineDoesNotExist` carrying `State
//! Machine Does Not Exist: '<stateMachineArn>'`, and the machine is in no listing of that
//! service either. No wait of this suite's own stands between the settled teardown and that
//! read — waiting for the record to go after the stack already said it had would be exactly the
//! leak the rule forbids: a client that confirmed a teardown through CloudFormation would still
//! be served the workflow, which still holds its name against a redeployment.
//!
//! The rows differ along what the OWNING service's own deletion has to wait for before the
//! record goes — the dimension the rule generalises over, since each gives the stack a
//! different amount of waiting to do: nothing at all, a run of the machine that has not
//! finished when the stack is destroyed, and the `EXPRESS` workflow type, the one type that
//! service publishes a deletion span for. Every expected value is computed from what the row
//! declares plus the ARN the stack published, never read back out of the answer being checked.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::stack_lifecycle::{
    call, create_stack, member, output_value, router, settled_stack, xml_text,
};
use crate::stack_owned_secret_teardown::error_code;
use crate::step_functions_state_machine_replacement::sfn_json;

/// The role every declared machine runs its executions as, which the type requires.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/StepFunctionsRole";

/// The error code Step Functions refuses a call naming a state machine it does not hold with
/// (`StateMachineDoesNotExist`, that service's own modelled refusal, HTTP 400).
const STATE_MACHINE_DOES_NOT_EXIST: &str = "StateMachineDoesNotExist";

/// The status `DescribeStateMachine` reports a usable state machine in
/// (`StateMachineStatus`: ACTIVE | DELETING).
const ACTIVE: &str = "ACTIVE";

/// The logical id the template declares the machine under, which also names its output.
const LOGICAL_ID: &str = "Workflow";

/// A workflow that finishes by itself, so the machine's deletion has no run to wait for.
const QUICK_DEFINITION: &str =
    r#"{"StartAt":"Done","States":{"Done":{"Type":"Pass","End":true}}}"#;

/// A workflow whose run waits for far longer than this suite runs, so a run started on it is
/// one the machine's deletion still has to deal with when the stack is destroyed.
const HELD_DEFINITION: &str =
    r#"{"StartAt":"Hold","States":{"Hold":{"Type":"Wait","Seconds":1200,"End":true}}}"#;

/// The sentence the refusal carries: the condition the error shape names, then the ARN the
/// request asked about.
fn expected_missing_message(arn: &str) -> String {
    format!("State Machine Does Not Exist: '{arn}'")
}

/// One row: a stack declaring one state machine, and what that machine is doing when the stack
/// is destroyed.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The `StateMachineType` the declaration states.
    machine_type: &'static str,
    /// The workflow the declaration states.
    definition: &'static str,
    /// Whether a run is started on the machine before the teardown, and so is still going when
    /// the stack is destroyed.
    start_a_run: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The recorded shape: a STANDARD machine with nothing left running on it, whose
            // deletion has nothing to wait for.
            case: "a STANDARD machine with nothing running on it",
            stack: "sfn-teardown-idle",
            machine_type: "STANDARD",
            definition: QUICK_DEFINITION,
            start_a_run: false,
        },
        Row {
            // A run that has not finished: "a state machine is deleted only when all its
            // executions are completed", so the owning service holds the record past the call
            // the stack made, and the stack's own deletion is not finished either.
            case: "a STANDARD machine still running a workflow when the stack is destroyed",
            stack: "sfn-teardown-running",
            machine_type: "STANDARD",
            definition: HELD_DEFINITION,
            start_a_run: true,
        },
        Row {
            // The one workflow type whose deletion that service publishes a span for, which it
            // takes with nothing running on it at all.
            case: "an EXPRESS machine, the type whose deletion takes a span of its own",
            stack: "sfn-teardown-express",
            machine_type: "EXPRESS",
            definition: QUICK_DEFINITION,
            start_a_run: false,
        },
    ]
}

/// The template of a row: one state machine, publishing its ARN as an output — "Ref returns
/// the ARN of the state machine", which is the handle every Step Functions call takes.
fn template(row: &Row) -> String {
    let mut resources = serde_json::Map::new();
    resources.insert(
        LOGICAL_ID.to_string(),
        json!({
            "Type": "AWS::StepFunctions::StateMachine",
            "Properties": {
                "DefinitionString": row.definition,
                "RoleArn": ROLE_ARN,
                "StateMachineType": row.machine_type,
            },
        }),
    );
    let mut outputs = serde_json::Map::new();
    outputs.insert(arn_output(), json!({"Value": {"Ref": LOGICAL_ID}}));
    json!({"Resources": resources, "Outputs": outputs}).to_string()
}

/// The output key the machine's ARN is published under.
fn arn_output() -> String {
    format!("{LOGICAL_ID}Arn")
}

/// Every state machine ARN Step Functions lists right now.
async fn listed_machines(router: &MultiServiceRouter) -> Vec<String> {
    let (_, listed) = sfn_json(router, "ListStateMachines", &json!({})).await;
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

/// A required string member of an answer.
fn text(case: &str, answered: &Value, member: &str) -> String {
    answered
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no {member} in {answered}"))
        .to_string()
}

#[tokio::test]
async fn a_destroyed_stacks_state_machine_is_absent_from_step_functions() {
    for row in rows() {
        let case = row.case;
        let stack = row.stack;
        let machine_type = row.machine_type;
        let start_a_run = row.start_a_run;
        let router = router();
        let (status_code, body) = create_stack(&router, stack, &template(&row), &[]).await;
        assert_eq!(
            status_code, 200,
            "case {case:?}: expected CreateStack to answer 200, got {status_code} {body}"
        );
        let described = settled_stack(&router, case, stack).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the create to complete, got {described}"
        );
        let stack_id = xml_text(&described, "StackId").unwrap_or_default();
        let arn = output_value(&described, &arn_output()).unwrap_or_else(|| {
            panic!("case {case:?}: the stack published no state machine ARN in {described}")
        });

        // Before the teardown the machine really is there, in the type the row declared.
        let (status_code, answered) = sfn_json(
            &router,
            "DescribeStateMachine",
            &json!({"stateMachineArn": &arn}),
        )
        .await;
        assert_eq!(
            status_code, 200,
            "case {case:?}: expected Step Functions to hold the machine the stack created, got \
             {status_code} {answered}"
        );
        assert_eq!(
            (
                text(case, &answered, "status"),
                text(case, &answered, "type")
            ),
            (ACTIVE.to_string(), machine_type.to_string()),
            "case {case:?}: expected a created machine to be {ACTIVE} and {machine_type}, got \
             {answered}"
        );

        // ...and for the row whose machine is busy, a run of it that has not finished.
        if start_a_run {
            let (status_code, started) = sfn_json(
                &router,
                "StartExecution",
                &json!({"stateMachineArn": &arn, "name": "held", "input": "{}"}),
            )
            .await;
            assert_eq!(
                status_code, 200,
                "case {case:?}: expected StartExecution to answer 200, got {status_code} \
                 {started}"
            );
            let execution = text(case, &started, "executionArn");
            let (status_code, running) = sfn_json(
                &router,
                "DescribeExecution",
                &json!({"executionArn": &execution}),
            )
            .await;
            assert_eq!(
                (status_code, text(case, &running, "status").as_str()),
                (200, "RUNNING"),
                "case {case:?}: the run the deletion has to deal with must still be going, got \
                 {status_code} {running}"
            );
        }

        // The teardown, waited out on the stack's own status — the CONDITION a client waits
        // for — read by stack id, which a deleted stack is still described under.
        let (status_code, body) =
            call(&router, "DeleteStack", &[member("StackName", stack)]).await;
        assert_eq!(
            status_code, 200,
            "case {case:?}: expected DeleteStack to answer 200, got {status_code} {body}"
        );
        let described = settled_stack(&router, case, &stack_id).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some("DELETE_COMPLETE"),
            "case {case:?}: expected the teardown to reach DELETE_COMPLETE, got {described}"
        );

        // The rule: with no wait of this suite's own in between, the owning service reports the
        // machine absent — the refusal, its code and its message — and lists it no more.
        let (status_code, refused) = sfn_json(
            &router,
            "DescribeStateMachine",
            &json!({"stateMachineArn": &arn}),
        )
        .await;
        assert_eq!(
            (status_code, error_code(case, &refused).as_str()),
            (400, STATE_MACHINE_DOES_NOT_EXIST),
            "case {case:?}: expected DescribeStateMachine({arn:?}) on the destroyed stack's \
             machine to be refused with {STATE_MACHINE_DOES_NOT_EXIST}, got {status_code} \
             {refused}"
        );
        let expected = expected_missing_message(&arn);
        assert_eq!(
            refused.get("message").and_then(Value::as_str),
            Some(expected.as_str()),
            "case {case:?}: expected the refusal to state {expected:?}, got {refused}"
        );
        let listed = listed_machines(&router).await;
        assert!(
            !listed.iter().any(|machine| machine == &arn),
            "case {case:?}: expected the destroyed stack's machine {arn:?} to be listed no \
             more, got {listed:?}"
        );
    }
}
