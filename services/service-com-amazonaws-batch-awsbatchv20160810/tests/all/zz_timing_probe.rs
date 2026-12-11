// SPDX-License-Identifier: CC0-1.0

//! What ONE child of a `SEQUENTIAL` array is RUNNING for — the window the job itself reports —
//! and what that window is made of, driven end to end against the services that own the facts.
//!
//! The RULE under test: **a job's container runs the program its definition declares, so a job
//! whose program names a WAIT is `RUNNING` until that work is over — but the seconds the wait
//! names are the REQUEST's own words, so what they cost is this emulator's bounded reading of
//! them and never the seconds themselves. The window `JobDetail$startedAt`/`$stoppedAt` report
//! is therefore at least the span the service that runs the container spends on that wait and
//! strictly SHORTER than the seconds the program named — and in an array ordered by a
//! `SEQUENTIAL` dependency those windows do not overlap, so the whole chain costs this
//! emulator's spans per child rather than the request's seconds.**
//!
//! `JobStatus$RUNNING` is where "the job is in the `RUNNING` state", `JobDetail$startedAt` is
//! "the Unix timestamp … when the job was started (when the job transitioned from the
//! `STARTING` state to the `RUNNING` state)" and `$stoppedAt` is when it "transitioned from the
//! `RUNNING` state to a terminal state"; `SubmitJob$dependsOn` documents the array form the rows
//! submit ("you can specify a `SEQUENTIAL` type dependency without specifying a job ID for array
//! jobs so that each child array job completes sequentially, starting at index 0"). POSIX states
//! what the program's own `sleep` means for the program ("suspend execution for at least the
//! integral number of seconds specified by the `time` operand"), which is the work it declares;
//! the span this emulator spends on one such wait is the Amazon ECS crate's own reading of it
//! (`state::wait_ceiling`), because the container of a Batch job placed on Fargate capacity is a
//! container of that service's task.
//!
//! The rows differ along what the rule generalises over: HOW MANY seconds the program names (one
//! inside the band where the window a watching client samples a hold over decides the reading,
//! one well past it, where a fraction of the seconds named decides) — so neither row's verdict
//! comes from one recorded number.
//!
//! Nothing here asserts on elapsed time or sleeps outside a poll loop: every wait looks again
//! for the CONDITION under a generous deadline, and what the assertions read is the window the
//! JOB reports, which is state rather than this test's own clock. The ordering between children
//! and the per-child log delivery are
//! [`crate::sequential_array_children_run_in_index_order`]'s; what this suite adds is what ONE
//! child's reported window is made of.

use std::time::Duration;

use serde_json::json;

use service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::wait_ceiling;

use crate::fargate_job_execution_role_and_task_tags::{batch, SUCCEEDED};
use crate::sequential_array_children_run_in_index_order::{
    container, fixture, logs, until_terminal, SEQUENTIAL,
};

/// Every name this suite creates begins with this, so nothing of it collides with another
/// suite's resources in the one test binary.
const PREFIX: &str = "arraywindow";

/// How many children each row's array carries: two is the fewest that makes the chain a CHAIN,
/// and the fewest this emulator's clock has to carry for the rule to be observable.
const CHILDREN: i32 = 2;

/// One row: the seconds the program of every child names, read off the program text below.
struct Row {
    case: &'static str,
    names_seconds: u64,
}

const ROWS: &[Row] = &[
    Row {
        // Inside the band where the window a watching client samples a hold over decides the
        // reading.
        case: "children whose program names fifteen seconds",
        names_seconds: 15,
    },
    Row {
        // Well past that band, where a fraction of the seconds named decides instead.
        case: "children whose program names half a minute",
        names_seconds: 30,
    },
];

/// The program a child of `row` runs: a line, the wait its row names, and a line after it.
fn program(row: &Row) -> String {
    format!(
        "echo BEGIN=$AWS_BATCH_JOB_ARRAY_INDEX; sleep {}; echo END=$AWS_BATCH_JOB_ARRAY_INDEX",
        row.names_seconds
    )
}

/// RULE: a child of a `SEQUENTIAL` array is reported running for the span this emulator spends
/// on the wait its program names — never for the seconds that program named — and consecutive
/// children's windows do not overlap.
#[tokio::test]
async fn a_sequential_arrays_children_report_the_compressed_window_of_their_own_wait() {
    let (router, queue, role) = fixture().await;
    let group = format!("/emulator/batch/{PREFIX}");
    logs(&router, "CreateLogGroup", json!({"logGroupName": &group})).await;

    // Every row is submitted BEFORE any is waited on, so the spans the clocks owe the rows run
    // together rather than one row after another.
    let mut submitted: Vec<String> = Vec::with_capacity(ROWS.len());
    for (index, row) in ROWS.iter().enumerate() {
        let definition = format!("{PREFIX}-jd-{index}");
        batch(
            &router,
            "/v1/registerjobdefinition",
            json!({
                "jobDefinitionName": &definition,
                "type": "container",
                "platformCapabilities": ["FARGATE"],
                "containerProperties": container(&program(row), &role, &group),
            }),
        )
        .await;
        let answered = batch(
            &router,
            "/v1/submitjob",
            json!({
                "jobName": format!("{PREFIX}-job-{index}"),
                "jobQueue": &queue,
                "jobDefinition": &definition,
                "arrayProperties": {"size": CHILDREN},
                "dependsOn": [{"type": SEQUENTIAL}],
            }),
        )
        .await;
        submitted.push(
            answered["jobId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {:?}: expected the array's jobId in {answered}", row.case))
                .to_string(),
        );
    }

    for (row, parent_id) in ROWS.iter().zip(submitted.iter()) {
        let case = row.case;
        let named = Duration::from_secs(row.names_seconds);
        // What the service that runs the container spends on one wait of those seconds, which is
        // the only figure this suite takes from the implementation.
        let spends = i64::try_from(wait_ceiling(named).as_millis()).unwrap_or(i64::MAX);
        let names = i64::try_from(named.as_millis()).unwrap_or(i64::MAX);

        let mut windows: Vec<(i64, i64)> = Vec::with_capacity(CHILDREN as usize);
        for index in 0..CHILDREN {
            let child_case = format!("{case}: child {index}");
            let detail = until_terminal(&router, &child_case, &format!("{parent_id}:{index}")).await;
            assert_eq!(
                detail["status"].as_str(),
                Some(SUCCEEDED),
                "case {child_case}: the program exits zero, so the child settles {SUCCEEDED}, \
                 got {detail}"
            );
            let started = detail["startedAt"].as_i64().unwrap_or_else(|| {
                panic!("case {child_case}: a child whose container ran reports startedAt, got {detail}")
            });
            let stopped = detail["stoppedAt"].as_i64().unwrap_or_else(|| {
                panic!("case {child_case}: a child whose container ran reports stoppedAt, got {detail}")
            });
            let window = stopped - started;
            assert!(
                window >= spends,
                "case {child_case}: the child must run the work its program declares, which is \
                 {spends} ms of this emulator's clock, got {window} ms between {started} and \
                 {stopped}"
            );
            assert!(
                window < names,
                "case {child_case}: the seconds a program names are never spent in full — they \
                 are the request's own words — so the window must be under {names} ms, got \
                 {window} ms"
            );
            windows.push((started, stopped));
        }

        // The chain: consecutive children of a SEQUENTIAL array never run at the same time, so
        // what the whole chain costs is one compressed window per child.
        for pair in windows.windows(2) {
            let (_, earlier_stopped) = pair[0];
            let (later_started, _) = pair[1];
            assert!(
                later_started >= earlier_stopped,
                "case {case:?}: a child of a {SEQUENTIAL} array runs only once the index before \
                 it has stopped, got the windows {windows:?}"
            );
        }
        let chain: i64 = windows
            .iter()
            .map(|(started, stopped)| stopped - started)
            .sum();
        assert!(
            chain < names.saturating_mul(i64::from(CHILDREN)),
            "case {case:?}: the chain costs this emulator's spans per child rather than the \
             seconds its programs named, so it must be under {} ms, got {chain} ms over \
             {windows:?}",
            names.saturating_mul(i64::from(CHILDREN))
        );
    }
}
