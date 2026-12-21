// SPDX-License-Identifier: CC0-1.0

//! WHICH roles a delivery to an AMAZON ECS TASK TARGET hands Amazon ECS, and the grant each of
//! them needs before any task is launched — driven end to end over the wire through the real
//! `MultiServiceRouter`, with Amazon ECS, Amazon EC2 and IAM mounted beside EventBridge on one
//! engine, so the task a delivery ran is read back where a client reads it
//! (`ecs:ListTasks`/`ecs:DescribeTasks`).
//!
//! RULE: running the task an ECS target describes HANDS Amazon ECS every role that task acts
//! under — the task role its containers assume and the execution role its agent acts as, each
//! taken from the run's own overrides where the target's input names one and from the REGISTERED
//! revision otherwise — so a delivery EventBridge makes acting as the target's role is made only
//! when the documents in force on that role allow `iam:PassRole` on EACH of those role ARNs ("to
//! pass a role to a service, a user must have permission to pass the role to the service"), under
//! the `iam:PassedToService` key naming the service they are handed to. A run one of them is
//! withheld on places NOTHING, and the refusal names the FIRST role the hand-over order reaches
//! that the documents withhold — the task role before the execution role.
//!
//! The rows differ along what the rule generalises over: WHERE each handed-over role comes from
//! (the revision's `executionRoleArn`, the revision's `taskRoleArn`, a `taskRoleArn` the target's
//! own input overrides, and a revision declaring neither) and WHICH of those role ARNs the grant
//! names (each of them, several, another role the run never hands over, none at all). No row
//! states its own verdict: whether the delivery launches is DERIVED from the rule — every role
//! the run hands over has to be granted — so a row cannot be right about the wrong reason.
//!
//! The sibling suite `ecs_target_pass_role_gate.rs` pins how the grant may be WRITTEN (its
//! resource, its condition key, a deny beside it); this one pins which roles that grant has to
//! cover.

use std::time::Instant;

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::{
    InvocationOutcome, NO_PERMISSIONS, SERVICE_PRINCIPAL,
};

use crate::target_dispatch::{
    described, ec2, ecs_ok, emulator, fargate_parameters, given_cluster, given_rule, iam,
    invocations, publish, tasks_started_by, trust_policy, xml_text, Emulator, ECS_IMAGE,
    POLL_INTERVAL, TASK_LAUNCH_BUDGET,
};

/// The two actions one delivery to a task target performs: the run itself, and the hand-over of
/// each role that run gives Amazon ECS.
const RUN_TASK_ACTION: &str = "ecs:RunTask";
const PASS_ROLE_ACTION: &str = "iam:PassRole";

/// The condition key naming the service a role is handed TO, and the service principal Amazon ECS
/// assumes a task's roles as — which is the service a run hands them to.
const PASSED_TO_SERVICE_KEY: &str = "iam:PassedToService";
const TASKS_SERVICE_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";

/// The session name EventBridge opens on a target's role, which is the identity a refusal of the
/// delivery is about: the service's own prefix, the rule and the target id.
const SESSION_NAME_PREFIX: &str = "AWSEvents_";

/// The estate every row below stands on, and the one target of the one rule it hangs off.
const CLUSTER: &str = "handed-roles";
const FAMILY: &str = "ebecs-handed-roles";
const CONTAINER: &str = "app";
const RULE: &str = "ecs-handed-roles";
const TARGET_ID: &str = "the-task";

/// The names IAM holds every role of a row under: the one EventBridge acts as, and the three a
/// run can hand Amazon ECS.
const TARGET_ROLE_NAME: &str = "events-handed-roles";
const REVISION_TASK_ROLE_NAME: &str = "ecs-revision-task-role";
const REVISION_EXECUTION_ROLE_NAME: &str = "ecs-revision-execution-role";
const OVERRIDE_TASK_ROLE_NAME: &str = "ecs-overridden-task-role";
const UNRELATED_ROLE_NAME: &str = "ecs-unrelated-role";

/// One role a run can hand Amazon ECS, named by WHERE the run takes it from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Handed {
    /// `TaskDefinition$taskRoleArn` of the registered revision.
    RevisionTask,
    /// `TaskDefinition$executionRoleArn` of the registered revision.
    RevisionExecution,
    /// `TaskOverride$taskRoleArn` of the document the target's own input carries, which stands in
    /// place of the revision's own.
    OverrideTask,
    /// A role of the account no run of these rows hands over at all.
    Unrelated,
}

/// The ARNs IAM minted for those four roles.
struct Scene {
    revision_task: String,
    revision_execution: String,
    overridden_task: String,
    unrelated: String,
}

impl Scene {
    /// The ARN of one of them.
    fn arn(&self, role: Handed) -> &str {
        match role {
            Handed::RevisionTask => &self.revision_task,
            Handed::RevisionExecution => &self.revision_execution,
            Handed::OverrideTask => &self.overridden_task,
            Handed::Unrelated => &self.unrelated,
        }
    }
}

/// One row: which roles the revision DECLARES, whether the target's own input overrides the task
/// role, and which role ARNs the target role's hand-over grant names.
struct Row {
    case: &'static str,
    /// Whether the registered revision declares `taskRoleArn`.
    declares_task_role: bool,
    /// Whether the registered revision declares `executionRoleArn`.
    declares_execution_role: bool,
    /// Whether the target's constant `Input` is a `TaskOverride` naming its own `taskRoleArn`.
    overrides_task_role: bool,
    /// The roles the grant on the target's role names, by provenance.
    granted: &'static [Handed],
}

impl Row {
    /// The roles this row's run HANDS Amazon ECS, in the order a run hands them over: the task
    /// role its containers assume — the run's own override where it names one, the revision's
    /// otherwise — and then the execution role its agent acts as.
    fn handed(&self) -> Vec<Handed> {
        let mut handed = Vec::new();
        if self.overrides_task_role {
            handed.push(Handed::OverrideTask);
        } else if self.declares_task_role {
            handed.push(Handed::RevisionTask);
        }
        if self.declares_execution_role {
            handed.push(Handed::RevisionExecution);
        }
        handed
    }

    /// The first handed-over role the grant withholds, which is the one a refusal names — and
    /// `None` for a row whose grant covers every role its run hands over, which is the row that
    /// launches.
    fn withheld(&self) -> Option<Handed> {
        self.handed()
            .into_iter()
            .find(|role| !self.granted.contains(role))
    }
}

/// The table: every provenance a handed-over role has, against grants that cover it, cover only
/// its sibling, or name a role the run never hands over.
const ROWS: &[Row] = &[
    Row {
        case: "the revision's execution role, granted on that role",
        declares_task_role: false,
        declares_execution_role: true,
        overrides_task_role: false,
        granted: &[Handed::RevisionExecution],
    },
    Row {
        case: "the revision's execution role, with no hand-over granted at all",
        declares_task_role: false,
        declares_execution_role: true,
        overrides_task_role: false,
        granted: &[],
    },
    Row {
        case: "the revision's task role, granted on that role",
        declares_task_role: true,
        declares_execution_role: false,
        overrides_task_role: false,
        granted: &[Handed::RevisionTask],
    },
    Row {
        case: "the revision's task role, granted on another role the run never hands over",
        declares_task_role: true,
        declares_execution_role: false,
        overrides_task_role: false,
        granted: &[Handed::Unrelated],
    },
    Row {
        case: "both roles of the revision, granted on both",
        declares_task_role: true,
        declares_execution_role: true,
        overrides_task_role: false,
        granted: &[Handed::RevisionTask, Handed::RevisionExecution],
    },
    Row {
        case: "both roles of the revision, granted on the execution role alone",
        declares_task_role: true,
        declares_execution_role: true,
        overrides_task_role: false,
        granted: &[Handed::RevisionExecution],
    },
    Row {
        case: "a task role the target's own input overrides, granted on the overriding role",
        declares_task_role: true,
        declares_execution_role: true,
        overrides_task_role: true,
        granted: &[Handed::OverrideTask, Handed::RevisionExecution],
    },
    Row {
        case: "a task role the target's own input overrides, granted on the declared role instead",
        declares_task_role: true,
        declares_execution_role: true,
        overrides_task_role: true,
        granted: &[Handed::RevisionTask, Handed::RevisionExecution],
    },
    Row {
        case: "a revision declaring neither role, with no hand-over granted at all",
        declares_task_role: false,
        declares_execution_role: false,
        overrides_task_role: false,
        granted: &[],
    },
];

/// The first subnet of the account, as a client reads them — the networking an `awsvpc` task of
/// these runs is placed into.
async fn a_subnet(emulator: &Emulator, case: &str) -> String {
    let (status, listed) = ec2(emulator, "DescribeSubnets", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeSubnets answered {status}: {listed}"
    );
    xml_text(&listed, "subnetId")
        .unwrap_or_else(|| panic!("case {case:?}: no subnetId in {listed}"))
}

/// A role called `name` trusting `principal`, carrying the inline document `statements` state when
/// a row states any; answers the ARN IAM persisted.
async fn given_role_with(
    emulator: &Emulator,
    case: &str,
    name: &str,
    principal: &str,
    statements: &Value,
) -> String {
    let trust = trust_policy(principal);
    let (status, created) = iam(
        emulator,
        "CreateRole",
        &[("RoleName", name), ("AssumeRolePolicyDocument", &trust)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole {name} answered {status}: {created}"
    );
    let arn = xml_text(&created, "Arn")
        .unwrap_or_else(|| panic!("case {case:?}: no Arn in {created}"));
    if statements.as_array().is_some_and(|list| !list.is_empty()) {
        let document = json!({ "Version": "2012-10-17", "Statement": statements }).to_string();
        let (status, written) = iam(
            emulator,
            "PutRolePolicy",
            &[
                ("RoleName", name),
                ("PolicyName", "delivery"),
                ("PolicyDocument", &document),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: PutRolePolicy {name} answered {status}: {written}"
        );
    }
    arn
}

/// One role a run can hand over: trusted by the tasks service, which is what lets Amazon ECS
/// assume it, and carrying nothing of its own.
async fn given_handed_role(emulator: &Emulator, case: &str, name: &str) -> String {
    given_role_with(emulator, case, name, TASKS_SERVICE_PRINCIPAL, &json!([])).await
}

/// One `awsvpc`/Fargate revision of [`FAMILY`], declaring the roles this row's revision declares;
/// answers the ARN it was registered under.
async fn given_revision_declaring(emulator: &Emulator, row: &Row, scene: &Scene) -> String {
    let mut request = json!({
        "family": FAMILY,
        "networkMode": "awsvpc",
        "requiresCompatibilities": ["FARGATE"],
        "cpu": "256",
        "memory": "512",
        "containerDefinitions": [{
            "name": CONTAINER,
            "image": ECS_IMAGE,
            "essential": true,
        }],
    });
    if row.declares_task_role {
        request["taskRoleArn"] = json!(scene.arn(Handed::RevisionTask));
    }
    if row.declares_execution_role {
        request["executionRoleArn"] = json!(scene.arn(Handed::RevisionExecution));
    }
    let registered = ecs_ok(emulator, row.case, "RegisterTaskDefinition", &request).await;
    registered["taskDefinition"]["taskDefinitionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {:?}: no taskDefinitionArn in {registered}", row.case))
        .to_string()
}

/// The statements the target's own role carries: the run itself on every resource — the half the
/// sibling suite owns — and the hand-over, scoped to the role ARNs this row grants it on, under
/// the key naming the service they are handed to.
fn target_role_statements(row: &Row, scene: &Scene) -> Value {
    let mut statements = vec![json!({
        "Effect": "Allow",
        "Action": RUN_TASK_ACTION,
        "Resource": "*",
    })];
    if !row.granted.is_empty() {
        let resources: Vec<&str> = row.granted.iter().map(|role| scene.arn(*role)).collect();
        statements.push(json!({
            "Effect": "Allow",
            "Action": PASS_ROLE_ACTION,
            "Resource": resources,
            "Condition": { "StringEquals": { PASSED_TO_SERVICE_KEY: TASKS_SERVICE_PRINCIPAL } },
        }));
    }
    json!(statements)
}

/// The constant `Input` a row whose target overrides the task role carries: a `TaskOverride`
/// document naming the role the run is to hand over in place of the revision's own.
fn override_document(scene: &Scene) -> String {
    json!({
        "taskRoleArn": scene.arn(Handed::OverrideTask),
        "containerOverrides": [{ "name": CONTAINER }],
    })
    .to_string()
}

/// The sentence a delivery refused for want of the hand-over reports: who was refused — the
/// SESSION of the target's role the call would have been made in — which action, on which
/// resource, and the clause naming the document that withheld it. Built from this suite's own
/// literals, so a wrong answer in the implementation cannot make the assertion pass.
fn no_identity_policy_sentence(resource: &str) -> String {
    format!(
        "User: arn:aws:sts::{account}:assumed-role/{TARGET_ROLE_NAME}/{SESSION_NAME_PREFIX}\
         {RULE}_{TARGET_ID} is not authorized to perform: {PASS_ROLE_ACTION} on resource: \
         {resource} because no identity-based policy allows the {PASS_ROLE_ACTION} action",
        account = engine::emulator_account_id(),
    )
}

/// What EventBridge recorded of this row's one handover, looked for again until it is there: the
/// delivery is decided inside `PutEvents`, so the first read usually answers, and the loop keeps
/// the assertion about the decision rather than about how fast the host runs.
async fn decided(emulator: &Emulator, case: &str) -> InvocationOutcome {
    let deadline = Instant::now() + TASK_LAUNCH_BUDGET;
    loop {
        if let Some((_, _, outcome)) = invocations(emulator).into_iter().next() {
            return outcome;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: EventBridge recorded no handover for the rule's one target within \
             {TASK_LAUNCH_BUDGET:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The tasks of `cluster` this rule's firing ran, across both desired statuses — a task on its
/// way out is still a task the delivery launched.
async fn launched_by(emulator: &Emulator, case: &str, cluster: &str) -> Vec<String> {
    let mut arns: Vec<String> = Vec::new();
    for desired_status in [None, Some("STOPPED")] {
        for arn in tasks_started_by(emulator, case, cluster, RULE, desired_status).await {
            if !arns.contains(&arn) {
                arns.push(arn);
            }
        }
    }
    arns
}

/// [`launched_by`] read again until it holds one task or the budget runs out.
async fn launched_until_one(emulator: &Emulator, case: &str, cluster: &str) -> Vec<String> {
    let deadline = Instant::now() + TASK_LAUNCH_BUDGET;
    let mut seen = launched_by(emulator, case, cluster).await;
    while seen.is_empty() && Instant::now() < deadline {
        tokio::time::sleep(POLL_INTERVAL).await;
        seen = launched_by(emulator, case, cluster).await;
    }
    seen
}

/// One row, driven end to end: a rule with ONE task target whose role carries this row's grant,
/// and the two observations that decide it — what EventBridge recorded of the handover, and what
/// Amazon ECS holds for the cluster.
async fn assert_row(row: &Row) {
    let case = row.case;
    let emulator = emulator();
    let subnet = a_subnet(&emulator, case).await;
    let cluster = given_cluster(&emulator, case, CLUSTER).await;
    let scene = Scene {
        revision_task: given_handed_role(&emulator, case, REVISION_TASK_ROLE_NAME).await,
        revision_execution: given_handed_role(&emulator, case, REVISION_EXECUTION_ROLE_NAME).await,
        overridden_task: given_handed_role(&emulator, case, OVERRIDE_TASK_ROLE_NAME).await,
        unrelated: given_handed_role(&emulator, case, UNRELATED_ROLE_NAME).await,
    };
    let revision = given_revision_declaring(&emulator, row, &scene).await;
    let target_role = given_role_with(
        &emulator,
        case,
        TARGET_ROLE_NAME,
        SERVICE_PRINCIPAL,
        &target_role_statements(row, &scene),
    )
    .await;
    let mut target = json!({
        "Id": TARGET_ID,
        "Arn": cluster,
        "RoleArn": target_role,
        "EcsParameters": fargate_parameters(&revision, &subnet),
    });
    if row.overrides_task_role {
        target["Input"] = json!(override_document(&scene));
    }
    given_rule(&emulator, RULE, json!([target])).await;

    publish(&emulator).await;

    let outcome = decided(&emulator, case).await;
    let Some(withheld) = row.withheld() else {
        assert_eq!(
            outcome,
            InvocationOutcome::Invoked,
            "case {case:?}: a run every handed-over role {:?} is granted on must be made, got \
             {outcome:?}",
            row.handed()
        );
        let launched = launched_until_one(&emulator, case, &cluster).await;
        assert_eq!(
            launched.len(),
            1,
            "case {case:?}: expected the delivery to run exactly one task, got {launched:?}"
        );
        let tasks = described(&emulator, case, &cluster, &launched).await;
        let task = tasks
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: DescribeTasks reported no task"));
        if row.overrides_task_role {
            assert_eq!(
                task["overrides"]["taskRoleArn"].as_str(),
                Some(scene.arn(Handed::OverrideTask)),
                "case {case:?}: the run must carry the task role the target's own input named, \
                 got {task}"
            );
        }
        return;
    };

    let expected = no_identity_policy_sentence(scene.arn(withheld));
    assert_eq!(
        outcome,
        InvocationOutcome::Failed {
            code: NO_PERMISSIONS.to_string(),
            message: expected.clone(),
        },
        "case {case:?}: a run whose hand-over of {withheld:?} is withheld must be refused under \
         {NO_PERMISSIONS} naming that role, got {outcome:?}"
    );
    let launched = launched_by(&emulator, case, &cluster).await;
    assert!(
        launched.is_empty(),
        "case {case:?}: a delivery the documents barred must run no task, got {launched:?}"
    );
}

/// RULE: a delivery to a task target is made only when the target's role may hand Amazon ECS
/// EVERY role the run resolves — wherever that role comes from.
#[tokio::test]
async fn a_task_targets_run_needs_the_hand_over_of_every_role_it_resolves() {
    for row in ROWS {
        assert_row(row).await;
    }
}
