// SPDX-License-Identifier: CC0-1.0

//! The FIELDS one word of a container's program comes to, driven end to end over HTTP.
//!
//! RULE under test, over a table of words rather than one:
//!
//! > A container's program is read by a shell, and "the shell shall … treat as a field … the
//! > results of expansions": the result of an expansion performed on an UNQUOTED word is SPLIT
//! > into fields on the separators the session publishes (`IFS`, and "<space>, <tab> and
//! > <newline>" where it publishes none), so ONE written word becomes one argument per field —
//! > and no argument at all when the expansion came to nothing or to separators alone. A run of
//! > separators is one separator and leading or trailing ones leave no field; a QUOTED expansion
//! > is one field however many separators its value carries, and so is a word carrying no
//! > expansion at all; and where `IFS` is null no splitting is performed. The command NAME is
//! > the first field its word comes to, so a variable holding a command line names the command
//! > it begins with.
//!
//! Sources: POSIX Shell Command Language, Field Splitting ("the shell shall … treat as a field",
//! the run-of-blanks reading and the null-`IFS` exception) and `IFS` ("if IFS is not set, the
//! shell shall behave as if the value of IFS is <space>, <tab> and <newline>"); the operands a
//! format is reused over are `printf`'s own ("the format operand shall be reused as often as
//! necessary to satisfy the argument operands").
//!
//! The rows differ along what the rule generalises over: the KIND of expansion (a command
//! substitution, a variable, an arithmetic expansion), whether it is QUOTED, what its value
//! CARRIES (newlines, a run of blanks, leading and trailing blanks, nothing at all), the
//! separators in force (the default blanks, a separator the program publishes, and none), WHERE
//! the fields land (the operands of a utility, the iterations of a loop, the command name
//! itself) and HOW MANY there are — one, a handful, and a thousand, which is the form a program
//! writes a long line with.
//!
//! CloudWatch Logs is mounted BESIDE Amazon ECS on the SAME engine, so what each container's
//! program wrote is read back with that service's own `GetLogEvents`: nothing here reads the
//! session's own buffer. Every clock-owed move is POLLED for until it holds.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    cluster_with_capacity, list, logs, ok, poll_until, present_count, seed_awsvpc_subnets, string,
    SIGNED_REGION,
};

/// The cluster every task below is placed in.
const CLUSTER: &str = "fieldsplitting";

/// The one container of every revision below.
const CONTAINER: &str = "app";

/// The image the containers start from.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The log group every container delivers to.
const LOG_GROUP: &str = "/emulator/ecs/field-splitting";

/// The `awslogs-stream-prefix` the revisions configure.
const STREAM_PREFIX: &str = "fields";

/// `Task$lastStatus` this suite polls for.
const STOPPED: &str = "STOPPED";

/// How many operands the closing row's one word comes to — a program that writes a long line by
/// repeating a format over a sequence, which is the form the whole rule is read through.
const MANY_FIELDS: usize = 1_000;

/// One row: the shell program its container runs, and the ONE line that program writes once its
/// words have been split into the fields they come to.
struct Row {
    case: &'static str,
    /// The shell program the container's `command` carries.
    program: String,
    /// The one line the container's process writes.
    written: String,
}

/// The rows of the table.
fn rows() -> Vec<Row> {
    vec![
        Row {
            // The reported class: one unquoted substitution becomes one operand per number, and
            // `printf` reuses its format over all of them.
            case: "a substitution's numbers as the operands a format is reused over",
            program: "printf 'x%.0s' $(seq 1 5); echo".to_string(),
            written: "xxxxx".to_string(),
        },
        Row {
            // The newlines of the substituted text are separators, so what `echo` writes is one
            // line of its operands rather than the text as it was captured.
            case: "the newlines of a substitution, which separate fields",
            program: "echo $(seq 1 5)".to_string(),
            written: "1 2 3 4 5".to_string(),
        },
        Row {
            case: "the iterations a loop over a substitution takes",
            program: "for i in $(seq 1 3); do printf \"[$i]\"; done; echo".to_string(),
            written: "[1][2][3]".to_string(),
        },
        Row {
            // A RUN of separators is one separator, and the leading and trailing ones leave no
            // field.
            case: "a variable whose value carries runs of blanks and blanks at both ends",
            program: "v='  a   b c  '; printf '<%s>' $v; echo".to_string(),
            written: "<a><b><c>".to_string(),
        },
        Row {
            // "The result shall be one field": this is what the quoting is written for.
            case: "that same value QUOTED, which is one field",
            program: "v='  a   b c  '; printf '<%s>' \"$v\"; echo".to_string(),
            written: "<  a   b c  >".to_string(),
        },
        Row {
            case: "a quoted substitution, which keeps the blanks its output carried",
            program: "printf '<%s>' \"$(printf ' a  b ')\"; echo".to_string(),
            written: "< a  b >".to_string(),
        },
        Row {
            // An expansion that came to nothing contributes no field at all.
            case: "an expansion that came to nothing, beside an operand that did not",
            program: "e=; printf '<%s>' $e X; echo".to_string(),
            written: "<X>".to_string(),
        },
        Row {
            case: "an expansion that came to separators alone",
            program: "v='   '; printf '<%s>' $v X; echo".to_string(),
            written: "<X>".to_string(),
        },
        Row {
            // The separators are the ones the program publishes.
            case: "a separator the program publishes itself",
            program: "IFS=:; v=a:b:c; printf '<%s>' $v; echo".to_string(),
            written: "<a><b><c>".to_string(),
        },
        Row {
            // "If the value of IFS is null, no field splitting shall be performed."
            case: "the null separator, at which nothing is split",
            program: "IFS=; v='a b c'; printf '<%s>' $v; echo".to_string(),
            written: "<a b c>".to_string(),
        },
        Row {
            // The contrast row: a word carrying no expansion is the one field it is written as,
            // whatever blanks it quotes.
            case: "a word carrying no expansion at all",
            program: "printf '<%s>' 'a b c'; echo".to_string(),
            written: "<a b c>".to_string(),
        },
        Row {
            // An arithmetic expansion is an expansion too, and its value carries no separator.
            case: "an arithmetic expansion, whose value is the one field it is",
            program: "printf '<%s>' $((20 + 2)); echo".to_string(),
            written: "<22>".to_string(),
        },
        Row {
            // The command NAME is the first field its word came to.
            case: "a variable holding a whole command line",
            program: "line='echo hello world'; $line".to_string(),
            written: "hello world".to_string(),
        },
        Row {
            // The LENGTH the rule generalises over: a thousand fields out of one written word,
            // which is how a program writes a line of a thousand characters.
            case: "a thousand operands out of one written word",
            program: format!("printf 'y%.0s' $(seq 1 {MANY_FIELDS}); echo"),
            written: "y".repeat(MANY_FIELDS),
        },
    ]
}

/// Amazon ECS and CloudWatch Logs over ONE shared engine — the two services a container's output
/// travels through.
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
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// The stream one task's container delivers to: `<prefix>/<container name>/<task id>`.
fn stream_of(task_arn: &str) -> String {
    let task_id = task_arn.rsplit('/').next().unwrap_or_default();
    format!("{STREAM_PREFIX}/{CONTAINER}/{task_id}")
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

/// Register one row's revision and place one task of it, answering the task's ARN.
async fn place(router: &MultiServiceRouter, index: usize, row: &Row) -> String {
    let case = row.case;
    let family = format!("fieldsplit-{index}");
    let container = json!({
        "name": CONTAINER,
        "image": IMAGE,
        "memory": 128,
        "essential": true,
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
    ok(
        router,
        "RegisterTaskDefinition",
        json!({ "family": &family, "containerDefinitions": [container] }),
        case,
    )
    .await;
    let placed = ok(
        router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": &family,
            "launchType": "EC2",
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

/// RULE: the words of a container's command line are the FIELDS they expand to — one per field an
/// unquoted expansion was split into, none for an expansion that came to nothing, and the one
/// field a quoted expansion or a word carrying no expansion is — so the container runs to its end
/// and its `awslogs` stream carries the line those fields make.
#[tokio::test]
async fn an_unquoted_expansion_is_split_into_the_fields_its_command_is_given() {
    let router = emulator();
    cluster_with_capacity(&router, CLUSTER, "the cluster every row's task is placed into").await;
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

    let rows = rows();
    // Every row's task is placed up front, so the runs happen beside each other.
    let mut placed: Vec<String> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        placed.push(place(&router, index, row).await);
    }

    for (row, task_arn) in rows.iter().zip(&placed) {
        let case = row.case;
        let task = poll_until(
            case,
            "the task to stop on the status its program ended with",
            || describe(&router, task_arn, case),
            |task| task["lastStatus"] == json!(STOPPED),
        )
        .await;
        let containers = list(&task, "containers", case);
        assert_eq!(
            containers
                .first()
                .and_then(|container| present_count(container, "exitCode", case)),
            Some(0),
            "case {case:?}: expected the container to exit 0, got {task}"
        );

        let stream = stream_of(task_arn);
        let read = poll_until(
            case,
            &format!("the line the container's program wrote into {stream}"),
            || async { json!(delivered(&router, &stream).await) },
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
            "case {case:?}: expected the one line the program writes, got {} of them with lengths \
             {:?}",
            lines.len(),
            lines.iter().map(String::len).collect::<Vec<usize>>()
        );
        assert!(
            lines[0] == row.written,
            "case {case:?}: expected the program to write {:?} ({} bytes), got {:?} ({} bytes)",
            row.written.chars().take(80).collect::<String>(),
            row.written.len(),
            lines[0].chars().take(80).collect::<String>(),
            lines[0].len()
        );
    }
}
