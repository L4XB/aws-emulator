// SPDX-License-Identifier: CC0-1.0

//! WHICH VERSION of a Secrets Manager secret a container definition's `secrets` reference
//! resolves against, driven end to end over the wire with Secrets Manager and CloudWatch Logs
//! mounted beside Amazon ECS on ONE shared engine — the secret and its second version are
//! created through the owning service's own API, and every value asserted is read back out of
//! the stream the container's own log configuration names.
//!
//! RULE: a `secrets` `valueFrom` naming a Secrets Manager secret may write, after the secret's
//! own ARN, three selectors — the JSON key, the version stage and the version id — and what is
//! exposed to the container's process is the value that service serves for the version those
//! selectors select: the whole string value where no key is written, and the value of that one
//! key where one is ("you can also specify a specific JSON key within the secret"). Each
//! selector may be left empty to take the default, which for the version positions is the
//! version a read naming none is served. A reference whose selectors select NO version — a
//! staging label no version of the secret carries, an id the secret holds no version under, or
//! a label and an id that name different versions — resolves to nothing, so the agent has no
//! resource to give the container: the task runs nothing and is stopped at the instant it
//! would otherwise have started, with the stop of a task that never ran and the agent's
//! account of the resource it could not retrieve.
//!
//! The rows differ along what the rule generalises over: WHICH of the three positions is
//! written (the key alone, the key beside a staging label, the key beside a version id, both
//! version positions beside each other, and no key at all beside a version position), which
//! VERSION they select (the one a read naming none is served, and the one it was taken from),
//! how the revision SPELLS the shell invocation that carries the container's program, and —
//! for the refused table — WHY no version is selected (a label nothing carries, an id nothing
//! is held under, and a label and an id that disagree). Every row also asserts that its
//! reference comes back from `RegisterTaskDefinition` and `DescribeTaskDefinition` byte for
//! byte, selectors and all.
//!
//! The fixed text of the stop's reason is spelled out here rather than imported, so a wrong
//! wording in the implementation cannot make a test pass. Nothing here reaches into a state
//! struct, nothing asserts on how long anything took, and every clock-owed move is POLLED for
//! until it holds.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    assert_absent, awsvpc_network_configuration, container_of, create_cluster, list, logs, ok,
    poll_until, present_count, secrets_manager, seed_awsvpc_subnets, string, ACCOUNT,
    SIGNED_REGION,
};

/// The log group every container below delivers to.
const LOG_GROUP: &str = "/emulator/ecs/secret-version-selectors";

/// The `awslogs-stream-prefix` they configure, and so the first segment of every stream they
/// deliver to.
const STREAM_PREFIX: &str = "ecs";

/// The one container of every revision below.
const CONTAINER: &str = "app";

/// The image the containers start from.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// The secret every reference below names, and the two documents its two versions hold.
const SECRET_NAME: &str = "version-selected-credentials";
const FIRST_DOCUMENT: &str = "{\"USERNAME\":\"admin\",\"PASSWORD\":\"first-pass\"}";
const SECOND_DOCUMENT: &str = "{\"USERNAME\":\"operator\",\"PASSWORD\":\"second-pass-longer\"}";

/// The staging labels Secrets Manager itself moves between a secret's versions: the one every
/// read naming no version is served, the one it leaves on the version it was taken from, and
/// the one a rotation in progress holds — which this secret carries no version under.
const STAGE_CURRENT: &str = "AWSCURRENT";
const STAGE_PREVIOUS: &str = "AWSPREVIOUS";
const STAGE_PENDING: &str = "AWSPENDING";

/// A version id of the modelled shape (`SecretVersionIdType`, 32 to 64 characters) that no
/// version of this secret is held under.
const UNHELD_VERSION_ID: &str = "00000000-0000-4000-8000-000000000000";

/// `Task$lastStatus` of a task that has stopped.
const STOPPED: &str = "STOPPED";

/// `Task$stopCode` of a task Amazon ECS could not launch the containers of at all, and of one
/// whose essential container ran and exited
/// (`smithy_query(query="shape",shape="TaskStopCode")` -> EssentialContainerExited,
/// InfrastructureHealth, ServiceSchedulerInitiated, SpotInterruption, TaskFailedToStart,
/// TerminationNotice, UserInitiated).
const TASK_FAILED_TO_START: &str = "TaskFailedToStart";
const ESSENTIAL_CONTAINER_EXITED: &str = "EssentialContainerExited";

/// The fixed text of the `stoppedReason` the agent words for an execution resource it could
/// not retrieve from Secrets Manager, spelled out rather than imported.
const RESOURCE_INITIALIZATION_ERROR: &str =
    "ResourceInitializationError: unable to pull secrets or registry auth: execution resource \
     retrieval failed: unable to retrieve secret from asm: service call has been retried 1 \
     time(s): ";

/// A router carrying Amazon ECS, AWS Secrets Manager — which holds the secret every reference
/// names — and CloudWatch Logs, which the containers' output is delivered to, over ONE shared
/// engine.
///
/// No IAM store is mounted: WHICH role may retrieve a secret is the subject of
/// `container_secret_injection`, so every row here turns on which VERSION its reference
/// selects and on nothing else.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    // A Fargate task is allocated its own elastic network interface in a subnet of the
    // account, so the placement below resolves against Amazon VPC's records.
    seed_awsvpc_subnets(&engine);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// The one secret of a run, with the ids of its two versions.
struct Secret {
    /// The ARN a `valueFrom` names it by.
    arn: String,
    /// The version a read naming none is served, which is the one written second.
    current_id: String,
    /// The version that one was taken from, which keeps the label Secrets Manager moves onto
    /// it.
    previous_id: String,
}

/// A `ClientRequestToken` for one write: the modelled member is at least 32 characters long,
/// and names the version the write creates.
fn request_token(label: &str) -> String {
    let mut token = format!("{SECRET_NAME}-{label}-");
    while token.len() < 32 {
        token.push('0');
    }
    token
}

/// Create the secret holding [`FIRST_DOCUMENT`] and write [`SECOND_DOCUMENT`] over it, so the
/// account holds one secret with two versions — all through Secrets Manager's OWN API.
async fn versioned_secret(router: &MultiServiceRouter, case: &str) -> Secret {
    let created = secrets_manager(
        router,
        "CreateSecret",
        json!({
            "Name": SECRET_NAME,
            "SecretString": FIRST_DOCUMENT,
            "ClientRequestToken": request_token("first"),
        }),
        case,
    )
    .await;
    let arn = string(&created, "ARN", case);
    let previous_id = string(&created, "VersionId", case);
    // "Secrets Manager ... moves the staging label AWSPREVIOUS to the version that AWSCURRENT
    // was removed from" (`PutSecretValue`), so after this write the first version is the one
    // that label selects and the second is the one a read naming no version is served.
    let put = secrets_manager(
        router,
        "PutSecretValue",
        json!({
            "SecretId": &arn,
            "SecretString": SECOND_DOCUMENT,
            "ClientRequestToken": request_token("second"),
        }),
        case,
    )
    .await;
    let current_id = string(&put, "VersionId", case);
    assert_ne!(
        current_id, previous_id,
        "case {case:?}: expected the second write to create its own version, got {put}"
    );
    Secret {
        arn,
        current_id,
        previous_id,
    }
}

/// Create the log group every container of a run delivers to.
async fn create_log_group(router: &MultiServiceRouter, case: &str) {
    let (status, body) = logs(router, "CreateLogGroup", json!({ "logGroupName": LOG_GROUP })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLogGroup to answer 200, got {status} with {body}"
    );
}

/// The task execution role every revision below declares — a Fargate revision whose container
/// configures the `awslogs` driver has to name one — against which this account's IAM holds no
/// record at all, so no gate over a role's documents decides anything for these launches.
fn execution_role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/secret-version-selectors-exec")
}

/// The two spellings a `command` hands one shell program over with: the program option on its
/// own, and that option GROUPED with another the shell takes (`sh -ec <program>`), which is the
/// same invocation.
const SHELL: &[&str] = &["sh", "-c"];
const SHELL_WITH_GROUPED_OPTIONS: &[&str] = &["sh", "-ec"];

/// The program every container of this suite runs: it writes what its one `secrets` entry put
/// in its environment, so the value is read back off the container's own output rather than off
/// a store.
const PROGRAM: &str = "echo \"injected=$INJECTED\"";

/// Register one revision of `family` whose single container takes `value_from` as the
/// environment variable `INJECTED` and writes it to its `awslogs` stream, with its program
/// handed to the shell the way `shell` spells that invocation — and assert the reference comes
/// back BYTE FOR BYTE, selectors and all, from the registration and from
/// `DescribeTaskDefinition`.
async fn register(
    router: &MultiServiceRouter,
    family: &str,
    value_from: &str,
    shell: &[&str],
    case: &str,
) {
    let mut command: Vec<String> = shell.iter().map(|word| (*word).to_string()).collect();
    command.push(PROGRAM.to_string());
    let registered = ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            // A documented Fargate task size: 256 CPU units, 512 MiB.
            "cpu": "256",
            "memory": "512",
            "executionRoleArn": execution_role_arn(),
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "command": command,
                "secrets": [{ "name": "INJECTED", "valueFrom": value_from }],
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
    let described = ok(
        router,
        "DescribeTaskDefinition",
        json!({ "taskDefinition": family }),
        case,
    )
    .await;
    for body in [&registered, &described] {
        assert_eq!(
            body["taskDefinition"]["containerDefinitions"][0]["secrets"][0]["valueFrom"],
            json!(value_from),
            "case {case:?}: expected {value_from:?} back byte for byte, got {body}"
        );
    }
}

/// Launch one standalone Fargate task of `family` in `cluster` and answer its ARN.
async fn run_task(router: &MultiServiceRouter, cluster: &str, family: &str, case: &str) -> String {
    let body = ok(
        router,
        "RunTask",
        json!({
            "cluster": cluster,
            "taskDefinition": family,
            "launchType": "FARGATE",
            "networkConfiguration": awsvpc_network_configuration(),
        }),
        case,
    )
    .await;
    assert!(
        list(&body, "failures", case).is_empty(),
        "case {case:?}: expected RunTask to place the task, got {body}"
    );
    let tasks = list(&body, "tasks", case);
    let task = tasks
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected RunTask to place one task, got {body}"));
    string(task, "taskArn", case)
}

/// Read one task again until its `lastStatus` is `STOPPED`, and answer it.
async fn stopped_task(router: &MultiServiceRouter, cluster: &str, arn: &str, case: &str) -> Value {
    let body = poll_until(
        case,
        &format!("the task {arn} to reach {STOPPED}"),
        || {
            ok(
                router,
                "DescribeTasks",
                json!({ "cluster": cluster, "tasks": [arn] }),
                case,
            )
        },
        |body| body["tasks"][0]["lastStatus"] == json!(STOPPED),
    )
    .await;
    body["tasks"][0].clone()
}

/// The stream the `awslogs` driver delivers one container of one task to:
/// `<prefix>/<container name>/<task id>`, the naming the driver's own
/// `awslogs-stream-prefix` documentation states. Spelled out rather than imported.
fn stream_of(task_arn: &str) -> String {
    format!(
        "{STREAM_PREFIX}/{CONTAINER}/{}",
        task_arn.rsplit('/').next().unwrap_or_default()
    )
}

/// The messages CloudWatch Logs holds in that stream, oldest first. An unknown stream reads as
/// no messages, which is what a stream nothing was delivered to holds.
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

/// The streams the log group holds for one task's container — none for a task whose container
/// never started.
async fn streams_of(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Vec<String> {
    let (status, body) = logs(
        router,
        "DescribeLogStreams",
        json!({ "logGroupName": LOG_GROUP, "logStreamNamePrefix": stream_of(task_arn) }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeLogStreams to answer 200, got {status} with {body}"
    );
    body["logStreams"]
        .as_array()
        .map(|streams| {
            streams
                .iter()
                .filter_map(|stream| stream["logStreamName"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// One row of either table: what is written after the secret's ARN, and what the row expects
/// of the launch.
struct Row {
    case: &'static str,
    /// The selectors written after the secret's ARN.
    selector: String,
    /// For a resolving row, the value the container's process is given; for a refused one, the
    /// clause of the agent's account that says what could not be produced.
    expected: String,
    /// The words of the container's `command` before the program text: the shell and the
    /// options the vector gives it, so the rule holds however the revision spells that
    /// invocation.
    shell: &'static [&'static str],
}

/// RULE, the resolving half: the version positions of a `valueFrom` select the version the
/// value is read from, and the key position selects within the document that version holds.
#[tokio::test]
async fn the_version_selectors_choose_which_version_the_value_is_read_from() {
    let case = "a reference that selects a version the secret holds";
    let router = emulator();
    let cluster = "secretversions";
    create_cluster(&router, cluster, case).await;
    create_log_group(&router, case).await;
    let secret = versioned_secret(&router, case).await;

    let rows = [
        Row {
            case: "no selector at all, which is the whole value of the version a read naming \
                   none is served",
            selector: String::new(),
            expected: SECOND_DOCUMENT.to_string(),
            shell: SHELL,
        },
        Row {
            case: "a JSON key with both version positions left empty",
            selector: ":PASSWORD::".to_string(),
            expected: "second-pass-longer".to_string(),
            shell: SHELL,
        },
        Row {
            case: "a JSON key beside the staging label the earlier version carries",
            selector: format!(":PASSWORD:{STAGE_PREVIOUS}:"),
            expected: "first-pass".to_string(),
            shell: SHELL_WITH_GROUPED_OPTIONS,
        },
        Row {
            case: "no JSON key beside that label, which is the whole value of that version",
            selector: format!("::{STAGE_PREVIOUS}:"),
            expected: FIRST_DOCUMENT.to_string(),
            shell: SHELL,
        },
        Row {
            case: "a JSON key beside the version id of the earlier version",
            selector: format!(":USERNAME::{}", secret.previous_id),
            expected: "admin".to_string(),
            shell: SHELL_WITH_GROUPED_OPTIONS,
        },
        Row {
            case: "a JSON key beside a staging label and a version id that name the same \
                   version",
            selector: format!(":USERNAME:{STAGE_CURRENT}:{}", secret.current_id),
            expected: "operator".to_string(),
            shell: SHELL,
        },
    ];
    let rows = rows.as_slice();

    // Every row's task is launched FIRST and polled afterwards: the runs happen in parallel in
    // the one emulator, so the suite waits for the longest of them rather than for their sum.
    let mut launched: Vec<(&Row, String)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let family = format!("versionselected{index}");
        register(
            &router,
            &family,
            &format!("{}{}", secret.arn, row.selector),
            row.shell,
            row.case,
        )
        .await;
        launched.push((row, run_task(&router, cluster, &family, row.case).await));
    }

    for (row, task_arn) in &launched {
        let case = row.case;
        let task = stopped_task(&router, cluster, task_arn, case).await;
        let exit_code = present_count(&container_of(&task, CONTAINER, case), "exitCode", case);
        assert_eq!(
            exit_code,
            Some(0),
            "case {case:?}: expected the container to exit 0, got {exit_code:?} in {task}"
        );
        assert_eq!(
            string(&task, "stopCode", case),
            ESSENTIAL_CONTAINER_EXITED,
            "case {case:?}: expected the stop of a task that RAN, got {task}"
        );
        let events = delivered(&router, task_arn).await;
        assert_eq!(
            events,
            vec![format!("injected={}", row.expected)],
            "case {case:?}: expected the container to write injected={} to {}, got {events:?}",
            row.expected,
            stream_of(task_arn)
        );
    }
}

/// RULE, the other half: selectors that select NO version resolve to nothing, so the launch
/// runs nothing and the task is stopped as one that never ran, with the agent's account naming
/// the selector it could not resolve.
#[tokio::test]
async fn selectors_that_select_no_version_stop_the_task_before_it_runs() {
    let case = "a reference whose version selectors select no version";
    let router = emulator();
    let cluster = "unselectedversions";
    create_cluster(&router, cluster, case).await;
    create_log_group(&router, case).await;
    let secret = versioned_secret(&router, case).await;

    let rows = [
        Row {
            case: "a staging label no version of the secret carries",
            selector: format!(":PASSWORD:{STAGE_PENDING}:"),
            expected: format!(
                "ResourceNotFoundException: Secrets Manager can't find the specified secret \
                 value for staging label: {STAGE_PENDING}"
            ),
            shell: SHELL,
        },
        Row {
            case: "a version id the secret holds no version under",
            selector: format!(":PASSWORD::{UNHELD_VERSION_ID}"),
            expected: format!(
                "ResourceNotFoundException: Secrets Manager can't find the specified secret \
                 value for VersionId: {UNHELD_VERSION_ID}"
            ),
            shell: SHELL_WITH_GROUPED_OPTIONS,
        },
        Row {
            case: "a staging label and a version id that name different versions",
            selector: format!(":PASSWORD:{STAGE_PREVIOUS}:{}", secret.current_id),
            expected: "InvalidRequestException: You provided a VersionStage that is not \
                       associated to the provided VersionId."
                .to_string(),
            shell: SHELL,
        },
    ];
    let rows = rows.as_slice();

    let mut launched: Vec<(&Row, String)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let family = format!("versionunselected{index}");
        register(
            &router,
            &family,
            &format!("{}{}", secret.arn, row.selector),
            row.shell,
            row.case,
        )
        .await;
        launched.push((row, run_task(&router, cluster, &family, row.case).await));
    }

    for (row, task_arn) in &launched {
        let case = row.case;
        let task = stopped_task(&router, cluster, task_arn, case).await;
        assert_eq!(
            task["stopCode"],
            json!(TASK_FAILED_TO_START),
            "case {case:?}: expected stopCode {TASK_FAILED_TO_START}, got {task}"
        );
        let reason = string(&task, "stoppedReason", case);
        assert!(
            reason.starts_with(RESOURCE_INITIALIZATION_ERROR),
            "case {case:?}: expected a reason beginning {RESOURCE_INITIALIZATION_ERROR:?}, got \
             {reason:?}"
        );
        assert!(
            reason.contains(&row.expected),
            "case {case:?}: expected the reason to state {:?}, got {reason:?}",
            row.expected
        );
        // A task that never started carries no `startedAt` and no container status: nothing
        // ran, so there is nothing for either to report.
        assert_absent(&task, "startedAt", case);
        let exit_code = present_count(&container_of(&task, CONTAINER, case), "exitCode", case);
        assert_eq!(
            exit_code, None,
            "case {case:?}: a container that never ran reports no exitCode, got {exit_code:?} \
             in {task}"
        );
        let streams = streams_of(&router, task_arn, case).await;
        assert!(
            streams.is_empty(),
            "case {case:?}: nothing is delivered for a container that never started, the group \
             held {streams:?}"
        );
    }
}
