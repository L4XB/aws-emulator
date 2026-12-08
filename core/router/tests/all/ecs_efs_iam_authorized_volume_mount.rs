// SPDX-License-Identifier: CC0-1.0

//! An Amazon EFS volume mounted with IAM AUTHORIZATION turned on: what the TASK ROLE lets the
//! container do at it.
//!
//! RULE under test: `EFSAuthorizationConfig$iam` "determines whether to use the Amazon ECS task
//! role defined in a task definition when mounting the Amazon EFS file system", so a volume
//! that turns it on is mounted AS the role the task runs under, and an NFS client mounting an
//! Amazon EFS file system is authorized the way any other client of one is — mounting it is
//! `elasticfilesystem:ClientMount` and writing through the mount is
//! `elasticfilesystem:ClientWrite`, both on the FILE SYSTEM and in the condition context the
//! mount publishes (the ARN of the access point the request goes through). So: a task whose
//! role the account's IAM shows holds neither grant NEVER RUNS — Amazon ECS mounts a task's
//! volumes before it starts any container of it, so the task is stopped with the stop code of
//! a task that failed to start and the agent's `ResourceInitializationError` account of the
//! volume it could not set up, with no container exit status, no output and nothing left on the
//! file system; a role holding the mount grant but not the write grant has the volume mounted
//! READ-ONLY, so the kernel refuses its write with EROFS (`Read-only file system`) while its
//! read still answers the file system's bytes; a grant conditioned on the access point the
//! mount goes through covers it while one conditioned on ANOTHER access point of the same file
//! system does not; and a volume that leaves `iam` at its default ("if this parameter is
//! omitted, the default value of `DISABLED` is used") is mounted without asking the role at
//! all.
//!
//! Member and doc source: `smithy_query(query="doc", shape="EFSAuthorizationConfig",
//! member="iam")`, `smithy_query(query="shape", shape="EFSAuthorizationConfig")` for
//! `accessPointId` ("the Amazon EFS access point ID to use"), and `smithy_query(query="shape",
//! shape="MountPoint")` for `readOnly` ("if this value is `true`, the container has read-only
//! access to the volume").
//!
//! Why this suite lives beside the router: the decision spans four services — the GRANTS are
//! IAM's records, the FILES are Amazon EFS's, the mount is Amazon ECS's and what the container
//! saw is read back out of CloudWatch Logs — so nothing here is read out of a producer's own
//! buffer. Whether each row's write really reached the FILE SYSTEM is confirmed by a last task,
//! mounting the same volume under a role that holds both grants, listing what the file system
//! then holds.
//!
//! Nothing here sleeps for a span: every wait polls its CONDITION until a generous deadline.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for.
const REGION: &str = "us-west-2";

/// The cluster the tasks run in, the one container of every revision, and where the file system
/// is mounted inside it.
const CLUSTER: &str = "efsiamauth";
const CONTAINER: &str = "app";
const MOUNT_PATH: &str = "/mnt/shared";

/// The image the containers start from. Nothing is fetched from it: what runs is the `command`
/// each launch's own container override states.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// The log group the containers deliver their output to, and the `awslogs-stream-prefix` their
/// log configuration names.
const LOG_GROUP: &str = "/emulator/ecs/efs-iam-auth";
const STREAM_PREFIX: &str = "efs";

/// The bytes the seeding task stores in the file system, which every row then reads.
const MARKER: &str = "iam-authorized-marker-0123456789";

/// The text the kernel's EROFS is reported with. Spelled out here rather than imported from the
/// implementation, so a wrong wording there cannot make this suite pass.
const READ_ONLY_FILE_SYSTEM: &str = "Read-only file system";

/// How long a poll keeps looking before it calls a state the emulator owes unreached, and how
/// long it leaves between looks. Generous on purpose: the wait ends on the CONDITION, and the
/// deadline is only there so a state that is never reached fails this suite instead of hanging
/// it.
const DEADLINE: Duration = Duration::from_secs(180);
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(150);

/// A SigV4 `Authorization` header whose credential scope names `signing_name`, which is what
/// routes the request; the signature is never checked.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}\
         /aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// One awsJson1_1 call to the service `signing_name` serves, answered with the HTTP status and
/// the parsed body.
async fn rpc(
    router: &MultiServiceRouter,
    signing_name: &str,
    target_prefix: &str,
    operation: &str,
    body: Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(
            serde_json::to_vec(&body).expect("the test body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    (status, parsed)
}

/// One Amazon ECS call that has to succeed.
async fn ecs_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    let (status, answer) = rpc(
        router,
        "ecs",
        "AmazonEC2ContainerServiceV20141113",
        operation,
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ecs {operation} must answer 200, got {status} with {answer}"
    );
    answer
}

/// One CloudWatch Logs call, answered with the HTTP status and the parsed body.
async fn logs(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    rpc(router, "logs", "Logs_20140328", operation, body).await
}

/// One Amazon EFS call — restJson1, so a METHOD and a PATH rather than a target header.
async fn efs(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://elasticfilesystem.{REGION}.amazonaws.com{path}"
        ))
        .header("host", format!("elasticfilesystem.{REGION}.amazonaws.com"))
        .header("authorization", authorization("elasticfilesystem"));
    let bytes = match &body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            Bytes::from(serde_json::to_vec(value).expect("the test body serializes"))
        }
        None => Bytes::new(),
    };
    let request = builder.body(bytes).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    (status, parsed)
}

/// One ec2Query action that has to succeed, answered with the first `element` of its XML body.
async fn ec2_element(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    parameters: &[(&str, &str)],
    element: &str,
) -> String {
    let mut body = format!("Action={action}&Version=2016-11-15");
    for (name, value) in parameters {
        body.push('&');
        body.push_str(&crate::query_wire::form_encode(name));
        body.push('=');
        body.push_str(&crate::query_wire::form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ec2.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("ec2"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: ec2 {action} must answer 200, got {status} with {text}"
    );
    crate::query_wire::opt_element(&text, element)
        .unwrap_or_else(|| panic!("case {case:?}: no <{element}> in {text}"))
}

/// One awsQuery call to IAM that has to succeed, answered with its XML body.
async fn iam(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    parameters: &[(&str, &str)],
) -> String {
    let mut body = format!("Action={action}&Version=2010-05-08");
    for (name, value) in parameters {
        body.push('&');
        body.push_str(&crate::query_wire::form_encode(name));
        body.push('=');
        body.push_str(&crate::query_wire::form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "iam.amazonaws.com")
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("iam"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: iam {action} must answer 200, got {status} with {text}"
    );
    text
}

/// One role of this account, trusted by the principal Amazon ECS assumes a task's roles as and
/// carrying `document` as its one inline policy. Answers its ARN.
async fn role(router: &MultiServiceRouter, case: &str, name: &str, document: &Value) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "ecs-tasks.amazonaws.com" },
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
    let written = document.to_string();
    iam(
        router,
        case,
        "PutRolePolicy",
        &[
            ("RoleName", name),
            ("PolicyName", "what-the-task-may-do"),
            ("PolicyDocument", &written),
        ],
    )
    .await;
    crate::query_wire::opt_element(&created, "Arn")
        .unwrap_or_else(|| panic!("case {case:?}: no <Arn> in {created}"))
}

/// The stream the `awslogs` driver delivers one container of one task to:
/// `<prefix>/<container name>/<task id>`, the naming that driver's own documentation states.
fn stream_of(task_arn: &str) -> String {
    let task_id = task_arn.rsplit('/').next().unwrap_or_default();
    format!("{STREAM_PREFIX}/{CONTAINER}/{task_id}")
}

/// The value a line `NAME=<value>` carries, and `None` when no line names it.
fn reported(lines: &[String], name: &str) -> Option<String> {
    lines
        .iter()
        .find_map(|line| line.strip_prefix(&format!("{name}=")))
        .map(str::to_string)
}

/// The statement granting both calls an NFS client makes on `file_system_arn`, with the
/// `Condition` element `condition` states (`Value::Null` for a grant that carries none).
fn efs_grant(file_system_arn: &str, condition: Value) -> Value {
    let mut statement = json!({
        "Effect": "Allow",
        "Action": ["elasticfilesystem:ClientMount", "elasticfilesystem:ClientWrite"],
        "Resource": file_system_arn,
    });
    if !condition.is_null() {
        statement["Condition"] = condition;
    }
    json!({ "Version": "2012-10-17", "Statement": [statement] })
}

/// The grants every task role below also needs: the calls the `awslogs` driver makes for the
/// container, which are not what this suite is about.
fn logging_grant() -> Value {
    json!({
        "Effect": "Allow",
        "Action": ["logs:CreateLogStream", "logs:PutLogEvents"],
        "Resource": "*",
    })
}

/// Everything one run of this suite's chain needs, created through the real operation of the
/// service that owns it on ONE shared engine.
struct Fixture {
    router: MultiServiceRouter,
    subnet: String,
    security_group: String,
    file_system: String,
    file_system_arn: String,
    access_point: String,
    access_point_arn: String,
    other_access_point_arn: String,
    execution_role: String,
}

impl Fixture {
    /// The services the chain spans, the network the task and the mount target are placed in,
    /// the file system with a mount target in that subnet and TWO access points on it, the
    /// cluster, and the log group the containers deliver to.
    async fn build(case: &str, name: &str) -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_efs_magnolioapiservice_v20150201::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );

        let vpc = ec2_element(
            &router,
            case,
            "CreateVpc",
            &[("CidrBlock", "10.0.0.0/16")],
            "vpcId",
        )
        .await;
        let subnet = ec2_element(
            &router,
            case,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", "10.0.0.0/24"),
                ("AvailabilityZone", &format!("{REGION}a")),
            ],
            "subnetId",
        )
        .await;
        let security_group = ec2_element(
            &router,
            case,
            "CreateSecurityGroup",
            &[
                ("VpcId", vpc.as_str()),
                ("GroupName", &format!("{name}-tasks")),
                ("GroupDescription", "the tasks and the mount target"),
            ],
            "groupId",
        )
        .await;
        // A Fargate task with a public address fetches its image over the VPC's own route off
        // it, which Amazon ECS reads before it starts the task.
        crate::ec2_network::register_internet_route(&engine, &vpc);

        let (created_status, created) = efs(
            &router,
            "POST",
            "/2015-02-01/file-systems",
            Some(json!({ "CreationToken": name, "Encrypted": true })),
        )
        .await;
        assert_eq!(
            created_status, 201,
            "case {case:?}: CreateFileSystem must answer 201, got {created_status} with {created}"
        );
        let file_system = created["FileSystemId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no FileSystemId in {created}"))
            .to_string();
        let file_system_arn = created["FileSystemArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no FileSystemArn in {created}"))
            .to_string();
        poll(case, "the file system reaching available", || async {
            let (_, read) = efs(
                &router,
                "GET",
                &format!("/2015-02-01/file-systems?FileSystemId={file_system}"),
                None,
            )
            .await;
            (
                read["FileSystems"][0]["LifeCycleState"].as_str() == Some("available"),
                read,
            )
        })
        .await;

        let (mount_status, mount_target) = efs(
            &router,
            "POST",
            "/2015-02-01/mount-targets",
            Some(json!({
                "FileSystemId": file_system,
                "SubnetId": subnet,
                "SecurityGroups": [security_group],
            })),
        )
        .await;
        assert_eq!(
            mount_status, 200,
            "case {case:?}: CreateMountTarget must answer 200, got {mount_status} with \
             {mount_target}"
        );
        poll(case, "the mount target reaching available", || async {
            let (_, read) = efs(
                &router,
                "GET",
                &format!("/2015-02-01/mount-targets?FileSystemId={file_system}"),
                None,
            )
            .await;
            (
                read["MountTargets"][0]["LifeCycleState"].as_str() == Some("available"),
                read,
            )
        })
        .await;

        // TWO access points on the one file system: the one every mount below goes through, and
        // another one, which is what a grant scoped to the WRONG access point names.
        let mut points = Vec::new();
        for (token, path) in [("mounted", "/data"), ("other", "/elsewhere")] {
            let (status, point) = efs(
                &router,
                "POST",
                "/2015-02-01/access-points",
                Some(json!({
                    "FileSystemId": file_system,
                    "ClientToken": format!("{name}-{token}"),
                    "PosixUser": { "Uid": 1000, "Gid": 1000 },
                    "RootDirectory": {
                        "Path": path,
                        "CreationInfo": {
                            "OwnerUid": 1000,
                            "OwnerGid": 1000,
                            "Permissions": "0755",
                        },
                    },
                })),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: CreateAccessPoint must answer 200, got {status} with {point}"
            );
            let id = point["AccessPointId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no AccessPointId in {point}"))
                .to_string();
            let arn = point["AccessPointArn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no AccessPointArn in {point}"))
                .to_string();
            poll(case, "the access point reaching available", || async {
                let (_, read) = efs(
                    &router,
                    "GET",
                    &format!("/2015-02-01/access-points?AccessPointId={id}"),
                    None,
                )
                .await;
                (
                    read["AccessPoints"][0]["LifeCycleState"].as_str() == Some("available"),
                    read,
                )
            })
            .await;
            points.push((id, arn));
        }

        // The execution role Amazon ECS pulls the image and opens the log stream as, which is
        // not the role a mount is made as.
        let execution_role = role(
            &router,
            case,
            &format!("{name}exec"),
            &json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Action": ["ecr:BatchGetImage", "logs:CreateLogStream", "logs:PutLogEvents"],
                    "Resource": "*",
                }],
            }),
        )
        .await;

        ecs_ok(
            &router,
            case,
            "CreateCluster",
            json!({ "clusterName": CLUSTER }),
        )
        .await;
        let (log_status, log_group) = logs(
            &router,
            "CreateLogGroup",
            json!({ "logGroupName": LOG_GROUP }),
        )
        .await;
        assert_eq!(
            log_status, 200,
            "case {case:?}: CreateLogGroup must answer 200, got {log_status} with {log_group}"
        );

        let (access_point, access_point_arn) = points[0].clone();
        let other_access_point_arn = points[1].1.clone();
        Self {
            router,
            subnet,
            security_group,
            file_system,
            file_system_arn,
            access_point,
            access_point_arn,
            other_access_point_arn,
            execution_role,
        }
    }

    /// Register one revision whose single container mounts the volume at [`MOUNT_PATH`] under
    /// `task_role_arn`, with `iam` set as `iam_authorization` says and the mount point's
    /// `readOnly` as `read_only` says. It declares NO command: the program arrives with the
    /// launch.
    async fn revision(
        &self,
        case: &str,
        family: &str,
        task_role_arn: &str,
        iam_authorization: Option<&str>,
        read_only: bool,
    ) {
        let mut authorization = json!({ "accessPointId": self.access_point });
        if let Some(iam) = iam_authorization {
            authorization["iam"] = json!(iam);
        }
        ecs_ok(
            &self.router,
            case,
            "RegisterTaskDefinition",
            json!({
                "family": family,
                "networkMode": "awsvpc",
                "cpu": "256",
                "memory": "512",
                "executionRoleArn": self.execution_role,
                "taskRoleArn": task_role_arn,
                "requiresCompatibilities": ["FARGATE"],
                "volumes": [{
                    "name": "shared",
                    "efsVolumeConfiguration": {
                        "fileSystemId": self.file_system,
                        "transitEncryption": "ENABLED",
                        "authorizationConfig": authorization,
                    },
                }],
                "containerDefinitions": [{
                    "name": CONTAINER,
                    "image": IMAGE,
                    "essential": true,
                    "mountPoints": [{
                        "sourceVolume": "shared",
                        "containerPath": MOUNT_PATH,
                        "readOnly": read_only,
                    }],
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
        )
        .await;
    }

    /// Place one task of `family` whose container runs `program` and wait for it to STOP,
    /// answering the stored task record and the task's ARN.
    async fn place(&self, case: &str, family: &str, program: &str) -> (Value, String) {
        let launched = ecs_ok(
            &self.router,
            case,
            "RunTask",
            json!({
                "cluster": CLUSTER,
                "taskDefinition": family,
                "launchType": "FARGATE",
                "count": 1,
                "networkConfiguration": {
                    "awsvpcConfiguration": {
                        "subnets": [self.subnet],
                        "securityGroups": [self.security_group],
                        "assignPublicIp": "ENABLED",
                    }
                },
                "overrides": {
                    "containerOverrides": [{
                        "name": CONTAINER,
                        "command": ["sh", "-c", program],
                        "environment": [{ "name": "MARKER", "value": MARKER }],
                    }],
                },
            }),
        )
        .await;
        let task_arn = launched["tasks"][0]["taskArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected RunTask to place a task, {launched}"))
            .to_string();
        let task = poll(case, "the task reaching STOPPED", || async {
            let read = ecs_ok(
                &self.router,
                case,
                "DescribeTasks",
                json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
            )
            .await;
            let task = read["tasks"][0].clone();
            (task["lastStatus"].as_str() == Some("STOPPED"), task)
        })
        .await;
        (task, task_arn)
    }

    /// Place one task of `family` whose container runs `program`, wait for it to STOP, and
    /// answer the lines its `awslogs` driver delivered.
    async fn run(&self, case: &str, family: &str, program: &str) -> Vec<String> {
        let (task, task_arn) = self.place(case, family, program).await;
        // The container RAN: a task whose essential container's program ended, reporting the
        // status that program exited with — never a task that failed to start.
        assert_eq!(
            (
                task["stopCode"].as_str(),
                task["containers"][0]["lastStatus"].as_str(),
                task["containers"][0]["exitCode"].as_i64(),
            ),
            (Some("EssentialContainerExited"), Some("STOPPED"), Some(0)),
            "case {case:?}: expected the container to run and exit 0, got {task}"
        );
        let (events_status, events) = logs(
            &self.router,
            "GetLogEvents",
            json!({
                "logGroupName": LOG_GROUP,
                "logStreamName": stream_of(&task_arn),
                "startFromHead": true,
            }),
        )
        .await;
        assert_eq!(
            events_status, 200,
            "case {case:?}: GetLogEvents must answer 200, got {events_status} with {events}"
        );
        let lines: Vec<String> = events["events"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|event| event["message"].as_str().map(str::to_string))
            .collect();
        assert!(
            lines.iter().any(|line| line == "DONE"),
            "case {case:?}: expected the program to run to its end, got {lines:?}"
        );
        lines
    }

    /// Place one task of `family` whose container would run `program`, wait for it to STOP, and
    /// assert it is a task that NEVER RAN: Amazon ECS mounts a task's volumes before it starts
    /// any container of it, so a mount it may not make stops the task with the stop code of a
    /// task that failed to start and no container of it reports an exit status. Answers the
    /// `stoppedReason` the task came to rest with.
    async fn refused(&self, case: &str, family: &str, program: &str) -> String {
        let (task, task_arn) = self.place(case, family, program).await;
        assert_eq!(
            task["stopCode"].as_str(),
            Some("TaskFailedToStart"),
            "case {case:?}: expected the stop of a task that never started, got {task}"
        );
        assert!(
            task["containers"][0]["exitCode"].is_null(),
            "case {case:?}: a container that never ran reports no exit status, got {task}"
        );
        assert!(
            task["startedAt"].is_null(),
            "case {case:?}: a task that never started reports no startedAt, got {task}"
        );
        // And nothing of the container's own is in its stream: no program ran to write one.
        let (_, events) = logs(
            &self.router,
            "GetLogEvents",
            json!({
                "logGroupName": LOG_GROUP,
                "logStreamName": stream_of(&task_arn),
                "startFromHead": true,
            }),
        )
        .await;
        let lines: Vec<String> = events["events"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|event| event["message"].as_str().map(str::to_string))
            .collect();
        assert!(
            lines.is_empty(),
            "case {case:?}: a container that never ran delivered no output, got {lines:?}"
        );
        task["stoppedReason"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a stoppedReason, got {task}"))
            .to_string()
    }
}

/// Look again until `condition` holds or [`DEADLINE`] passes, answering the reading it held on.
/// The wait ends on the CONDITION; the deadline is only there so a state that is never reached
/// fails this suite instead of hanging it.
async fn poll<F, Fut>(case: &str, what: &str, mut look: F) -> Value
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = (bool, Value)>,
{
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (held, read) = look().await;
        if held {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {what} never happened, last read {read}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// The program every row of the tables below runs: it reports what it SAW at the mount point,
/// then whether its own write there was served or refused — and writes to a file of its own, so
/// one row's write cannot change what the next row reads.
fn program(own_file: &str) -> String {
    format!(
        "echo \"SAW=$(cat {MOUNT_PATH}/payload 2>/dev/null)\"; \
         if echo \"$MARKER\" >> {MOUNT_PATH}/{own_file} 2>/tmp/err; \
         then echo WROTE; else echo \"DENIED=$(cat /tmp/err)\"; fi; echo DONE"
    )
}

/// The program that SEEDS the file system: the bytes every row then reads back.
fn seed_program() -> String {
    format!("set -e; echo \"$MARKER\" > {MOUNT_PATH}/payload; sync; echo DONE")
}

/// The program the LAST task of each table runs: what the file system itself then holds, read
/// under a role that holds both grants — so each row's write is confirmed where the bytes would
/// have landed rather than out of the writer's own report.
fn listing_program() -> String {
    format!("echo \"HELD=$(ls {MOUNT_PATH} | tr \"\\n\" \"|\")\"; echo DONE")
}

/// RULE: a volume that turns IAM authorization on is mounted as the TASK ROLE, so whether the
/// container may WRITE through the mount is what that role's `elasticfilesystem:ClientWrite`
/// grant says — a role short of it has the volume read-only and the kernel refuses its write
/// with EROFS, while its read still answers the file system's bytes.
///
/// The rows differ along what the rule generalises over: the grant in force on the role (both
/// calls, only the mount call, both with the write call explicitly denied) and whether the
/// volume asks the role at all (a volume that leaves `iam` at its default, under a role holding
/// no Amazon EFS grant whatsoever).
#[tokio::test]
async fn the_task_roles_write_grant_decides_what_an_iam_authorized_mount_may_write() {
    let case = "the write grant of an IAM-authorized mount";
    let fixture = Fixture::build(case, "efsiamwrite").await;

    // (case, the family, the role's document, whether `iam` is on for the volume, whether the
    //  write must be served)
    let rows: [(&str, &str, Value, Option<&str>, bool); 4] = [
        (
            "a role holding both calls an NFS client makes",
            "iamwriteboth",
            efs_grant(&fixture.file_system_arn, Value::Null),
            Some("ENABLED"),
            true,
        ),
        (
            "a role holding only the mount call",
            "iamwritemountonly",
            json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Action": "elasticfilesystem:ClientMount",
                    "Resource": fixture.file_system_arn,
                }, logging_grant()],
            }),
            Some("ENABLED"),
            false,
        ),
        (
            "a role whose write call is explicitly denied",
            "iamwritedenied",
            json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Action": [
                        "elasticfilesystem:ClientMount",
                        "elasticfilesystem:ClientWrite",
                    ],
                    "Resource": fixture.file_system_arn,
                }, {
                    "Effect": "Deny",
                    "Action": "elasticfilesystem:ClientWrite",
                    "Resource": fixture.file_system_arn,
                }],
            }),
            Some("ENABLED"),
            false,
        ),
        (
            // "If this parameter is omitted, the default value of DISABLED is used": such a
            // mount is not made as the task role, so a role holding no Amazon EFS grant at all
            // still has the volume read-write.
            "a volume that leaves iam at its default",
            "iamwritedefault",
            json!({ "Version": "2012-10-17", "Statement": [logging_grant()] }),
            None,
            true,
        ),
    ];

    // The bytes every row reads back, stored by a task that holds both grants.
    fixture
        .revision(
            case,
            "iamwriteseed",
            &role(
                &fixture.router,
                case,
                "efsiamwriteseed",
                &efs_grant(&fixture.file_system_arn, Value::Null),
            )
            .await,
            Some("ENABLED"),
            false,
        )
        .await;
    fixture
        .run("seeding the file system", "iamwriteseed", &seed_program())
        .await;

    let mut written = Vec::new();
    for (row, family, document, iam_authorization, writable) in rows {
        let task_role = role(
            &fixture.router,
            row,
            &format!("{family}role"),
            &document,
        )
        .await;
        fixture
            .revision(row, family, &task_role, iam_authorization, false)
            .await;
        let own_file = format!("{family}-wrote");
        let lines = fixture.run(row, family, &program(&own_file)).await;

        // Every row MOUNTS the volume, so its read answers the file system's bytes.
        assert_eq!(
            reported(&lines, "SAW").as_deref(),
            Some(MARKER),
            "case {row:?}: expected the mount to show the file system's bytes, got {lines:?}"
        );
        if writable {
            assert!(
                lines.iter().any(|line| line == "WROTE"),
                "case {row:?}: expected the write through the mount to be served, got {lines:?}"
            );
            written.push(own_file);
        } else {
            assert!(
                lines
                    .iter()
                    .any(|line| line.contains(READ_ONLY_FILE_SYSTEM)),
                "case {row:?}: expected the refused write to be reported with \
                 {READ_ONLY_FILE_SYSTEM:?}, got {lines:?}"
            );
            assert!(
                !lines.iter().any(|line| line == "WROTE"),
                "case {row:?}: a refused write must not be reported as done, got {lines:?}"
            );
        }
    }

    // What the FILE SYSTEM holds: exactly the files the rows that were allowed to write created,
    // read by a task mounting the same volume under a role holding both grants.
    let listed = fixture
        .run(
            "what the file system holds",
            "iamwriteseed",
            &listing_program(),
        )
        .await;
    let held = reported(&listed, "HELD").unwrap_or_default();
    for file in &written {
        assert!(
            held.split('|').any(|entry| entry == file),
            "case \"what the file system holds\": expected {file:?} to have been stored, got \
             {held:?}"
        );
    }
    for refused in ["iamwritemountonly-wrote", "iamwritedenied-wrote"] {
        assert!(
            !held.split('|').any(|entry| entry == refused),
            "case \"what the file system holds\": a refused write must leave nothing behind, \
             got {held:?}"
        );
    }
}

/// RULE: mounting the file system is `elasticfilesystem:ClientMount`, and Amazon ECS mounts a
/// task's volumes before it starts any container of it — so a task whose role the account's IAM
/// shows does not hold that grant FOR THIS MOUNT never runs: no container of it starts, it is
/// stopped with the stop code of a task that failed to start and the agent's
/// `ResourceInitializationError` account of the volume it could not set up, it reports no exit
/// status and no output, and it leaves nothing on the file system.
///
/// The rows differ along what the rule generalises over: how the grant misses this mount — a
/// role stating no Amazon EFS action at all, a grant scoped to another file system, and a grant
/// conditioned on another access point of the SAME file system, beside the grant conditioned on
/// the access point the mount really goes through, which covers it and runs.
#[tokio::test]
async fn the_task_roles_mount_grant_decides_whether_an_iam_authorized_volume_is_mounted() {
    let case = "the mount grant of an IAM-authorized mount";
    let fixture = Fixture::build(case, "efsiammount").await;
    let other_file_system_arn = fixture
        .file_system_arn
        .replace(&fixture.file_system, "fs-00000000000000000");

    // (case, the family, the role's document, whether the volume must be mounted)
    let rows: [(&str, &str, Value, bool); 4] = [
        (
            "a grant conditioned on the access point the mount goes through",
            "iammountscoped",
            efs_grant(
                &fixture.file_system_arn,
                json!({
                    "StringEquals": {
                        "elasticfilesystem:AccessPointArn": fixture.access_point_arn,
                    },
                }),
            ),
            true,
        ),
        (
            "a grant conditioned on another access point of the same file system",
            "iammountotherpoint",
            efs_grant(
                &fixture.file_system_arn,
                json!({
                    "StringEquals": {
                        "elasticfilesystem:AccessPointArn": fixture.other_access_point_arn,
                    },
                }),
            ),
            false,
        ),
        (
            "a grant scoped to another file system",
            "iammountotherfs",
            efs_grant(&other_file_system_arn, Value::Null),
            false,
        ),
        (
            "a role stating no Amazon EFS action at all",
            "iammountnogrant",
            json!({ "Version": "2012-10-17", "Statement": [logging_grant()] }),
            false,
        ),
    ];

    // The bytes a mounted volume shows, stored by a task that holds both grants.
    fixture
        .revision(
            case,
            "iammountseed",
            &role(
                &fixture.router,
                case,
                "efsiammountseed",
                &efs_grant(&fixture.file_system_arn, Value::Null),
            )
            .await,
            Some("ENABLED"),
            false,
        )
        .await;
    fixture
        .run("seeding the file system", "iammountseed", &seed_program())
        .await;

    for (row, family, document, mounted) in rows {
        let task_role = role(
            &fixture.router,
            row,
            &format!("{family}role"),
            &document,
        )
        .await;
        fixture
            .revision(row, family, &task_role, Some("ENABLED"), false)
            .await;
        let own_program = program(&format!("{family}-wrote"));
        if mounted {
            let lines = fixture.run(row, family, &own_program).await;
            assert_eq!(
                reported(&lines, "SAW").as_deref(),
                Some(MARKER),
                "case {row:?}: expected the mount to show the file system's bytes, got {lines:?}"
            );
        } else {
            // A mount Amazon ECS may not make is a task that never runs, stopped with the
            // agent's account of the volume it could not set up.
            let reason = fixture.refused(row, family, &own_program).await;
            for clause in [
                "ResourceInitializationError",
                "failed to invoke EFS utils commands to set up EFS volumes",
                "access denied by server",
            ] {
                assert!(
                    reason.contains(clause),
                    "case {row:?}: expected the stop to be worded with {clause:?}, got \
                     {reason:?}"
                );
            }
            assert!(
                reason.contains(&fixture.file_system),
                "case {row:?}: expected the stop to name the file system that was not mounted, \
                 got {reason:?}"
            );
        }
    }

    // What the FILE SYSTEM holds: only the seeded file and whatever the one mounted row wrote —
    // a row that mounted nothing wrote nowhere near it.
    let listed = fixture
        .run(
            "what the file system holds",
            "iammountseed",
            &listing_program(),
        )
        .await;
    let held = reported(&listed, "HELD").unwrap_or_default();
    let entries: Vec<&str> = held.split('|').filter(|entry| !entry.is_empty()).collect();
    assert!(
        entries.contains(&"payload") && entries.contains(&"iammountscoped-wrote"),
        "case \"what the file system holds\": expected the seeded file and the mounted row's \
         write, got {held:?}"
    );
    for unmounted in [
        "iammountotherpoint-wrote",
        "iammountotherfs-wrote",
        "iammountnogrant-wrote",
    ] {
        assert!(
            !entries.contains(&unmounted),
            "case \"what the file system holds\": a volume that was never mounted must hold \
             nothing the container wrote, got {held:?}"
        );
    }
}
