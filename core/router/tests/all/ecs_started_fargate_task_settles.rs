// SPDX-License-Identifier: CC0-1.0

//! A standalone Fargate task's WHOLE run on the emulator a client STARTS: placed with
//! `RunTask`, reaching `STOPPED` with its container's own exit code, and the line its program
//! wrote delivered to the `awslogs` group its definition names.
//!
//! RULE: a task Amazon ECS has placed runs the program its container definition states, and
//! that run settles — `Task$lastStatus` reaches `STOPPED`, `Container$exitCode` is "the exit
//! code returned from the container", and "the `awslogs` log driver sends container logs to
//! Amazon CloudWatch Logs", into the group and the stream its `logConfiguration` names. A
//! placed task therefore always reaches a terminal status: a client that polls `DescribeTasks`
//! and nothing else sees the whole lifecycle.
//!
//! It is driven against the STARTED binary — request authentication on, over TLS, with
//! SigV4-signed calls and every service of the emulator mounted — because that is the
//! configuration a client is in, and the in-process suites of the service crate cannot show
//! that the lifecycle settles there.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::Started;
use crate::query_wire::element;

/// The Region every call below is signed for, which must stay the one [`Started`] signs with.
const REGION: &str = "us-east-1";

/// The cluster the task runs in, the family it runs and its one container.
const CLUSTER: &str = "startedfargaterun";
const FAMILY: &str = "startedfargaterun-family";
const CONTAINER: &str = "app";

/// The log group the container delivers to and the prefix its stream is named under.
const LOG_GROUP: &str = "/emulator/ecs/started-fargate-run";
const STREAM_PREFIX: &str = "ecs";

/// The image the container starts from.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// The network the task is placed in.
const VPC_CIDR: &str = "10.93.0.0/16";
const SUBNET_CIDR: &str = "10.93.1.0/24";

/// The execution role the revision names, and what Amazon ECS assumes it as.
const EXECUTION_ROLE: &str = "startedFargateRunExecutionRole";
const ECS_TASKS_TRUST: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow",
 "Principal":{"Service":"ecs-tasks.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;
const LOG_DELIVERY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow",
 "Action":["logs:CreateLogStream","logs:PutLogEvents"],"Resource":"*"}]}"#;

/// The line the container's program writes, which is what its stream must carry.
const MARKER: &str = "started-fargate-run-marker";

/// `Task$lastStatus` of a settled task.
const STOPPED: &str = "STOPPED";

/// How long a wait keeps looking, and how long it leaves between looks. Generous on purpose:
/// every wait is on a CONDITION, looked for again until it holds.
const DEADLINE: Duration = Duration::from_secs(120);
const LOOK_INTERVAL: Duration = Duration::from_millis(200);

/// One `X-Amz-Target` RPC call, answered with its status and parsed body.
fn rpc(emulator: &Started, signing_name: &str, target: &str, body: &Value) -> (u16, Value) {
    let (status, text) = emulator.call(
        signing_name,
        "POST",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1"),
            ("x-amz-target", target),
        ],
        body.to_string().into_bytes(),
    );
    let parsed: Value =
        serde_json::from_str(&text).unwrap_or_else(|_| json!({ "__unparsed": text.clone() }));
    (status, parsed)
}

/// One Amazon ECS call that must answer 200.
fn ecs(emulator: &Started, case: &str, operation: &str, body: &Value) -> Value {
    let (status, parsed) = rpc(
        emulator,
        "ecs",
        &format!("AmazonEC2ContainerServiceV20141113.{operation}"),
        body,
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from Amazon ECS {operation}, got {status} with \
         {parsed}; the log:\n{}",
        emulator.log()
    );
    parsed
}

/// One CloudWatch Logs call, answered with its status and parsed body.
fn logs(emulator: &Started, operation: &str, body: &Value) -> (u16, Value) {
    rpc(
        emulator,
        "logs",
        &format!("Logs_20140328.{operation}"),
        body,
    )
}

/// One form-wire call that must answer 200, as its XML body.
fn form(
    emulator: &Started,
    case: &str,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&crate::query_wire::form_encode(name));
        body.push('=');
        body.push_str(&crate::query_wire::form_encode(value));
    }
    let (status, text) = emulator.call(
        signing_name,
        "POST",
        "/",
        &[("content-type", "application/x-www-form-urlencoded")],
        body.into_bytes(),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {signing_name} {action}, got {status} with \
         {text}; the log:\n{}",
        emulator.log()
    );
    text
}

/// The Amazon VPC networking the task is placed in, built through Amazon EC2's own API.
struct Network {
    subnet_id: String,
    group_id: String,
}

fn network(emulator: &Started, case: &str) -> Network {
    let ec2 = |action: &str, params: &[(&str, &str)]| {
        form(emulator, case, "ec2", "2016-11-15", action, params)
    };
    let vpc_id = element(&ec2("CreateVpc", &[("CidrBlock", VPC_CIDR)]), "vpcId");
    let subnet_id = element(
        &ec2(
            "CreateSubnet",
            &[
                ("VpcId", &vpc_id),
                ("CidrBlock", SUBNET_CIDR),
                ("AvailabilityZone", &format!("{REGION}a")),
            ],
        ),
        "subnetId",
    );
    let gateway_id = element(&ec2("CreateInternetGateway", &[]), "internetGatewayId");
    ec2(
        "AttachInternetGateway",
        &[("InternetGatewayId", &gateway_id), ("VpcId", &vpc_id)],
    );
    let route_table_id =
        element(&ec2("CreateRouteTable", &[("VpcId", &vpc_id)]), "routeTableId");
    ec2(
        "AssociateRouteTable",
        &[("RouteTableId", &route_table_id), ("SubnetId", &subnet_id)],
    );
    ec2(
        "CreateRoute",
        &[
            ("RouteTableId", &route_table_id),
            ("DestinationCidrBlock", "0.0.0.0/0"),
            ("GatewayId", &gateway_id),
        ],
    );
    let group_id = element(
        &ec2(
            "CreateSecurityGroup",
            &[
                ("GroupName", "started-fargate-run"),
                ("GroupDescription", "the group the task runs in"),
                ("VpcId", &vpc_id),
            ],
        ),
        "groupId",
    );
    Network {
        subnet_id,
        group_id,
    }
}

/// RULE: a placed standalone Fargate task settles — it reaches `STOPPED` with its container's
/// own exit code, and the line its program wrote is in the stream its log configuration names.
#[test]
fn a_placed_fargate_task_settles_and_delivers_its_output_on_a_started_emulator() {
    let case = "a standalone Fargate task on the started emulator";
    let emulator = Started::start();
    let network = network(&emulator, case);
    form(
        &emulator,
        case,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", EXECUTION_ROLE),
            ("AssumeRolePolicyDocument", ECS_TASKS_TRUST),
        ],
    );
    form(
        &emulator,
        case,
        "iam",
        "2010-05-08",
        "PutRolePolicy",
        &[
            ("RoleName", EXECUTION_ROLE),
            ("PolicyName", "log-delivery"),
            ("PolicyDocument", LOG_DELIVERY),
        ],
    );
    let (status, created) = logs(&emulator, "CreateLogGroup", &json!({ "logGroupName": LOG_GROUP }));
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLogGroup to answer 200, got {status} with {created}; the \
         log:\n{}",
        emulator.log()
    );
    ecs(&emulator, case, "CreateCluster", &json!({ "clusterName": CLUSTER }));
    ecs(
        &emulator,
        case,
        "RegisterTaskDefinition",
        &json!({
            "family": FAMILY,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "256",
            "memory": "512",
            "executionRoleArn": format!("arn:aws:iam::000000000000:role/{EXECUTION_ROLE}"),
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "essential": true,
                "command": ["sh", "-c", format!("echo {MARKER}")],
                "logConfiguration": {
                    "logDriver": "awslogs",
                    "options": {
                        "awslogs-group": LOG_GROUP,
                        "awslogs-region": REGION,
                        "awslogs-stream-prefix": STREAM_PREFIX,
                    },
                },
            }],
        }),
    );
    let placed = ecs(
        &emulator,
        case,
        "RunTask",
        &json!({
            "cluster": CLUSTER,
            "taskDefinition": FAMILY,
            "launchType": "FARGATE",
            "networkConfiguration": {
                "awsvpcConfiguration": {
                    "subnets": [network.subnet_id],
                    "securityGroups": [network.group_id],
                    "assignPublicIp": "ENABLED",
                },
            },
        }),
    );
    assert_eq!(
        placed["failures"],
        json!([]),
        "case {case:?}: expected RunTask to place the task, got {placed}; the log:\n{}",
        emulator.log()
    );
    let task_arn = placed["tasks"][0]["taskArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a placed task, got {placed}"))
        .to_string();

    // The task settles on its own: the only call made from here on is the reporting one a
    // client polls with.
    let giving_up_at = Instant::now() + DEADLINE;
    let settled = loop {
        let described = ecs(
            &emulator,
            case,
            "DescribeTasks",
            &json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
        );
        if described["tasks"][0]["lastStatus"] == json!(STOPPED) {
            break described;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected the task to reach {STOPPED}, got {described}; the log:\n{}",
            emulator.log()
        );
        std::thread::sleep(LOOK_INTERVAL);
    };
    let container = &settled["tasks"][0]["containers"][0];
    assert_eq!(
        container["exitCode"],
        json!(0),
        "case {case:?}: expected the container to report the status its program ended with, got \
         {settled}; the log:\n{}",
        emulator.log()
    );

    let stream = format!(
        "{STREAM_PREFIX}/{CONTAINER}/{}",
        task_arn.rsplit('/').next().unwrap_or_default()
    );
    let delivered = loop {
        let (_, body) = logs(
            &emulator,
            "GetLogEvents",
            &json!({
                "logGroupName": LOG_GROUP,
                "logStreamName": stream,
                "startFromHead": true,
            }),
        );
        let lines: Vec<String> = body["events"]
            .as_array()
            .map(|events| {
                events
                    .iter()
                    .filter_map(|event| event["message"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        if !lines.is_empty() {
            break lines;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected the container's line in {stream}, got {body}; the log:\n{}",
            emulator.log()
        );
        std::thread::sleep(LOOK_INTERVAL);
    };
    assert_eq!(
        delivered,
        vec![MARKER.to_string()],
        "case {case:?}: expected the container's own line in {stream}, got {delivered:?}"
    );
}

/// The document the secret of the probe below holds, and the key its selector names.
const SECRET_NAME: &str = "started-probe-credentials";
const PASSWORD: &str = "pa55w0rd-with-length";
const SECRET_DOCUMENT: &str = r#"{"USERNAME":"probe-user","PASSWORD":"pa55w0rd-with-length"}"#;

/// The probe program the container runs: it checks what the launch put in its environment and
/// reports the LENGTH of both values.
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

/// RULE, carried over a container whose `secrets` take one Secrets Manager document both whole
/// and through a json-key selector: the task settles the same way, its probe reports the value
/// each reference selected, and a selector naming a key the document does not state stops the
/// task before its container runs.
#[test]
fn a_json_key_secret_probe_settles_on_a_started_emulator() {
    let case = "a Fargate task probing a json-key secret on the started emulator";
    let emulator = Started::start();
    let network = network(&emulator, case);
    form(
        &emulator,
        case,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", EXECUTION_ROLE),
            ("AssumeRolePolicyDocument", ECS_TASKS_TRUST),
        ],
    );
    form(
        &emulator,
        case,
        "iam",
        "2010-05-08",
        "PutRolePolicy",
        &[
            ("RoleName", EXECUTION_ROLE),
            ("PolicyName", "probe-grants"),
            (
                "PolicyDocument",
                r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow",
 "Action":["secretsmanager:GetSecretValue","logs:CreateLogStream","logs:PutLogEvents"],
 "Resource":"*"}]}"#,
            ),
        ],
    );
    let (status, created) = logs(&emulator, "CreateLogGroup", &json!({ "logGroupName": LOG_GROUP }));
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLogGroup to answer 200, got {status} with {created}; the \
         log:\n{}",
        emulator.log()
    );
    let (status, secret) = rpc(
        &emulator,
        "secretsmanager",
        "secretsmanager.CreateSecret",
        &json!({
            "Name": SECRET_NAME,
            "SecretString": SECRET_DOCUMENT,
            "ClientRequestToken": "started-probe-credentials-version-0000",
        }),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateSecret to answer 200, got {status} with {secret}; the \
         log:\n{}",
        emulator.log()
    );
    let secret_arn = secret["ARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected the secret's ARN, got {secret}"))
        .to_string();
    ecs(&emulator, case, "CreateCluster", &json!({ "clusterName": CLUSTER }));
    let revision = |key: &str| {
        json!({
            "family": FAMILY,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "256",
            "memory": "512",
            "executionRoleArn": format!("arn:aws:iam::000000000000:role/{EXECUTION_ROLE}"),
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "essential": true,
                "command": ["sh", "-c", probe_program()],
                "secrets": [
                    { "name": "WHOLE", "valueFrom": secret_arn },
                    { "name": "JUST_KEY", "valueFrom": format!("{secret_arn}:{key}::") },
                ],
                "logConfiguration": {
                    "logDriver": "awslogs",
                    "options": {
                        "awslogs-group": LOG_GROUP,
                        "awslogs-region": REGION,
                        "awslogs-stream-prefix": STREAM_PREFIX,
                    },
                },
            }],
        })
    };
    let positive = ecs(
        &emulator,
        case,
        "RegisterTaskDefinition",
        &revision("PASSWORD"),
    );
    let negative = ecs(
        &emulator,
        case,
        "RegisterTaskDefinition",
        &revision("API_TOKEN"),
    );
    // The references round-trip byte for byte and stay distinct.
    let described = ecs(
        &emulator,
        case,
        "DescribeTaskDefinition",
        &json!({ "taskDefinition": positive["taskDefinition"]["taskDefinitionArn"] }),
    );
    let echoed = &described["taskDefinition"]["containerDefinitions"][0]["secrets"];
    assert_eq!(
        echoed,
        &json!([
            { "name": "WHOLE", "valueFrom": secret_arn },
            { "name": "JUST_KEY", "valueFrom": format!("{secret_arn}:PASSWORD::") },
        ]),
        "case {case:?}: expected both references back as written, got {echoed}"
    );

    let run = |definition: &Value| {
        let placed = ecs(
            &emulator,
            case,
            "RunTask",
            &json!({
                "cluster": CLUSTER,
                "taskDefinition": definition["taskDefinition"]["taskDefinitionArn"],
                "launchType": "FARGATE",
                "networkConfiguration": {
                    "awsvpcConfiguration": {
                        "subnets": [network.subnet_id],
                        "securityGroups": [network.group_id],
                        "assignPublicIp": "ENABLED",
                    },
                },
            }),
        );
        placed["tasks"][0]["taskArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a placed task, got {placed}"))
            .to_string()
    };
    let good = run(&positive);
    let bad = run(&negative);

    let giving_up_at = Instant::now() + DEADLINE;
    let stopped = |task_arn: &str| {
        loop {
            let described = ecs(
                &emulator,
                case,
                "DescribeTasks",
                &json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
            );
            if described["tasks"][0]["lastStatus"] == json!(STOPPED) {
                break described["tasks"][0].clone();
            }
            assert!(
                Instant::now() < giving_up_at,
                "case {case:?}: expected {task_arn} to reach {STOPPED}, got {described}; the \
                 log:\n{}",
                emulator.log()
            );
            std::thread::sleep(LOOK_INTERVAL);
        }
    };
    let settled = stopped(&good);
    assert_eq!(
        settled["containers"][0]["exitCode"],
        json!(0),
        "case {case:?}: expected the probe to end successfully, got {settled}; the log:\n{}",
        emulator.log()
    );
    let stream = format!(
        "{STREAM_PREFIX}/{CONTAINER}/{}",
        good.rsplit('/').next().unwrap_or_default()
    );
    let delivered = loop {
        let (_, body) = logs(
            &emulator,
            "GetLogEvents",
            &json!({
                "logGroupName": LOG_GROUP,
                "logStreamName": stream,
                "startFromHead": true,
            }),
        );
        let lines: Vec<String> = body["events"]
            .as_array()
            .map(|events| {
                events
                    .iter()
                    .filter_map(|event| event["message"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        if !lines.is_empty() {
            break lines;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected the probe's marker in {stream}, got {body}; the log:\n{}",
            emulator.log()
        );
        std::thread::sleep(LOOK_INTERVAL);
    };
    assert_eq!(
        delivered,
        vec![format!(
            "marker just_key_len={} whole_len={}",
            PASSWORD.chars().count(),
            SECRET_DOCUMENT.chars().count()
        )],
        "case {case:?}: expected the probe to report each reference's own value, got \
         {delivered:?}"
    );
    let failed = stopped(&bad);
    assert_eq!(
        failed["stopCode"],
        json!("TaskFailedToStart"),
        "case {case:?}: expected the stop of a task that never ran, got {failed}; the log:\n{}",
        emulator.log()
    );
}
