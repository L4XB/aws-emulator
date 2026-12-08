// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for how the run-batch STATE GUARDS word the `ValidationException`
//! they answer: `CancelRunBatch` on a batch in a state that admits no cancel, and
//! `DeleteBatch` on a batch that is still live.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is
//! what a signed AWS SDK request observes. The HTTP harness is the one
//! `private_workflow_runs` owns and the batch helpers are the ones `run_batches` owns.
//!
//! The rule under test: a state-guard refusal states the condition that blocked the call and
//! nothing else — the resource the modelled id names, the id the REQUEST carried, and the
//! status the resource holds in this emulator's state, with no enumeration of the states the
//! operation would admit. So `CancelRunBatch` answers `Batch <batchId> cannot be cancelled
//! as the status is <STATUS>`, `DeleteBatch` answers `Cannot delete batch <batchId> while
//! <STATUS>` and `DeleteRunBatch` answers `Runs in batch <batchId> cannot be deleted while
//! batch status is <STATUS>`, whichever blocking status the batch happens to hold and
//! however the request spelled an id the modelled `BatchId` (`@length(1..18)`, `^[0-9]+$`)
//! admits.
//!
//! Source for the status vocabulary: `smithy_query(query="shape",shape="BatchStatus")` and
//! the operation docs of `CancelRunBatch` ("Cancel is only allowed on batches in PENDING,
//! SUBMITTING, or INPROGRESS state"), `DeleteBatch` ("DeleteBatch requires the batch to
//! be in a terminal state: PROCESSED, FAILED, CANCELLED, RUNS_DELETE_FAILED, or
//! RUNS_DELETED") and `DeleteRunBatch` ("Delete is only allowed on batches in PROCESSED or
//! CANCELLED state"), reachable as
//! `smithy_query(query="operation",operation="CancelRunBatch,DeleteBatch,DeleteRunBatch")`.

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::private_workflow_runs::{emulator, error_code};
use crate::run_batches::{
    await_batch_status, batch_on_its_own_workflow, cancel_batch, delete_batch,
    delete_runs_in_batch, get_batch, status_of, BATCH_STATUSES, TERMINAL_BATCH_STATUSES,
};

/// The `BatchStatus` values `DeleteRunBatch` admits, so a row can tell a refusal that is
/// owed from a runs-delete that is taken.
/// Source: the `DeleteRunBatch` documentation, "Delete is only allowed on batches in
/// PROCESSED or CANCELLED state".
const RUNS_DELETABLE_BATCH_STATUSES: &[&str] = &["PROCESSED", "CANCELLED"];

/// The `BatchStatus` values `CancelRunBatch` admits, so a row can tell a refusal that is
/// owed from a cancel that is taken.
/// Source: the `CancelRunBatch` documentation, "Cancel is only allowed on batches in
/// PENDING, SUBMITTING, or INPROGRESS state".
const CANCELLABLE_BATCH_STATUSES: &[&str] = &["PENDING", "SUBMITTING", "INPROGRESS"];

/// The `BatchStatus` a batch a cancel has stopped rests in.
const CANCELLED: &str = "CANCELLED";

/// The `BatchStatus` a batch rests in once every run it submitted has stopped.
const PROCESSED: &str = "PROCESSED";

/// The `BatchStatus` a batch holds once every run it planned has been submitted.
const INPROGRESS: &str = "INPROGRESS";

/// The `message` member of a refusal body.
fn message_of(case: &str, body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: the refusal carried no message, got {body:?}"))
        .to_string()
}

/// Assert the modelled refusal shape of a state guard: HTTP 400 and `ValidationException`.
fn assert_validation_refusal(case: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 from the state guard, got {status} with {body:?}"
    );
    assert_eq!(
        error_code(body),
        "ValidationException",
        "case {case:?}: expected ValidationException, got {body:?}"
    );
}

/// The status a refusal names, taken from a message that must be exactly `prefix` + a value
/// the modelled `BatchStatus` admits — so the fixed text is asserted verbatim and nothing
/// follows the status.
fn status_named_by(case: &str, message: &str, prefix: &str) -> String {
    let named = message.strip_prefix(prefix).unwrap_or_else(|| {
        panic!("case {case:?}: expected the message to start {prefix:?}, got {message:?}")
    });
    assert!(
        BATCH_STATUSES.contains(&named),
        "case {case:?}: expected the message to end with a modelled BatchStatus \
         ({BATCH_STATUSES:?}), got {named:?} out of {message:?}"
    );
    named.to_string()
}

/// How a row spells the `batchId` it sends: a modelled `BatchId` is `^[0-9]+$`, so the same
/// batch is named by its minted id and by that id with leading zeros, and the refusal echoes
/// whichever spelling the request carried.
fn spellings(minted: &str) -> [(&'static str, String); 2] {
    [
        ("the minted id", minted.to_string()),
        ("that id with leading zeros", format!("00{minted}")),
    ]
}

#[tokio::test]
async fn a_cancel_a_settled_batch_admits_no_more_names_only_the_status_it_holds() {
    let router = emulator();

    // Two batches, settled the two ways a batch settles in this emulator: one stopped by a
    // cancel, one that ran its runs to the end. The rows differ along the status the guard
    // reports, which is what the rule's variable part is read from.
    let (_, cancelled_batch) = batch_on_its_own_workflow(&router, "cancelled batch", &["a"]).await;
    let (_, processed_batch) = batch_on_its_own_workflow(&router, "processed batch", &["a"]).await;

    // The cancel this batch does admit is taken first, so the row below is a SECOND cancel of
    // a batch that has already stopped.
    await_batch_status(&router, &cancelled_batch, INPROGRESS).await;
    let (status, body) = cancel_batch(&router, &cancelled_batch).await;
    assert_eq!(
        status, 202,
        "case \"cancelled batch\": a batch in {INPROGRESS} must admit a cancel, got {body:?}"
    );
    await_batch_status(&router, &cancelled_batch, CANCELLED).await;
    await_batch_status(&router, &processed_batch, PROCESSED).await;

    for (settled, batch_id) in [(CANCELLED, &cancelled_batch), (PROCESSED, &processed_batch)] {
        for (spelling, sent) in spellings(batch_id) {
            let case = format!("cancel of a {settled} batch named by {spelling}");
            let (status, body) = cancel_batch(&router, &sent).await;
            assert_validation_refusal(&case, status, &body);
            let expected = format!("Batch {sent} cannot be cancelled as the status is {settled}");
            assert_eq!(
                message_of(&case, &body),
                expected,
                "case {case:?}: expected the message {expected:?}, got {body:?}"
            );
        }
    }

    // The refusal changed nothing: the batches are still served in the status they settled
    // in, so the guard is a read of state and not a write to it.
    for (settled, batch_id) in [(CANCELLED, &cancelled_batch), (PROCESSED, &processed_batch)] {
        let case = format!("{settled} batch after its refused cancel");
        let (status, body) = get_batch(&router, batch_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the batch must still be served, got {body:?}"
        );
        assert_eq!(
            status_of(&case, &body),
            settled,
            "case {case:?}: the batch must still hold {settled}, got {body:?}"
        );
    }
}

/// Drive one delete row: every spelling of `batch_id` is refused while the batch is live,
/// and the refusal is worded as the rule states.
///
/// A batch the clock settled while the row was being driven is deletable instead, which is
/// asserted against the status read just before the call rather than against the clock.
async fn assert_delete_row(router: &MultiServiceRouter, row: &str, batch_id: &str) {
    for (spelling, sent) in spellings(batch_id) {
        let case = format!("delete of {row} named by {spelling}");
        let before = get_batch(router, &sent).await.1;
        let was_live = !TERMINAL_BATCH_STATUSES.contains(&status_of(&case, &before).as_str());
        let (status, body) = delete_batch(router, &sent).await;
        if status == 202 {
            // Only a batch the clock had already settled is deletable; a live one is not.
            assert!(
                !was_live,
                "case {case:?}: a live batch must not be deletable, got {body:?}"
            );
            // The record is gone, so no further spelling of it reaches the guard.
            return;
        }
        assert_validation_refusal(&case, status, &body);
        let message = message_of(&case, &body);
        let prefix = format!("Cannot delete batch {sent} while ");
        let named = status_named_by(&case, &message, &prefix);
        assert!(
            !TERMINAL_BATCH_STATUSES.contains(&named.as_str()),
            "case {case:?}: a refused delete names the LIVE status that blocked it, \
             got {named:?} out of {message:?}"
        );
    }
}

#[tokio::test]
async fn a_delete_a_live_batch_admits_no_more_names_only_the_status_it_holds() {
    let router = emulator();

    // The rows differ along where in its life the batch is when the delete lands: one that
    // has submitted every run it planned, one just started. Each batch is started
    // immediately before its row, so the clock has not carried it past the status the row is
    // about.
    let (_, mid_flight) = batch_on_its_own_workflow(&router, "inprogress batch", &["a", "b"]).await;
    await_batch_status(&router, &mid_flight, INPROGRESS).await;
    assert_delete_row(&router, "a batch mid-flight", &mid_flight).await;

    let (_, fresh) = batch_on_its_own_workflow(&router, "fresh batch", &["a"]).await;
    assert_delete_row(&router, "a batch just started", &fresh).await;

    // The same guard on the cancel path: the state the batch is in decides whether the
    // cancel is taken, and when it is refused the refusal names that state and nothing else.
    let (_, creating) = batch_on_its_own_workflow(&router, "creating batch", &["a"]).await;
    let case = "cancel of a batch still being set up";
    let before = get_batch(&router, &creating).await.1;
    let was_cancellable = CANCELLABLE_BATCH_STATUSES.contains(&status_of(case, &before).as_str());
    let (status, body) = cancel_batch(&router, &creating).await;
    if status == 202 {
        assert!(
            was_cancellable,
            "case {case:?}: a cancel was taken for a batch in no state that admits one, \
             got {before:?}"
        );
    } else {
        assert_validation_refusal(case, status, &body);
        let message = message_of(case, &body);
        let named = status_named_by(
            case,
            &message,
            &format!("Batch {creating} cannot be cancelled as the status is "),
        );
        assert!(
            !CANCELLABLE_BATCH_STATUSES.contains(&named.as_str()),
            "case {case:?}: a refused cancel names the status that blocked it, got {named:?} \
             out of {message:?}"
        );
    }
}

/// Drive one runs-delete row: every spelling of `batch_id` is refused while the batch is in
/// no state that admits a delete of its runs, and the refusal is worded as the rule states.
///
/// A batch the clock settled into a state that DOES admit one while the row was being driven
/// takes the runs-delete instead, which is asserted against the status read just before the
/// call rather than against the clock.
async fn assert_runs_delete_row(router: &MultiServiceRouter, row: &str, batch_id: &str) {
    for (spelling, sent) in spellings(batch_id) {
        let case = format!("runs-delete of {row} named by {spelling}");
        let before = get_batch(router, &sent).await.1;
        let was_admitted =
            RUNS_DELETABLE_BATCH_STATUSES.contains(&status_of(&case, &before).as_str());
        let (status, body) = delete_runs_in_batch(router, &sent).await;
        if status == 202 {
            assert!(
                was_admitted,
                "case {case:?}: a runs-delete was taken for a batch in no state that admits \
                 one, got {before:?}"
            );
            // The batch is now deleting its runs, so no further spelling meets the status
            // this row is about.
            return;
        }
        assert_validation_refusal(&case, status, &body);
        let message = message_of(&case, &body);
        let prefix = format!("Runs in batch {sent} cannot be deleted while batch status is ");
        let named = status_named_by(&case, &message, &prefix);
        assert!(
            !RUNS_DELETABLE_BATCH_STATUSES.contains(&named.as_str()),
            "case {case:?}: a refused runs-delete names the status that blocked it, \
             got {named:?} out of {message:?}"
        );
    }
}

#[tokio::test]
async fn a_runs_delete_a_batch_admits_no_more_names_only_the_status_it_holds() {
    let router = emulator();

    // The rows differ along where in its life the batch is when the runs-delete lands: one
    // whose runs are still in flight, and one still being set up, which has not submitted a
    // run at all. Each batch is started immediately before its row.
    let (_, mid_flight) =
        batch_on_its_own_workflow(&router, "runs-delete inprogress", &["a", "b"]).await;
    await_batch_status(&router, &mid_flight, INPROGRESS).await;
    assert_runs_delete_row(&router, "a batch mid-flight", &mid_flight).await;

    let (_, fresh) = batch_on_its_own_workflow(&router, "runs-delete fresh", &["a"]).await;
    assert_runs_delete_row(&router, "a batch just started", &fresh).await;
}
