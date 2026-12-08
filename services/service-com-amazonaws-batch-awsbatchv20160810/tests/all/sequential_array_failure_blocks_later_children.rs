// SPDX-License-Identifier: CC0-1.0

//! What a FAILING child of a `SEQUENTIAL` array does to the children after it, driven end to
//! end against the services that own the facts.
//!
//! The RULE under test: **in an array whose `dependsOn` carries a `SEQUENTIAL` entry, the child
//! at index `i` runs only once the child at `i - 1` is terminal, and a child whose dependency
//! ENDED FAILED is never attempted at all — it ends `FAILED` with no attempt (`attempts` empty,
//! no `container.logStreamName` and no `container.exitCode`, because no container of it ever
//! ran), while every child that DID run carries the status its own container exited with back
//! unchanged in `container.exitCode` and writes exactly the lines it printed into a log stream
//! of its own; the parent is what its children add up to.**
//!
//! `SubmitJob$dependsOn`: "You can specify a `SEQUENTIAL` type dependency without specifying a
//! job ID for array jobs so that each child array job completes sequentially, starting at index
//! 0." `AttemptContainerDetail$exitCode` is "the exit code for the job attempt. A non-zero exit
//! code is considered failed", `ContainerDetail$exitCode` is "the exit code returned upon
//! completion", and `ContainerDetail$logStreamName`/`AttemptContainerDetail$logStreamName` state
//! that "each container attempt receives a log stream name when they reach the `RUNNING`
//! status" — so a child nothing ever attempted has neither. `JobDetail$attempts` is "a list of
//! job attempts that are associated with this job", which for such a child is empty.
//!
//! The rows differ along what the rule generalises over: WHICH index fails (the first, one in
//! the middle after a child that succeeded, the last — so the number of children left
//! unattempted is 2, 1 and 0), the array's SIZE, and the non-zero status the failing child's
//! program exits with, which must come back as that exact number rather than as a
//! service-authored substitute. The CONTROL job of each row is the same job definition submitted
//! with no array properties at all: it takes the program's other branch and succeeds, which is
//! what shows the blocking comes from the failed predecessor rather than from the program or the
//! queue.
//!
//! Sources: `smithy_query(query="doc",shape="SubmitJob",member="dependsOn")`,
//! `smithy_query(query="shape",shape="ArrayPropertiesDetail,JobDependency")`,
//! `smithy_query(query="shape",shape="ContainerDetail,AttemptContainerDetail")` for `exitCode`
//! and `logStreamName`, `smithy_query(query="shape",shape="JobStatus")` for the statuses, and
//! `smithy_query(query="doc",shape="ListJobs",member="arrayJobId")`.
//!
//! What is NOT asserted here, because `sequential_array_children_run_in_index_order.rs` asserts
//! it: the ordering of children that all succeed, and the per-index dependency each array form
//! inherits at submit (`dependency_hold_at_submit.rs`). What this suite adds is the FAIL-FAST
//! face of the same rule.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::fargate_job_execution_role_and_task_tags::{batch, FAILED, SUCCEEDED};
use crate::sequential_array_children_run_in_index_order::{
    container, fixture, logs, until_terminal, INDEX_VARIABLE, POLL_INTERVAL, SEQUENTIAL,
    SETTLES_WITHIN,
};

/// Every name this suite creates begins with this, so nothing of it collides with another
/// suite's resources in the one test binary.
const PREFIX: &str = "seqfail";

/// The `JobStatus` values no child of a settled array is in any more. Source:
/// `smithy_query(query="shape",shape="JobStatus")`.
const LIVE_STATUSES: &[&str] = &["SUBMITTED", "PENDING", "RUNNABLE", "STARTING", "RUNNING"];

/// What one row submits, and what its children must then report.
struct Row {
    case: &'static str,
    /// `ArrayProperties$size` — how many children the submit spawns.
    size: i32,
    /// The index whose program exits non-zero; every index after it is never attempted.
    failing_index: i32,
    /// The status that index's program exits with, which the job has to carry back unchanged.
    exit_code: i64,
}

const ROWS: &[Row] = &[
    Row {
        case: "the first child fails, so both indices after it are never attempted",
        size: 3,
        failing_index: 0,
        exit_code: 7,
    },
    Row {
        case: "a middle child fails after two succeeded, so only the last is unattempted",
        size: 4,
        failing_index: 2,
        exit_code: 3,
    },
    Row {
        case: "the last child fails, so no index is left unattempted",
        size: 2,
        failing_index: 1,
        exit_code: 1,
    },
];

/// The program every child of `row` runs: it prints the index it read, exits with the row's own
/// status for the failing index, and otherwise prints a second line. The reserved array-index
/// variable is the only thing that tells one child's run from another's.
fn program(row: &Row) -> String {
    format!(
        "echo BEGIN=${INDEX_VARIABLE}; if [ \"${INDEX_VARIABLE}\" = \"{}\" ]; then exit {}; fi; \
         echo END=${INDEX_VARIABLE}",
        row.failing_index, row.exit_code
    )
}

/// The lines the child at `index` of `row` prints, in order — nothing at all for an index the
/// failure before it stopped from ever running.
fn expected_lines(row: &Row, index: i32) -> Vec<String> {
    match index.cmp(&row.failing_index) {
        std::cmp::Ordering::Less => vec![format!("BEGIN={index}"), format!("END={index}")],
        std::cmp::Ordering::Equal => vec![format!("BEGIN={index}")],
        std::cmp::Ordering::Greater => Vec::new(),
    }
}

/// The log group this row's array delivers to, and the one its control job delivers to: one each,
/// so "the group holds exactly these streams" is a statement about one submission's containers.
fn array_log_group(row_index: usize) -> String {
    format!("/emulator/batch/{PREFIX}-array-{row_index}")
}

fn control_log_group(row_index: usize) -> String {
    format!("/emulator/batch/{PREFIX}-control-{row_index}")
}

/// The `JobDetail` `DescribeJobs` reports for `job_id`.
async fn described(router: &MultiServiceRouter, job_id: &str) -> Value {
    let body = batch(router, "/v1/describejobs", json!({"jobs": [job_id]})).await;
    body["jobs"][0].clone()
}

/// The events CloudWatch Logs holds in `stream` of `group`, oldest first.
async fn delivered(router: &MultiServiceRouter, group: &str, stream: &str) -> Vec<String> {
    let body = logs(
        router,
        "GetLogEvents",
        json!({
            "logGroupName": group,
            "logStreamName": stream,
            "startFromHead": true,
        }),
    )
    .await;
    body["events"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|event| event["message"].as_str().map(str::to_string))
        .collect()
}

/// Look again until `stream` of `group` holds `wanted` events, and answer them.
async fn until_delivered(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    stream: &str,
    wanted: usize,
) -> Vec<String> {
    let deadline = Instant::now() + SETTLES_WITHIN;
    loop {
        let held = delivered(router, group, stream).await;
        if held.len() >= wanted {
            return held;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {wanted} event(s) in {stream:?}, got {held:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The streams `group` holds, by name, sorted.
async fn streams_of(router: &MultiServiceRouter, group: &str) -> Vec<String> {
    let body = logs(router, "DescribeLogStreams", json!({"logGroupName": group})).await;
    let mut names: Vec<String> = body["logStreams"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|stream| stream["logStreamName"].as_str().map(str::to_string))
        .collect();
    names.sort_unstable();
    names
}

/// Every message `group` holds, over all of its streams.
async fn every_line_in(router: &MultiServiceRouter, group: &str) -> Vec<String> {
    let mut held: Vec<String> = Vec::new();
    for stream in streams_of(router, group).await {
        held.extend(delivered(router, group, &stream).await);
    }
    held
}

/// The ids `ListJobs` enumerates for the array `parent_id` in `status`, sorted.
async fn listed_children(
    router: &MultiServiceRouter,
    parent_id: &str,
    status: &str,
) -> Vec<String> {
    let body = batch(
        router,
        "/v1/listjobs",
        json!({"arrayJobId": parent_id, "jobStatus": status}),
    )
    .await;
    let mut ids: Vec<String> = body["jobSummaryList"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|summary| summary["jobId"].as_str().map(str::to_string))
        .collect();
    ids.sort_unstable();
    ids
}

/// RULE: a `SEQUENTIAL` array stops at its first failure — the child that ran reports its own
/// container's exit status, and every index after it ends `FAILED` having never been attempted —
/// while the same job definition submitted without the array succeeds.
#[tokio::test]
async fn a_sequential_arrays_failure_leaves_every_later_index_unattempted() {
    let (router, queue, role) = fixture().await;

    // Every row is submitted BEFORE any is waited on, so the spans the clocks owe the rows run
    // together rather than one row after another.
    let mut submitted: Vec<(String, String)> = Vec::with_capacity(ROWS.len());
    for (row_index, row) in ROWS.iter().enumerate() {
        let array_group = array_log_group(row_index);
        let control_group = control_log_group(row_index);
        logs(
            &router,
            "CreateLogGroup",
            json!({"logGroupName": &array_group}),
        )
        .await;
        logs(
            &router,
            "CreateLogGroup",
            json!({"logGroupName": &control_group}),
        )
        .await;
        let text = program(row);
        for (definition, group) in [
            (format!("{PREFIX}-jd-{row_index}"), &array_group),
            (format!("{PREFIX}-jd-control-{row_index}"), &control_group),
        ] {
            batch(
                &router,
                "/v1/registerjobdefinition",
                json!({
                    "jobDefinitionName": definition,
                    "type": "container",
                    "platformCapabilities": ["FARGATE"],
                    "containerProperties": container(&text, &role, group),
                }),
            )
            .await;
        }
        // The CONTROL job: the same program with no array properties, so the index variable is
        // unset, the failing branch is not taken and the job succeeds.
        let control = batch(
            &router,
            "/v1/submitjob",
            json!({
                "jobName": format!("{PREFIX}-control-{row_index}"),
                "jobQueue": &queue,
                "jobDefinition": format!("{PREFIX}-jd-control-{row_index}"),
            }),
        )
        .await;
        let answered = batch(
            &router,
            "/v1/submitjob",
            json!({
                "jobName": format!("{PREFIX}-job-{row_index}"),
                "jobQueue": &queue,
                "jobDefinition": format!("{PREFIX}-jd-{row_index}"),
                "arrayProperties": {"size": row.size},
                // The documented sequential-array form: a type with no job id, so the
                // dependency is between the children of this very submission.
                "dependsOn": [{"type": SEQUENTIAL}],
            }),
        )
        .await;
        let parent_id = answered["jobId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {}: expected the array's jobId in {answered}", row.case)
            })
            .to_string();
        let control_id = control["jobId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {}: expected the control job's jobId in {control}",
                    row.case
                )
            })
            .to_string();
        submitted.push((parent_id, control_id));
    }

    for ((row_index, row), (parent_id, control_id)) in ROWS.iter().enumerate().zip(submitted.iter())
    {
        let case = row.case;
        let array_group = array_log_group(row_index);
        let control_group = control_log_group(row_index);

        // The CONTROL job takes the other branch of the same program: it succeeds, carries the
        // zero its container exited with, and writes its own two lines.
        let control_case = format!("{case}: the control job");
        let control = until_terminal(&router, &control_case, control_id).await;
        assert_eq!(
            control["status"].as_str(),
            Some(SUCCEEDED),
            "case {control_case}: expected the non-array job to settle {SUCCEEDED}, got {control}"
        );
        assert_eq!(
            control["container"]["exitCode"].as_i64(),
            Some(0),
            "case {control_case}: expected the zero its container exited with, got {control}"
        );
        let control_stream = control["container"]["logStreamName"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {control_case}: expected the container to name its stream, got {control}")
            })
            .to_string();
        let control_lines =
            until_delivered(&router, &control_case, &control_group, &control_stream, 2).await;
        assert_eq!(
            control_lines,
            vec!["BEGIN=".to_string(), "END=".to_string()],
            "case {control_case}: expected the lines of a run with no array index set, got \
             {control_lines:?}"
        );

        // The PARENT is what its children add up to: a failed child makes it FAILED, and the
        // summary counts the real outcomes.
        let parent = until_terminal(&router, case, parent_id).await;
        assert_eq!(
            parent["status"].as_str(),
            Some(FAILED),
            "case {case:?}: a child failed, so the parent settles {FAILED}, got {parent}"
        );
        let summary = &parent["arrayProperties"]["statusSummary"];
        assert_eq!(
            summary[SUCCEEDED].as_i64(),
            Some(i64::from(row.failing_index)),
            "case {case:?}: expected only the indices before the failure counted as \
             {SUCCEEDED}, got {parent}"
        );
        assert_eq!(
            summary[FAILED].as_i64(),
            Some(i64::from(row.size - row.failing_index)),
            "case {case:?}: expected the failing index and every one after it counted as \
             {FAILED}, got {parent}"
        );
        for live in LIVE_STATUSES {
            assert_eq!(
                summary[*live].as_i64(),
                Some(0),
                "case {case:?}: every child is terminal, so {live} counts none, got {parent}"
            );
        }

        // `ListJobs` still enumerates every child of the array, blocked ones included.
        let mut every_child: Vec<String> = (0..row.size)
            .map(|index| format!("{parent_id}:{index}"))
            .collect();
        let mut terminal: Vec<String> = Vec::new();
        for status in [SUCCEEDED, FAILED] {
            terminal.extend(listed_children(&router, parent_id, status).await);
        }
        terminal.sort_unstable();
        every_child.sort_unstable();
        assert_eq!(
            terminal, every_child,
            "case {case:?}: expected every child of the array to be enumerated once settled"
        );

        // Each CHILD: the ones up to and including the failure ran, and the ones after it were
        // never attempted at all.
        let mut streams: Vec<String> = Vec::new();
        for index in 0..row.size {
            let child_case = format!("{case}: child {index}");
            let child_id = format!("{parent_id}:{index}");
            let detail = until_terminal(&router, &child_case, &child_id).await;
            assert_eq!(
                detail["arrayProperties"]["index"].as_i64(),
                Some(i64::from(index)),
                "case {child_case}: expected the child to report its own index, got {detail}"
            );
            let ran = index <= row.failing_index;
            let wanted_status = if index < row.failing_index {
                SUCCEEDED
            } else {
                FAILED
            };
            assert_eq!(
                detail["status"].as_str(),
                Some(wanted_status),
                "case {child_case}: expected {wanted_status}, got {detail}"
            );
            if !ran {
                // A child nothing attempted: no attempt, no stream, no exit code — the three
                // facts a run is what produces.
                assert_eq!(
                    detail["attempts"].as_array().map(Vec::len),
                    Some(0),
                    "case {child_case}: a child the failure before it stopped from running has \
                     no attempt, got {detail}"
                );
                assert!(
                    detail["container"]["logStreamName"].is_null(),
                    "case {child_case}: no container ran, so no log stream is reported, got \
                     {detail}"
                );
                assert!(
                    detail["container"]["exitCode"].is_null(),
                    "case {child_case}: no container ran, so no exit code is reported, got \
                     {detail}"
                );
                continue;
            }
            let wanted_code = if index == row.failing_index {
                row.exit_code
            } else {
                0
            };
            assert_eq!(
                detail["container"]["exitCode"].as_i64(),
                Some(wanted_code),
                "case {child_case}: expected the status its own container exited with, got \
                 {detail}"
            );
            assert_eq!(
                detail["attempts"].as_array().map(Vec::len),
                Some(1),
                "case {child_case}: a child that ran records the attempt it ran as, got {detail}"
            );
            let stream = detail["container"]["logStreamName"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {child_case}: expected the container to name its log stream, got \
                         {detail}"
                    )
                })
                .to_string();
            let wanted = expected_lines(row, index);
            let held =
                until_delivered(&router, &child_case, &array_group, &stream, wanted.len()).await;
            assert_eq!(
                held, wanted,
                "case {child_case}: expected exactly the lines its container printed, got {held:?}"
            );
            streams.push(stream);
        }

        // The group holds exactly the streams of the containers that RAN, and no line of an
        // index that never ran is anywhere in it.
        let mut unique = streams.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(
            unique.len(),
            streams.len(),
            "case {case:?}: each child that ran writes to a stream of its own, got {streams:?}"
        );
        assert_eq!(
            streams_of(&router, &array_group).await,
            unique,
            "case {case:?}: expected {array_group} to hold exactly the streams of the \
             containers that ran"
        );
        let every_line = every_line_in(&router, &array_group).await;
        for index in 0..row.size {
            for line in expected_lines(row, index) {
                assert!(
                    every_line.contains(&line),
                    "case {case:?}: expected {line:?} among the group's lines, got {every_line:?}"
                );
            }
            if index > row.failing_index {
                let never = format!("BEGIN={index}");
                assert!(
                    !every_line.contains(&never),
                    "case {case:?}: index {index} never ran, so {never:?} is nowhere in the \
                     group, got {every_line:?}"
                );
            }
        }
        // The failing index printed its first line and nothing after it.
        let after_failure = format!("END={}", row.failing_index);
        assert!(
            !every_line.contains(&after_failure),
            "case {case:?}: the failing index exited before its second line, so \
             {after_failure:?} is nowhere in the group, got {every_line:?}"
        );
    }

    // The child of a settled array reports the dependency the array form gave it, which is what
    // the ordering (and so the blocking) is.
    let (parent_id, _) = &submitted[0];
    let second = described(&router, &format!("{parent_id}:1")).await;
    assert_eq!(
        second["dependsOn"],
        json!([{"jobId": format!("{parent_id}:0"), "type": SEQUENTIAL}]),
        "expected the child at index 1 to depend on the index before it, got {second}"
    );
}
