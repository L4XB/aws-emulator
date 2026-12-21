// SPDX-License-Identifier: CC0-1.0

//! The two container-runtime API versions a registered revision requires for the CALL Amazon
//! ECS makes to create its containers, driven end to end over the shared wire harness in
//! [`crate::ecs_wire`] and read back through BOTH projections of the stored revision
//! (`RegisterTaskDefinition` and `DescribeTaskDefinition`), so a list rendered off the request
//! rather than off the record shows up as a difference between them.
//!
//! The rules under test:
//!
//! > 1. `TaskDefinition$requiresAttributes` ("The container instance attributes required by
//! >    your task") carries the container-runtime API version the CONTAINER-CREATE call
//! >    Amazon ECS makes for a task's containers is served at for EVERY revision, whatever it
//! >    declares and whichever network mode it runs in — once, beside the capability each
//! >    feature of the revision needs. A revision that declares no such feature reads back
//! >    with that attribute alone.
//! > 2. A container the agent PROBES (`ContainerDefinition$healthCheck` "maps to
//! >    `HealthCheck` in the docker container create command") needs the API version that
//! >    carries the probe it is created with beside the capability the agent publishes for
//! >    probing at all — the same version a container whose start or stop waits on another
//! >    container of the task needs, derived once per revision and reported last.
//!
//! The rows span what the rules generalise over: every value of the `NetworkMode` enum plus
//! the registration that declares none, the launch types a registration pins, how MANY
//! containers the revision declares, which of them is probed, and the other features of the
//! same revision that contribute versions of their own — so the ORDER and the ONE-ENTRY-PER
//! -VERSION rule are read too. The capability names are spelled out here rather than imported,
//! so a wrong name in the implementation cannot make a test pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{list, ok, service};

/// An image Amazon ECR Public serves to anyone, so no row needs a pull capability.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The Amazon ECS container-agent capability names this suite asserts on, as the agent
/// publishes them (Amazon ECS Developer Guide, the attributes a registered agent reports).
const DOCKER_1_18: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.18";
const DOCKER_1_21: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.21";
const DOCKER_1_24: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.24";
const DOCKER_1_29: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.29";
const CONTAINER_HEALTH_CHECK: &str = "ecs.capability.container-health-check";
const CONTAINER_ORDERING: &str = "ecs.capability.container-ordering";
const CONTAINER_RESTART_POLICY: &str = "ecs.capability.container-restart-policy";
const TASK_ENI: &str = "ecs.capability.task-eni";

/// A Fargate task size, from `RegisterTaskDefinition$memory`'s documented cpu/memory pairs, for
/// the rows whose task runs with an interface of its own.
const TASK_CPU: &str = "512";
/// See [`TASK_CPU`].
const TASK_MEMORY: &str = "1024";

/// One container: the members every row carries, plus what the row declares.
fn container(name: &str, declared: Value) -> Value {
    let mut definition = json!({ "name": name, "image": IMAGE, "memory": 128 });
    crate::ecs_wire::with_members(&mut definition, declared);
    definition
}

/// The `name` of every attribute a projection's `requiresAttributes` carries, in the order it
/// reports them, and the empty list where the member is ABSENT.
fn required_attributes(definition: &Value, case: &str) -> Vec<String> {
    list(definition, "requiresAttributes", case)
        .iter()
        .map(|attribute| {
            attribute["name"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a named attribute, got {attribute}")
                })
                .to_string()
        })
        .collect()
}

/// Register `request` under `family` and read the revision back, answering both projections of
/// the same stored revision.
async fn register_and_read(
    router: &MultiServiceRouter,
    family: &str,
    mut request: Value,
    case: &str,
) -> Vec<(&'static str, Value)> {
    request["family"] = json!(family);
    let registered = ok(router, "RegisterTaskDefinition", request, case).await;
    let described = ok(
        router,
        "DescribeTaskDefinition",
        json!({ "taskDefinition": family }),
        case,
    )
    .await;
    vec![
        (
            "RegisterTaskDefinition",
            registered["taskDefinition"].clone(),
        ),
        ("DescribeTaskDefinition", described["taskDefinition"].clone()),
    ]
}

/// One row: what the registration declares beyond its family, and the WHOLE list of attributes
/// the revision it stores requires, in order.
struct Row {
    case: &'static str,
    /// The registration body, without `family`.
    request: fn() -> Value,
    expected: &'static [&'static str],
}

/// A single container declaring nothing an instance has to publish a capability for.
fn plain_bridge() -> Value {
    json!({ "networkMode": "bridge", "containerDefinitions": [container("app", json!({}))] })
}

/// The same registration with no `networkMode` member at all ("If no network mode is
/// specified, the default is `bridge`").
fn plain_default_mode() -> Value {
    json!({ "containerDefinitions": [container("app", json!({}))] })
}

/// A task attached to the instance's own network stack.
fn plain_host() -> Value {
    json!({ "networkMode": "host", "containerDefinitions": [container("app", json!({}))] })
}

/// A task with no external connectivity.
fn plain_none() -> Value {
    json!({ "networkMode": "none", "containerDefinitions": [container("app", json!({}))] })
}

/// A task allocated an elastic network interface of its own, pinned to Fargate.
fn plain_awsvpc_fargate() -> Value {
    json!({
        "networkMode": "awsvpc",
        "cpu": TASK_CPU,
        "memory": TASK_MEMORY,
        "requiresCompatibilities": ["FARGATE"],
        "containerDefinitions": [container("app", json!({}))],
    })
}

/// Three containers, none of which declares a feature: the version is reported once for the
/// revision, not once per container.
fn three_plain_containers() -> Value {
    json!({
        "networkMode": "bridge",
        "containerDefinitions": [
            container("app", json!({})),
            container("sidecar", json!({})),
            container("logger", json!({})),
        ],
    })
}

/// A container setting a namespaced kernel parameter of its own IPC namespace, which needs a
/// LATER version of the same API — both entries are reported, one per version.
fn system_control() -> Value {
    json!({
        "networkMode": "bridge",
        "containerDefinitions": [container(
            "app",
            json!({ "systemControls": [{ "namespace": "kernel.shmmax", "value": "68719476736" }] }),
        )],
    })
}

/// A container the agent may restart in place, which needs its own capability beside the
/// version.
fn restart_policy() -> Value {
    json!({
        "networkMode": "bridge",
        "containerDefinitions": [container(
            "app",
            json!({ "restartPolicy": { "enabled": true, "restartAttemptPeriod": 60 } }),
        )],
    })
}

const ROWS: &[Row] = &[
    Row {
        case: "bridge, with no feature declared",
        request: plain_bridge,
        expected: &[DOCKER_1_21],
    },
    Row {
        case: "no networkMode member at all",
        request: plain_default_mode,
        expected: &[DOCKER_1_21],
    },
    Row {
        case: "host, whose task uses the instance's own network stack",
        request: plain_host,
        expected: &[DOCKER_1_21, DOCKER_1_18],
    },
    Row {
        case: "none, whose task has no external connectivity",
        request: plain_none,
        expected: &[DOCKER_1_21],
    },
    Row {
        case: "awsvpc pinned to Fargate, whose task has an interface of its own",
        request: plain_awsvpc_fargate,
        expected: &[DOCKER_1_21, DOCKER_1_18, TASK_ENI],
    },
    Row {
        case: "three containers declaring nothing report the version once",
        request: three_plain_containers,
        expected: &[DOCKER_1_21],
    },
    Row {
        case: "a namespaced kernel parameter, which needs a later version of the same API",
        request: system_control,
        expected: &[DOCKER_1_24, DOCKER_1_21],
    },
    Row {
        case: "a container the agent may restart in place",
        request: restart_policy,
        expected: &[CONTAINER_RESTART_POLICY, DOCKER_1_21],
    },
];

/// RULE 1: every revision requires the version its containers are created through, once,
/// beside what its own features need — and a revision that declares no feature requires that
/// one attribute alone.
#[tokio::test]
async fn every_revision_requires_the_container_create_api_version() {
    let router = service();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let family = format!("createcap{index}");
        for (source, definition) in
            register_and_read(&router, &family, (row.request)(), case).await
        {
            let actual = required_attributes(&definition, case);
            assert_eq!(
                actual, row.expected,
                "case {case:?}: {source} expected requiresAttributes {:?}, got {actual:?} in \
                 {definition}",
                row.expected
            );
            let carried = actual
                .iter()
                .filter(|name| name.as_str() == DOCKER_1_21)
                .count();
            assert_eq!(
                carried, 1,
                "case {case:?}: {source} expected exactly one {DOCKER_1_21} entry, got \
                 {carried} in {definition}"
            );
        }
    }
}

/// One row of the probe table: which containers declare a probe or a wait, and the WHOLE list
/// the revision requires.
struct ProbeRow {
    case: &'static str,
    containers: fn() -> Value,
    expected: &'static [&'static str],
}

/// A container that declares nothing: no probe, no wait.
fn unprobed() -> Value {
    json!([container("app", json!({}))])
}

/// A probed container, the shape's required `command` and nothing else.
fn probed() -> Value {
    json!([container(
        "app",
        json!({ "healthCheck": { "command": ["CMD-SHELL", "exit 0"] } }),
    )])
}

/// A probed container whose probe also carries the grace period before a failure counts
/// (`HealthCheck$startPeriod`), which asks for no further version.
fn probed_with_start_period() -> Value {
    json!([container(
        "app",
        json!({
            "healthCheck": {
                "command": ["CMD-SHELL", "exit 0"],
                "interval": 30,
                "timeout": 5,
                "retries": 3,
                "startPeriod": 60,
            },
        }),
    )])
}

/// Two probed containers: the version is reported once for the revision.
fn two_probed() -> Value {
    json!([
        container(
            "app",
            json!({ "healthCheck": { "command": ["CMD-SHELL", "exit 0"] } }),
        ),
        container(
            "sidecar",
            json!({ "healthCheck": { "command": ["CMD-SHELL", "exit 0"] } }),
        ),
    ])
}

/// A probed container and one whose start waits for it: two features needing the same version.
fn probed_and_waiting() -> Value {
    json!([
        container(
            "db",
            json!({ "healthCheck": { "command": ["CMD-SHELL", "exit 0"] } }),
        ),
        container(
            "app",
            json!({ "dependsOn": [{ "containerName": "db", "condition": "HEALTHY" }] }),
        ),
    ])
}

const PROBE_ROWS: &[ProbeRow] = &[
    ProbeRow {
        case: "a container that is neither probed nor waited on",
        containers: unprobed,
        expected: &[DOCKER_1_21],
    },
    ProbeRow {
        case: "a probed container",
        containers: probed,
        expected: &[CONTAINER_HEALTH_CHECK, DOCKER_1_21, DOCKER_1_29],
    },
    ProbeRow {
        case: "a probe that also carries its grace period",
        containers: probed_with_start_period,
        expected: &[CONTAINER_HEALTH_CHECK, DOCKER_1_21, DOCKER_1_29],
    },
    ProbeRow {
        case: "two probed containers report the version once",
        containers: two_probed,
        expected: &[CONTAINER_HEALTH_CHECK, DOCKER_1_21, DOCKER_1_29],
    },
    ProbeRow {
        case: "a probed container and one that waits for it to pass",
        containers: probed_and_waiting,
        expected: &[
            CONTAINER_HEALTH_CHECK,
            CONTAINER_ORDERING,
            DOCKER_1_21,
            DOCKER_1_29,
        ],
    },
];

/// RULE 2: a revision that declares a probe requires the version that carries it, once and
/// last, and a revision that declares none requires no such version.
#[tokio::test]
async fn a_probed_container_requires_the_api_version_that_carries_its_probe() {
    let router = service();

    for (index, row) in PROBE_ROWS.iter().enumerate() {
        let case = row.case;
        let family = format!("probecap{index}");
        let request = json!({
            "networkMode": "bridge",
            "containerDefinitions": (row.containers)(),
        });
        for (source, definition) in register_and_read(&router, &family, request, case).await {
            let actual = required_attributes(&definition, case);
            assert_eq!(
                actual, row.expected,
                "case {case:?}: {source} expected requiresAttributes {:?}, got {actual:?} in \
                 {definition}",
                row.expected
            );
        }
    }
}
