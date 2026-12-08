// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `DeleteRunBatch`: the delete of the RUNS of a batch, which is
//! "separate from DeleteBatch, which removes the batch metadata".
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is
//! what a signed AWS SDK request observes. The HTTP harness is the one
//! `private_workflow_runs` owns and the batch helpers are the ones `run_batches` owns.
//!
//! The rule under test: an accepted runs-delete submits one delete per run the batch
//! STARTED — the same delete `DeleteRun` applies to one run, so a run that operation would
//! refuse is a submission that failed rather than a record taken away behind its guard — and
//! the counts `GetBatch` reports in its `submissionSummary` are read off those submissions.
//! The batch's own record stays and carries the transient `RUNS_DELETING`, which the clock
//! settles into `RUNS_DELETED` when every submission succeeded and into `RUNS_DELETE_FAILED`
//! when any did not ("RUNS_DELETE_FAILED (run deletion failed for some or all runs)").
//!
//! Source: `smithy_query(query="operation",operation="DeleteRunBatch,GetBatch")` and
//! `smithy_query(query="shape",shape="BatchStatus,SubmissionStatus,SubmissionSummary")`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::private_workflow_runs::{
    assert_members, delete_run, emulator, error_code, get_run, POLL_INTERVAL, SETTLE_DEADLINE,
};
use crate::run_batches::{
    await_batch_status, batch_on_its_own_workflow, delete_batch, delete_runs_in_batch, get_batch,
    list_runs_in_batch, status_of,
};

/// The `BatchStatus` a batch rests in once every run it submitted has stopped, which is one
/// of the two states `DeleteRunBatch` admits: "Delete is only allowed on batches in
/// PROCESSED or CANCELLED state."
const PROCESSED: &str = "PROCESSED";

/// The transient `BatchStatus` an accepted runs-delete leaves the batch in.
const RUNS_DELETING: &str = "RUNS_DELETING";

/// The `BatchStatus` the clock owes a batch every one of whose run deletes was taken.
const RUNS_DELETED: &str = "RUNS_DELETED";

/// The `BatchStatus` the clock owes a batch some of whose run deletes were not taken.
const RUNS_DELETE_FAILED: &str = "RUNS_DELETE_FAILED";

/// The `SubmissionStatus` of a run whose delete the runs-delete carried out.
const DELETE_SUCCESS: &str = "DELETE_SUCCESS";

/// The `SubmissionStatus` of a run the runs-delete could not take away.
const DELETE_FAILED: &str = "DELETE_FAILED";

/// The `runId` of each entry `ListRunsInBatch` reports, paired with the `submissionStatus`
/// the entry carries, in page order.
async fn submissions(
    router: &MultiServiceRouter,
    case: &str,
    batch_id: &str,
) -> Vec<(String, String)> {
    let (status, body) = list_runs_in_batch(router, batch_id, "").await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 listing the runs of batch {batch_id}, got {body:?}"
    );
    body.get("runs")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: the page carried no runs, got {body:?}"))
        .iter()
        .map(|entry| {
            let run_id = entry
                .get("runId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let submission = entry
                .get("submissionStatus")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: an entry carried no submissionStatus, got {entry:?}")
                })
                .to_string();
            (run_id, submission)
        })
        .collect()
}

/// The batch as `GetBatch` reports it, after asserting the read succeeded.
async fn read_batch(router: &MultiServiceRouter, case: &str, batch_id: &str) -> Value {
    let (status, body) = get_batch(router, batch_id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 reading batch {batch_id}, got {body:?}"
    );
    body
}

/// Read the batch until its `submissionSummary` carries `expected`, and answer that
/// response.
///
/// Polling the CONDITION rather than sleeping a fixed span: what is asserted is that the
/// counts arrive, not when a single read happened to land.
async fn await_submission_summary(
    router: &MultiServiceRouter,
    case: &str,
    batch_id: &str,
    expected: &Value,
) -> Value {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let body = read_batch(router, case, batch_id).await;
        let summary = body.get("submissionSummary").cloned().unwrap_or(Value::Null);
        let carried = expected
            .as_object()
            .expect("an object of expected counts")
            .iter()
            .all(|(member, want)| summary.get(member) == Some(want));
        if carried {
            return body;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: batch {batch_id} must report the submission counts {expected} \
             within {SETTLE_DEADLINE:?}, last read {body:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

#[tokio::test]
async fn a_runs_delete_takes_the_runs_the_batch_started_and_leaves_the_batch() {
    let case = "runs delete";
    let router = emulator();
    let (_, batch_id) = batch_on_its_own_workflow(&router, case, &["first", "second"]).await;

    // "Delete is only allowed on batches in PROCESSED or CANCELLED state": the batch is
    // driven to one of them, and the runs it started are served before the delete, so what
    // the delete takes away is state that was really there.
    await_batch_status(&router, &batch_id, PROCESSED).await;
    let before = submissions(&router, case, &batch_id).await;
    assert_eq!(
        before.len(),
        2,
        "case {case:?}: the batch must report the two runs it started, got {before:?}"
    );
    for (run_id, _) in &before {
        let (status, run) = get_run(&router, run_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: run {run_id} must be served before the runs-delete, got {run:?}"
        );
    }

    let (status, body) = delete_runs_in_batch(&router, &batch_id).await;
    assert_eq!(
        status, 202,
        "case {case:?}: a batch in {PROCESSED} must admit a runs-delete, got {body:?}"
    );
    assert_eq!(
        body,
        json!({}),
        "case {case:?}: DeleteRunBatch models no output member, so its body is the empty \
         object, got {body:?}"
    );

    // Every run the batch started is GONE from the one run store every run operation reads:
    // the delete was carried out, not just reported.
    for (run_id, _) in &before {
        let (status, run) = get_run(&router, run_id).await;
        assert_eq!(
            status, 404,
            "case {case:?}: run {run_id} must be gone after the runs-delete, got {run:?}"
        );
        assert_eq!(
            error_code(&run),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException for run {run_id}, got {run:?}"
        );
    }

    // The batch's own record stays, and reports the submissions it made.
    let during = read_batch(&router, case, &batch_id).await;
    let status = status_of(case, &during);
    assert!(
        status == RUNS_DELETING || status == RUNS_DELETED,
        "case {case:?}: a batch whose runs-delete was taken is deleting them or has, \
         got {status:?} in {during:?}"
    );
    assert_members(
        case,
        "GetBatch submissionSummary",
        &json!({
            "successfulDeleteSubmissionCount": 2,
            "failedDeleteSubmissionCount": 0,
        }),
        &during.get("submissionSummary").cloned().unwrap_or(Value::Null),
    );
    assert_members(
        case,
        "GetBatch runSummary",
        &json!({ "deletedRunCount": 2 }),
        &during.get("runSummary").cloned().unwrap_or(Value::Null),
    );
    for (run_id, submission) in submissions(&router, case, &batch_id).await {
        assert_eq!(
            submission, DELETE_SUCCESS,
            "case {case:?}: entry {run_id} must report the delete it took, got {submission:?}"
        );
    }

    // The clock owes the batch the end state its submissions established.
    await_batch_status(&router, &batch_id, RUNS_DELETED).await;

    // A second runs-delete has nothing left to delete: the batch is in no state that admits
    // one, which is the modelled 400 naming the state it is in.
    let (status, body) = delete_runs_in_batch(&router, &batch_id).await;
    assert_eq!(
        status, 400,
        "case {case:?}: a batch whose runs are gone must admit no second runs-delete, \
         got {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "case {case:?}: expected ValidationException, got {body:?}"
    );
    let expected =
        format!("Runs in batch {batch_id} cannot be deleted while batch status is {RUNS_DELETED}");
    assert_eq!(
        body.get("message").and_then(Value::as_str),
        Some(expected.as_str()),
        "case {case:?}: expected the message {expected:?}, got {body:?}"
    );

    // `RUNS_DELETED` is one of the terminal states `DeleteBatch` requires, so the batch's own
    // record can now be reclaimed — the two deletes are separate operations on separate
    // resources.
    let (status, body) = delete_batch(&router, &batch_id).await;
    assert_eq!(
        status, 202,
        "case {case:?}: a batch in {RUNS_DELETED} must be deletable, got {body:?}"
    );
    let (status, body) = get_batch(&router, &batch_id).await;
    assert_eq!(
        status, 404,
        "case {case:?}: the deleted batch must no longer be served, got {body:?}"
    );
}

#[tokio::test]
async fn a_run_the_delete_cannot_take_is_a_failed_delete_submission() {
    let case = "partly successful runs delete";
    let router = emulator();
    let (_, batch_id) = batch_on_its_own_workflow(&router, case, &["first", "second"]).await;
    await_batch_status(&router, &batch_id, PROCESSED).await;

    // One run is deleted under its OWN delete first, so the batch's runs-delete meets a run
    // whose record is already gone: "Delete operations are non-atomic and may be partially
    // successful."
    let entries = submissions(&router, case, &batch_id).await;
    let (taken, _) = entries
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the batch started no runs, got {entries:?}"));
    let (status, body) = delete_run(&router, &taken).await;
    assert_eq!(
        status, 202,
        "case {case:?}: the run must be deletable on its own, got {body:?}"
    );

    let (status, body) = delete_runs_in_batch(&router, &batch_id).await;
    assert_eq!(
        status, 202,
        "case {case:?}: a batch in {PROCESSED} must admit a runs-delete, got {body:?}"
    );

    // The counts are read off what the submissions really did: one run was there to delete,
    // the other was not.
    let body = await_submission_summary(
        &router,
        case,
        &batch_id,
        &json!({
            "successfulDeleteSubmissionCount": 1,
            "failedDeleteSubmissionCount": 1,
        }),
    )
    .await;
    assert_eq!(
        body.get("id").and_then(Value::as_str),
        Some(batch_id.as_str()),
        "case {case:?}: GetBatch must report the batch it was asked for, got {body:?}"
    );

    for (run_id, submission) in submissions(&router, case, &batch_id).await {
        let expected = if run_id == taken {
            DELETE_FAILED
        } else {
            DELETE_SUCCESS
        };
        assert_eq!(
            submission, expected,
            "case {case:?}: entry {run_id} must report the delete submission it made, \
             got {submission:?}"
        );
    }

    // "RUNS_DELETE_FAILED (run deletion failed for some or all runs)".
    await_batch_status(&router, &batch_id, RUNS_DELETE_FAILED).await;
}
