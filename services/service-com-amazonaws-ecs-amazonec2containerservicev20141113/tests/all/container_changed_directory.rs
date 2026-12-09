// SPDX-License-Identifier: CC0-1.0

//! The DIRECTORY a container's program is working in, and what changing it does to everything
//! the program does next.
//!
//! The rule under test, over the whole class rather than one program:
//!
//! > `ContainerDefinition$command` is "the command that's passed to the container", and a shell
//! > program it carries may change where it is working: POSIX words `cd` as "change the working
//! > directory", with the operand resolved against the directory the session is in now, `-`
//! > changing back to the one before it and writing it, and an invocation with no operand
//! > changing to the directory `HOME` names ("if no directory operand is given and the HOME
//! > environment variable is set to a non-empty value, the cd utility shall behave as if the
//! > directory named in the HOME variable was specified"). The change holds for the REST of the
//! > program: a relative path it names afterwards resolves there, `pwd` writes that directory,
//! > and a server it starts with no directory of its own serves it. An operand naming a path
//! > the container holds a FILE at is no directory, so the utility writes its own sentence and
//! > answers a FAILING status — which is what stops an `&&` chain written after it.
//!
//! Why it matters: `cd <dir> && exec <server>` is how a container's program puts the document it
//! just wrote under the root its server serves. A session that does not perform `cd` at all ends
//! the chain at it: nothing after it runs, no server is started, and a load balancer forwarding
//! to that task reaches nothing — which is exactly what a client of such a service observes.
//!
//! The rows differ along what the rule generalises over: the FORM of the operand (absolute,
//! relative, `..`, `-`, none at all), what the session then does with the directory (resolves a
//! relative path in it, reports it, starts a server in it), whether the environment publishes a
//! `HOME` for an invocation that names no operand, and whether the operand names a directory, a
//! file, or nothing at all.
//!
//! Everything is driven through the real operations: the revision is registered and the task
//! placed through this service's own API, what the program WROTE is read back through CloudWatch
//! Logs' own `GetLogEvents`, and the server it started is asked through the very records a load
//! balancer resolves a target through (`service_common::served_http_addresses`). Every wait is a
//! poll for the CONDITION.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, cluster_with_capacity, create_cluster, list, logs, ok,
    poll_until, present_count, seed_awsvpc_subnets, string, SIGNED_REGION,
};

/// The log group the containers of the first suite deliver to, and the stream prefix their
/// `awslogs` driver is configured with.
const LOG_GROUP: &str = "/emulator/ecs/changed-directory";
const STREAM_PREFIX: &str = "cd";

/// The one container every revision below declares.
const CONTAINER: &str = "app";

/// The image the containers start from: a distribution image, which is what a revision that runs
/// a program of its own rather than a server the image ships names.
const IMAGE: &str = "public.ecr.aws/amazonlinux/amazonlinux:2023";

/// The status a task whose server is still listening reports.
const RUNNING: &str = "RUNNING";

/// How often a poll looks again, and how long it keeps looking: far past the clock-owed
/// transitions a task takes to start and to stop, so a loaded machine delays a row instead of
/// breaking it. Only the loop's CONDITION ends a wait.
const POLL_INTERVAL: Duration = Duration::from_millis(25);
const POLL_BUDGET: Duration = Duration::from_secs(60);

/// Amazon ECS and CloudWatch Logs over ONE shared engine, holding the subnet an `awsvpc`
/// placement of this suite names.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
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
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    (router, engine)
}

/// The messages CloudWatch Logs holds in `stream`, oldest first.
async fn delivered(router: &MultiServiceRouter, stream: &str) -> Vec<String> {
    let (status, body) = logs(
        router,
        "GetLogEvents",
        json!({
            "logGroupName": LOG_GROUP,
            "logStreamName": stream,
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

/// The stream the `awslogs` driver delivers one container of one task to:
/// `<prefix>/<container name>/<task id>`, spelled out here rather than imported.
fn stream_of(task_arn: &str) -> String {
    let task_id = task_arn.rsplit('/').next().unwrap_or_default();
    format!("{STREAM_PREFIX}/{CONTAINER}/{task_id}")
}

/// One program this suite runs, and what the rule says it leaves behind.
struct Row {
    case: &'static str,
    /// `ContainerDefinition$command`, the program as the revision carries it.
    program: &'static str,
    /// `ContainerDefinition$workingDirectory`, where the row names one of its own.
    working_directory: Option<&'static str>,
    /// `ContainerDefinition$environment`, for a row whose `cd` reads a variable.
    environment: &'static [(&'static str, &'static str)],
    /// The lines its `awslogs` stream must hold, in order.
    delivered: &'static [&'static str],
    /// The status its program ends with, which is the container's `exitCode`.
    exit: i64,
}

const ROWS: &[Row] = &[
    Row {
        case: "an absolute operand is where the session works from then on",
        program: "mkdir -p /srv && cd /srv && pwd",
        working_directory: None,
        environment: &[],
        delivered: &["/srv"],
        exit: 0,
    },
    Row {
        case: "a relative operand walks from the directory the session is in",
        program: "mkdir -p /opt/app && cd /opt && cd app && pwd",
        working_directory: None,
        environment: &[],
        delivered: &["/opt/app"],
        exit: 0,
    },
    Row {
        case: "a `..` operand walks to the directory above",
        program: "mkdir -p /opt/app && cd /opt/app && cd .. && pwd",
        working_directory: None,
        environment: &[],
        delivered: &["/opt"],
        exit: 0,
    },
    Row {
        case: "a relative path named after the change resolves in the new directory",
        program: "mkdir -p /srv && cd /srv && echo written > page && cat /srv/page",
        working_directory: None,
        environment: &[],
        delivered: &["written"],
        exit: 0,
    },
    Row {
        case: "the change holds for a program that started somewhere else",
        program: "mkdir -p /srv && pwd && cd /srv && pwd",
        working_directory: Some("/opt"),
        environment: &[],
        delivered: &["/opt", "/srv"],
        exit: 0,
    },
    Row {
        case: "`-` changes back to the directory before this one and writes it",
        program: "mkdir -p /srv /var/data && cd /srv && cd /var/data && cd - && pwd",
        working_directory: None,
        environment: &[],
        delivered: &["/srv", "/srv"],
        exit: 0,
    },
    Row {
        case: "`-` in a session that has changed nowhere yet is a failure",
        program: "cd - ; pwd",
        working_directory: Some("/opt"),
        environment: &[],
        delivered: &["cd: OLDPWD not set", "/opt"],
        exit: 0,
    },
    Row {
        case: "no operand changes to the directory HOME names",
        program: "mkdir -p /home/app && cd && pwd",
        working_directory: Some("/opt"),
        environment: &[("HOME", "/home/app")],
        delivered: &["/home/app"],
        exit: 0,
    },
    Row {
        case: "no operand and no HOME changes nothing",
        program: "cd && pwd",
        working_directory: Some("/opt"),
        environment: &[],
        delivered: &["/opt"],
        exit: 0,
    },
    Row {
        case: "an operand naming a file is no directory, and the chain after it stops",
        program: "echo page > /holder && cd /holder && echo reached",
        working_directory: None,
        environment: &[],
        delivered: &["cd: /holder: Not a directory"],
        exit: 1,
    },
];

/// RULE: `cd` changes the directory a container's program works in — resolved from where it is
/// now, `-` changing back, no operand changing to `HOME` — and the change holds for everything
/// the program does next; an operand naming a file is refused in the utility's own words with a
/// failing status, which stops the chain written after it.
#[tokio::test]
async fn a_containers_program_works_in_the_directory_it_changed_to() {
    let (router, _engine) = emulator();
    let cluster = "changed-directory";
    cluster_with_capacity(&router, cluster, "a changed working directory").await;
    let (status, body) = logs(
        &router,
        "CreateLogGroup",
        json!({ "logGroupName": LOG_GROUP }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateLogGroup answered {status} with {body}"
    );

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let family = format!("changed-directory-{index}");
        let mut container = json!({
            "name": CONTAINER,
            "image": IMAGE,
            "memory": 128,
            "command": ["sh", "-c", row.program],
            "logConfiguration": {
                "logDriver": "awslogs",
                "options": {
                    "awslogs-group": LOG_GROUP,
                    "awslogs-region": SIGNED_REGION,
                    "awslogs-stream-prefix": STREAM_PREFIX,
                },
            },
        });
        if let Some(directory) = row.working_directory {
            container["workingDirectory"] = json!(directory);
        }
        if !row.environment.is_empty() {
            container["environment"] = json!(row
                .environment
                .iter()
                .map(|(name, value)| json!({ "name": name, "value": value }))
                .collect::<Vec<Value>>());
        }
        let definition = ok(
            &router,
            "RegisterTaskDefinition",
            json!({ "family": &family, "containerDefinitions": [container] }),
            case,
        )
        .await;
        let definition_arn = string(&definition["taskDefinition"], "taskDefinitionArn", case);
        let launched = ok(
            &router,
            "RunTask",
            json!({
                "cluster": cluster,
                "taskDefinition": definition_arn,
                "launchType": "EC2",
            }),
            case,
        )
        .await;
        let tasks = list(&launched, "tasks", case);
        assert_eq!(
            tasks.len(),
            1,
            "case {case:?}: expected RunTask to place one task, got {launched}"
        );
        let task_arn = string(&tasks[0], "taskArn", case);
        let stream = stream_of(&task_arn);

        // The program ends on its own: a wait for the CONDITION — an exit status being
        // reported — and never for a span of the clock.
        let deadline = Instant::now() + POLL_BUDGET;
        let exit_code = loop {
            let described = ok(
                &router,
                "DescribeTasks",
                json!({ "cluster": cluster, "tasks": [&task_arn] }),
                case,
            )
            .await;
            let described_tasks = list(&described, "tasks", case);
            let containers = list(&described_tasks[0], "containers", case);
            if let Some(code) = present_count(&containers[0], "exitCode", case) {
                break code;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the container never reported an exit status, last {described}"
            );
            ::tokio::time::sleep(POLL_INTERVAL).await;
        };
        assert_eq!(
            exit_code, row.exit,
            "case {case:?}: expected the program to exit {}, got {exit_code}",
            row.exit
        );

        // What it WROTE, as the log service holds it: a wait for the CONDITION, because the
        // delivery of the last line and the exit status are two writes.
        let expected: Vec<String> = row
            .delivered
            .iter()
            .map(|line| (*line).to_string())
            .collect();
        let deadline = Instant::now() + POLL_BUDGET;
        loop {
            let held = delivered(&router, &stream).await;
            if held == expected {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected {stream} to hold {expected:?}, got {held:?}"
            );
            ::tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// The cluster the serving suite's tasks run in.
const SERVING_CLUSTER: &str = "changed-directory-serving";

/// What one serving row stands up: where its program writes the document, the port its server
/// listens on, and how the invocation names the directory it serves.
struct Serving {
    case: &'static str,
    family: &'static str,
    /// The directory the document is written in and the server serves.
    root: &'static str,
    port: i32,
    /// The bytes the program writes there, which are the bytes the server answers with.
    body: &'static str,
    /// Whether the invocation names the directory it serves ITSELF (`--directory`), as against
    /// changing into it first and naming none — the form a `cd` decides.
    names_the_directory: bool,
}

const SERVING: &[Serving] = &[
    Serving {
        case: "a program that changes into the directory and names none to the server",
        family: "changed-directory-served",
        root: "/srv",
        port: 8080,
        body: "origin-revision",
        names_the_directory: false,
    },
    Serving {
        case: "a program that changes into another directory and names none",
        family: "changed-directory-served-elsewhere",
        root: "/var/www",
        port: 9000,
        body: "second-revision",
        names_the_directory: true,
    },
];

/// The program one serving row's container runs: it writes the row's bytes as the document the
/// server answers `/` with, and then runs that server in the FOREGROUND — which is what keeps
/// the task running and what answers whatever sends the task traffic.
fn serving_program(row: &Serving) -> String {
    let Serving { root, port, body, .. } = row;
    match row.names_the_directory {
        true => format!(
            "mkdir -p {root} && echo -n {body} > {root}/index.html && \
             exec python3 -m http.server {port} --directory {root}"
        ),
        false => format!(
            "mkdir -p {root} && echo -n {body} > {root}/index.html && cd {root} && \
             exec python3 -m http.server {port}"
        ),
    }
}

/// RULE: the server a container's program starts after changing directory serves THAT directory,
/// so the task's own address answers with the document the program wrote there — the same answer
/// an invocation that names the directory itself gives.
#[tokio::test]
async fn a_server_started_after_a_change_serves_that_directory() {
    let (router, engine) = emulator();
    create_cluster(&router, SERVING_CLUSTER, "the cluster these tasks run in").await;
    // The records a load balancer resolves a target through, which is where a container's
    // server is published.
    let addresses = ::service_common::served_http_addresses::ServedAddresses::of(&*engine)
        .expect("the shared engine vends the records a server is published in");

    for row in SERVING {
        let case = row.case;
        ok(
            &router,
            "RegisterTaskDefinition",
            json!({
                "family": row.family,
                "networkMode": "awsvpc",
                "requiresCompatibilities": ["FARGATE"],
                "cpu": "256",
                "memory": "512",
                "containerDefinitions": [{
                    "name": CONTAINER,
                    "image": IMAGE,
                    "essential": true,
                    "command": ["/bin/sh", "-c", serving_program(row)],
                    "portMappings": [{ "containerPort": row.port, "protocol": "tcp" }],
                }],
            }),
            case,
        )
        .await;
        let placed = ok(
            &router,
            "RunTask",
            json!({
                "cluster": SERVING_CLUSTER,
                "taskDefinition": row.family,
                "count": 1,
                "launchType": "FARGATE",
                "networkConfiguration": awsvpc_network_configuration(),
            }),
            case,
        )
        .await;
        let tasks = list(&placed, "tasks", case);
        assert_eq!(
            tasks.len(),
            1,
            "case {case:?}: expected RunTask to place one task, got {placed}"
        );
        let task_arn = string(&tasks[0], "taskArn", case);

        // The task has to be running its program before anything is asked of it, which is
        // clock-owed, so it is polled for.
        let task = poll_until(
            case,
            "the task to report itself running",
            || {
                let router = &router;
                let task_arn = task_arn.clone();
                async move {
                    let described = ok(
                        router,
                        "DescribeTasks",
                        json!({ "cluster": SERVING_CLUSTER, "tasks": [task_arn] }),
                        case,
                    )
                    .await;
                    list(&described, "tasks", case)
                        .into_iter()
                        .next()
                        .unwrap_or(json!({}))
                }
            },
            |task| task["lastStatus"] == json!(RUNNING) || task["lastStatus"] == json!("STOPPED"),
        )
        .await;
        assert_eq!(
            task["lastStatus"].as_str(),
            Some(RUNNING),
            "case {case:?}: expected the task to be running its program, got {task}"
        );
        let address = list(&task, "attachments", case)
            .iter()
            .flat_map(|attachment| list(attachment, "details", case))
            .find(|detail| detail["name"].as_str() == Some("privateIPv4Address"))
            .and_then(|detail| detail["value"].as_str().map(str::to_string))
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the task to carry its address, got {task}")
            });

        // The cause this suite is here for: the server the program started answers the task's
        // own address with the document it wrote in the directory it serves. The start is
        // clock-owed too, so it is polled for.
        let answered = poll_until(
            case,
            "the container's own server to answer the document it wrote",
            || {
                let answered = addresses.serve(&address, row.port, "GET", "/");
                async move {
                    answered.map_or(json!(null), |answer| {
                        json!({
                            "status": answer.status,
                            "body": String::from_utf8_lossy(&answer.body),
                        })
                    })
                }
            },
            |read| read["status"] == json!(200),
        )
        .await;
        assert_eq!(
            answered["body"].as_str(),
            Some(row.body),
            "case {case:?}: expected the document the program wrote in {}, got {answered}",
            row.root
        );
    }
}
