// SPDX-License-Identifier: CC0-1.0

//! A container program that draws a NUMBER from the shell's own `RANDOM` parameter really
//! draws one, so a workload whose reading varies within a range publishes values from that
//! range.
//!
//! RULE: a container's `command` is the argument vector its image runs — "the command that's
//! passed to the container" — so when that vector hands a program to a shell, every parameter
//! that shell DEFINES resolves, `RANDOM` included: "each time this parameter is referenced, it
//! expands to a random integer between 0 and 32767. Assigning a value to this variable seeds
//! the random number generator", and "if RANDOM is unset, it loses its special properties,
//! even if it is subsequently reset". A name the session merely holds nothing under stays what
//! it was — the empty string, and therefore zero inside an arithmetic expansion — so the ONE
//! name that answers without being assigned is that parameter.
//!
//! Why it matters: a workload states a reading that varies as one draw from a range
//! (`$(( FLOOR + RANDOM % WIDTH ))` is the whole of it), so a session that resolves the
//! parameter as a name it does not hold collapses every such range onto its floor. The series
//! then carries one constant per branch instead of the spread the workload publishes, and
//! every percentile, average and alarm computed over it is a statistic of a single value —
//! while the container reports no error at all.
//!
//! The rows differ along what the rule generalises over: where the draw stands (a plain
//! reference, inside an arithmetic expansion, inside the form that computes from the value),
//! how wide the range it is folded into is and where that range sits, whether the parameter was
//! SEEDED first, and whether the name is the special one at all — a name the session holds
//! nothing under, and the same name after it has been unset. What each row's program really
//! drew is read back twice: from the lines the `awslogs` driver delivered, and from the
//! `Minimum`/`Maximum`/`SampleCount` CloudWatch's own `GetMetricStatistics` reports for the
//! values the program published.
//!
//! Member and doc source: `smithy_query(query="shape", shape="ContainerDefinition")` for
//! `command`/`entryPoint`/`logConfiguration`, and `smithy_query(query="operation",
//! operation="GetMetricStatistics")` for the read of the series.
//!
//! Every wait polls for its CONDITION until a generous deadline passes; nothing here asserts
//! how long anything took.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    cloudwatch, cluster_with_capacity, iam, list, logs, ok, present_count, string, ACCOUNT,
    SIGNED_REGION,
};

/// The cluster every launch below runs in.
const CLUSTER: &str = "draws";

/// The one container of every revision below.
const CONTAINER: &str = "publisher";

/// The image every container starts from: the official AWS CLI image, which is what a workload
/// whose program is a sequence of `aws` commands is routinely built on. Its own entry point is
/// that program, so every revision states the `entryPoint` the shell program it runs needs.
const IMAGE: &str = "public.ecr.aws/aws-cli/aws-cli:2.36.44";

/// The log group every row delivers to, and the `awslogs-stream-prefix` its configuration
/// names — so its stream is `<prefix>/<container>/<task id>`.
const LOG_GROUP: &str = "/emulator/ecs/draws";
const STREAM_PREFIX: &str = "publisher";

/// The execution role the revisions name, under which the `awslogs` driver creates the stream,
/// and the task role whose session the programs' calls are signed with.
const EXECUTION_ROLE: &str = "drawExecutionRole";
const TASK_ROLE: &str = "drawTaskRole";

/// The service principal Amazon ECS assumes a task's roles as, and the action it performs to
/// do it.
const ECS_TASKS_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";
const ASSUME_ROLE: &str = "sts:AssumeRole";

/// The metric every row publishes its draws under, and the dimension naming the component one
/// reading covers.
const METRIC: &str = "Time";
const OPERATION_DIMENSION: &str = "Operation";
const COMPONENT: &str = "ProcessFrame";

/// The line a program writes each draw on, which is how the draws are read back.
const DRAW_PREFIX: &str = "DRAW=";

/// One PAST the largest number a reference to the parameter yields: "a random integer between
/// 0 and 32767".
const DRAWS_BELOW: f64 = 32_768.0;

/// `Task$stopCode` of a task whose essential container exited.
const ESSENTIAL_CONTAINER_EXITED: &str = "EssentialContainerExited";

/// How often a poll re-reads the emulator, and how long it keeps looking. The deadline is
/// generous on purpose: it is here only so a publish that never happens fails the test instead
/// of hanging it.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
const POLL_BUDGET: Duration = Duration::from_secs(120);

/// The period a metric read aggregates into, and the span it reads around the publishes — both
/// generous, so a read is never a race with the clock.
const PERIOD_SECS: i64 = 60;
const WINDOW_SECS: i64 = 300;

/// One row: the program one container runs, how many draws it publishes, and the range every
/// one of them must fall in.
struct Row {
    case: &'static str,
    /// The family its revision is registered under.
    family: &'static str,
    /// The namespace it publishes into, so each row's read is about its own task alone.
    namespace: &'static str,
    /// The program its container runs, which is handed to a shell.
    program: &'static str,
    /// How many values it draws and publishes.
    draws: usize,
    /// The lowest number any of those draws may be, and the first number ABOVE the range.
    lowest: f64,
    below: f64,
    /// Whether the draws must not all be the same number — the rows whose range is wide enough
    /// that one repeated value is a collapsed range rather than a coincidence.
    varies: bool,
    /// Lines its program reports that must be among the delivered ones.
    reported: &'static [&'static str],
    /// The status the program ends with.
    exit_code: i64,
}

/// The loop every row that takes several draws is written as: eight passes, each drawing,
/// reporting and publishing one value, which is the shape of a workload's publishing loop with
/// the wait taken out of it.
const PASSES: usize = 8;

const ROWS: &[Row] = &[
    Row {
        case: "the parameter referenced on its own, once per pass",
        family: "drawplain",
        namespace: "flint/draw/plain",
        program: "for PASS in 1 2 3 4 5 6 7 8; do V=$RANDOM; echo \"DRAW=$V\"; \
                  aws cloudwatch put-metric-data --namespace flint/draw/plain \
                  --metric-name Time --value $V --unit Milliseconds \
                  --dimensions Operation=ProcessFrame; done; exit 21",
        draws: PASSES,
        lowest: 0.0,
        below: DRAWS_BELOW,
        varies: true,
        reported: &[],
        exit_code: 21,
    },
    Row {
        case: "a draw folded into a range above a threshold, inside an arithmetic expansion",
        family: "drawdegraded",
        namespace: "flint/draw/degraded",
        program: "for PASS in 1 2 3 4 5 6 7 8; do V=$((18000 + RANDOM % 2000)); \
                  echo \"DRAW=$V\"; \
                  aws cloudwatch put-metric-data --namespace flint/draw/degraded \
                  --metric-name Time --value $V --unit Milliseconds \
                  --dimensions Operation=ProcessFrame; done; exit 22",
        draws: PASSES,
        lowest: 18_000.0,
        below: 20_000.0,
        varies: true,
        reported: &[],
        exit_code: 22,
    },
    Row {
        case: "a draw folded into a wider range under that threshold",
        family: "drawhealthy",
        namespace: "flint/draw/healthy",
        program: "for PASS in 1 2 3 4 5 6 7 8; do V=$((2000 + RANDOM % 2500)); \
                  echo \"DRAW=$V\"; \
                  aws cloudwatch put-metric-data --namespace flint/draw/healthy \
                  --metric-name Time --value $V --unit Milliseconds \
                  --dimensions Operation=ProcessFrame; done; exit 23",
        draws: PASSES,
        lowest: 2_000.0,
        below: 4_500.0,
        varies: true,
        reported: &[],
        exit_code: 23,
    },
    Row {
        // The form that COMPUTES from the value reads the draw too, so the length is the digit
        // count of a number in the published range: one to five digits.
        case: "the digit count of a draw, through the form that computes from the value",
        family: "drawlength",
        namespace: "flint/draw/length",
        program: "for PASS in 1 2 3 4 5 6 7 8; do V=${#RANDOM}; echo \"DRAW=$V\"; \
                  aws cloudwatch put-metric-data --namespace flint/draw/length \
                  --metric-name Time --value $V --unit Milliseconds \
                  --dimensions Operation=ProcessFrame; done; exit 24",
        draws: PASSES,
        lowest: 1.0,
        below: 6.0,
        varies: false,
        reported: &[],
        exit_code: 24,
    },
    Row {
        // "Assigning a value to this variable seeds the random number generator", so the two
        // draws after one seed are the two draws after the same seed again.
        case: "a program that seeds the parameter, which names the sequence it then draws",
        family: "drawseeded",
        namespace: "flint/draw/seeded",
        program: "RANDOM=7; A=$RANDOM; B=$RANDOM; RANDOM=7; C=$RANDOM; D=$RANDOM; \
                  if [ \"$A\" = \"$C\" ]; then echo FIRST=repeated; else echo FIRST=differs; fi; \
                  if [ \"$B\" = \"$D\" ]; then echo SECOND=repeated; \
                  else echo SECOND=differs; fi; \
                  echo \"DRAW=$A\"; \
                  aws cloudwatch put-metric-data --namespace flint/draw/seeded \
                  --metric-name Time --value $A --unit Milliseconds \
                  --dimensions Operation=ProcessFrame; exit 25",
        draws: 1,
        lowest: 0.0,
        below: DRAWS_BELOW,
        varies: false,
        reported: &["FIRST=repeated", "SECOND=repeated"],
        exit_code: 25,
    },
    Row {
        // The contrast: a name the session holds nothing under is still the empty string, and
        // therefore zero inside an arithmetic expansion — so the range collapses onto its
        // floor, which is exactly what a session that did not resolve the parameter did to
        // every range.
        case: "an ordinary name the session holds nothing under, which adds nothing",
        family: "drawunheld",
        namespace: "flint/draw/unheld",
        program: "for PASS in 1 2 3 4 5 6 7 8; do V=$((18000 + NOT_A_HELD_NAME % 2000)); \
                  echo \"DRAW=$V\"; \
                  aws cloudwatch put-metric-data --namespace flint/draw/unheld \
                  --metric-name Time --value $V --unit Milliseconds \
                  --dimensions Operation=ProcessFrame; done; exit 26",
        draws: PASSES,
        lowest: 18_000.0,
        below: 18_001.0,
        varies: false,
        reported: &[],
        exit_code: 26,
    },
    Row {
        // "If RANDOM is unset, it loses its special properties, even if it is subsequently
        // reset": after the unset the name is an ordinary variable, so it reads back the value
        // the program assigned to it.
        case: "the parameter after it has been unset, which is an ordinary name again",
        family: "drawunset",
        namespace: "flint/draw/unset",
        program: "unset RANDOM; RANDOM=4242; echo \"HELD=$RANDOM\"; \
                  for PASS in 1 2 3 4 5 6 7 8; do V=$RANDOM; echo \"DRAW=$V\"; \
                  aws cloudwatch put-metric-data --namespace flint/draw/unset \
                  --metric-name Time --value $V --unit Milliseconds \
                  --dimensions Operation=ProcessFrame; done; exit 27",
        draws: PASSES,
        lowest: 4_242.0,
        below: 4_243.0,
        varies: false,
        reported: &["HELD=4242"],
        exit_code: 27,
    },
];

/// A router carrying Amazon ECS and the services a container's program reaches through the CLI
/// its session provides, over ONE shared engine: IAM and the token service, which hold the task
/// role and mint the session its calls are signed with; CloudWatch, which the draws are
/// published to; and CloudWatch Logs, which the container's output is delivered to.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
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
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// Create one role through IAM's OWN API, with a trust policy that lets Amazon ECS assume it
/// and `actions` as its one inline policy, and answer its ARN.
async fn create_role(
    router: &MultiServiceRouter,
    name: &str,
    actions: &[&str],
    case: &str,
) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": ECS_TASKS_PRINCIPAL },
            "Action": ASSUME_ROLE,
        }],
    })
    .to_string();
    iam(
        router,
        "CreateRole",
        &[
            ("RoleName", name.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
        case,
    )
    .await;
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": actions, "Resource": "*" }],
    })
    .to_string();
    iam(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", name.to_string()),
            ("PolicyName", "inline".to_string()),
            ("PolicyDocument", document),
        ],
        case,
    )
    .await;
    format!("arn:aws:iam::{ACCOUNT}:role/{name}")
}

/// Register one revision of `row`'s family whose single essential container runs its program
/// through a shell and delivers its output through the `awslogs` driver.
async fn register(router: &MultiServiceRouter, row: &Row, execution_role: &str, task_role: &str) {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": row.family,
            "executionRoleArn": execution_role,
            "taskRoleArn": task_role,
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "memory": 128,
                "essential": true,
                "entryPoint": ["sh", "-c"],
                "command": [row.program],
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
        row.case,
    )
    .await;
}

/// `RunTask` one task of `family`, and answer its ARN.
async fn run_task(router: &MultiServiceRouter, family: &str, case: &str) -> String {
    let body = ok(
        router,
        "RunTask",
        json!({ "cluster": CLUSTER, "taskDefinition": family }),
        case,
    )
    .await;
    let tasks = list(&body, "tasks", case);
    let task = tasks
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected a task back, got {body}"));
    string(task, "taskArn", case)
}

/// Read one task again until its `lastStatus` is `STOPPED`, and answer it: a standalone task is
/// stopped once the essential container it was placed to run has exited, which is what makes
/// that container's program certainly over.
async fn stopped_task(router: &MultiServiceRouter, arn: &str, case: &str) -> Value {
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let body = ok(
            router,
            "DescribeTasks",
            json!({ "cluster": CLUSTER, "tasks": [arn] }),
            case,
        )
        .await;
        let task = list(&body, "tasks", case)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: expected the task back, got {body}"));
        if string(&task, "lastStatus", case) == "STOPPED" {
            return task;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the task to stop within the poll budget, got {task}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The lines the stream of the task `arn` holds, in order.
async fn delivered_lines(router: &MultiServiceRouter, arn: &str) -> Vec<String> {
    let task_id = arn.rsplit('/').next().unwrap_or_default();
    let (status, body) = logs(
        router,
        "GetLogEvents",
        json!({
            "logGroupName": LOG_GROUP,
            "logStreamName": format!("{STREAM_PREFIX}/{CONTAINER}/{task_id}"),
            "startFromHead": true,
        }),
    )
    .await;
    if status != 200 {
        return Vec::new();
    }
    body["events"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|event| event["message"].as_str().map(str::to_string))
        .collect()
}

/// What the series of `namespace` holds, as a client reads it: the total `SampleCount` and the
/// smallest and largest value over the window around `at`.
async fn published(
    router: &MultiServiceRouter,
    namespace: &str,
    at: i64,
) -> (f64, Option<f64>, Option<f64>) {
    let read = cloudwatch(
        router,
        "GetMetricStatistics",
        json!({
            "Namespace": namespace,
            "MetricName": METRIC,
            "Dimensions": [{ "Name": OPERATION_DIMENSION, "Value": COMPONENT }],
            "StartTime": at - WINDOW_SECS,
            "EndTime": at + WINDOW_SECS,
            "Period": PERIOD_SECS,
            "Statistics": ["SampleCount", "Minimum", "Maximum"],
        }),
    )
    .await;
    let datapoints = read["Datapoints"].as_array().cloned().unwrap_or_default();
    let samples: f64 = datapoints
        .iter()
        .filter_map(|point| point["SampleCount"].as_f64())
        .sum();
    let smallest = datapoints
        .iter()
        .filter_map(|point| point["Minimum"].as_f64())
        .min_by(f64::total_cmp);
    let largest = datapoints
        .iter()
        .filter_map(|point| point["Maximum"].as_f64())
        .max_by(f64::total_cmp);
    (samples, smallest, largest)
}

/// The numbers a run reported on its `DRAW=` lines, in order.
fn drawn(lines: &[String], case: &str) -> Vec<f64> {
    lines
        .iter()
        .filter_map(|line| line.strip_prefix(DRAW_PREFIX))
        .map(|value| {
            value.trim().parse::<f64>().unwrap_or_else(|_| {
                panic!("case {case:?}: expected a number on every draw line, got {value:?}")
            })
        })
        .collect()
}

/// RULE: every reference to the shell's own `RANDOM` is a draw from the published range, so a
/// program that folds one into a range publishes values from that range; a seed names the
/// sequence; and no OTHER name gains a value it was never given.
#[tokio::test]
async fn a_program_that_references_the_random_parameter_draws_a_number() {
    let case = "container program draws";
    let router = emulator();
    cluster_with_capacity(&router, CLUSTER, case).await;
    let (status, body) = logs(
        &router,
        "CreateLogGroup",
        json!({ "logGroupName": LOG_GROUP }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLogGroup to answer 200, got {status} with {body}"
    );
    let execution_role = create_role(
        &router,
        EXECUTION_ROLE,
        &["logs:CreateLogStream", "logs:PutLogEvents"],
        case,
    )
    .await;
    let task_role = create_role(&router, TASK_ROLE, &["cloudwatch:PutMetricData"], case).await;

    // The instant the reads below ask around, taken once so every row's window is the same.
    let at = i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the clock is past the epoch")
            .as_secs(),
    )
    .expect("the epoch seconds fit");

    // Every row's task is launched FIRST and polled afterwards: the runs happen in parallel in
    // the one emulator, so the suite waits for the longest of them rather than for their sum.
    let mut launched: Vec<(&Row, String)> = Vec::new();
    for row in ROWS {
        register(&router, row, &execution_role, &task_role).await;
        let arn = run_task(&router, row.family, row.case).await;
        launched.push((row, arn));
    }

    for (row, arn) in &launched {
        let case = row.case;
        let task = stopped_task(&router, arn, case).await;
        let container = list(&task, "containers", case)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: expected a container, got {task}"));
        let reported_code = present_count(&container, "exitCode", case);
        assert_eq!(
            reported_code,
            Some(row.exit_code),
            "case {case:?}: expected the program to run to its end and exit {:?}, got \
             {reported_code:?} in {task}",
            row.exit_code
        );
        assert_eq!(
            string(&task, "stopCode", case),
            ESSENTIAL_CONTAINER_EXITED,
            "case {case:?}: expected the stop of a task whose container ran and exited, got \
             {task}"
        );

        let lines = delivered_lines(&router, arn).await;
        for expected in row.reported {
            assert!(
                lines.iter().any(|line| line == expected),
                "case {case:?}: expected the line {expected:?} among what the container wrote, \
                 got {lines:?}"
            );
        }

        // What the program DREW, off the lines it wrote.
        let draws = drawn(&lines, case);
        assert_eq!(
            draws.len(),
            row.draws,
            "case {case:?}: expected {} draw(s) to be reported, got {draws:?} out of {lines:?}",
            row.draws
        );
        for drawn in &draws {
            assert!(
                *drawn >= row.lowest && *drawn < row.below,
                "case {case:?}: expected every draw in [{}, {}), got {drawn} among {draws:?}",
                row.lowest,
                row.below
            );
        }
        if row.varies {
            // A range this wide answering one repeated number is a range that was never drawn
            // from: the probability of it over this many draws is nil.
            let distinct: BTreeSet<String> = draws.iter().map(f64::to_string).collect();
            assert!(
                distinct.len() > 1,
                "case {case:?}: expected the draws over [{}, {}) to differ from one another, \
                 got {draws:?}",
                row.lowest,
                row.below
            );
        }

        // ...and every drawn value really travelled into the call the program made, so the
        // series a client reads holds them and nothing else.
        let (samples, smallest, largest) = published(&router, row.namespace, at).await;
        let expected = row.draws as f64;
        assert!(
            (samples - expected).abs() < f64::EPSILON,
            "case {case:?}: expected {expected} published reading(s) of {METRIC} under \
             {OPERATION_DIMENSION}={COMPONENT:?} in {:?}, got {samples}",
            row.namespace
        );
        assert!(
            smallest.is_some_and(|value| value >= row.lowest)
                && largest.is_some_and(|value| value < row.below),
            "case {case:?}: expected the published series to span [{}, {}), got minimum \
             {smallest:?} and maximum {largest:?}",
            row.lowest,
            row.below
        );
    }
}
