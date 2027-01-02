// SPDX-License-Identifier: CC0-1.0

//! A Step Functions `Task` state that asks for the run-a-job (`.sync`) integration
//! pattern over Amazon ECS: the task the state starts is Amazon ECS's own, the container
//! it runs sees the environment the state's parameters built, and the execution's end is
//! that task's end.
//!
//! The rule under test: **a `Task` state whose `Resource` names the run-a-job pattern of
//! an integration the catalogue carries makes that integration's STARTING call with the
//! document the state built — every member of it under the spelling the invoked
//! operation's model uses, however deep it sits — records what came back as the task's
//! submission, polls the job through the integration's own reporting call until the
//! invoked service reports it finished, and resolves the task from what that report says
//! the job did; and the starting call is made AS the state machine's execution role, so a
//! role whose documents do not allow it is refused before anything is started, which the
//! task reports under the error the invoked operation models for an unauthorized call
//! (`<Service>.<ErrorName>`).**
//!
//! Three services have to agree for that to hold — Step Functions starts, polls and
//! resolves the job, Amazon ECS places the task, runs its container and reports it, and
//! IAM holds the documents the call is judged against — and all three are mounted here on
//! ONE engine, the shape `core/router/src/lib.rs` mounts them in. They are this crate's
//! own dependencies (Amazon ECS answers which revision a placement is authorized over and
//! IAM holds the role's documents), so the suite lives in this crate's test target rather
//! than in the router's, whose one target links every service crate of the workspace and
//! has to stay inside the size the x86-64 release links under.
//!
//! The rows differ along what the rule generalises over: what the container's program
//! makes of the environment the state's parameters resolved for it (a program that finds
//! the value the execution's input carried, and one that does not, which exits non-zero),
//! the revision of the pattern the `Resource` asks for (`.sync` and `.sync:2`), and
//! whether the execution role's documents allow the placement at all.
//!
//! Nothing here asserts a value this emulator invented: the task is read through Amazon
//! ECS's own `ListTasks` and `DescribeTasks`, the environment asserted on is the one that
//! service stored for the task, and the outcome asserted on is what `DescribeExecution`
//! reports for the execution that started it. Every wait looks again for the CONDITION it
//! waits on until a generous deadline passes.
//!
//! The XML reader and the form encoder the IAM calls need are this crate root's own
//! (`form_protocol_integration`, `execution_data_encryption`), which is what a sibling
//! suite driving an awsQuery service reads; the Amazon EC2 network records the placements
//! resolve against are this suite's own, the ids being the fixed ones its requests name.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ec2_amazonec2 as ec2;

use crate::execution_data_encryption::form_encode;
use crate::form_protocol_integration::element;

/// Put the route off `vpc_id` in the account's Amazon EC2 store.
///
/// Amazon ECS reads that path off these records before it starts a task — a placement with
/// no route off the VPC cannot reach a public registry, and the task is stopped with a
/// `CannotPullContainerError` instead of running — so a suite whose rule is about a
/// RUNNING task holds the route beside the subnets.
fn register_internet_route(engine: &engine::InMemoryEngine, vpc_id: &str) {
    let ec2_state = ec2::state::service_state(engine)
        .expect("the in-memory engine carries the account's Amazon EC2 store");
    let mut store = ec2_state.lock();
    let route_table_id = format!("rtb-{}", vpc_id.trim_start_matches("vpc-"));
    let gateway_id = format!("igw-{}", vpc_id.trim_start_matches("vpc-"));
    store.route_tables.insert(
        route_table_id.clone(),
        ec2::ops::types::RouteTable {
            route_table_id: Some(route_table_id.clone()),
            vpc_id: Some(vpc_id.to_string()),
            routes: Some(vec![ec2::ops::types::Route {
                destination_cidr_block: Some("0.0.0.0/0".to_string()),
                gateway_id: Some(gateway_id),
                state: Some("active".to_string()),
                ..Default::default()
            }]),
            associations: Some(vec![ec2::ops::types::RouteTableAssociation {
                main: Some(true),
                route_table_id: Some(route_table_id),
                ..Default::default()
            }]),
            ..Default::default()
        },
    );
}

/// Put `vpc_id` and `subnet_ids` in the account's Amazon EC2 store, every subnet in the
/// Availability Zone `availability_zone` of the VPC.
///
/// The Region of a subnet is the Region of its zone, so a suite signing for one Region
/// names a zone of that Region here; a placement in another Region resolves none of these.
fn register_network(
    engine: &engine::InMemoryEngine,
    vpc_id: &str,
    subnet_ids: &[&str],
    availability_zone: &str,
) {
    let ec2_state = ec2::state::service_state(engine)
        .expect("the in-memory engine carries the account's Amazon EC2 store");
    let mut store = ec2_state.lock();
    store.vpcs.insert(
        vpc_id.to_string(),
        ec2::ops::types::Vpc {
            vpc_id: Some(vpc_id.to_string()),
            cidr_block: Some("10.0.0.0/16".to_string()),
            state: Some(ec2::state::VPC_STATE_AVAILABLE.to_string()),
            ..Default::default()
        },
    );
    for (index, subnet_id) in subnet_ids.iter().enumerate() {
        store.subnets.insert(
            (*subnet_id).to_string(),
            ec2::ops::types::Subnet {
                subnet_id: Some((*subnet_id).to_string()),
                vpc_id: Some(vpc_id.to_string()),
                cidr_block: Some(format!("10.0.{index}.0/24")),
                availability_zone: Some(availability_zone.to_string()),
                state: Some(ec2::state::SUBNET_STATE_AVAILABLE.to_string()),
                ..Default::default()
            },
        );
    }
}

/// The Region every request here is signed for, which is the Region the state machine's
/// ARN names and therefore the Region a task's integration call is made in.
const REGION: &str = "us-west-2";

/// The account every ARN this emulator mints carries.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The `X-Amz-Target` prefix of the Amazon ECS model (awsJson1.1) and of the Step
/// Functions one (awsJson1.0).
const ECS_TARGET_PREFIX: &str = "AmazonEC2ContainerServiceV20141113";
const SFN_TARGET_PREFIX: &str = "AWSStepFunctions";

/// The IAM API version an `awsQuery` request names.
const IAM_API_VERSION: &str = "2010-05-08";

/// The service principal a Step Functions execution role's trust policy is written for.
const STATES_PRINCIPAL: &str = "states.amazonaws.com";

/// The execution statuses this suite asserts on (`smithy_query(query="shape",
/// shape="ExecutionStatus")`).
const RUNNING: &str = "RUNNING";
const SUCCEEDED: &str = "SUCCEEDED";
const FAILED: &str = "FAILED";

/// The Amazon States Language error name a task whose own work failed reports, and the
/// error an Amazon ECS placement its caller may not make is reported under: the service
/// as Step Functions names it in a task error, and the class `RunTask` models for an
/// unauthorized call (`AccessDeniedException`, HTTP 403).
const TASK_FAILED: &str = "States.TaskFailed";
const ECS_ACCESS_DENIED: &str = "ECS.AccessDeniedException";

/// The IAM action an Amazon ECS placement is taken under, which a refusal names.
const RUN_TASK_ACTION: &str = "ecs:RunTask";

/// The condition key Amazon ECS publishes for an action taken IN a cluster, whose value a
/// placement's own request determines ("Actions defined by Amazon Elastic Container
/// Service", IAM Service Authorization Reference, which lists it for `ecs:RunTask`). Its
/// value is the cluster's ARN.
const CLUSTER_CONDITION_KEY: &str = "ecs:cluster";

/// The history event types this suite polls for and asserts on
/// (`smithy_query(query="shape",shape="HistoryEventType")`).
const TASK_SUBMITTED_EVENT: &str = "TaskSubmitted";
const TASK_FAILED_EVENT: &str = "TaskFailed";
const EXECUTION_FAILED_EVENT: &str = "ExecutionFailed";

/// The cluster every row's task runs in.
const CLUSTER: &str = "sfn-ecs-sync";

/// The one container of every row's revision.
const CONTAINER: &str = "app";

/// The variable the state's parameters override that container's environment with, and
/// the one it overrides beside it, standing for the resolved parameters a client sends a
/// container (a service-integration task token among them).
const MARKER_VARIABLE: &str = "SFN_MARKER";
const EXECUTION_VARIABLE: &str = "SFN_EXECUTION";

/// The image the container names. The VPC the tasks are placed in has a route off it and
/// the placements take a public address, so the fetch is reachable.
const IMAGE: &str = "public.ecr.aws/amazonlinux/amazonlinux:2023";

/// The network the Fargate placements are made in. The ids are fixed, because the
/// requests and the records have to name the same ones, so they are written into the
/// account's Amazon EC2 records rather than minted ([`register_network`]).
const VPC: &str = "vpc-0ec50000000000007";
const SUBNET: &str = "subnet-0ec50000000000007";

/// The security group a Fargate placement names beside its subnet. Nothing resolves it —
/// what a row is about is the run — so one value does.
const SECURITY_GROUP: &str = "sg-0ec50000000000007";

/// How long a poll waits for a condition before declaring the work never to have
/// happened. Generous rather than tight: a row crosses the placement, the task's own
/// launch steps, the span its work takes and then the poll that resolves the parked task,
/// and each loop stops the instant its condition holds — so a host running the whole
/// suite at once must not be the thing that trips it.
const PATIENCE: Duration = Duration::from_secs(120);

/// How often a poll asks again.
const POLL: Duration = Duration::from_millis(50);

/// Step Functions, Amazon ECS and IAM mounted on ONE engine, as `core/router/src/lib.rs`
/// mounts them, with the network the placements resolve against in the account's Amazon
/// EC2 records. Request authentication is off, as in every other suite here; the
/// in-process callback Step Functions makes signs its request either way, and its
/// credential scope is what routes it.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    register_network(&engine, VPC, &[SUBNET], &format!("{REGION}a"));
    register_internet_route(&engine, VPC);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sfn_awsstepfunctions::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what
/// routes the request and what each handler reads its Region from.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// One `X-Amz-Target` RPC call, answered with its status and parsed body.
async fn json_call(
    router: &MultiServiceRouter,
    signing_name: &str,
    target: &str,
    json_version: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header(
            "content-type",
            format!("application/x-amz-json-{json_version}"),
        )
        .header("x-amz-target", target)
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed: Value = if payload.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "unparsed": String::from_utf8_lossy(&payload) }))
    };
    (status, parsed)
}

/// One Step Functions call, requiring a 200.
async fn sfn(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let target = format!("{SFN_TARGET_PREFIX}.{operation}");
    let (status, parsed) = json_call(router, "states", &target, "1.0", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from Step Functions {operation}, got {status} with {parsed}"
    );
    parsed
}

/// One Amazon ECS call, requiring a 200.
async fn ecs(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let target = format!("{ECS_TARGET_PREFIX}.{operation}");
    let (status, parsed) = json_call(router, "ecs", &target, "1.1", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from Amazon ECS {operation}, got {status} with {parsed}"
    );
    parsed
}

/// One IAM `awsQuery` call, requiring a 200, answered with its XML body.
async fn iam(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    members: &[(&str, &str)],
) -> String {
    let mut body = format!("Action={action}&Version={IAM_API_VERSION}");
    for (name, value) in members {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let host = format!("iam.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", host)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("iam"))
        .body(Bytes::from(body))
        .expect("a well-formed awsQuery request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from IAM {action}, got {status} with {text}"
    );
    text
}

/// A string member at `pointer`, or a panic naming the case and what came back.
fn member(case: &str, body: &Value, pointer: &str) -> String {
    body.pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected {pointer} in {body}"))
        .to_string()
}

/// A role named `name`, trusted by Step Functions and carrying `statements` as its one
/// inline policy; answers its ARN, read off IAM's own answer.
async fn role(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    statements: Value,
) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": STATES_PRINCIPAL },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let created = iam(
        router,
        case,
        "CreateRole",
        &[("RoleName", name), ("AssumeRolePolicyDocument", &trust)],
    )
    .await;
    let arn = element(&created, "Arn");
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

/// The statements a role that may run, report and stop a task of this account carries:
/// the three calls the run-a-job pattern over this integration is made of.
fn may_run_tasks() -> Value {
    json!([{
        "Effect": "Allow",
        "Action": ["ecs:RunTask", "ecs:DescribeTasks", "ecs:StopTask"],
        "Resource": "*",
    }])
}

/// The statements a role that may NOT run a task carries: a grant on another service
/// altogether, which says nothing about the placement.
fn may_not_run_tasks() -> Value {
    json!([{
        "Effect": "Allow",
        "Action": ["logs:CreateLogStream", "logs:PutLogEvents"],
        "Resource": "*",
    }])
}

/// Register one revision of `family` whose single essential container runs `program`
/// through the shell its image ships; answers nothing, the family being what a placement
/// names.
async fn register(router: &MultiServiceRouter, case: &str, family: &str, program: &str) {
    let container = json!({
        "name": CONTAINER,
        "image": IMAGE,
        "essential": true,
        "command": ["sh", "-c", program],
        // The environment the REVISION declares, which the placement's overrides
        // replace: a value here that survived would make a row pass on the definition's
        // own value rather than on the one the state resolved.
        "environment": [{ "name": MARKER_VARIABLE, "value": "from-the-revision" }],
    });
    ecs(
        router,
        case,
        "RegisterTaskDefinition",
        &json!({
            "family": family,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            // The smallest documented Fargate pair (`RegisterTaskDefinition$cpu`: "256
            // (.25 vCPU) - Available memory values: 512 (0.5 GB)").
            "cpu": "256",
            "memory": "512",
            "containerDefinitions": [container],
        }),
    )
    .await;
}

/// The definition of a single `Task` state asking for the run-a-job pattern over
/// `ecs:runTask`, written in the integration's own PascalCase at every level — which is
/// how a client writes these parameters — with the container's environment taken from
/// the execution's own input and context.
fn definition(suffix: &str, family: &str) -> Value {
    json!({
        "StartAt": "RunTask",
        "States": {
            "RunTask": {
                "Type": "Task",
                "Resource": format!("arn:aws:states:::ecs:runTask{suffix}"),
                "Parameters": {
                    "Cluster": CLUSTER,
                    "TaskDefinition": family,
                    "LaunchType": "FARGATE",
                    "NetworkConfiguration": {
                        "AwsvpcConfiguration": {
                            "Subnets": [SUBNET],
                            "SecurityGroups": [SECURITY_GROUP],
                            "AssignPublicIp": "ENABLED",
                        }
                    },
                    "Overrides": {
                        "ContainerOverrides": [{
                            "Name": CONTAINER,
                            "Environment": [
                                { "Name": MARKER_VARIABLE, "Value.$": "$.marker" },
                                { "Name": EXECUTION_VARIABLE, "Value.$": "$$.Execution.Name" },
                            ],
                        }],
                    },
                },
                "End": true
            }
        }
    })
}

/// `DescribeExecution`, as the API answers it.
async fn described(router: &MultiServiceRouter, case: &str, execution_arn: &str) -> Value {
    sfn(
        router,
        case,
        "DescribeExecution",
        &json!({ "executionArn": execution_arn }),
    )
    .await
}

/// The events `GetExecutionHistory` reports for the execution, as they stand.
async fn history(router: &MultiServiceRouter, case: &str, execution_arn: &str) -> Vec<Value> {
    let reported = sfn(
        router,
        case,
        "GetExecutionHistory",
        &json!({ "executionArn": execution_arn }),
    )
    .await;
    reported["events"].as_array().cloned().unwrap_or_default()
}

/// The events of `events` of the type `event_type`.
fn events_of<'a>(events: &'a [Value], event_type: &str) -> Vec<&'a Value> {
    events
        .iter()
        .filter(|event| event["type"] == json!(event_type))
        .collect()
}

/// The execution once it has left `RUNNING`.
async fn settled(router: &MultiServiceRouter, case: &str, execution_arn: &str) -> Value {
    let began = Instant::now();
    loop {
        let described = described(router, case, execution_arn).await;
        if described.get("status").and_then(Value::as_str) != Some(RUNNING) {
            return described;
        }
        assert!(
            began.elapsed() < PATIENCE,
            "case {case:?}: expected a terminal status within {PATIENCE:?}, got {described}"
        );
        ::tokio::time::sleep(POLL).await;
    }
}

/// Every task of the cluster, whichever status it is in, as `ListTasks` reports them.
async fn listed(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let mut arns: Vec<String> = Vec::new();
    for status in ["RUNNING", "STOPPED"] {
        let listed = ecs(
            router,
            case,
            "ListTasks",
            &json!({ "cluster": CLUSTER, "desiredStatus": status }),
        )
        .await;
        for arn in listed["taskArns"].as_array().cloned().unwrap_or_default() {
            if let Some(arn) = arn.as_str() {
                let arn = arn.to_string();
                if !arns.contains(&arn) {
                    arns.push(arn);
                }
            }
        }
    }
    arns
}

/// The one task the cluster holds, once Amazon ECS reports one.
async fn placed_task(router: &MultiServiceRouter, case: &str) -> String {
    let began = Instant::now();
    loop {
        let arns = listed(router, case).await;
        if let Some(arn) = arns.first() {
            assert_eq!(
                arns.len(),
                1,
                "case {case:?}: expected the one task the state started, got {arns:?}"
            );
            return arn.clone();
        }
        assert!(
            began.elapsed() < PATIENCE,
            "case {case:?}: expected Amazon ECS to hold the task the state started within \
             {PATIENCE:?}"
        );
        ::tokio::time::sleep(POLL).await;
    }
}

/// The task `DescribeTasks` reports for `task_arn`.
async fn task_record(router: &MultiServiceRouter, case: &str, task_arn: &str) -> Value {
    let body = ecs(
        router,
        case,
        "DescribeTasks",
        &json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
    )
    .await;
    body["tasks"]
        .as_array()
        .and_then(|tasks| tasks.first())
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected the task {task_arn} back, got {body}"))
}

/// The value the container override of `task` carries for the variable `name`.
fn overridden(task: &Value, name: &str) -> Option<String> {
    task.pointer("/overrides/containerOverrides")?
        .as_array()?
        .iter()
        .find(|override_for| override_for["name"] == json!(CONTAINER))?
        .get("environment")?
        .as_array()?
        .iter()
        .find(|pair| pair["name"] == json!(name))?
        .get("value")?
        .as_str()
        .map(str::to_string)
}

/// One row: what the container's program makes of the environment the state resolved, and
/// which revision of the pattern the `Resource` asks for.
struct Row {
    case: &'static str,
    /// The revision of the run-a-job pattern the `Resource` asks for.
    suffix: &'static str,
    /// The marker the execution's input carries, which the state's parameters put in the
    /// container's environment.
    marker: &'static str,
    /// The value the container's program expects to find there: the row where it is the
    /// marker is the program that found what the state resolved.
    expected: &'static str,
    /// Whether the task the program ran is work the job DID, which is what the execution
    /// then ends as.
    did_its_work: bool,
}

/// The table spans the rule: the pattern's two revisions, and a program that finds the
/// value the state resolved for it against one that does not — the exit status of the
/// container deciding, through the task's own stop, what the execution ends as.
const ROWS: &[Row] = &[
    Row {
        case: "a container that finds the value the state resolved",
        suffix: ".sync",
        marker: "handed-to-the-container",
        expected: "handed-to-the-container",
        did_its_work: true,
    },
    Row {
        case: "the pattern's second revision, resolving another value",
        suffix: ".sync:2",
        marker: "another-value-entirely",
        expected: "another-value-entirely",
        did_its_work: true,
    },
    Row {
        case: "a container whose program ends without doing its work",
        suffix: ".sync",
        marker: "handed-to-the-container",
        expected: "something-else",
        did_its_work: false,
    },
];

/// RULE: a `.sync` task over Amazon ECS runs a real task, hands its container the
/// environment the state's parameters resolved, and is resolved by what that task ENDED
/// as.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_sync_task_over_ecs_is_resolved_by_the_container_task_it_started() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // A fresh emulator per row, so one row's tasks and documents cannot decide
        // another's.
        let router = build_router();
        ecs(&router, case, "CreateCluster", &json!({ "clusterName": CLUSTER })).await;
        let family = format!("sfn-ecs-sync-{index}");
        // The program answers ONE question: is the variable the state's parameters
        // overrode the value this row expects? Its status is the container's exit code,
        // so what the task ends as is what the program found.
        let program = format!("test \"${MARKER_VARIABLE}\" = \"{}\"", row.expected);
        register(&router, case, &family, &program).await;
        let role_arn = role(
            &router,
            case,
            &format!("sfn-ecs-sync-role-{index}"),
            may_run_tasks(),
        )
        .await;
        let machine = sfn(
            &router,
            case,
            "CreateStateMachine",
            &json!({
                "name": format!("sfn-ecs-sync-{index}"),
                "definition": definition(row.suffix, &family).to_string(),
                "roleArn": role_arn,
            }),
        )
        .await;
        let machine_arn = member(case, &machine, "/stateMachineArn");
        let started = sfn(
            &router,
            case,
            "StartExecution",
            &json!({
                "stateMachineArn": machine_arn,
                "name": format!("run-{index}"),
                "input": json!({ "marker": row.marker }).to_string(),
            }),
        )
        .await;
        let execution_arn = member(case, &started, "/executionArn");
        let execution_name = format!("run-{index}");

        // The task Amazon ECS holds is the one the state started, and its container was
        // handed the environment the state's parameters RESOLVED — the value out of the
        // execution's input and the one out of its context — rather than the revision's
        // own.
        let task_arn = placed_task(&router, case).await;
        let task = task_record(&router, case, &task_arn).await;
        assert_eq!(
            overridden(&task, MARKER_VARIABLE).as_deref(),
            Some(row.marker),
            "case {case:?}: expected {MARKER_VARIABLE} to carry the value the state resolved, got \
             {task}"
        );
        assert_eq!(
            overridden(&task, EXECUTION_VARIABLE).as_deref(),
            Some(execution_name.as_str()),
            "case {case:?}: expected {EXECUTION_VARIABLE} to carry the execution's own name, got \
             {task}"
        );
        assert_eq!(
            task["taskDefinitionArn"].as_str().map(|arn| arn.contains(&family)),
            Some(true),
            "case {case:?}: expected a task of the revision the state named, got {task}"
        );

        // The execution's outcome is the TASK's: it ends when the task does, and what it
        // ends as is what the container's program made of the environment it was handed.
        let settled = settled(&router, case, &execution_arn).await;
        let stopped = task_record(&router, case, &task_arn).await;
        assert_eq!(
            stopped["lastStatus"],
            json!("STOPPED"),
            "case {case:?}: the task the execution waited for must have stopped, got {stopped}"
        );
        // What the starting call answered is the task's SUBMISSION, recorded once in the
        // history the execution ended with and naming the task it started.
        let events = history(&router, case, &execution_arn).await;
        let submitted = events_of(&events, "TaskSubmitted");
        assert_eq!(
            submitted.len(),
            1,
            "case {case:?}: expected the one submission of the job the task started, got {:?}",
            events
                .iter()
                .filter_map(|event| event["type"].as_str())
                .collect::<Vec<_>>()
        );
        let reported = member(case, submitted[0], "/taskSubmittedEventDetails/output");
        assert!(
            reported.contains(&task_arn),
            "case {case:?}: expected the submission to carry the answer that named the task, got \
             {reported}"
        );
        match row.did_its_work {
            true => {
                assert_eq!(
                    settled.get("status").and_then(Value::as_str),
                    Some(SUCCEEDED),
                    "case {case:?}: expected the execution to end with the task that did its \
                     work, got {settled}"
                );
                // What the task reports is the invoked service's own report of the job:
                // the task's identity is in it, under the spelling that report carries.
                let output = member(case, &settled, "/output");
                assert!(
                    output.contains(&task_arn),
                    "case {case:?}: expected the result to be the report of the task the state \
                     started, got {output}"
                );
            }
            false => {
                assert_eq!(
                    settled.get("status").and_then(Value::as_str),
                    Some(FAILED),
                    "case {case:?}: expected the execution to fail with the task that did not do \
                     its work, got {settled}"
                );
                assert_eq!(
                    settled.get("error").and_then(Value::as_str),
                    Some(TASK_FAILED),
                    "case {case:?}: expected {TASK_FAILED}, got {settled}"
                );
                let cause = member(case, &settled, "/cause");
                assert!(
                    cause.contains(&task_arn),
                    "case {case:?}: expected the cause to be the report of the task that failed, \
                     got {cause}"
                );
            }
        }
        assert_eq!(
            stopped["containers"][0]["exitCode"].as_i64() == Some(0),
            row.did_its_work,
            "case {case:?}: the execution's outcome must follow the container's exit status, got \
             {stopped}"
        );
    }
}

/// RULE: the starting call is made as the execution role, so a role whose documents do
/// not allow the placement has it refused BEFORE anything is started — the execution
/// fails under the error `RunTask` models for an unauthorized call, and Amazon ECS holds
/// no task at all.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_sync_task_whose_role_may_not_run_the_task_starts_nothing() {
    let case = "an execution role that does not allow the placement";
    let router = build_router();
    ecs(&router, case, "CreateCluster", &json!({ "clusterName": CLUSTER })).await;
    let family = "sfn-ecs-denied";
    register(&router, case, family, "test \"$SFN_MARKER\" = \"never-run\"").await;
    let role_arn = role(&router, case, "sfn-ecs-denied-role", may_not_run_tasks()).await;
    let machine = sfn(
        &router,
        case,
        "CreateStateMachine",
        &json!({
            "name": "sfn-ecs-denied",
            "definition": definition(".sync", family).to_string(),
            "roleArn": role_arn,
        }),
    )
    .await;
    let machine_arn = member(case, &machine, "/stateMachineArn");
    let started = sfn(
        &router,
        case,
        "StartExecution",
        &json!({
            "stateMachineArn": machine_arn,
            "name": "denied",
            "input": json!({ "marker": "never-run" }).to_string(),
        }),
    )
    .await;
    let execution_arn = member(case, &started, "/executionArn");

    let settled = settled(&router, case, &execution_arn).await;
    assert_eq!(
        settled.get("status").and_then(Value::as_str),
        Some(FAILED),
        "case {case:?}: expected a refused placement to fail the execution, got {settled}"
    );
    assert_eq!(
        settled.get("error").and_then(Value::as_str),
        Some(ECS_ACCESS_DENIED),
        "case {case:?}: expected {ECS_ACCESS_DENIED}, got {settled}"
    );
    let cause = member(case, &settled, "/cause");
    assert!(
        cause.contains(RUN_TASK_ACTION),
        "case {case:?}: expected the cause to name the action that was refused, got {cause}"
    );
    // Nothing was started for it: the call was refused before it was made, so Amazon ECS
    // holds no task of this cluster.
    let arns = listed(&router, case).await;
    assert!(
        arns.is_empty(),
        "case {case:?}: a refused placement starts no task, got {arns:?}"
    );
    // And the refusal names the REVISION the placement resolves to, which is the resource
    // a grant for it is written over: the family the state named carries no revision, and
    // the sentence carries the one the call would have put to work.
    let revision = format!("task-definition/{family}:1");
    assert!(
        cause.contains(&revision),
        "case {case:?}: expected the cause to name the revision the placement resolves to \
         ({revision}), got {cause}"
    );
}

/// The ARN of the cluster every row's task runs in, as Amazon ECS mints one.
fn cluster_arn() -> String {
    format!("arn:aws:ecs:{REGION}:{ACCOUNT}:cluster/{CLUSTER}")
}

/// The history of `execution_arn` once it holds an event of one of `types`, or a panic
/// naming the case and every event type the history held when the deadline passed.
///
/// Looks again for the CONDITION rather than waiting a span: each loop stops the instant
/// one of those events is recorded.
async fn history_holding(
    router: &MultiServiceRouter,
    case: &str,
    execution_arn: &str,
    types: &[&str],
) -> Vec<Value> {
    let began = Instant::now();
    loop {
        let events = history(router, case, execution_arn).await;
        if types.iter().any(|kind| !events_of(&events, kind).is_empty()) {
            return events;
        }
        assert!(
            began.elapsed() < PATIENCE,
            "case {case:?}: expected one of {types:?} within {PATIENCE:?}, got {:?}",
            events
                .iter()
                .filter_map(|event| event["type"].as_str())
                .collect::<Vec<_>>()
        );
        ::tokio::time::sleep(POLL).await;
    }
}

/// One row of the condition-key table: the clause the execution role's grant of the
/// placement carries, and whether the documents in force then admit the run.
struct ConditionRow {
    case: &'static str,
    /// The condition operator the clause is written with.
    operator: &'static str,
    /// What the clause states for [`CLUSTER_CONDITION_KEY`], `{cluster}` standing for the
    /// ARN of the cluster every row places into.
    states: &'static str,
    /// Whether the placement happens: the grant covers the run when the clause holds for
    /// the cluster the request names.
    admitted: bool,
}

/// The table spans what the rule generalises over: the operator the clause compares with
/// (an ARN comparison, its wildcard form, and the string comparison of the same value),
/// and whether the cluster the clause names is the one the request places into.
const CONDITION_ROWS: &[ConditionRow] = &[
    ConditionRow {
        case: "a grant narrowed to the cluster the run places into",
        operator: "ArnEquals",
        states: "{cluster}",
        admitted: true,
    },
    ConditionRow {
        case: "a grant narrowed by a wildcard the cluster matches",
        operator: "ArnLike",
        states: "arn:aws:ecs:*:*:cluster/sfn-ecs-*",
        admitted: true,
    },
    ConditionRow {
        case: "the same value compared as a string",
        operator: "StringEquals",
        states: "{cluster}",
        admitted: true,
    },
    ConditionRow {
        case: "a grant narrowed to another cluster entirely",
        operator: "ArnEquals",
        states: "arn:aws:ecs:us-west-2:000000000000:cluster/elsewhere",
        admitted: false,
    },
];

/// RULE: the access request a `Task` state's call is decided against carries the condition
/// keys the invoked operation publishes and the request itself determines — for an Amazon
/// ECS placement, the cluster it runs in — so a grant narrowed by such a key is decided on
/// the value the call carries: it admits the call whose value the clause holds for, and
/// withholds the one it does not.
///
/// And a placement the documents in force withhold is reported to the state as the SDK
/// envelope Amazon ECS answers an authorization failure with, whose status is the one a
/// client error of that front door carries.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_grant_narrowed_by_the_cluster_key_is_decided_on_the_cluster_the_run_names() {
    for (index, row) in CONDITION_ROWS.iter().enumerate() {
        let case = row.case;
        // A fresh emulator per row, so one row's documents cannot decide another's.
        let router = build_router();
        ecs(&router, case, "CreateCluster", &json!({ "clusterName": CLUSTER })).await;
        let family = format!("sfn-ecs-condition-{index}");
        // The program answers for nothing here: what a row is about is whether the
        // placement was admitted at all.
        register(&router, case, &family, "true").await;
        let states = row.states.replace("{cluster}", &cluster_arn());
        let role_arn = role(
            &router,
            case,
            &format!("sfn-ecs-condition-role-{index}"),
            json!([
                {
                    "Effect": "Allow",
                    "Action": RUN_TASK_ACTION,
                    "Resource": "*",
                    "Condition": { row.operator: { CLUSTER_CONDITION_KEY: states } },
                },
                {
                    "Effect": "Allow",
                    "Action": ["ecs:DescribeTasks", "ecs:StopTask"],
                    "Resource": "*",
                },
            ]),
        )
        .await;
        let machine = sfn(
            &router,
            case,
            "CreateStateMachine",
            &json!({
                "name": format!("sfn-ecs-condition-{index}"),
                "definition": definition(".sync", &family).to_string(),
                "roleArn": role_arn,
            }),
        )
        .await;
        let machine_arn = member(case, &machine, "/stateMachineArn");
        let started = sfn(
            &router,
            case,
            "StartExecution",
            &json!({
                "stateMachineArn": machine_arn,
                "name": format!("condition-{index}"),
                "input": json!({ "marker": "narrowed" }).to_string(),
            }),
        )
        .await;
        let execution_arn = member(case, &started, "/executionArn");
        let events = history_holding(
            &router,
            case,
            &execution_arn,
            &[TASK_SUBMITTED_EVENT, TASK_FAILED_EVENT, EXECUTION_FAILED_EVENT],
        )
        .await;
        let submitted = events_of(&events, TASK_SUBMITTED_EVENT);
        match row.admitted {
            // The call was MADE: Amazon ECS holds the task it started, and the submission
            // the history records carries the answer that named it.
            true => {
                assert_eq!(
                    submitted.len(),
                    1,
                    "case {case:?}: expected the one submission of the task the state \
                     started, got {:?}",
                    events
                        .iter()
                        .filter_map(|event| event["type"].as_str())
                        .collect::<Vec<_>>()
                );
                let task_arn = placed_task(&router, case).await;
                let reported = member(case, submitted[0], "/taskSubmittedEventDetails/output");
                let output: Value = serde_json::from_str(&reported).unwrap_or_else(|why| {
                    panic!("case {case:?}: the submission's output must be a JSON document, got \
                            {reported} ({why})")
                });
                assert_eq!(
                    output.pointer("/Tasks/0/TaskArn").and_then(Value::as_str),
                    Some(task_arn.as_str()),
                    "case {case:?}: expected the submission to report the task Amazon ECS holds \
                     under the integration's own spelling, got {output}"
                );
            }
            // And a clause the request's own value does not satisfy withholds the grant:
            // nothing is submitted, Amazon ECS holds no task, and the task reports the
            // refusal as that service's own answer.
            false => {
                assert!(
                    submitted.is_empty(),
                    "case {case:?}: a withheld placement submits nothing, got {submitted:?}"
                );
                let settled = settled(&router, case, &execution_arn).await;
                assert_eq!(
                    settled.get("error").and_then(Value::as_str),
                    Some(ECS_ACCESS_DENIED),
                    "case {case:?}: expected {ECS_ACCESS_DENIED}, got {settled}"
                );
                let cause = member(case, &settled, "/cause");
                assert!(
                    cause.contains(ECS_REFUSAL_METADATA) && cause.ends_with(REFUSAL_CLOSING),
                    "case {case:?}: expected the refusal's envelope to read \
                     {ECS_REFUSAL_METADATA:?} and to close {REFUSAL_CLOSING:?}, got {cause}"
                );
                let arns = listed(&router, case).await;
                assert!(
                    arns.is_empty(),
                    "case {case:?}: a withheld placement starts no task, got {arns:?}"
                );
            }
        }
    }
}

/// RULE: the refusal of an unauthorized Amazon ECS call reaches the state as that
/// service's own SDK envelope, whose status is the one its front door answers a client
/// error with — the status recorded for the identity-policy refusal of a placement.
///
/// Asserted on the one refusal every row of this suite's denial tables earns, so the
/// envelope is pinned where it is rendered rather than per row.
const ECS_REFUSAL_METADATA: &str =
    " (Service: AmazonECS; Status Code: 400; Error Code: AccessDeniedException; Request ID: ";

/// What every SDK exception message closes with.
const REFUSAL_CLOSING: &str = "; Proxy: null)";

/// RULE: a placement's access request is over the REVISION the `taskDefinition` reference
/// resolves to — "a change was made to resolve the task definition revision before
/// authorization. When a task definition revision is not specified, authorization will
/// occur using the latest revision of a task definition" (`RunTask`) — so a grant written
/// for a revision of the family admits a state that names the family alone, and the
/// placement happens.
///
/// The grant shapes differ along what the rule generalises over: the revision's own ARN,
/// every revision of the family, and a grant over another family's revisions, which is no
/// grant on this call at all.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_grant_for_the_revision_admits_a_placement_that_names_the_family() {
    // (the case, the resource the grant is written over, whether the placement happens)
    let rows: [(&str, &str, bool); 3] = [
        ("the revision's own ARN", "task-definition/{family}:1", true),
        (
            "every revision of the family",
            "task-definition/{family}:*",
            true,
        ),
        (
            "every revision of another family",
            "task-definition/{family}-elsewhere:*",
            false,
        ),
    ];

    for (index, (case, scope, placed)) in rows.into_iter().enumerate() {
        let router = build_router();
        ecs(&router, case, "CreateCluster", &json!({ "clusterName": CLUSTER })).await;
        let family = format!("sfn-ecs-scoped-{index}");
        // The program answers for nothing here: what a row is about is whether the
        // placement happened at all.
        register(&router, case, &family, "true").await;
        let resource = format!(
            "arn:aws:ecs:{REGION}:{ACCOUNT}:{}",
            scope.replace("{family}", &family)
        );
        let role_arn = role(
            &router,
            case,
            &format!("sfn-ecs-scoped-role-{index}"),
            json!([
                { "Effect": "Allow", "Action": "ecs:RunTask", "Resource": resource },
                {
                    "Effect": "Allow",
                    "Action": ["ecs:DescribeTasks", "ecs:StopTask"],
                    "Resource": "*",
                },
            ]),
        )
        .await;
        let machine = sfn(
            &router,
            case,
            "CreateStateMachine",
            &json!({
                "name": format!("sfn-ecs-scoped-{index}"),
                // The state names the FAMILY, which carries no revision: the grant is
                // written for a revision, so the two meet only where the reference is
                // resolved before the decision.
                "definition": definition(".sync", &family).to_string(),
                "roleArn": role_arn,
            }),
        )
        .await;
        let machine_arn = member(case, &machine, "/stateMachineArn");
        let started = sfn(
            &router,
            case,
            "StartExecution",
            &json!({
                "stateMachineArn": machine_arn,
                "name": format!("scoped-{index}"),
                "input": json!({ "marker": "scoped" }).to_string(),
            }),
        )
        .await;
        let execution_arn = member(case, &started, "/executionArn");
        match placed {
            // The call was MADE: Amazon ECS holds the task the state started.
            true => {
                let task_arn = placed_task(&router, case).await;
                let task = task_record(&router, case, &task_arn).await;
                assert_eq!(
                    task["taskDefinitionArn"]
                        .as_str()
                        .map(|arn| arn.ends_with(&format!("{family}:1"))),
                    Some(true),
                    "case {case:?}: expected a task of the revision the grant admits, got {task}"
                );
            }
            // And a grant over another family's revisions admits nothing: the execution
            // fails on the refusal and Amazon ECS holds no task.
            false => {
                let settled = settled(&router, case, &execution_arn).await;
                assert_eq!(
                    settled.get("error").and_then(Value::as_str),
                    Some(ECS_ACCESS_DENIED),
                    "case {case:?}: expected {ECS_ACCESS_DENIED}, got {settled}"
                );
                let arns = listed(&router, case).await;
                assert!(
                    arns.is_empty(),
                    "case {case:?}: a refused placement starts no task, got {arns:?}"
                );
            }
        }
    }
}
