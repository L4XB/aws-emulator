// SPDX-License-Identifier: CC0-1.0

//! A Fargate task whose launch CONFIGURES A MANAGED AMAZON EBS VOLUME AT LAUNCH and whose
//! essential container probes that volume and then WAITS: it settles `RUNNING`, with the volume
//! attached to it and nothing about a stop of it reported, and only a program that really ended
//! earns a stop record.
//!
//! RULE under test, over the whole class rather than one launch:
//!
//! > `Task$lastStatus` is "the last known status for the task", `Task$stoppedReason` "the reason
//! > that the task was stopped" and `Task$stopCode` the classification of that stop, so each of
//! > the latter two describes a task that HAS stopped and a task that has not carries neither.
//! > The `EssentialContainerExited` member of `TaskStopCode` states that "the task stopped
//! > because an essential container exited", and `Container$exitCode` is "the exit code returned
//! > from the container", so that stop is recorded only for a container whose program really
//! > ended, with the status that program ended with. None of that is decided by the STORAGE the
//! > task was given: a volume a launch configures at launch is "the configuration for the Amazon
//! > EBS volume that Amazon ECS creates and manages on your behalf ... with one volume created
//! > for each task" (`TaskManagedEBSVolumeConfiguration`), created and attached before the task's
//! > containers run, so a task carrying one reaches `RUNNING` with its
//! > `AmazonElasticBlockStorage` attachment in place and stays there for as long as its essential
//! > container's program runs.
//!
//! Sources: `smithy_query(query="shape",shape="Task,Container,TaskStopCode")` for those members
//! and that stop code, `smithy_query(query="shape",shape="TaskManagedEBSVolumeConfiguration")`
//! for the configuration a launch carries ("the available filesystem types are `ext3`, `ext4`,
//! and `xfs`. If no value is specified, the `xfs` filesystem type is used by default", and the
//! `1`-`16,384` GiB a `gp3` volume may be), and
//! `smithy_query(query="doc",shape="Attachment",member="type")` for the attachment type a volume
//! of a task is reported under.
//!
//! Why it matters: a client that gives a task a volume reads the task to find out whether it got
//! one. A task reported stopped because its essential container exited, while that container's
//! program is still running, is indistinguishable from one whose program really failed — so the
//! volume, the filesystem inside it and everything that follows from the task being up are
//! unreachable.
//!
//! The rows differ along what the rule generalises over: the FORM the wait after the probe is
//! written in (a wait that names its seconds, a loop that goes round one, a wait with no end of
//! its own), the `filesystemType` the configuration names (`ext4`, `ext3`, and none at all,
//! which is the documented default), the SIZE of the volume, WHERE it is mounted, whether the
//! mount is `readOnly` — and the BOUNDARY: a probe that really ends, successfully and with a
//! failing status, which is the only thing that earns a stop record.
//!
//! Amazon ECS, IAM and CloudWatch Logs are mounted on ONE shared engine, the way the production
//! router mounts them: the roles the launch names are created through IAM's own API, the group
//! through CloudWatch Logs' own `CreateLogGroup`, and what the container wrote is read back
//! through that service's own `GetLogEvents` — which is what says the program really ran the
//! probe while the task reads `RUNNING`. Every clock-owed move is POLLED for until it holds; no
//! assertion is about how long anything took.
//!
//! What the mount table, the device list and `df` report ABOUT such a volume is
//! [`super::container_procfs`]'s concern, which places its own launches for it; what this suite
//! is about is the task's own `lastStatus`, the attachment reported for the volume, and the stop
//! boundary — so the probe is read here only far enough to say the program ran it and is still
//! going.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    assert_absent, awsvpc_network_configuration, create_cluster, iam, list, logs, ok, poll_until,
    present_count, seed_awsvpc_subnets, string, ACCOUNT, SIGNED_REGION,
};

/// The cluster every task below is placed in.
const CLUSTER: &str = "ebswaits";

/// The one container of every revision below.
const CONTAINER: &str = "app";

/// The image the containers start from: a release of the one public gallery this emulator serves,
/// which any principal may pull.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The task execution role every revision below names — "the task execution role that grants the
/// Amazon ECS container agent permission to make Amazon Web Services API calls on your behalf"
/// (`TaskDefinition$executionRoleArn`) — created through IAM's own API.
const EXECUTION_ROLE: &str = "ecsEbsWaitExecutionRole";

/// The managed policy AWS publishes for a task execution role, which is how a console client and
/// AWS's own templates grant the calls the `awslogs` driver makes.
const TASK_EXECUTION_POLICY: &str =
    "arn:aws:iam::aws:policy/service-role/AmazonECSTaskExecutionRolePolicy";

/// The infrastructure role every volume configuration below names —
/// `TaskManagedEBSVolumeConfiguration$roleArn`, "the ARN of the IAM role to associate with this
/// volume. This is the Amazon ECS infrastructure IAM role that is used to manage your Amazon Web
/// Services infrastructure" — created through IAM's own API as well.
const INFRASTRUCTURE_ROLE: &str = "ecsEbsWaitInfrastructureRole";

/// The service principal Amazon ECS assumes a task's roles as, the one it manages a task's
/// infrastructure as, and the action a trust policy admits either by.
const ECS_TASKS_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";
const ECS_PRINCIPAL: &str = "ecs.amazonaws.com";
const ASSUME_ROLE: &str = "sts:AssumeRole";

/// The log group every container below delivers to, created through CloudWatch Logs' own API the
/// way a client sets one up, and the `awslogs-stream-prefix` the revisions configure — so a
/// container's stream is `<prefix>/<container name>/<task id>`.
const LOG_GROUP: &str = "/emulator/ecs/ebs-waits";
const STREAM_PREFIX: &str = "ecs";

/// The name the revisions declare the volume under, and the launch configures it by:
/// `Volume$name` "must also be specified as the volume name in the ... `TaskVolumeConfiguration`
/// parameter".
const VOLUME: &str = "ebs";

/// `TaskManagedEBSVolumeConfiguration$volumeType`: a general-purpose SSD, the type a client that
/// states none of the performance members asks for.
const VOLUME_TYPE: &str = "gp3";

/// What a writable row writes through its mount and reads back, which is what proves the probe
/// really worked over the volume before the wait after it.
const MARKER: &str = "written-through-the-mount";

/// The markers the probe writes around the mount table it prints, the name it reports the
/// read-back under, and the last line it writes before its wait — so a reader can tell the probe
/// finished from the task's own status.
const MOUNTS_BEGIN: &str = "BEGIN-MOUNT";
const MOUNTS_END: &str = "END-MOUNT";
const READ_BACK: &str = "READ";
const READY: &str = "READY";

/// `Task$lastStatus` / `Container$lastStatus` members this suite names.
const RUNNING: &str = "RUNNING";
const STOPPED: &str = "STOPPED";

/// `Attachment$type` of the Amazon EBS volume a launch configured at launch — the third type the
/// member's own doc names ("such as `ElasticNetworkInterface`, `Service Connect`, and
/// `AmazonElasticBlockStorage`") — and the `Attachment$status` of one that is in place.
const ATTACHMENT_TYPE_EBS: &str = "AmazonElasticBlockStorage";
const ATTACHED: &str = "ATTACHED";

/// The `Attachment$details` keys such an attachment carries ("for Elastic Block Storage, this
/// includes `roleArn`, `deleteOnTermination`, `volumeName`, `volumeId`").
const DETAIL_VOLUME_NAME: &str = "volumeName";
const DETAIL_VOLUME_ID: &str = "volumeId";
const DETAIL_ROLE_ARN: &str = "roleArn";
const DETAIL_DELETE_ON_TERMINATION: &str = "deleteOnTermination";

/// What `TaskManagedEBSVolumeTerminationPolicy$deleteOnTermination` is for a configuration that
/// states no policy: "if no value is specified, the default value is `true` is used".
const DELETES_ON_TERMINATION: &str = "true";

/// The prefix Amazon EC2 issues a volume id under, which is all this suite says about the id: the
/// id itself is minted per volume by the store that owns it.
const VOLUME_ID_PREFIX: &str = "vol-";

/// `Task$stopCode` of a task stopped because an essential container of it exited, and the sentence
/// Amazon ECS words that stop with. Spelled out here rather than imported from the service crate,
/// so a wrong constant in the implementation cannot make this suite pass.
const ESSENTIAL_CONTAINER_EXITED: &str = "EssentialContainerExited";
const ESSENTIAL_CONTAINER_EXITED_REASON: &str = "Essential container in task exited";

/// What a row's program does once its probe has run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ends {
    /// It waits for the seconds the step NAMES: the task settles at `RUNNING` while that wait is
    /// outstanding. How much wall clock this emulator spends on seconds a request named is its
    /// own bounded reading of them, so a row like this is asserted up on the read its start
    /// settled at rather than again later — nothing here is about how long anything takes.
    Waits(&'static str),
    /// The step names NO end of its own — a loop that goes round a wait, a wait nothing follows —
    /// so only something from outside the container ends it: the task is up on the read its start
    /// settled at and on every later read of this suite.
    WaitsWithNoEnd(&'static str),
    /// It ends with this status, which is the one thing that earns a stop record.
    Exits(i64),
}

impl Ends {
    /// Whether the program of a row holds its container open rather than ending.
    fn is_waiting(self) -> bool {
        matches!(self, Ends::Waits(_) | Ends::WaitsWithNoEnd(_))
    }

    /// The last step the row's program takes once its probe has run, written out of this reading
    /// itself — so a row cannot name a step that ends while claiming to wait, or the other way
    /// round.
    fn last_step(self) -> String {
        match self {
            Ends::Waits(step) | Ends::WaitsWithNoEnd(step) => step.to_string(),
            Ends::Exits(status) => format!("exit {status}"),
        }
    }
}

/// One row: the volume its launch configures, where the container mounts it, and what its program
/// does after it has probed it.
struct Row {
    case: &'static str,
    /// The family the row registers its revision under.
    family: &'static str,
    /// `TaskManagedEBSVolumeConfiguration$filesystemType`, as the launch writes it — `None` for a
    /// launch that names none.
    filesystem_type: Option<&'static str>,
    /// `TaskManagedEBSVolumeConfiguration$sizeInGiB`.
    size_in_gib: u64,
    /// `MountPoint$containerPath`.
    mount_path: &'static str,
    /// `MountPoint$readOnly`.
    read_only: bool,
    /// What the program does after the probe, which is also the last step of its command
    /// ([`Ends::last_step`]).
    ends: Ends,
}

const ROWS: &[Row] = &[
    Row {
        // The reported class: a probe of an ext4 volume, then a wait of minutes.
        case: "a probe of an ext4 volume of a few gibibytes, then a wait of fifteen minutes",
        family: "ebswait-ext4",
        filesystem_type: Some("ext4"),
        size_in_gib: 4,
        mount_path: "/data",
        read_only: false,
        ends: Ends::Waits("sleep 900"),
    },
    Row {
        // "If no value is specified, the `xfs` filesystem type is used by default."
        case: "a probe of a volume whose configuration names no filesystem type, then a loop",
        family: "ebswait-default",
        filesystem_type: None,
        size_in_gib: 1,
        mount_path: "/mnt/store",
        read_only: false,
        ends: Ends::WaitsWithNoEnd("while true; do sleep 1; done"),
    },
    Row {
        case: "a probe of an ext3 volume mounted read-only, then a wait with no end of its own",
        family: "ebswait-ext3",
        filesystem_type: Some("ext3"),
        size_in_gib: 8,
        mount_path: "/archive",
        read_only: true,
        ends: Ends::WaitsWithNoEnd("sleep infinity"),
    },
    Row {
        // The boundary: a probe that comes to its own end is the one case a stop record states.
        case: "a probe that ends successfully",
        family: "ebswait-ends",
        filesystem_type: Some("ext4"),
        size_in_gib: 2,
        mount_path: "/data",
        read_only: false,
        ends: Ends::Exits(0),
    },
    Row {
        case: "a probe that ends with a failing status",
        family: "ebswait-fails",
        filesystem_type: Some("xfs"),
        size_in_gib: 3,
        mount_path: "/mnt/data",
        read_only: false,
        ends: Ends::Exits(9),
    },
];

/// Amazon ECS, IAM and CloudWatch Logs over ONE shared engine — the three services this launch
/// travels through — holding the Amazon VPC subnet an `awsvpc` placement of this suite names in
/// the account's records.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    seed_awsvpc_subnets(&engine);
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
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// The ARN of a role of this account, as the launch writes it.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{name}")
}

/// A trust policy admitting the assume `principal` reaches a role by.
fn trust(principal: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": principal },
            "Action": ASSUME_ROLE,
        }],
    })
    .to_string()
}

/// Create the two roles the launches name, through IAM's OWN API: the task execution role Amazon
/// ECS acts as to deliver the containers' output, carrying the managed policy AWS publishes for
/// one, and the infrastructure role the volume configurations associate with their volume.
async fn create_roles(router: &MultiServiceRouter, case: &str) {
    iam(
        router,
        "CreateRole",
        &[
            ("RoleName", EXECUTION_ROLE.to_string()),
            ("AssumeRolePolicyDocument", trust(ECS_TASKS_PRINCIPAL)),
        ],
        case,
    )
    .await;
    iam(
        router,
        "AttachRolePolicy",
        &[
            ("RoleName", EXECUTION_ROLE.to_string()),
            ("PolicyArn", TASK_EXECUTION_POLICY.to_string()),
        ],
        case,
    )
    .await;
    iam(
        router,
        "CreateRole",
        &[
            ("RoleName", INFRASTRUCTURE_ROLE.to_string()),
            ("AssumeRolePolicyDocument", trust(ECS_PRINCIPAL)),
        ],
        case,
    )
    .await;
}

/// The program one row's container runs: it prints the mount table the kernel publishes and the
/// space on the filesystem its mount point is on, writes a file through the mount and reads it
/// back where the mount is writable, says it is ready — and then does whatever the row's own last
/// step is.
fn program(row: &Row) -> String {
    let path = row.mount_path;
    let mut written = format!(
        "echo {MOUNTS_BEGIN}; cat /proc/mounts; echo {MOUNTS_END}; \
         echo DF=$(df -k {path} | tail -1); "
    );
    if !row.read_only {
        written.push_str(&format!(
            "echo {MARKER} > {path}/probe.txt; echo {READ_BACK}=$(cat {path}/probe.txt); "
        ));
    }
    written.push_str(&format!("echo {READY}; {}", row.ends.last_step()));
    written
}

/// Register one row's FARGATE/`awsvpc` revision — the volume the LAUNCH configures, the one
/// essential container that mounts it, the program above, the `awslogs` configuration and the
/// execution role — and place one task of it carrying the row's volume configuration. Answers the
/// task's ARN.
async fn place(router: &MultiServiceRouter, row: &Row) -> String {
    let case = row.case;
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": row.family,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "256",
            "memory": "512",
            "executionRoleArn": role_arn(EXECUTION_ROLE),
            "runtimePlatform": { "operatingSystemFamily": "LINUX", "cpuArchitecture": "X86_64" },
            // "To configure a volume at launch time, use this task definition revision and
            // specify a `volumeConfigurations` object when calling ... `RunTask`."
            "volumes": [{ "name": VOLUME, "configuredAtLaunch": true }],
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "essential": true,
                "command": ["sh", "-c", program(row)],
                "mountPoints": [{
                    "sourceVolume": VOLUME,
                    "containerPath": row.mount_path,
                    "readOnly": row.read_only,
                }],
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
    let mut managed = json!({
        "roleArn": role_arn(INFRASTRUCTURE_ROLE),
        "sizeInGiB": row.size_in_gib,
        "volumeType": VOLUME_TYPE,
    });
    if let Some(filesystem_type) = row.filesystem_type {
        managed["filesystemType"] = json!(filesystem_type);
    }
    let placed = ok(
        router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": row.family,
            "launchType": "FARGATE",
            "count": 1,
            "networkConfiguration": awsvpc_network_configuration(),
            "volumeConfigurations": [{ "name": VOLUME, "managedEBSVolume": managed }],
        }),
        case,
    )
    .await;
    assert!(
        list(&placed, "failures", case).is_empty(),
        "case {case:?}: expected the launch to report no failure, got {placed}"
    );
    let tasks = list(&placed, "tasks", case);
    assert_eq!(
        tasks.len(),
        1,
        "case {case:?}: expected RunTask to place one task, got {placed}"
    );
    string(&tasks[0], "taskArn", case)
}

/// One task, as `DescribeTasks` reports it.
async fn describe(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
        case,
    )
    .await;
    list(&body, "tasks", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the task {task_arn} back, got {body}"))
}

/// The one container of a described task.
fn only_container(task: &Value, case: &str) -> Value {
    let containers = list(task, "containers", case);
    assert_eq!(
        containers.len(),
        1,
        "case {case:?}: expected the one container the revision declares, got {task}"
    );
    containers[0].clone()
}

/// The value one attachment's `details` entry named `name` carries.
fn detail(attachment: &Value, name: &str) -> Option<String> {
    attachment["details"].as_array().and_then(|details| {
        details
            .iter()
            .find(|entry| entry["name"] == json!(name))
            .and_then(|entry| entry["value"].as_str().map(str::to_string))
    })
}

/// Everything the rule says of a task whose program has not ended: it is up, it records when it
/// started, its container reports no status its program has not produced, and nothing about a stop
/// of it is reported.
///
/// `when` names the phase the reading was taken in, so a failure says which read of the row
/// failed.
fn assert_up(task: &Value, row_case: &str, when: &str) {
    let case = format!("{row_case}, {when}");
    let case = case.as_str();
    assert_eq!(
        string(task, "lastStatus", case),
        RUNNING,
        "case {case:?}: a container whose program is still running is up, so its task goes on \
         running, got {task}"
    );
    assert_eq!(
        string(task, "desiredStatus", case),
        RUNNING,
        "case {case:?}: expected the task to be wanted {RUNNING}, got {task}"
    );
    assert!(
        task["startedAt"].as_f64().is_some(),
        "case {case:?}: expected the instant the task started at, got {task}"
    );
    for member in ["stopCode", "stoppedReason", "stoppedAt", "stoppingAt"] {
        assert_absent(task, member, case);
    }
    let container = only_container(task, case);
    assert_eq!(
        string(&container, "lastStatus", case),
        RUNNING,
        "case {case:?}: expected the container to be {RUNNING}, got {container}"
    );
    assert_absent(&container, "exitCode", case);
}

/// The volume the row's launch configured, as the task reports it: exactly one
/// `AmazonElasticBlockStorage` attachment, in place, naming the volume the launch asked for and
/// the id the store that owns it minted.
fn assert_volume_attached(task: &Value, row: &Row) {
    let case = row.case;
    let attached: Vec<Value> = list(task, "attachments", case)
        .into_iter()
        .filter(|attachment| attachment["type"] == json!(ATTACHMENT_TYPE_EBS))
        .collect();
    assert_eq!(
        attached.len(),
        1,
        "case {case:?}: expected the one volume the launch configured, got {task}"
    );
    let attachment = &attached[0];
    assert_eq!(
        string(attachment, "status", case),
        ATTACHED,
        "case {case:?}: expected the volume of a running task to be in place, got {attachment}"
    );
    assert_eq!(
        detail(attachment, DETAIL_VOLUME_NAME).as_deref(),
        Some(VOLUME),
        "case {case:?}: expected the name the launch configured the volume by, got {attachment}"
    );
    assert_eq!(
        detail(attachment, DETAIL_ROLE_ARN).as_deref(),
        Some(role_arn(INFRASTRUCTURE_ROLE).as_str()),
        "case {case:?}: expected the role the configuration associated, got {attachment}"
    );
    assert_eq!(
        detail(attachment, DETAIL_DELETE_ON_TERMINATION).as_deref(),
        Some(DELETES_ON_TERMINATION),
        "case {case:?}: expected the default termination policy, got {attachment}"
    );
    let volume_id = detail(attachment, DETAIL_VOLUME_ID).unwrap_or_default();
    assert!(
        volume_id.starts_with(VOLUME_ID_PREFIX),
        "case {case:?}: expected the id of a volume that exists, got {volume_id:?} in \
         {attachment}"
    );
}

/// The stream one task's container delivers to, as the driver's own `awslogs-stream-prefix`
/// documentation names it: `<prefix>/<container name>/<task id>`.
fn stream_of(task_arn: &str) -> String {
    let task_id = task_arn.rsplit('/').next().unwrap_or_default();
    format!("{STREAM_PREFIX}/{CONTAINER}/{task_id}")
}

/// The messages one stream holds, oldest first, and an empty list for a stream nothing has been
/// delivered to yet.
async fn delivered_lines(router: &MultiServiceRouter, stream: &str) -> Vec<String> {
    let (_, body) = logs(
        router,
        "GetLogEvents",
        json!({
            "logGroupName": LOG_GROUP,
            "logStreamName": stream,
            "startFromHead": true,
        }),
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

/// The value the program wrote for `name`, and `None` for a name it wrote none for.
fn value_of(lines: &[String], name: &str) -> Option<String> {
    lines
        .iter()
        .find_map(|line| line.strip_prefix(&format!("{name}=")))
        .map(str::to_string)
}

/// What the row's probe wrote, read back out of the group its configuration names until it has
/// said it is ready: the mount table it printed, the space it asked for, and — where the mount is
/// writable — the bytes it wrote through the mount and read back.
async fn assert_probed(router: &MultiServiceRouter, task_arn: &str, row: &Row) {
    let case = row.case;
    let stream = stream_of(task_arn);
    let read = poll_until(
        case,
        &format!("the probe to write {READY} in {stream}"),
        || async { json!(delivered_lines(router, &stream).await) },
        |read| {
            read.as_array()
                .is_some_and(|lines| lines.iter().any(|line| line == &json!(READY)))
        },
    )
    .await;
    let lines: Vec<String> = read
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|line| line.as_str().map(str::to_string))
        .collect();
    for marker in [MOUNTS_BEGIN, MOUNTS_END] {
        assert!(
            lines.iter().any(|line| line == marker),
            "case {case:?}: expected the probe's {marker} marker in {stream}, got {lines:?}"
        );
    }
    // The last column of a `df` row is the mount point the filesystem is mounted at, compared
    // whole: a path that merely ENDS in the row's own would be another mount of this table.
    let reported = value_of(&lines, "DF").unwrap_or_default();
    assert_eq!(
        reported.split_whitespace().next_back(),
        Some(row.mount_path),
        "case {case:?}: expected the space on the filesystem {} is on, got {reported:?} in \
         {lines:?}",
        row.mount_path
    );
    if !row.read_only {
        assert_eq!(
            value_of(&lines, READ_BACK).as_deref(),
            Some(MARKER),
            "case {case:?}: expected the bytes written through the mount back, got {lines:?}"
        );
    }
}

/// RULE: a Fargate task whose launch configures a managed Amazon EBS volume is `RUNNING`, with
/// that volume attached to it and no stop recorded against it, while its essential container's
/// program runs — and only a program that really ended earns `EssentialContainerExited` with that
/// program's own exit status.
#[tokio::test]
async fn a_managed_ebs_task_runs_while_its_essential_containers_program_waits() {
    let router = emulator();
    create_cluster(&router, CLUSTER, "the cluster every row's task is placed into").await;
    create_roles(&router, "the roles the launches name").await;
    let (status, created) = logs(
        &router,
        "CreateLogGroup",
        json!({ "logGroupName": LOG_GROUP }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateLogGroup must answer 200, got {status} with {created}"
    );

    // Every row's task is placed up front, so each row's clock-owed start runs beside the others
    // rather than one row's after another's.
    let mut placed: Vec<String> = Vec::new();
    for row in ROWS {
        placed.push(place(&router, row).await);
    }

    // The rows whose program is still running: each task settles at RUNNING with its volume in
    // place and no stop recorded against it, and its probe has already written what it found.
    for (row, task_arn) in ROWS.iter().zip(&placed) {
        if !row.ends.is_waiting() {
            continue;
        }
        let case = row.case;
        let task = poll_until(
            case,
            &format!("the task to reach {RUNNING}"),
            || describe(&router, task_arn, case),
            // A task that STOPPED is settled too: the poll ends on it so the assertion below
            // reports the stop rather than timing out on it.
            |task| task["lastStatus"] == json!(RUNNING) || task["lastStatus"] == json!(STOPPED),
        )
        .await;
        assert_up(&task, case, "once its start has fallen due");
        assert_volume_attached(&task, row);
        assert_probed(&router, task_arn, row).await;
    }

    // The boundary rows: a program that really ended is what a stop record states, carrying the
    // status that program ended with — and its probe ran over the volume on the way there.
    for (row, task_arn) in ROWS.iter().zip(&placed) {
        let Ends::Exits(expected) = row.ends else {
            continue;
        };
        let case = row.case;
        assert_probed(&router, task_arn, row).await;
        let task = poll_until(
            case,
            "the task to stop on the status its program ended with",
            || describe(&router, task_arn, case),
            |task| task["lastStatus"] == json!(STOPPED),
        )
        .await;
        assert_eq!(
            string(&task, "stopCode", case),
            ESSENTIAL_CONTAINER_EXITED,
            "case {case:?}: expected the stop its essential container's exit earns, got {task}"
        );
        assert_eq!(
            string(&task, "stoppedReason", case),
            ESSENTIAL_CONTAINER_EXITED_REASON,
            "case {case:?}: expected the sentence Amazon ECS words that stop with, got {task}"
        );
        let container = only_container(&task, case);
        assert_eq!(
            present_count(&container, "exitCode", case),
            Some(expected),
            "case {case:?}: expected the status the container's own program ended with, got \
             {container}"
        );
    }

    // Read the rows whose program names NO END of its own again, now that the rows whose programs
    // ended have stopped and every clock pass those reads drove has run: only something from
    // outside such a container ends it, so it is still up, with its volume still attached, and
    // nothing those reads did took it down. A row whose wait names a length is left out of this
    // pass on purpose: how much wall clock this emulator spends on seconds a request named is its
    // own bounded reading of them, so a later read of one of those is a statement about the clock
    // rather than about the rule.
    for (row, task_arn) in ROWS.iter().zip(&placed) {
        if !matches!(row.ends, Ends::WaitsWithNoEnd(_)) {
            continue;
        }
        let task = describe(&router, task_arn, row.case).await;
        assert_up(&task, row.case, "on a later read");
        assert_volume_attached(&task, row);
    }
}
