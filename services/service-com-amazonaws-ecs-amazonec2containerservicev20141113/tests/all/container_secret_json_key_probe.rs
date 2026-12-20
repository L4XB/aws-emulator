// SPDX-License-Identifier: CC0-1.0

//! A container whose `secrets` entries take ONE Secrets Manager document both whole and through a
//! json-key selector, probed by the container's own program and read back off its `awslogs`
//! stream.
//!
//! RULE: every `secrets` entry of a container is retrieved before that container exists and
//! exposed to its program as the environment variable the entry's `name` spells — the whole
//! string value for a `valueFrom` naming the secret alone, and "you can also specify a specific
//! JSON key within the secret" the value of that one key for a `valueFrom` whose selector names
//! one — so a task whose references all resolve RUNS, its program's own status is its container's
//! `exitCode` and what it wrote is in its stream; a task whose selector names a key the retrieved
//! document does not state runs nothing and is STOPPED with the stop of a task that never ran.
//!
//! Driven end to end over the real operations on ONE shared engine: the network through Amazon
//! EC2's own API, the secret through Secrets Manager's own, the execution role and the grant on it
//! through IAM's own, the log group through CloudWatch Logs' own, and every value asserted read
//! back through `DescribeTasks` and `GetLogEvents`.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    create_cluster, ec2, ec2_element, iam, list, logs, ok, poll_until, present_count, string,
    ACCOUNT, SIGNED_REGION,
};

/// The cluster every task below runs in.
const CLUSTER: &str = "secretjsonkeyprobe";

/// The one container of every revision below.
const CONTAINER: &str = "app";

/// The log group it delivers to, and the stream prefix its streams are named under.
const LOG_GROUP: &str = "/emulator/ecs/secret-json-key-probe";
const STREAM_PREFIX: &str = "ecs";

/// The image every revision starts from.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// The network every task below is placed in.
const VPC_CIDR: &str = "10.91.0.0/16";
const SUBNET_CIDR: &str = "10.91.1.0/24";

/// The role every revision names as its task execution role.
const EXECUTION_ROLE: &str = "secretJsonKeyProbeExecutionRole";

/// The service principal Amazon ECS assumes a task's roles as, and the action it performs to do it.
const ECS_TASKS_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";
const ASSUME_ROLE: &str = "sts:AssumeRole";

/// The document the one secret of this suite holds, and the key the selector names.
const SECRET_NAME: &str = "probe-credentials";
const PASSWORD: &str = "pa55w0rd-with-length";
const SELECTED_KEY: &str = "PASSWORD";

/// A key no document of this suite states, which is the negative control's selector.
const ABSENT_KEY: &str = "API_TOKEN";

/// `Task$lastStatus` and `Task$stopCode` members this suite names.
const STOPPED: &str = "STOPPED";
const TASK_FAILED_TO_START: &str = "TaskFailedToStart";

fn secret_document() -> String {
    json!({ "USERNAME": "probe-user", SELECTED_KEY: PASSWORD }).to_string()
}

/// The probe program the container runs: it checks what the launch put in its environment and
/// reports the LENGTH of both values, so the whole document and the one key it states are told
/// apart by what the container itself saw.
fn probe_program() -> String {
    "set -e\n\
     if [ -z \"$JUST_KEY\" ]; then exit 4; fi\n\
     case \"$WHOLE\" in {*) ;; *) exit 5;; esac\n\
     if [ \"$JUST_KEY\" = \"$WHOLE\" ]; then exit 3; fi\n\
     case \"$WHOLE\" in *\"\\\"PASSWORD\\\":\\\"$JUST_KEY\\\"\"*) ;; *) exit 8;; esac\n\
     echo \"marker just_key_len=${#JUST_KEY} whole_len=${#WHOLE}\"\n\
     exit 0\n"
        .to_string()
}

/// A router carrying Amazon ECS, Amazon EC2, IAM, AWS Secrets Manager and CloudWatch Logs over
/// ONE shared engine, mounted the way the production router mounts them.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_ec2_amazonec2::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    (router, engine)
}

/// The Amazon VPC networking every task below runs in.
struct Network {
    subnet_id: String,
    group_id: String,
}

/// Build that network through Amazon EC2's OWN API: a VPC, one subnet of it, a route table
/// sending internet-bound traffic to an internet gateway, and one security group of it.
async fn network(router: &MultiServiceRouter, case: &str) -> Network {
    let vpc_id = ec2_element(
        &ec2(router, "CreateVpc", &[("CidrBlock", VPC_CIDR)], case).await,
        "vpcId",
        case,
    );
    let subnet_id = ec2_element(
        &ec2(
            router,
            "CreateSubnet",
            &[
                ("VpcId", &vpc_id),
                ("CidrBlock", SUBNET_CIDR),
                ("AvailabilityZone", &format!("{SIGNED_REGION}a")),
            ],
            case,
        )
        .await,
        "subnetId",
        case,
    );
    let gateway_id = ec2_element(
        &ec2(router, "CreateInternetGateway", &[], case).await,
        "internetGatewayId",
        case,
    );
    ec2(
        router,
        "AttachInternetGateway",
        &[("InternetGatewayId", &gateway_id), ("VpcId", &vpc_id)],
        case,
    )
    .await;
    let route_table_id = ec2_element(
        &ec2(router, "CreateRouteTable", &[("VpcId", &vpc_id)], case).await,
        "routeTableId",
        case,
    );
    ec2(
        router,
        "AssociateRouteTable",
        &[("RouteTableId", &route_table_id), ("SubnetId", &subnet_id)],
        case,
    )
    .await;
    ec2(
        router,
        "CreateRoute",
        &[
            ("RouteTableId", &route_table_id),
            ("DestinationCidrBlock", "0.0.0.0/0"),
            ("GatewayId", &gateway_id),
        ],
        case,
    )
    .await;
    let group_id = ec2_element(
        &ec2(
            router,
            "CreateSecurityGroup",
            &[
                ("GroupName", "secret-json-key-probe"),
                ("GroupDescription", "the group the probe task runs in"),
                ("VpcId", &vpc_id),
            ],
            case,
        )
        .await,
        "groupId",
        case,
    );
    Network {
        subnet_id,
        group_id,
    }
}

/// One Secrets Manager call that must succeed.
async fn secrets_manager(
    router: &MultiServiceRouter,
    operation: &str,
    body: Value,
    case: &str,
) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("secretsmanager.{SIGNED_REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("secretsmanager.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDECSTEST/20260101/{SIGNED_REGION}\
                 /secretsmanager/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed: Value = if payload.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    assert_eq!(
        status, 200,
        "case {case:?}: expected Secrets Manager {operation} to answer 200, got {status} with \
         {parsed}"
    );
    parsed
}

/// Create the one secret of this suite and answer the ARN it was allocated.
async fn create_secret(router: &MultiServiceRouter, case: &str) -> String {
    let mut token = format!("{SECRET_NAME}-version-");
    while token.len() < 32 {
        token.push('0');
    }
    let created = secrets_manager(
        router,
        "CreateSecret",
        json!({
            "Name": SECRET_NAME,
            "SecretString": secret_document(),
            "ClientRequestToken": token,
        }),
        case,
    )
    .await;
    string(&created, "ARN", case)
}

/// Create the execution role, granted the retrieval of that secret and the delivery of the
/// container's output, through IAM's own API.
async fn create_role(router: &MultiServiceRouter, secret_arn: &str, case: &str) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": [ECS_TASKS_PRINCIPAL] },
            "Action": [ASSUME_ROLE],
        }],
    })
    .to_string();
    iam(
        router,
        "CreateRole",
        &[
            ("RoleName", EXECUTION_ROLE.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
        case,
    )
    .await;
    let grants = json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Effect": "Allow",
                "Action": ["secretsmanager:GetSecretValue"],
                "Resource": [secret_arn],
            },
            {
                "Effect": "Allow",
                "Action": ["logs:CreateLogStream", "logs:PutLogEvents"],
                "Resource": "*",
            },
        ],
    })
    .to_string();
    iam(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", EXECUTION_ROLE.to_string()),
            ("PolicyName", "probe-grants".to_string()),
            ("PolicyDocument", grants),
        ],
        case,
    )
    .await;
    format!("arn:aws:iam::{ACCOUNT}:role/{EXECUTION_ROLE}")
}

/// Register one revision whose container takes the whole document under `WHOLE` and the key
/// `selector` names under `JUST_KEY`.
async fn register(
    router: &MultiServiceRouter,
    family: &str,
    secret_arn: &str,
    selected_key: &str,
    role: &str,
    case: &str,
) {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "256",
            "memory": "512",
            "executionRoleArn": role,
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "essential": true,
                "command": ["sh", "-c", probe_program()],
                "secrets": [
                    { "name": "WHOLE", "valueFrom": secret_arn },
                    {
                        "name": "JUST_KEY",
                        "valueFrom": format!("{secret_arn}:{selected_key}::"),
                    },
                ],
                "logConfiguration": {
                    "logDriver": "awslogs",
                    "options": {
                        "awslogs-group": LOG_GROUP,
                        "awslogs-region": SIGNED_REGION,
                        "awslogs-stream-prefix": STREAM_PREFIX,
                    },
                },
            }],
        }),
        case,
    )
    .await;
}

/// Launch one task of `family` and answer its ARN.
async fn run_task(
    router: &MultiServiceRouter,
    network: &Network,
    family: &str,
    case: &str,
) -> String {
    let body = ok(
        router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": family,
            "launchType": "FARGATE",
            "networkConfiguration": {
                "awsvpcConfiguration": {
                    "subnets": [network.subnet_id],
                    "securityGroups": [network.group_id],
                    "assignPublicIp": "ENABLED",
                },
            },
        }),
        case,
    )
    .await;
    assert!(
        list(&body, "failures", case).is_empty(),
        "case {case:?}: expected RunTask to place the task, got {body}"
    );
    string(&body["tasks"][0], "taskArn", case)
}

/// The stream the `awslogs` driver delivers one container of one task to.
fn stream_of(task_arn: &str) -> String {
    format!(
        "{STREAM_PREFIX}/{CONTAINER}/{}",
        task_arn.rsplit('/').next().unwrap_or_default()
    )
}

/// The messages that stream holds, oldest first.
async fn delivered(router: &MultiServiceRouter, task_arn: &str) -> Vec<String> {
    let (status, body) = logs(
        router,
        "GetLogEvents",
        json!({
            "logGroupName": LOG_GROUP,
            "logStreamName": stream_of(task_arn),
            "startFromHead": true,
        }),
    )
    .await;
    if status != 200 {
        return Vec::new();
    }
    body["events"]
        .as_array()
        .map(|events| {
            events
                .iter()
                .filter_map(|event| event["message"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// One task, read again until it is `STOPPED`.
async fn stopped(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
    let body = poll_until(
        case,
        &format!("the task {task_arn} to reach {STOPPED}"),
        || {
            ok(
                router,
                "DescribeTasks",
                json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
                case,
            )
        },
        |body| body["tasks"][0]["lastStatus"] == json!(STOPPED),
    )
    .await;
    body["tasks"][0].clone()
}

/// Everything a launch of this suite needs in place: the cluster, the network, the log group,
/// the secret and the execution role granted the retrieval of it.
async fn prepared(router: &MultiServiceRouter, case: &str) -> (Network, String, String) {
    create_cluster(router, CLUSTER, case).await;
    let network = network(router, case).await;
    let (status, created) = logs(
        router,
        "CreateLogGroup",
        json!({ "logGroupName": LOG_GROUP }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLogGroup to answer 200, got {status} with {created}"
    );
    let secret_arn = create_secret(router, case).await;
    let role = create_role(router, &secret_arn, case).await;
    (network, secret_arn, role)
}

/// RULE: a container's `secrets` are retrieved before it exists, so a probe program reports the
/// whole document for a bare reference and only the selected key's value for a json-key one; a
/// selector naming a key the document does not state launches nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_json_key_selector_injects_only_that_key_and_an_absent_one_stops_the_task() {
    let case = "a container probing a json-key selector against the whole document";
    let (router, _engine) = emulator();
    let (network, secret_arn, role) = prepared(&router, case).await;
    register(&router, "probepositive", &secret_arn, SELECTED_KEY, &role, case).await;
    register(&router, "probenegative", &secret_arn, ABSENT_KEY, &role, case).await;

    let positive = run_task(&router, &network, "probepositive", case).await;
    let negative = run_task(&router, &network, "probenegative", case).await;

    let positive_case = format!("{case}: the selector names a key the document states");
    let positive_case = positive_case.as_str();
    let settled = stopped(&router, &positive, positive_case).await;
    assert_eq!(
        present_count(&settled["containers"][0], "exitCode", positive_case),
        Some(0),
        "case {positive_case:?}: expected the probe to end successfully, got {settled}"
    );
    let lines = delivered(&router, &positive).await;
    assert_eq!(
        lines,
        vec![format!(
            "marker just_key_len={} whole_len={}",
            PASSWORD.chars().count(),
            secret_document().chars().count()
        )],
        "case {positive_case:?}: expected the probe's marker line, got {lines:?}"
    );

    let negative_case = format!("{case}: the selector names a key the document does not state");
    let negative_case = negative_case.as_str();
    let failed = stopped(&router, &negative, negative_case).await;
    assert_eq!(
        failed["stopCode"],
        json!(TASK_FAILED_TO_START),
        "case {negative_case:?}: expected the stop of a task that never ran, got {failed}"
    );
    assert_eq!(
        present_count(&failed["containers"][0], "exitCode", negative_case),
        None,
        "case {negative_case:?}: a container that never ran reports no exitCode, got {failed}"
    );
    let reason = string(&failed, "stoppedReason", negative_case);
    assert!(
        reason.contains(ABSENT_KEY) && reason.contains(&secret_arn),
        "case {negative_case:?}: expected the reason to name the key and the secret, got \
         {reason:?}"
    );
}

/// RULE, over the same class but with NOTHING driving the lifecycle between the calls: the
/// values a launch's containers take are retrieved before any container of the task is created,
/// so the start of such a task is withheld until that retrieval has answered — whatever pass
/// takes the launch's steps and whenever it arrives. A client that places a task and then only
/// POLLS it therefore sees the same two outcomes: a launch whose references resolve runs its
/// program and reports the status it ended with, and one whose selector names a key the
/// document does not state is stopped as a task that never ran, rather than left reporting
/// `RUNNING` with no container outcome ever to come.
///
/// The claim on this store's clock pump is what takes the pump out: it is a best-effort driver
/// between calls — it stands down at its own wake-up cap, and there is none at all where no
/// async runtime can be spawned onto — so the lifecycle may not depend on it, and the ORDER the
/// launch steps are taken in may not depend on how fast the host runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_launch_is_not_started_before_its_values_are_retrieved_without_the_clock_pump() {
    let case = "a launch polled through its whole lifecycle with no clock pump driving it";
    let (router, engine) = emulator();
    let state = service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::service_state(
        &*engine,
    )
    .expect("the shared engine carries the Amazon ECS store");
    // Claimed and never released, so every pump this store would start stands down and the
    // only thing that moves these tasks is the calls below.
    let claimed = state.lock().start_task_clock_pump();
    assert!(
        claimed.is_some(),
        "case {case:?}: expected the clock pump of a fresh store to be claimable"
    );

    let (network, secret_arn, role) = prepared(&router, case).await;
    register(&router, "pumplesspositive", &secret_arn, SELECTED_KEY, &role, case).await;
    register(&router, "pumplessnegative", &secret_arn, ABSENT_KEY, &role, case).await;
    let positive = run_task(&router, &network, "pumplesspositive", case).await;
    let negative = run_task(&router, &network, "pumplessnegative", case).await;

    let positive_case = format!("{case}: the selector names a key the document states");
    let positive_case = positive_case.as_str();
    let settled = stopped(&router, &positive, positive_case).await;
    assert_eq!(
        present_count(&settled["containers"][0], "exitCode", positive_case),
        Some(0),
        "case {positive_case:?}: expected the probe to end successfully, got {settled}"
    );

    let negative_case = format!("{case}: the selector names a key the document does not state");
    let negative_case = negative_case.as_str();
    let failed = stopped(&router, &negative, negative_case).await;
    assert_eq!(
        failed["stopCode"],
        json!(TASK_FAILED_TO_START),
        "case {negative_case:?}: expected the stop of a task that never ran, got {failed}"
    );
    assert_eq!(
        present_count(&failed["containers"][0], "exitCode", negative_case),
        None,
        "case {negative_case:?}: a container that never ran reports no exitCode, got {failed}"
    );
    assert_eq!(
        present_count(&failed, "startedAt", negative_case),
        None,
        "case {negative_case:?}: a task that never ran carries no startedAt, got {failed}"
    );
    let delivered = delivered(&router, &negative).await;
    assert!(
        delivered.is_empty(),
        "case {negative_case:?}: nothing is delivered for a container that never started, got \
         {delivered:?}"
    );
}
