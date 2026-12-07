// SPDX-License-Identifier: CC0-1.0

//! The RUN a placed job's declared work OCCUPIES, on capacity that can take no Amazon ECS task
//! — so the program is performed in this process — end to end over the wire.
//!
//! RULE under test: **a job whose container's program declares work is RUNNING for as long as
//! that work states it takes — `JobStatus$RUNNING` is where "the job is in the `RUNNING` state",
//! its container running the program it declared, and `JobDetail$startedAt`/`stoppedAt` are the
//! instants it entered and left that status (`smithy_query(query="shape",shape="JobStatus")`,
//! `smithy_query(query="doc",shape="JobDetail",member="startedAt")`) — compressed under this
//! emulator's own ceiling (`state::STATED_WORK_RUNS_FOR_MILLIS`), because the seconds are the
//! caller's own words and a client polling `JobStatus` may not be held for them. A program that
//! declares no work at all has nothing to be running, so it ends on the span the transition
//! itself takes.** That interval is what everything the job HOLDS while it runs — the quantity
//! of a consumable resource, the vCPUs of its compute environment — is in use for, so a job
//! whose work collapsed into nothing would report an idle system to the client watching it.
//!
//! The rows differ along what the rule generalises over: HOW MUCH work the program declares
//! (none, a second, two, the tens-of-seconds band a batch workload is written in, ten minutes),
//! HOW it is spelled (whole seconds, seconds with a fraction, two waits that add up, a wait
//! stated as the container's whole argument vector), WHERE the wait stands in the program and
//! WHAT the program then exits with — so no row's verdict comes from one recorded pair of
//! values. Every expectation is the documented reading of the row's own declaration, never a
//! number read back off a run.
//!
//! Nothing here is asserted on the wall clock: each job is polled for the CONDITION that it has
//! settled, and the interval each row judges is the one the job itself REPORTS (`stoppedAt`
//! less `startedAt`), which is this emulator's own record of the run and not a measurement of
//! how fast this machine got there.

use std::time::Duration;

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::state;

use crate::array_jobs_and_placement::managed_compute_environment;
use crate::job_lifecycle::{describe_job, job_definition, job_queue, Batch};

/// `JobStatus` members this suite judges by, spelled out rather than imported so a wrong
/// constant in the implementation cannot make it pass. Source:
/// `smithy_query(query="shape", shape="JobStatus")`.
const SUCCEEDED: &str = "SUCCEEDED";
const FAILED: &str = "FAILED";

/// How many times a job is looked at before this suite gives up on it: the whole life of a job
/// here is a handful of clock-owed moves plus the run its own program declares, so this many
/// looks at [`POLL_GAP`] apart is many times what the longest row needs, and the loop ends on
/// the CONDITION rather than on a deadline of its own.
const POLLS: usize = 6_000;

/// How long one look waits before the next: far below one span of the clock, so a status that is
/// occupied for a single span is still seen.
const POLL_GAP: Duration = Duration::from_millis(20);

/// One row: the program the job's container declares, how much work that program STATES in
/// milliseconds, and what the job must come to.
struct Row {
    case: &'static str,
    /// The `command` the container runs.
    command: &'static [&'static str],
    /// What the program's own waits add up to, in milliseconds — read off the row's program
    /// text, which is the only place the figure comes from.
    declares_millis: i64,
    /// The terminal `JobStatus` the program's own outcome decides.
    ends: &'static str,
    /// The `container.exitCode` it reports.
    exit_code: i64,
}

const ROWS: &[Row] = &[
    Row {
        // The CONTRAST: a program with no wait of its own declares no work, so there is nothing
        // for the job to be running and no interval is claimed for it.
        case: "a program that declares no work at all",
        command: &["/bin/sh", "-c", "echo hi"],
        declares_millis: 0,
        ends: SUCCEEDED,
        exit_code: 0,
    },
    Row {
        case: "a program that declares one second of work",
        command: &["/bin/sh", "-c", "sleep 1"],
        declares_millis: 1_000,
        ends: SUCCEEDED,
        exit_code: 0,
    },
    Row {
        // Two waits with a step between them: what the job is running is the work the WHOLE
        // program declares, not the first wait of it.
        case: "a program that declares two seconds over two waits",
        command: &["/bin/sh", "-c", "sleep 1; echo half; sleep 1; exit 0"],
        declares_millis: 2_000,
        ends: SUCCEEDED,
        exit_code: 0,
    },
    Row {
        // Seconds with a fraction, which the utility also reads, so the shape the seconds are
        // written in is not what the rule turns on.
        case: "a program that declares a second and a half, with a fraction",
        command: &["/bin/sh", "-c", "sleep 1.5; exit 3"],
        declares_millis: 1_500,
        ends: FAILED,
        exit_code: 3,
    },
    Row {
        // The band a dwelling batch workload is written in: far past the ceiling, so the run is
        // the ceiling and the job still ends on its program's own status.
        case: "a program that declares forty seconds of work",
        command: &["/bin/sh", "-c", "sleep 40; exit 7"],
        declares_millis: 40_000,
        ends: FAILED,
        exit_code: 7,
    },
    Row {
        // The wait stated as the container's WHOLE argument vector, and ten minutes of it.
        case: "a program whose whole argument vector is a wait of ten minutes",
        command: &["sleep", "600"],
        declares_millis: 600_000,
        ends: SUCCEEDED,
        exit_code: 0,
    },
];

/// The interval the run of `row` must OCCUPY, in milliseconds: the work its program declares,
/// under this emulator's ceiling on one declared run.
fn occupies_millis(row: &Row) -> i64 {
    row.declares_millis.min(state::STATED_WORK_RUNS_FOR_MILLIS)
}

/// `containerProperties` running `command`.
fn container_running(command: &[&str]) -> Value {
    json!({
        "image": "busybox",
        "command": command,
        "resourceRequirements": [
            {"type": "VCPU", "value": "1"},
            {"type": "MEMORY", "value": "512"},
        ],
    })
}

/// Look again until `job_id` reports a terminal `JobStatus`, and answer its last `JobDetail`.
async fn until_terminal(batch: &Batch, case: &str, job_id: &str) -> Value {
    for _ in 0..POLLS {
        let detail = describe_job(batch, job_id).await;
        match detail["status"].as_str().unwrap_or_default() {
            SUCCEEDED | FAILED => return detail,
            _ => tokio::time::sleep(POLL_GAP).await,
        }
    }
    panic!("case {case}: the job never reached a terminal status");
}

/// RULE: the run of a placed job occupies the work its container's program declares, under this
/// emulator's ceiling — so the interval the job reports between `startedAt` and `stoppedAt` is at
/// least that much — and the job still ends on the status its own program exited with.
#[tokio::test]
async fn a_declared_run_occupies_the_work_its_program_states() {
    let batch = Batch::new();
    let environment =
        managed_compute_environment(&batch, "ce-declared-run", state::STATE_ENABLED).await;
    let queue = job_queue(&batch, "q-declared-run", &environment).await;

    // Every row is submitted BEFORE any is waited on, so the runs the clock owes them happen
    // beside one another rather than one after another.
    let mut submitted: Vec<(&Row, String)> = Vec::with_capacity(ROWS.len());
    for (index, row) in ROWS.iter().enumerate() {
        let (definition, _) = job_definition(
            &batch,
            &format!("jd-declared-run-{index}"),
            container_running(row.command),
        )
        .await;
        let answered = batch
            .ok(
                "/v1/submitjob",
                json!({
                    "jobName": format!("declared-run-{index}"),
                    "jobQueue": &queue,
                    "jobDefinition": definition,
                }),
            )
            .await;
        let job_id = answered["jobId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {}: expected a jobId, got {answered}", row.case))
            .to_string();
        submitted.push((row, job_id));
    }

    for (row, job_id) in &submitted {
        let case = row.case;
        let detail = until_terminal(&batch, case, job_id).await;
        assert_eq!(
            detail["status"].as_str(),
            Some(row.ends),
            "case {case}: expected the job to end on its program's own status {}, got {detail}",
            row.ends
        );
        assert_eq!(
            detail["container"]["exitCode"].as_i64(),
            Some(row.exit_code),
            "case {case}: expected the status its program exited with ({}), got {detail}",
            row.exit_code
        );
        let started_at = detail["startedAt"].as_i64().unwrap_or_else(|| {
            panic!("case {case}: a job whose container ran reports startedAt, got {detail}")
        });
        let stopped_at = detail["stoppedAt"].as_i64().unwrap_or_else(|| {
            panic!("case {case}: a job whose container ran reports stoppedAt, got {detail}")
        });
        let occupied = stopped_at - started_at;
        let expected = occupies_millis(row);
        assert!(
            occupied >= expected,
            "case {case}: a run must occupy the work its program declares ({expected} ms of the \
             {} ms it states, under the ceiling), got {occupied} ms between {started_at} and \
             {stopped_at}",
            row.declares_millis
        );
        // The attempt that ran reports the same window the job does: one run, one pair of
        // instants.
        assert_eq!(
            detail["attempts"][0]["startedAt"].as_i64(),
            Some(started_at),
            "case {case}: the attempt reports the instant the job started running, got {detail}"
        );
        assert_eq!(
            detail["attempts"][0]["stoppedAt"].as_i64(),
            Some(stopped_at),
            "case {case}: the attempt reports the instant the job stopped, got {detail}"
        );
    }
}
