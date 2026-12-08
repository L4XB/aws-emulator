// SPDX-License-Identifier: CC0-1.0

//! The clock keeps driving a job AFTER the call that submitted it — including the children of a
//! SEQUENTIAL array that one of them fails.
//!
//! The RULE under test: **every transition this service's clock owes a job is materialised, and
//! published, with NO further call from any client — "AWS Batch sends job state change events to
//! EventBridge" is the polling-free way to watch a job, so a client that submits one and then
//! waits on the event stream still sees every status it takes, up to the terminal one.** The one
//! in-process pump that waits for a store's due instants is therefore never stopped by a caller's
//! own bookkeeping: a handler that hands its pump's task handle over AFTER that pump has already
//! stood down must leave the pump now driving the store alone, because an aborted pump releases
//! nothing — its claim would be held for good and every owed transition would fall to whoever
//! happened to call next.
//!
//! The rows differ along what the clock owes: a plain job the scheduler places (SUBMITTED through
//! its terminal status), and a `SEQUENTIAL` array whose first child's container exits non-zero,
//! which owes the failing child's own end AND the end of the child the failure leaves unattempted
//! ("you can specify a SEQUENTIAL type dependency without specifying a job ID for array jobs so
//! that each child array job completes sequentially, starting at index 0", `SubmitJob$dependsOn`).
//! Both are observed ONLY through the events EventBridge was given: nothing in the waiting loop
//! calls Batch, so the only thing that can move these jobs is the clock itself.
//!
//! Sources: the EventBridge reference page "AWS Batch events" for the `aws.batch` /
//! `Batch Job State Change` pair and the job detail it carries,
//! `smithy_query(query="shape",shape="JobStatus")` for the statuses, and
//! `smithy_query(query="doc",shape="SubmitJobRequest",member="dependsOn")` for the array form.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::state;

use crate::array_jobs_and_placement::managed_compute_environment;
use crate::job_lifecycle::{job_definition, job_queue, Batch};
use crate::job_state_change_events::published_for;

/// The terminal `JobStatus` values. Source: `smithy_query(query="shape",shape="JobStatus")`.
const SUCCEEDED: &str = "SUCCEEDED";
const FAILED: &str = "FAILED";

/// `ArrayJobDependency$SEQUENTIAL`.
const SEQUENTIAL: &str = "SEQUENTIAL";

/// The array the second row submits, the index whose container exits non-zero, and the status it
/// exits with.
const ARRAY_SIZE: i32 = 2;
const FAILING_INDEX: i32 = 0;
const FAILING_EXIT_CODE: i64 = 7;

/// How long the rows are given to settle on the clock alone: many times the spans the service
/// owes them, so a loaded machine delays this suite instead of breaking it. Every wait looks
/// again for the CONDITION.
const SETTLES_WITHIN: Duration = Duration::from_secs(120);

/// How long one look waits before the next, well under one clock-owed span.
fn poll_interval() -> Duration {
    let span = u64::try_from(state::JOB_PHASE_MILLIS).unwrap_or(500);
    Duration::from_millis((span / 10).max(5))
}

/// `containerProperties` whose program exits non-zero for [`FAILING_INDEX`] and zero for every
/// other index — including a job that is no array child at all, which reads no index.
fn container_running(program: &str) -> Value {
    json!({
        "image": "busybox",
        "command": ["sh", "-c", program],
        "resourceRequirements": [
            {"type": "VCPU", "value": "1"},
            {"type": "MEMORY", "value": "512"},
        ],
    })
}

/// The statuses the events published for `job_id` carry, oldest first — read out of the event
/// bus's own routing log, so observing costs no Batch call.
fn published_statuses(batch: &Batch, job_id: &str) -> Vec<String> {
    published_for(batch, job_id)
        .into_iter()
        .filter_map(|event| event.detail["status"].as_str().map(str::to_string))
        .collect()
}

/// Look again until the events published for `job_id` carry `wanted`, and answer the detail of
/// the event that did.
///
/// NOTHING here calls Batch: the only thing that can move the job while this waits is the clock
/// pump the submit left running.
async fn until_published(batch: &Batch, case: &str, job_id: &str, wanted: &str) -> Value {
    let deadline = Instant::now() + SETTLES_WITHIN;
    loop {
        if let Some(event) = published_for(batch, job_id)
            .into_iter()
            .find(|event| event.detail["status"].as_str() == Some(wanted))
        {
            return event.detail;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {job_id} to reach {wanted} on the clock alone, with no \
             further call; the statuses published for it were {:?}",
            published_statuses(batch, job_id)
        );
        tokio::time::sleep(poll_interval()).await;
    }
}

/// RULE: the clock finishes what a submit started with no further call — a plain job and the
/// children of a SEQUENTIAL array whose first child fails all reach their terminal status, and
/// publish it, while a stale handler hands its already-ended pump's handle over behind them.
#[tokio::test]
async fn the_clock_finishes_what_a_submit_started_with_no_further_call() {
    let batch = Batch::new();
    let environment =
        managed_compute_environment(&batch, "ce-clock-pump", state::STATE_ENABLED).await;
    let queue_arn = job_queue(&batch, "q-clock-pump", &environment).await;
    let (plain_definition, _) = job_definition(
        &batch,
        "jd-clock-pump-plain",
        container_running("echo ONLY=$AWS_BATCH_JOB_ARRAY_INDEX"),
    )
    .await;
    let (array_definition, _) = job_definition(
        &batch,
        "jd-clock-pump-array",
        container_running(
            "echo BEGIN=$AWS_BATCH_JOB_ARRAY_INDEX; \
             if [ \"$AWS_BATCH_JOB_ARRAY_INDEX\" = \"0\" ]; then exit 7; fi; \
             echo END=$AWS_BATCH_JOB_ARRAY_INDEX",
        ),
    )
    .await;

    // The claim a pump of this store takes, taken and given back here so the generation is one
    // that has ENDED: this is what a handler holds when its own pump stood down while a later
    // one took over. Looked for in a loop, because the setup above leaves the clock owed
    // transitions of its own and the pump driving them holds the claim until it is done.
    let stale = {
        let deadline = Instant::now() + SETTLES_WITHIN;
        loop {
            if let Some(generation) = batch.store().lock().start_clock_pump() {
                break generation;
            }
            assert!(
                Instant::now() < deadline,
                "setup: the store's clock pump never stood down after the setup calls"
            );
            tokio::time::sleep(poll_interval()).await;
        }
    };
    batch.store().lock().release_clock_pump(stale);

    let plain = batch
        .ok(
            "/v1/submitjob",
            json!({
                "jobName": "clock-pump-plain",
                "jobQueue": &queue_arn,
                "jobDefinition": plain_definition,
            }),
        )
        .await;
    let plain_id = plain["jobId"]
        .as_str()
        .unwrap_or_else(|| panic!("expected the plain job's jobId, got {plain}"))
        .to_string();
    let array = batch
        .ok(
            "/v1/submitjob",
            json!({
                "jobName": "clock-pump-array",
                "jobQueue": &queue_arn,
                "jobDefinition": array_definition,
                "arrayProperties": {"size": ARRAY_SIZE},
                "dependsOn": [{"type": SEQUENTIAL}],
            }),
        )
        .await;
    let parent_id = array["jobId"]
        .as_str()
        .unwrap_or_else(|| panic!("expected the array parent's jobId, got {array}"))
        .to_string();

    // The stale hand-over: a claim that has already been released, arriving with its task handle
    // AFTER the submits above started the pump that is now driving this store. It must not stop
    // that pump — every assertion below depends on the clock alone from here on.
    let ended = tokio::spawn(async {});
    batch.store().lock().set_clock_pump(stale, ended);

    // ROW ONE: the plain job walks to its terminal status on the clock.
    let plain_case = "a plain job left to the clock";
    let settled = until_published(&batch, plain_case, &plain_id, SUCCEEDED).await;
    assert_eq!(
        settled["container"]["exitCode"].as_i64(),
        Some(0),
        "case {plain_case:?}: expected the status its container exited with, got {settled}"
    );

    // ROW TWO: the array's failing child and the child that failure leaves unattempted both end
    // on the clock, and so does the parent they add up to.
    for index in 0..ARRAY_SIZE {
        let child_case = format!("child {index} of a SEQUENTIAL array whose first child fails");
        let child_id = state::array_child_job_id(&parent_id, index);
        let detail = until_published(&batch, &child_case, &child_id, FAILED).await;
        let expected_code = (index == FAILING_INDEX).then_some(FAILING_EXIT_CODE);
        assert_eq!(
            detail["container"]["exitCode"].as_i64(),
            expected_code,
            "case {child_case}: expected exitCode {expected_code:?} — the container's own status \
             for the child that ran, and none at all for the child nothing attempted, got {detail}"
        );
        let attempts = detail["attempts"].as_array().map(Vec::len);
        assert_eq!(
            attempts,
            Some(usize::from(index == FAILING_INDEX)),
            "case {child_case}: expected the attempt of a child that ran and none for one \
             nothing attempted, got {detail}"
        );
    }
    let parent_case = "the parent of a SEQUENTIAL array whose first child fails";
    let parent = until_published(&batch, parent_case, &parent_id, FAILED).await;
    assert_eq!(
        parent["arrayProperties"]["size"].as_i64(),
        Some(i64::from(ARRAY_SIZE)),
        "case {parent_case:?}: expected the parent to report the array's size, got {parent}"
    );
}
