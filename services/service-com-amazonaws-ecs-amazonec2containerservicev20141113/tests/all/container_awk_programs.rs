// SPDX-License-Identifier: CC0-1.0

//! What a container's program computes with `awk`, and the status that computation gives the
//! container.
//!
//! The rule under test, over the whole class rather than one request:
//!
//! > A container's program is performed by the session this emulator runs a task's command in,
//! > and every utility whose whole effect is inside that session — one input read, its own
//! > streams written, a status answered — is performed in process; `awk`, "the pattern-action
//! > language specialized for textual data manipulation", is one of them. So a program that
//! > computes with `awk` writes what its program computed, `Container$exitCode` is "the exit code
//! > returned from the container" for that program as for any other, and the essential container's
//! > exit stops the task.
//!
//! The rows differ along what the rule generalises over: WHERE the one input comes from (the stage
//! before it in a pipeline, a file of the container's own filesystem, no input at all), WHICH form
//! the invocation takes (`awk program`, `-F ERE`, `-v assignment`, a `BEGIN` action, and the
//! `-f progfile` form that carries the program in a file), and WHAT the program computes (a field
//! of a record, the field count, arithmetic over a field, text a surrounding `test` compares). The
//! invocation forms come from POSIX's `awk` — `awk [-F ERE] [-v assignment]… program [operand…]`
//! and `awk [-F ERE] [-v assignment]… -f progfile… [operand…]`.
//!
//! One row is the measurement a client sizes ephemeral storage with: `df -k /` piped through
//! `awk`, which reports the storage the task's placement gave it. Those rows differ along the
//! size asked for — none, each published bound of `EphemeralStorage$sizeInGiB` ("The minimum
//! supported value is 21 GiB and the maximum supported value is 200 GiB") and one between them —
//! so a measurement reported by a single row cannot stand in for the rest. The REFUSAL of a size
//! outside those bounds is the registration's, and is tabled by
//! `crate::task_override_and_size_validation`; what this suite adds is the measurement taken
//! INSIDE the container.
//!
//! Nothing here reaches into the state struct: every value asserted is read back through
//! `DescribeTasks`, and every wait is a poll for the CONDITION rather than for a span.
//!
//! The second test is the other half of the same rule: the session performs only what the
//! interpreter's own bounds admit, so a program outside them — by its shape, its size or its
//! reach — is one this container did not run, and the container claims NOTHING about it rather
//! than anything the payload asked for.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, container_of, create_cluster, list, ok, poll_until,
    present_count, service, string,
};

/// The cluster every row's task runs in.
const CLUSTER: &str = "containerawk";

/// The image every row's container declares.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The one container of every row's task.
const CONTAINER: &str = "probe";

/// The ephemeral storage, in GiB, a Fargate task is given when its revision expands none:
/// `TaskEphemeralStorage$sizeInGiB`, "the minimum supported value is `20` GiB", which
/// `EphemeralStorage` is what "expand[s] ... beyond the default amount" of.
const DEFAULT_STORAGE_GIB: i64 = 20;

/// The published bounds of `EphemeralStorage$sizeInGiB` ("The minimum supported value is 21 GiB
/// and the maximum supported value is 200 GiB"), and a size between them — the one the recorded
/// probe asks for.
const MIN_STORAGE_GIB: i64 = 21;
const MID_STORAGE_GIB: i64 = 50;
const MAX_STORAGE_GIB: i64 = 200;

/// The program that MEASURES the filesystem the container writes on: `df` reports it in
/// 1024-byte blocks and the `awk` program converts that count to the gibibytes the member is
/// sized in, which the program then exits with.
const MEASURE: &str = r#"exit $(df -k / | awk 'NR==2 {print int($2/1048576)}')"#;

/// One row: the revision it registers, the program its container runs, the ephemeral storage the
/// revision asks for, and the status that program must end with.
struct Row {
    case: &'static str,
    family: &'static str,
    /// The program the container runs under a shell.
    program: &'static str,
    /// `TaskDefinition$ephemeralStorage.sizeInGiB`, when the row expands it.
    storage_gib: Option<i64>,
    /// The status the program ends with, which is what the container reports.
    exit_status: i64,
}

/// The rows, each its own task-definition family and its own standalone task.
const ROWS: &[Row] = &[
    Row {
        case: "a measurement of a storage between the published bounds",
        family: "awkmeasuremid",
        program: MEASURE,
        storage_gib: Some(MID_STORAGE_GIB),
        exit_status: MID_STORAGE_GIB,
    },
    Row {
        case: "a measurement of the storage a task that expands none is given",
        family: "awkmeasuredefault",
        program: MEASURE,
        storage_gib: None,
        exit_status: DEFAULT_STORAGE_GIB,
    },
    Row {
        case: "a measurement of the smallest storage the member admits",
        family: "awkmeasuremin",
        program: MEASURE,
        storage_gib: Some(MIN_STORAGE_GIB),
        exit_status: MIN_STORAGE_GIB,
    },
    Row {
        case: "a measurement of the largest storage the member admits",
        family: "awkmeasuremax",
        program: MEASURE,
        storage_gib: Some(MAX_STORAGE_GIB),
        exit_status: MAX_STORAGE_GIB,
    },
    Row {
        case: "the fields of a record read off the stage before it in a pipeline",
        family: "awkfieldcount",
        program: "exit $(echo 'alpha beta gamma' | awk '{print NF}')",
        storage_gib: None,
        exit_status: 3,
    },
    Row {
        case: "a field separator the invocation states",
        family: "awkseparator",
        program: "exit $(echo 'a:b:c:d' | awk -F: '{print NF}')",
        storage_gib: None,
        exit_status: 4,
    },
    Row {
        case: "a value the invocation assigns, read by a program with no input at all",
        family: "awkassignment",
        program: "exit $(awk -v asked=37 'BEGIN {print asked}')",
        storage_gib: None,
        exit_status: 37,
    },
    Row {
        case: "a field of a record read out of a file of the container's own filesystem",
        family: "awkfileoperand",
        program: "echo '11 23' > /tmp/record; exit $(awk '{print $2}' /tmp/record)",
        storage_gib: None,
        exit_status: 23,
    },
    Row {
        case: "a program carried in a file of the container's own filesystem",
        family: "awkprogramfile",
        program: "echo '{print $3}' > /tmp/program; \
                  exit $(echo '5 7 29' | awk -f /tmp/program)",
        storage_gib: None,
        exit_status: 29,
    },
    Row {
        case: "the TEXT a program wrote, compared by the program around it",
        family: "awktextoutput",
        program: "if [ \"$(echo 'left right' | awk '{print $2}')\" = right ]; then exit 17; \
                  else exit 1; fi",
        storage_gib: None,
        exit_status: 17,
    },
];

/// Register one row's Fargate revision and place one standalone task of it, answering the task's
/// ARN.
async fn place(router: &MultiServiceRouter, row: &Row) -> String {
    place_program(router, row.family, row.program, row.storage_gib, row.case).await
}

/// [`place`] for a program built at run time rather than written as a row's own word.
async fn place_program(
    router: &MultiServiceRouter,
    family: &str,
    program: &str,
    storage_gib: Option<i64>,
    case: &str,
) -> String {
    let mut definition = json!({
        "family": family,
        "networkMode": "awsvpc",
        "requiresCompatibilities": ["FARGATE"],
        // A documented Fargate task size: 256 CPU units, 512 MiB.
        "cpu": "256",
        "memory": "512",
        "containerDefinitions": [{
            "name": CONTAINER,
            "image": IMAGE,
            "essential": true,
            "command": ["sh", "-c", program],
        }],
    });
    if let Some(size) = storage_gib {
        definition["ephemeralStorage"] = json!({ "sizeInGiB": size });
    }
    ok(router, "RegisterTaskDefinition", definition, case).await;
    let placed = ok(
        router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": family,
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

/// RULE: a container's program computes with `awk` over its one input, and the status that
/// program ends with is the container's own `exitCode` — so a program that measures the
/// filesystem it writes on reports the ephemeral storage the task's placement gave it.
#[tokio::test]
async fn a_container_program_computes_with_awk_and_exits_with_what_it_computed() {
    let router = service();
    create_cluster(&router, CLUSTER, "the cluster every row's task runs in").await;

    // Every row's task is placed up front, so each row's own waits run beside the others rather
    // than one row's after another's.
    let mut placed: Vec<String> = Vec::new();
    for row in ROWS {
        placed.push(place(&router, row).await);
    }

    for (row, task_arn) in ROWS.iter().zip(&placed) {
        let case = row.case;
        let task = poll_until(
            case,
            "the task to stop",
            || describe(&router, task_arn, case),
            |task| task["lastStatus"] == json!("STOPPED"),
        )
        .await;

        let container = container_of(&task, CONTAINER, case);
        assert_eq!(
            container["exitCode"],
            json!(row.exit_status),
            "case {case:?}: expected the container to report the status its own program \
             computed ({}), got {container}",
            row.exit_status
        );

        // The storage the program measured is the storage the task reports holding: one amount,
        // observed from inside the container and from the control plane.
        let reported = row.storage_gib.unwrap_or(DEFAULT_STORAGE_GIB);
        assert_eq!(
            task["ephemeralStorage"]["sizeInGiB"],
            json!(reported),
            "case {case:?}: expected the task to report the ephemeral storage its placement \
             gave it ({reported}), got {task}"
        );
    }
}

/// How many statements a program needs to carry more PARTS than one run evaluates, and how many
/// to carry more TEXT than one invocation may: both are the interpreter's own ceilings, far
/// below anything a command line is written with, and a row below passes each of them. The
/// counts are deliberately well past them so no row sits on a boundary.
const PARTS_PAST_THE_CEILING: usize = 400;
const STATEMENTS_PAST_THE_TEXT_CEILING: usize = 1_000;

/// One statement the payloads above repeat: the shortest thing a program can be made of more of.
const ONE_STATEMENT: &str = "print 1;";

/// The payloads that are OUTSIDE what one run may do: a program the interpreter runs none of
/// because of the shape it has, the parts it carries or the text it is written in, and the three
/// ways a program would reach THIS PROCESS — running a command of the host, reading a file of it,
/// and naming the array its environment is published through.
///
/// Each is a program a caller could put in a task definition, so each is answered by the run
/// claiming NOTHING about the container rather than by anything the payload asked for.
fn refused_payloads() -> Vec<(&'static str, String, String)> {
    vec![
        (
            "an iteration form, which a run performs none of",
            "awkloop".to_string(),
            "awk 'BEGIN { while (1) { n = n + 1 } }'".to_string(),
        ),
        (
            "a program carrying more parts than one run evaluates",
            "awkparts".to_string(),
            format!(
                "awk 'BEGIN {{ {} }}'",
                ONE_STATEMENT.repeat(PARTS_PAST_THE_CEILING)
            ),
        ),
        (
            "a program longer than one invocation may carry",
            "awktext".to_string(),
            format!(
                "awk 'BEGIN {{ {} }}'",
                ONE_STATEMENT.repeat(STATEMENTS_PAST_THE_TEXT_CEILING)
            ),
        ),
        (
            "a program that would run a command of the host",
            "awksystem".to_string(),
            "awk 'BEGIN { system(\"true\") }'".to_string(),
        ),
        (
            "a program that would read a file of the host",
            "awkgetline".to_string(),
            "awk 'BEGIN { getline line < \"/etc/passwd\"; print line }'".to_string(),
        ),
        (
            "a program that would read this process's environment",
            "awkenviron".to_string(),
            "awk 'BEGIN { print ENVIRON[\"PATH\"] }'".to_string(),
        ),
    ]
}

/// The control task of the refusal test: a program well inside every bound, whose status is what
/// makes the re-reads below happen AFTER a run of this cluster has finished rather than after a
/// span this test measured.
const CONTROL_FAMILY: &str = "awkcontrol";
const CONTROL_EXIT_STATUS: i64 = 3;

/// Assert of one described task that it claims NOTHING: no container of it reports an `exitCode`,
/// the task carries no `stopCode` and no `stoppedReason`, and it is both running and wanted
/// running.
fn claims_nothing(task: &Value, case: &str) {
    let containers = list(task, "containers", case);
    assert!(
        containers
            .iter()
            .all(|held| present_count(held, "exitCode", case).is_none()),
        "case {case:?}: a run this emulator performed none of claims no status, got {task}"
    );
    for member in ["stopCode", "stoppedReason"] {
        assert_eq!(
            task.get(member).and_then(Value::as_str),
            None,
            "case {case:?}: a task no container of which exited carries no {member}, got {task}"
        );
    }
    for member in ["lastStatus", "desiredStatus"] {
        assert_eq!(
            string(task, member, case),
            "RUNNING",
            "case {case:?}: a task no container of which exited goes on running, its {member} \
             included, got {task}"
        );
    }
}

/// RULE: the same session performs only what the interpreter's own bounds admit — a program whose
/// shape, size or reach is outside them is a program this container did not run, so the container
/// reports NO `exitCode` and its task is not stopped as one whose essential container exited,
/// exactly as a container whose command names a utility this emulator has no program for is.
/// Nothing the payload asked for happens.
#[tokio::test]
async fn an_awk_program_outside_the_runs_bounds_claims_nothing_about_the_container() {
    let router = service();
    create_cluster(&router, CLUSTER, "the cluster every payload's task runs in").await;

    let payloads = refused_payloads();
    let mut placed: Vec<String> = Vec::new();
    for (case, family, program) in &payloads {
        placed.push(place_program(&router, family, program, None, case).await);
    }
    // A program inside every bound, placed beside them: its own run has to finish for the
    // re-reads below, which is what makes those reads later than a finished run of this cluster
    // rather than later by a span this test waited out.
    let control = place_program(
        &router,
        CONTROL_FAMILY,
        &format!("exit {CONTROL_EXIT_STATUS}"),
        None,
        CONTROL_FAMILY,
    )
    .await;

    for ((case, _, _), task_arn) in payloads.iter().zip(&placed) {
        let task = poll_until(
            case,
            "the task to be running",
            || describe(&router, task_arn, case),
            |task| task["lastStatus"] == json!("RUNNING"),
        )
        .await;
        claims_nothing(&task, case);
    }

    let stopped = poll_until(
        CONTROL_FAMILY,
        "the control task to stop",
        || describe(&router, &control, CONTROL_FAMILY),
        |task| task["lastStatus"] == json!("STOPPED"),
    )
    .await;
    let control_container = container_of(&stopped, CONTAINER, CONTROL_FAMILY);
    assert_eq!(
        control_container["exitCode"],
        json!(CONTROL_EXIT_STATUS),
        "case {CONTROL_FAMILY:?}: expected the control program's own status, got \
         {control_container}"
    );

    // And still nothing: a run the interpreter admitted has ended since, so the payload tasks
    // were given the whole of that run's time and none of them reports an outcome.
    for ((case, _, _), task_arn) in payloads.iter().zip(&placed) {
        let task = describe(&router, task_arn, case).await;
        claims_nothing(&task, case);
    }
}
