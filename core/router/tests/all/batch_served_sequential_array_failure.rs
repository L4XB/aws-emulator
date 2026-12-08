// SPDX-License-Identifier: CC0-1.0

//! A SEQUENTIAL array job's FAILING child, and the children it blocks, on the WHOLE assembled
//! emulator — every service mounted, request authentication ON, so every call below and every
//! in-process call the job's own placement makes (Amazon ECS, Amazon VPC, CloudWatch Logs) is
//! routed and verified exactly as it is when the emulator serves traffic.
//!
//! The RULE under test: **a `dependsOn` entry of type `SEQUENTIAL` orders an array's own
//! children, so each child waits for the index before it — "you can specify a SEQUENTIAL type
//! dependency without specifying a job ID for array jobs so that each child array job completes
//! sequentially, starting at index 0" (`SubmitJob$dependsOn`) — and a child whose container
//! exits non-zero ends `FAILED` carrying that container's own status in
//! `ContainerDetail$exitCode` ("the exit code returned upon completion"), which leaves every
//! index after it NEVER ATTEMPTED: such a child ends `FAILED` with `attempts` empty, no
//! `container.logStreamName` and no `container.exitCode`, and its lines are nowhere in the log
//! group, while the parent ends `FAILED`.** The same job definition submitted with no
//! `arrayProperties` is no child of anything: it runs with no array index set, takes the other
//! branch of the program and succeeds.
//!
//! Sources: `smithy_query(query="doc",shape="SubmitJobRequest",member="dependsOn")`,
//! `smithy_query(query="shape",shape="ArrayJobDependency,ArrayPropertiesDetail")`,
//! `smithy_query(query="shape",shape="ContainerDetail,AttemptDetail")` and
//! `smithy_query(query="shape",shape="JobStatus")`.
//!
//! What only THIS suite reaches is the assembled, authenticating axis: with every service
//! mounted, a call the placement makes over the in-process callback has to be claimed by the
//! service that owns it and has to carry a signature that verifies — so a log stream that is
//! never opened, or a task that is never placed, shows up here and nowhere else. The pieces
//! either side are pinned with authentication off and a handful of services mounted
//! (`batch_sequential_array_stops_at_the_first_failing_child.rs`, and the owning crate's
//! `sequential_array_failure_blocks_later_children.rs`).
//!
//! Assembling the router costs stack, so it runs on an explicitly sized thread for the same
//! reason `zz_batch_job_probe.rs` does.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::query_wire::{element, form_encode};
use crate::zz_batch_job_probe::{Answer, Emulator, BOOT_STACK_SIZE, REGION};

/// The terminal `JobStatus`es, the `CEStatus` and the `JQStatus` this suite waits for, spelled
/// out rather than imported so a wrong constant in the implementation cannot make it pass.
/// Source: `smithy_query(query="shape",shape="JobStatus,CEStatus,JQStatus")`.
const SUCCEEDED: &str = "SUCCEEDED";
const FAILED: &str = "FAILED";
const VALID: &str = "VALID";

/// `ArrayJobDependency$SEQUENTIAL`.
const SEQUENTIAL: &str = "SEQUENTIAL";

/// The array's size, and the index whose container exits non-zero with that status: the
/// recorded shape of this scenario.
const ARRAY_SIZE: i64 = 3;
const FAILING_INDEX: i64 = 0;
const FAILING_EXIT_CODE: i64 = 7;

/// The log group the containers' `awslogs` configuration delivers to, and the stream prefix it
/// names.
const LOG_GROUP: &str = "/emulator/batch/served-sequential-array";
const STREAM_PREFIX: &str = "stage";

/// The image every job below runs: a repository the one public gallery this emulator serves
/// publishes, under a tag it publishes a release of.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The policy AWS publishes for an Amazon ECS task execution role, which is what the job
/// definition's execution role carries.
const EXECUTION_POLICY: &str = "arn:aws:iam::aws:policy/service-role/AmazonECSTaskExecutionRolePolicy";

/// The network the compute environment places its tasks in: one `/16` whose subnet has a way off
/// the VPC, which is what lets a task fetch its image.
const VPC_CIDR: &str = "10.77.0.0/16";
const SUBNET_CIDR: &str = "10.77.1.0/24";
const DEFAULT_ROUTE: &str = "0.0.0.0/0";

/// The compute environment, queue and job definition names this suite creates.
const ENVIRONMENT: &str = "served-seq-array-ce";
const QUEUE: &str = "served-seq-array-queue";
const DEFINITION: &str = "served-seq-array-jd";

/// How long a wait gives the clocks: far above the spans Batch and Amazon ECS give the moves a
/// placed job's task makes, times the children of one array that run one after another. Every
/// wait looks again for the CONDITION rather than sleeping a fixed stretch, so a loaded machine
/// delays this suite instead of breaking it.
const DEADLINE: Duration = Duration::from_secs(240);

/// How long one look waits before the next.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The JSON body of one answer, or the text it carried when it is not JSON.
fn parsed(answer: &Answer) -> Value {
    serde_json::from_str(&answer.body).unwrap_or_else(|_| Value::String(answer.body.clone()))
}

/// One AWS Batch call — a `restJson1` service, so `POST <path>` with a JSON body — which must
/// answer 200.
async fn batch(emulator: &Emulator, case: &str, path: &str, body: &Value) -> Value {
    let answer = emulator
        .send(
            "POST",
            &format!("batch.{REGION}.amazonaws.com"),
            "batch",
            path,
            &[("content-type", "application/json")],
            &body.to_string(),
        )
        .await;
    let decoded = parsed(&answer);
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from Batch {path}, got {} with {decoded}",
        answer.status
    );
    decoded
}

/// One CloudWatch Logs call, which must answer 200.
async fn logs(emulator: &Emulator, case: &str, operation: &str, body: &Value) -> Value {
    let answer = emulator
        .send(
            "POST",
            &format!("logs.{REGION}.amazonaws.com"),
            "logs",
            "/",
            &[
                ("content-type", "application/x-amz-json-1.1"),
                ("x-amz-target", &format!("Logs_20140328.{operation}")),
            ],
            &body.to_string(),
        )
        .await;
    let decoded = parsed(&answer);
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from CloudWatch Logs {operation}, got {} with {decoded}",
        answer.status
    );
    decoded
}

/// One Amazon EC2 call: an `ec2Query` service, so a form body naming the action, answered as XML.
async fn ec2(emulator: &Emulator, action: &str, params: &[(&str, &str)]) -> String {
    let mut body = format!("Action={}&Version=2016-11-15", form_encode(action));
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let answer = emulator
        .send(
            "POST",
            &format!("ec2.{REGION}.amazonaws.com"),
            "ec2",
            "/",
            &[("content-type", "application/x-www-form-urlencoded")],
            &body,
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "setup: EC2 {action} must succeed, got {} with {}",
        answer.status, answer.body
    );
    answer.body
}

/// The subnet and security group the placement names, built through Amazon EC2's own API with a
/// way off the VPC — so every id the placement carries is one that service minted and holds.
async fn network_of(emulator: &Emulator) -> (String, String) {
    let vpc = element(
        &ec2(emulator, "CreateVpc", &[("CidrBlock", VPC_CIDR)]).await,
        "vpcId",
    );
    let gateway = element(
        &ec2(emulator, "CreateInternetGateway", &[]).await,
        "internetGatewayId",
    );
    ec2(
        emulator,
        "AttachInternetGateway",
        &[
            ("InternetGatewayId", gateway.as_str()),
            ("VpcId", vpc.as_str()),
        ],
    )
    .await;
    let subnet = element(
        &ec2(
            emulator,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", SUBNET_CIDR),
                ("AvailabilityZone", &format!("{REGION}a")),
            ],
        )
        .await,
        "subnetId",
    );
    let table = element(
        &ec2(emulator, "CreateRouteTable", &[("VpcId", vpc.as_str())]).await,
        "routeTableId",
    );
    ec2(
        emulator,
        "AssociateRouteTable",
        &[
            ("RouteTableId", table.as_str()),
            ("SubnetId", subnet.as_str()),
        ],
    )
    .await;
    ec2(
        emulator,
        "CreateRoute",
        &[
            ("RouteTableId", table.as_str()),
            ("DestinationCidrBlock", DEFAULT_ROUTE),
            ("GatewayId", gateway.as_str()),
        ],
    )
    .await;
    let security_group = element(
        &ec2(
            emulator,
            "CreateSecurityGroup",
            &[
                ("GroupName", "served-seq-array-group"),
                (
                    "GroupDescription",
                    "the-group-this-suites-tasks-run-under",
                ),
                ("VpcId", vpc.as_str()),
            ],
        )
        .await,
        "groupId",
    );
    (subnet, security_group)
}

/// The IAM execution role the job definition names, trusted by the Amazon ECS task runtime and
/// carrying the policy AWS publishes for one; answers its ARN.
async fn execution_role(emulator: &Emulator, name: &str) -> String {
    let trust = concat!(
        r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":"#,
        r#"{"Service":"ecs-tasks.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#
    );
    let created = emulator
        .iam(&format!(
            "Action=CreateRole&Version=2010-05-08&RoleName={name}\
             &AssumeRolePolicyDocument={trust}"
        ))
        .await;
    assert_eq!(
        created.status, 200,
        "setup: the execution role must be created, got {} with {}",
        created.status, created.body
    );
    let arn = created.text("Arn");
    let attached = emulator
        .iam(&format!(
            "Action=AttachRolePolicy&Version=2010-05-08&RoleName={name}&PolicyArn={}",
            form_encode(EXECUTION_POLICY)
        ))
        .await;
    assert_eq!(
        attached.status, 200,
        "setup: the published execution policy must attach, got {} with {}",
        attached.status, attached.body
    );
    arn
}

/// The one program every job of this suite runs: it labels the index its container read and exits
/// non-zero for [`FAILING_INDEX`]. The index comes from the variable AWS Batch sets for an array
/// CHILD and is empty for a job that is not one, so the control job takes the success branch.
fn program() -> String {
    format!(
        "echo BEGIN=$AWS_BATCH_JOB_ARRAY_INDEX; \
         if [ \"$AWS_BATCH_JOB_ARRAY_INDEX\" = \"{FAILING_INDEX}\" ]; then \
         exit {FAILING_EXIT_CODE}; fi; echo END=$AWS_BATCH_JOB_ARRAY_INDEX"
    )
}

/// Look again until the Batch resource `path`/`member` reports `VALID`.
async fn until_valid(emulator: &Emulator, case: &str, path: &str, request: &Value, member: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let body = batch(emulator, case, path, request).await;
        if body[member][0]["status"].as_str() == Some(VALID) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {path} never reported {VALID}, last {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look again until EVERY one of `job_ids` reports a terminal status, and answer each one's
/// detail by its own id.
///
/// One `DescribeJobs` naming all of them, which is how a client waits on a submission: the
/// control job, the array parent and each `<parent>:<index>` child in a single call ("a list of
/// up to 100 job IDs", `DescribeJobsRequest$jobs`).
async fn until_all_terminal(
    emulator: &Emulator,
    case: &str,
    job_ids: &[String],
) -> BTreeMap<String, Value> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let body = batch(
            emulator,
            case,
            "/v1/describejobs",
            &json!({"jobs": job_ids}),
        )
        .await;
        let described: BTreeMap<String, Value> = body["jobs"]
            .as_array()
            .map(|jobs| {
                jobs.iter()
                    .filter_map(|detail| {
                        Some((detail["jobId"].as_str()?.to_string(), detail.clone()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let settled = job_ids.iter().all(|id| {
            described
                .get(id)
                .is_some_and(|detail| matches!(detail["status"].as_str(), Some(SUCCEEDED | FAILED)))
        });
        if settled {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected every job of the submission to settle, last {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every message the log GROUP holds, over all of its streams, through the operation that reads a
/// group rather than a stream.
async fn every_line(emulator: &Emulator, case: &str) -> Vec<String> {
    let body = logs(
        emulator,
        case,
        "FilterLogEvents",
        &json!({"logGroupName": LOG_GROUP}),
    )
    .await;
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

/// Look again until the group holds `wanted` lines, and answer them.
async fn until_lines(emulator: &Emulator, case: &str, wanted: usize) -> Vec<String> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let held = every_line(emulator, case).await;
        if held.len() >= wanted {
            return held;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {wanted} line(s) in {LOG_GROUP}, got {held:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The streams the group holds, by name, sorted.
async fn streams_of(emulator: &Emulator, case: &str) -> Vec<String> {
    let body = logs(
        emulator,
        case,
        "DescribeLogStreams",
        &json!({"logGroupName": LOG_GROUP}),
    )
    .await;
    let mut names: Vec<String> = body["logStreams"]
        .as_array()
        .map(|streams| {
            streams
                .iter()
                .filter_map(|stream| stream["logStreamName"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    names.sort_unstable();
    names
}

/// RULE: on the assembled, authenticating emulator a SEQUENTIAL array stops at its first failing
/// child — that child carries its container's own exit status and its own log stream, every index
/// after it ends FAILED having never been attempted, and the non-array control job on the same
/// definition succeeds.
#[test]
fn a_served_sequential_array_stops_at_its_first_failing_child() {
    std::thread::Builder::new()
        .name("served-sequential-array".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let emulator = Emulator::start();
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .worker_threads(2)
                .build()
                .expect("a multi-thread runtime");
            runtime.block_on(async {
                let case = "a SEQUENTIAL array whose first child fails";
                logs(
                    &emulator,
                    case,
                    "CreateLogGroup",
                    &json!({"logGroupName": LOG_GROUP}),
                )
                .await;
                let (subnet, security_group) = network_of(&emulator).await;
                let role = execution_role(&emulator, "ServedSeqArrayExec").await;

                batch(
                    &emulator,
                    case,
                    "/v1/createcomputeenvironment",
                    &json!({
                        "computeEnvironmentName": ENVIRONMENT,
                        "type": "MANAGED",
                        "state": "ENABLED",
                        "computeResources": {
                            "type": "FARGATE",
                            // Deliberately NOT the serialising constraint: the children ask for
                            // a quarter of a vCPU each.
                            "maxvCpus": 4,
                            "subnets": [&subnet],
                            "securityGroupIds": [&security_group],
                        },
                    }),
                )
                .await;
                until_valid(
                    &emulator,
                    case,
                    "/v1/describecomputeenvironments",
                    &json!({"computeEnvironments": [ENVIRONMENT]}),
                    "computeEnvironments",
                )
                .await;
                batch(
                    &emulator,
                    case,
                    "/v1/createjobqueue",
                    &json!({
                        "jobQueueName": QUEUE,
                        "state": "ENABLED",
                        "priority": 1,
                        "computeEnvironmentOrder": [
                            {"order": 1, "computeEnvironment": ENVIRONMENT},
                        ],
                    }),
                )
                .await;
                until_valid(
                    &emulator,
                    case,
                    "/v1/describejobqueues",
                    &json!({"jobQueues": [QUEUE]}),
                    "jobQueues",
                )
                .await;
                batch(
                    &emulator,
                    case,
                    "/v1/registerjobdefinition",
                    &json!({
                        "jobDefinitionName": DEFINITION,
                        "type": "container",
                        "platformCapabilities": ["FARGATE"],
                        "containerProperties": {
                            "image": IMAGE,
                            "command": ["sh", "-c", program()],
                            "executionRoleArn": &role,
                            "networkConfiguration": {"assignPublicIp": "ENABLED"},
                            "resourceRequirements": [
                                {"type": "VCPU", "value": "0.25"},
                                {"type": "MEMORY", "value": "512"},
                            ],
                            "logConfiguration": {
                                "logDriver": "awslogs",
                                "options": {
                                    "awslogs-group": LOG_GROUP,
                                    "awslogs-region": REGION,
                                    "awslogs-stream-prefix": STREAM_PREFIX,
                                },
                            },
                        },
                    }),
                )
                .await;

                // The control job and the array, submitted before either is waited on.
                let control = batch(
                    &emulator,
                    case,
                    "/v1/submitjob",
                    &json!({
                        "jobName": "served-seq-array-control",
                        "jobQueue": QUEUE,
                        "jobDefinition": DEFINITION,
                    }),
                )
                .await;
                let control_id = control["jobId"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: expected a jobId, got {control}"))
                    .to_string();
                let submitted = batch(
                    &emulator,
                    case,
                    "/v1/submitjob",
                    &json!({
                        "jobName": "served-seq-array",
                        "jobQueue": QUEUE,
                        "jobDefinition": DEFINITION,
                        "arrayProperties": {"size": ARRAY_SIZE},
                        "dependsOn": [{"type": SEQUENTIAL}],
                    }),
                )
                .await;
                let parent_id = submitted["jobId"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: expected a jobId, got {submitted}"))
                    .to_string();

                // Exactly the poll a client makes on this submission: ONE DescribeJobs naming
                // the control job, the array parent and every child, until all of them settle.
                let mut job_ids = vec![control_id.clone(), parent_id.clone()];
                job_ids.extend((0..ARRAY_SIZE).map(|index| format!("{parent_id}:{index}")));
                let described = until_all_terminal(&emulator, case, &job_ids).await;
                let detail_of = |id: &str| -> Value {
                    described
                        .get(id)
                        .cloned()
                        .unwrap_or_else(|| panic!("case {case:?}: {id} was not described"))
                };

                // The CONTROL job: no array index is set for it, so it takes the other branch of
                // the program and succeeds with its own stream.
                let control_case = format!("{case}: the control job");
                let control = detail_of(&control_id);
                assert_eq!(
                    control["status"].as_str(),
                    Some(SUCCEEDED),
                    "case {control_case}: expected {SUCCEEDED}, got {control}"
                );
                assert_eq!(
                    control["container"]["exitCode"].as_i64(),
                    Some(0),
                    "case {control_case}: expected the zero its container exited with, got \
                     {control}"
                );
                let control_stream = control["container"]["logStreamName"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {control_case}: expected its own log stream, got {control}")
                    })
                    .to_string();

                // The PARENT is what its children add up to.
                let parent = detail_of(&parent_id);
                assert_eq!(
                    parent["status"].as_str(),
                    Some(FAILED),
                    "case {case:?}: a child failed, so the parent settles {FAILED}, got {parent}"
                );

                // The children: index 0 ran and failed with its container's own status; the
                // indices after it were never attempted at all.
                let mut ran_streams: Vec<String> = Vec::new();
                for index in 0..ARRAY_SIZE {
                    let child_case = format!("{case}: child {index}");
                    let detail = detail_of(&format!("{parent_id}:{index}"));
                    assert_eq!(
                        detail["status"].as_str(),
                        Some(FAILED),
                        "case {child_case}: expected {FAILED}, got {detail}"
                    );
                    assert_eq!(
                        detail["arrayProperties"]["index"].as_i64(),
                        Some(index),
                        "case {child_case}: expected the child's own index, got {detail}"
                    );
                    if index == FAILING_INDEX {
                        assert_eq!(
                            detail["container"]["exitCode"].as_i64(),
                            Some(FAILING_EXIT_CODE),
                            "case {child_case}: expected the container's own exit status, got \
                             {detail}"
                        );
                        assert_eq!(
                            detail["attempts"].as_array().map(Vec::len),
                            Some(1),
                            "case {child_case}: a child that ran records its attempt, got {detail}"
                        );
                        let stream = detail["container"]["logStreamName"]
                            .as_str()
                            .unwrap_or_else(|| {
                                panic!(
                                    "case {child_case}: expected its own log stream, got {detail}"
                                )
                            })
                            .to_string();
                        ran_streams.push(stream);
                        continue;
                    }
                    assert_eq!(
                        detail["attempts"].as_array().map(Vec::len),
                        Some(0),
                        "case {child_case}: a child the failure before it stopped from running \
                         has no attempt, got {detail}"
                    );
                    assert!(
                        detail["container"]["logStreamName"].is_null(),
                        "case {child_case}: no container ran, so no stream is reported, got \
                         {detail}"
                    );
                    assert!(
                        detail["container"]["exitCode"].is_null(),
                        "case {child_case}: no container ran, so no exit code is reported, got \
                         {detail}"
                    );
                }

                // The group holds exactly the streams of the containers that RAN — the control
                // job's and the failing child's — and the lines those containers printed.
                let mut wanted_streams = ran_streams.clone();
                wanted_streams.push(control_stream);
                wanted_streams.sort_unstable();
                let held_lines = until_lines(&emulator, case, 3).await;
                assert_eq!(
                    streams_of(&emulator, case).await,
                    wanted_streams,
                    "case {case:?}: expected {LOG_GROUP} to hold exactly the streams of the \
                     containers that ran"
                );
                let mut expected_lines = vec![
                    format!("BEGIN={FAILING_INDEX}"),
                    "BEGIN=".to_string(),
                    "END=".to_string(),
                ];
                expected_lines.sort();
                let mut sorted_lines = held_lines.clone();
                sorted_lines.sort();
                assert_eq!(
                    sorted_lines, expected_lines,
                    "case {case:?}: expected exactly the lines the two containers that ran \
                     printed, got {held_lines:?}"
                );
            });
        })
        .expect("spawn the served sequential-array thread")
        .join()
        .expect("a served SEQUENTIAL array stops at its first failing child");
}
