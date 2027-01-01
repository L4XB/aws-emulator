// SPDX-License-Identifier: CC0-1.0

//! A FARGATE task whose container reads the `Labels` of its own task-metadata document and
//! EXITS on what it found, driven over the wire in the account's own default network.
//!
//! # The rule under test
//!
//! > A task Amazon ECS placed runs its containers, so a container whose program ENDS ends the
//! > task it is essential to: `Task$stopCode` `EssentialContainerExited` is "the task stopped
//! > because an essential container exited", `Container$exitCode` is "the exit code returned
//! > from the container", and the task reaches the terminal `STOPPED` status carrying both —
//! > whichever capacity placed it. What such a program reads about itself at the endpoint
//! > `ECS_CONTAINER_METADATA_URI_V4` names is computed from the same records a client reads
//! > back, so a `Labels` object carries the container's own `dockerLabels` beside the labels
//! > the agent authors itself.
//!
//! # What the rows span
//!
//! WHICH labels the program looks for — every label its own definition declared beside the
//! agent's own three (found), and a label no definition of the task declared (not found) —
//! and the status each reading comes to, one per label so the status NAMES the label that
//! was missing. The placement is the one a caller that created no network of its own gets:
//! a default subnet of the account's own default VPC, read through Amazon EC2's own API,
//! with and without the public address a Fargate task's image fetch travels over — the
//! contrast a reading whose container was never created is read against, since a task that
//! never ran reports no exit status of its own.
//!
//! Nothing is asserted off the store: the program runs inside the emulator, fetches the
//! document with the container's own HTTP client, and the verdict is read back through
//! `DescribeTasks`.

use serde_json::{json, Value};

use crate::ecs_wire::{create_cluster, emulator_with_ec2, list, ok, poll_until, string, ACCOUNT};
use crate::image_pull_placement::{default_subnet, STOPPED};
use crate::task_metadata_readings::METADATA_URI_VARIABLE;

/// The cluster and family of this suite, kept to itself so no other suite's task is placed
/// beside these.
const CLUSTER: &str = "fargatemetadatalabels";
const FAMILY: &str = "fargatemetadatalabelsfamily";

/// The container of that family, and the image it starts from: one held in a PUBLIC
/// registry, which is what the placement below has a path to.
const CONTAINER: &str = "reader";
const IMAGE: &str = "public.ecr.aws/amazonlinux/amazonlinux:2023";

/// The task size a FARGATE revision declares, and the network mode that launch type
/// requires.
const TASK_CPU_UNITS: &str = "256";
const TASK_MEMORY_MIB: &str = "512";

/// The labels this container's definition declares.
const DECLARED_LABELS: &[(&str, &str)] = &[
    ("org.example.tier", "backend"),
    ("org.example.build", "b-7f3a"),
];

/// The three labels the AGENT authors for a container it created, whose values come from the
/// task definition and the running task — the keys the task metadata endpoint version 4
/// publishes them under.
const CONTAINER_NAME_LABEL: &str = "com.amazonaws.ecs.container-name";
const TASK_DEFINITION_FAMILY_LABEL: &str = "com.amazonaws.ecs.task-definition-family";
const TASK_DEFINITION_VERSION_LABEL: &str = "com.amazonaws.ecs.task-definition-version";

/// Whether the placement is given the public address a Fargate task's image fetch travels
/// over — `AwsVpcConfiguration$assignPublicIp`, which is what the internet gateway of the
/// account's own default VPC carries traffic for.
const PUBLIC_ADDRESS_ASSIGNED: &str = "ENABLED";
const PUBLIC_ADDRESS_WITHHELD: &str = "DISABLED";

/// The `TaskStopCode` member for a task that failed BEFORE its containers started, which a
/// launch whose image cannot be fetched earns.
const TASK_FAILED_TO_START: &str = "TaskFailedToStart";

/// The status the program exits with having found every label it looked for.
const EVERY_LABEL_FOUND_STATUS: i64 = 0;

/// The status the program exits with for the FIRST label it did not find: one per label it
/// looks for, counting from here, so the status names WHICH label was missing.
const FIRST_MISSING_LABEL_STATUS: i64 = 11;

/// A label no definition of this task declares, which a reading that looks for it does not
/// find.
const ABSENT_LABEL: &str = "org.example.absent";

/// One row: the labels one run's program looks for, where that run is placed, and the verdict
/// its task comes to.
struct Row {
    case: &'static str,
    /// What the program looks for in its own `Labels`, in the order it looks.
    wanted: Vec<String>,
    /// Whether the placement is given the public address its image fetch travels over.
    assign_public_ip: &'static str,
    /// The `Task$stopCode` the task reaches.
    stop_code: &'static str,
    /// The status its container reports — `None` for a container that was never created,
    /// which reports none.
    exit_code: Option<i64>,
}

/// The program the container runs: it fetches its own metadata document with the container's
/// own HTTP client and looks in it for each label it was told to find, exiting with that
/// label's own status at the first one that is not there and [`EVERY_LABEL_FOUND_STATUS`]
/// once it has found them all.
fn label_reading_program(wanted: &[String]) -> String {
    let uri = format!("${METADATA_URI_VARIABLE}");
    let mut lines = vec![format!("DOC=$(curl -s {uri})")];
    for (index, label) in wanted.iter().enumerate() {
        let status = FIRST_MISSING_LABEL_STATUS + index as i64;
        lines.push(format!("echo \"$DOC\" | grep -q '{label}' || exit {status}"));
    }
    lines.push(format!("exit {EVERY_LABEL_FOUND_STATUS}"));
    lines.join("; ")
}

/// The `TaskStopCode` member for a task whose essential container ended
/// (`smithy_query(query="shape",shape="TaskStopCode")` -> EssentialContainerExited,
/// InfrastructureHealth, ServiceSchedulerInitiated, SpotInterruption, TaskFailedToStart,
/// TerminationNotice, UserInitiated): "The task stopped because an essential container
/// exited".
const ESSENTIAL_CONTAINER_EXITED: &str = "EssentialContainerExited";

/// RULE: a container's program reads those labels at the endpoint and EXITS on what it found,
/// so the task it is essential to reaches `STOPPED` with `EssentialContainerExited` and the
/// status that reading came to — which is how a label-driven program reports its own verdict —
/// while a launch whose image could not be fetched reaches that terminal status too, reporting
/// the stop code of a task that failed to start and no exit status at all.
#[tokio::test]
async fn a_fargate_container_stops_its_task_with_the_status_its_labels_came_to() {
    let router = emulator_with_ec2();
    let case = "a Fargate task whose container reads its own labels";
    create_cluster(&router, CLUSTER, case).await;
    let registered = ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": TASK_CPU_UNITS,
            "memory": TASK_MEMORY_MIB,
            "executionRoleArn": format!("arn:aws:iam::{ACCOUNT}:role/ecs-execution"),
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "essential": true,
                "command": ["sh", "-c", "sleep infinity"],
                "dockerLabels": Value::Object(
                    DECLARED_LABELS
                        .iter()
                        .map(|(key, value)| ((*key).to_string(), Value::from(*value)))
                        .collect(),
                ),
            }],
        }),
        case,
    )
    .await;
    let definition_arn = string(&registered["taskDefinition"], "taskDefinitionArn", case);
    let revision = definition_arn
        .rsplit(':')
        .next()
        .unwrap_or_default()
        .to_string();
    // The placement a caller that created no network of its own launches into, with the
    // public address an internet gateway's route carries traffic for.
    let subnet = default_subnet(&router, case).await;

    let every_label: Vec<String> = DECLARED_LABELS
        .iter()
        .map(|(key, _)| (*key).to_string())
        .chain([
            CONTAINER_NAME_LABEL.to_string(),
            TASK_DEFINITION_FAMILY_LABEL.to_string(),
            // The version label is looked for with the VALUE this family's revision gives it,
            // so a reading that found it found the revision the task really runs.
            format!("{TASK_DEFINITION_VERSION_LABEL}\":\"{revision}"),
        ])
        .collect();
    let mut absent = every_label.clone();
    absent.push(ABSENT_LABEL.to_string());
    // The rows: what the program looks for, where it is placed, and the verdict the task
    // comes to.
    let rows: Vec<Row> = vec![
        Row {
            case: "every label the definition declared, beside the agent's own",
            wanted: every_label.clone(),
            assign_public_ip: PUBLIC_ADDRESS_ASSIGNED,
            stop_code: ESSENTIAL_CONTAINER_EXITED,
            exit_code: Some(EVERY_LABEL_FOUND_STATUS),
        },
        Row {
            case: "a label no definition of the task declared, looked for last",
            assign_public_ip: PUBLIC_ADDRESS_ASSIGNED,
            stop_code: ESSENTIAL_CONTAINER_EXITED,
            exit_code: Some(FIRST_MISSING_LABEL_STATUS + absent.len() as i64 - 1),
            wanted: absent,
        },
        Row {
            case: "a label no definition of the task declared, looked for first",
            wanted: [ABSENT_LABEL.to_string()]
                .into_iter()
                .chain(every_label.clone())
                .collect(),
            assign_public_ip: PUBLIC_ADDRESS_ASSIGNED,
            stop_code: ESSENTIAL_CONTAINER_EXITED,
            exit_code: Some(FIRST_MISSING_LABEL_STATUS),
        },
        // The CONTRAST: the same reading placed where the image cannot be fetched at all —
        // "if you don't specify an IP address ... the task won't have access to the internet"
        // — so no container of it was created, it reports no exit code, and the verdict it
        // reaches instead names the launch that failed.
        Row {
            case: "the same reading placed with no path to the registry",
            wanted: every_label,
            assign_public_ip: PUBLIC_ADDRESS_WITHHELD,
            stop_code: TASK_FAILED_TO_START,
            exit_code: None,
        },
    ];

    for Row {
        case: row,
        wanted,
        assign_public_ip,
        stop_code,
        exit_code,
    } in rows
    {
        let launched = ok(
            &router,
            "RunTask",
            json!({
                "cluster": CLUSTER,
                "taskDefinition": FAMILY,
                "count": 1,
                "launchType": "FARGATE",
                "networkConfiguration": {
                    "awsvpcConfiguration": {
                        "subnets": [subnet.clone()],
                        "securityGroups": ["sg-0123456789abcdef0"],
                        "assignPublicIp": assign_public_ip,
                    },
                },
                "overrides": {
                    "containerOverrides": [{
                        "name": CONTAINER,
                        "command": ["sh", "-c", label_reading_program(&wanted)],
                    }],
                },
            }),
            row,
        )
        .await;
        let task_arn = string(&list(&launched, "tasks", row)[0], "taskArn", row);
        let settled = poll_until(
            row,
            "the task to stop with the status its container's program exited with",
            || {
                ok(
                    &router,
                    "DescribeTasks",
                    json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
                    row,
                )
            },
            |body| body["tasks"][0]["lastStatus"].as_str() == Some(STOPPED),
        )
        .await;
        let task = settled["tasks"][0].clone();
        assert_eq!(
            task["stopCode"],
            json!(stop_code),
            "case {row:?}: expected the task to stop as {stop_code}, got {task}"
        );
        // The container the verdict belongs to, found by NAME: a row whose expected status is
        // "none at all" must still be read off that container's own entry, not off a task that
        // reports no container.
        let container = list(&task, "containers", row)
            .into_iter()
            .find(|container| container["name"] == json!(CONTAINER))
            .unwrap_or_else(|| {
                panic!("case {row:?}: expected the task to report its container, got {task}")
            });
        assert_eq!(
            container["exitCode"],
            exit_code.map_or(Value::Null, Value::from),
            "case {row:?}: expected the container to report the exit status {exit_code:?}, got \
             {container}"
        );
    }
}
