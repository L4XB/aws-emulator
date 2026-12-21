// SPDX-License-Identifier: CC0-1.0

//! ONE JSON secret of AWS Secrets Manager, SELECTED PER CONTAINER: several containers of one
//! task each take a different key of the same document, driven end to end over the wire with
//! Secrets Manager and CloudWatch Logs mounted beside Amazon ECS on ONE shared engine — the
//! secret is created through the owning service's own API, and what each container really saw
//! is read back out of the stream its own log configuration names.
//!
//! RULE: a `secrets` entry whose `valueFrom` names a JSON key of a Secrets Manager secret —
//! "you can also specify a specific JSON key within the secret" — exposes to the container's
//! process ONLY the value that one key states, under the name that entry spells; no other key
//! of the same document reaches that process, and no entry of a SIBLING container reaches it
//! at all, because the values the agent fetches are the ones that container's own definition
//! references ([`ContainerDefinition$secrets`], "the secrets to pass to the container"). A
//! reference that names no key exposes the whole value, which is the contrast that makes the
//! selector observable.
//!
//! So every container of the task below runs the SAME program — it reports every name any
//! container of the task injects under — and the only thing that differs between them is
//! which key its own entry selects. A container therefore shows, in one line, both halves of
//! the rule: the value of its own key, and nothing under any of the other names.
//!
//! The rows differ along what the rule generalises over: WHICH key of the shared document is
//! selected, the FORM of the selector (the key with both version positions written empty, with
//! none written at all, beside the staging label of the current version, and no selector at
//! all), the TYPE of the value it names (text, a number, and the whole document), whether the
//! key selected is a PREFIX of another key the same document states — so a selector is matched
//! as the whole key it is rather than as a prefix — and, as the negative control, a container
//! of the same task that references NO secret at all.
//!
//! The selecting containers are non-essential and the one essential container of the task
//! holds it open, so every container's program runs to completion and is read back while the
//! task is up: "if the essential parameter of a container is marked as false, its failure
//! doesn't affect the rest of the containers in a task". Nothing here reaches into a state
//! struct, nothing asserts on how long anything took, and every clock-owed move is POLLED for
//! until it holds.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, container_of, create_cluster, list, logs, ok, poll_until,
    present_count, secrets_manager, seed_awsvpc_subnets, string, ACCOUNT, SIGNED_REGION,
};

/// The cluster the one task of this suite is placed in.
const CLUSTER: &str = "secretjsonkeys";

/// The log group every container of the task delivers to, created through CloudWatch Logs' own
/// API before the task is launched.
const LOG_GROUP: &str = "/emulator/ecs/secret-json-keys";

/// The `awslogs-stream-prefix` the revision configures, and so the first segment of every
/// stream name its containers deliver to.
const STREAM_PREFIX: &str = "ecs";

/// The image the containers start from.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// The family the one revision of this suite is registered under.
const FAMILY: &str = "secretjsonkeys";

/// The name of the secret the whole task draws from: ONE document holding several credentials,
/// which is the shape a client stores when each container is to take one of them.
const SECRET_NAME: &str = "shared-credentials";

/// The document that secret holds, stored through Secrets Manager's own `CreateSecret` exactly
/// as written here. `PASS` is stated beside `PASSWORD` on purpose: a selector names a WHOLE
/// key, so the one that is a prefix of the other must select its own value and nothing else.
const SECRET_DOCUMENT: &str =
    "{\"USERNAME\":\"admin\",\"PASSWORD\":\"only-this\",\"PASS\":\"prefix-key\",\"PORT\":5432}";

/// `Task$lastStatus` members this suite names.
const RUNNING: &str = "RUNNING";
const STOPPED: &str = "STOPPED";

/// The container that holds the task open while the selecting containers run their programs
/// and exit, and which references no secret at all.
const KEEPER: &str = "keeper";

/// Every name any container of the task injects a value under, in the order the shared program
/// reports them.
const NAMES: &[&str] = &["USERNAME", "PASSWORD", "PASS", "PORT", "WHOLE"];

/// The program EVERY container of the task runs: one line naming each of [`NAMES`] and what the
/// process holds under it, so a name nothing was injected under reports as empty brackets.
fn program() -> String {
    let reports: Vec<String> = NAMES
        .iter()
        .map(|name| format!("{name}=[${name}]"))
        .collect();
    format!("echo \"{}\"", reports.join(" "))
}

/// One selecting container: the key of the shared document its entry names, and what that
/// entry therefore exposes.
struct Row {
    case: &'static str,
    /// `ContainerDefinition$name` of the container this row declares.
    container: &'static str,
    /// `Secret$name`: the environment variable the value is exposed under, one of [`NAMES`].
    name: &'static str,
    /// What is written after the secret's ARN in the `valueFrom`: the JSON key and the version
    /// positions, empty for a reference to the whole value.
    selector: &'static str,
    /// The value the container's process is given under `name` — `None` for the whole
    /// document, which is spelled by [`SECRET_DOCUMENT`] rather than repeated here.
    injected: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "a text key with both version positions written empty",
        container: "username",
        name: "USERNAME",
        selector: ":USERNAME::",
        injected: Some("admin"),
    },
    Row {
        case: "a text key with no version positions written at all",
        container: "password",
        name: "PASSWORD",
        selector: ":PASSWORD",
        injected: Some("only-this"),
    },
    Row {
        case: "a key that is a prefix of another key the same document states",
        container: "pass",
        name: "PASS",
        selector: ":PASS::",
        injected: Some("prefix-key"),
    },
    Row {
        case: "a key whose value is a number, beside the staging label of the current version",
        container: "port",
        name: "PORT",
        selector: ":PORT:AWSCURRENT:",
        injected: Some("5432"),
    },
    Row {
        case: "no selector at all, which is the whole document",
        container: "whole",
        name: "WHOLE",
        selector: "",
        injected: None,
    },
];

impl Row {
    /// The one line this row's container writes: its own name holding the value its selector
    /// names, and every other name holding nothing.
    fn expected_line(&self) -> String {
        let held = self.injected.unwrap_or(SECRET_DOCUMENT);
        reported_line(&[(self.name, held)])
    }
}

/// The line a container writes when the process holds `held` under each of the names it names
/// and nothing under the rest.
fn reported_line(held: &[(&str, &str)]) -> String {
    let reports: Vec<String> = NAMES
        .iter()
        .map(|name| {
            let value = held
                .iter()
                .find(|(injected, _)| injected == name)
                .map(|(_, value)| *value)
                .unwrap_or_default();
            format!("{name}=[{value}]")
        })
        .collect();
    reports.join(" ")
}

/// A router carrying Amazon ECS, AWS Secrets Manager — which holds the document the references
/// name — and CloudWatch Logs, which the containers' output is delivered to, over ONE shared
/// engine.
///
/// No IAM store is mounted: WHICH role may retrieve a secret is the subject of
/// `container_secret_injection`, and an account whose IAM holds no record for the role this
/// revision names shows nothing about that role — which is what leaves every container here
/// turning on the selector its own entry is written with and on nothing else.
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

/// Create the one secret of this suite through Secrets Manager's OWN API, and answer the ARN it
/// allocated — the ARN every `valueFrom` below names it by.
async fn create_secret(router: &MultiServiceRouter, case: &str) -> String {
    // A write that stores a value creates a version the caller names, and the modelled
    // `ClientRequestToken` is at least 32 characters long.
    let mut token = format!("{SECRET_NAME}-version-");
    while token.len() < 32 {
        token.push('0');
    }
    let created = secrets_manager(
        router,
        "CreateSecret",
        json!({
            "Name": SECRET_NAME,
            "SecretString": SECRET_DOCUMENT,
            "ClientRequestToken": token,
        }),
        case,
    )
    .await;
    string(&created, "ARN", case)
}

/// The task execution role the revision declares. A Fargate revision whose containers configure
/// the `awslogs` driver has to name one, and this account's IAM holds no record for THIS one.
fn execution_role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/secret-json-keys-exec")
}

/// One container definition of the revision: the shared program, the `awslogs` configuration,
/// and the `secrets` entries it takes.
fn container(name: &str, essential: bool, secrets: Value) -> Value {
    json!({
        "name": name,
        "image": IMAGE,
        "essential": essential,
        "command": ["sh", "-c", program()],
        "secrets": secrets,
        "logConfiguration": {
            "logDriver": "awslogs",
            "options": {
                "awslogs-group": LOG_GROUP,
                "awslogs-region": SIGNED_REGION,
                "awslogs-stream-prefix": STREAM_PREFIX,
            },
        },
    })
}

/// The stream the `awslogs` driver delivers one container of one task to:
/// `<prefix>/<container name>/<task id>`, the naming the driver's own `awslogs-stream-prefix`
/// documentation states. Spelled out here rather than imported.
fn stream_of(container_name: &str, task_arn: &str) -> String {
    format!(
        "{STREAM_PREFIX}/{container_name}/{}",
        task_arn.rsplit('/').next().unwrap_or_default()
    )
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

/// The one line `container_name` wrote, read back until it has arrived.
async fn written_line(
    router: &MultiServiceRouter,
    task_arn: &str,
    container_name: &str,
    case: &str,
) -> String {
    let stream = stream_of(container_name, task_arn);
    let read = poll_until(
        case,
        &format!("the line {container_name} writes to be delivered to {stream}"),
        || async { json!(delivered_lines(router, &stream).await) },
        |read| read.as_array().is_some_and(|lines| !lines.is_empty()),
    )
    .await;
    let lines: Vec<String> = read
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|line| line.as_str().map(str::to_string))
        .collect();
    assert_eq!(
        lines.len(),
        1,
        "case {case:?}: expected the one line {container_name} writes in {stream}, got {lines:?}"
    );
    lines[0].clone()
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

/// RULE: each container of one task sees exactly the JSON key its own `secrets` entry selects
/// out of the shared document — nothing of the other keys, and nothing of what a sibling
/// container's entry selected.
#[tokio::test]
async fn each_container_sees_only_the_json_key_its_own_entry_selects() {
    let case = "several containers selecting out of one JSON secret";
    let router = emulator();
    create_cluster(&router, CLUSTER, case).await;
    let (status, created) = logs(
        &router,
        "CreateLogGroup",
        json!({ "logGroupName": LOG_GROUP }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLogGroup to answer 200, got {status} with {created}"
    );
    let secret_arn = create_secret(&router, case).await;

    // The keeper holds the task open while the selecting containers run and exit, and takes no
    // secret of its own: whatever its siblings were given, nothing of it reaches this process.
    let mut containers = vec![container(KEEPER, true, json!([]))];
    for row in ROWS {
        containers.push(container(
            row.container,
            false,
            json!([{
                "name": row.name,
                "valueFrom": format!("{secret_arn}{}", row.selector),
            }]),
        ));
    }
    ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            // A documented Fargate task size: 1024 CPU units, 2048 MiB.
            "cpu": "1024",
            "memory": "2048",
            "executionRoleArn": execution_role_arn(),
            "containerDefinitions": containers,
        }),
        case,
    )
    .await;
    let placed = ok(
        &router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": FAMILY,
            "launchType": "FARGATE",
            "count": 1,
            "networkConfiguration": awsvpc_network_configuration(),
        }),
        case,
    )
    .await;
    let tasks = list(&placed, "tasks", case);
    assert!(
        list(&placed, "failures", case).is_empty(),
        "case {case:?}: expected the placement to report no failure, got {placed}"
    );
    let task_arn = string(
        tasks
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: expected one placed task, got {placed}")),
        "taskArn",
        case,
    );

    // Every reference resolves, so the task comes up and its containers run their programs: a
    // launch whose references resolved to nothing would never report RUNNING at all.
    let running = poll_until(
        case,
        &format!("the task to reach {RUNNING}"),
        || describe(&router, &task_arn, case),
        // A task that STOPPED is settled too: the poll ends on it so the assertion below
        // reports that stop rather than timing out on it.
        |task| task["lastStatus"] == json!(RUNNING) || task["lastStatus"] == json!(STOPPED),
    )
    .await;
    assert_eq!(
        string(&running, "lastStatus", case),
        RUNNING,
        "case {case:?}: expected the task to be {RUNNING}, got {running}"
    );

    // What each selecting container really saw, read out of its own stream.
    for row in ROWS {
        let row_case = format!("{case}: {}", row.case);
        let row_case = row_case.as_str();
        let line = written_line(&router, &task_arn, row.container, row_case).await;
        assert_eq!(
            line,
            row.expected_line(),
            "case {row_case:?}: expected {} to report only its own key, got {line:?}",
            row.container
        );
    }

    // The negative control: a container of the same task that references no secret at all is
    // given none of the values its siblings were given.
    let keeper_case = format!("{case}: a container of the same task referencing no secret");
    let keeper_case = keeper_case.as_str();
    let keeper_line = written_line(&router, &task_arn, KEEPER, keeper_case).await;
    assert_eq!(
        keeper_line,
        reported_line(&[]),
        "case {keeper_case:?}: expected {KEEPER} to hold none of the keys, got {keeper_line:?}"
    );

    // Each selecting container's program ran to COMPLETION: its exit status is what the task
    // reports for it, and nothing it did ended the task its keeper holds open.
    let settled = poll_until(
        case,
        "every selecting container to report the status its program ended with",
        || describe(&router, &task_arn, case),
        |task| {
            ROWS.iter().all(|row| {
                task["containers"]
                    .as_array()
                    .and_then(|containers| {
                        containers
                            .iter()
                            .find(|container| container["name"] == json!(row.container))
                    })
                    .is_some_and(|container| container["exitCode"].is_i64())
            })
        },
    )
    .await;
    for row in ROWS {
        let row_case = format!("{case}: {}", row.case);
        let row_case = row_case.as_str();
        let container = container_of(&settled, row.container, row_case);
        assert_eq!(
            present_count(&container, "exitCode", row_case),
            Some(0),
            "case {row_case:?}: expected the container's program to end successfully, got \
             {container}"
        );
    }
    assert_eq!(
        string(&settled, "lastStatus", case),
        RUNNING,
        "case {case:?}: a non-essential container's exit ends no task, got {settled}"
    );
}
