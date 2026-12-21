// SPDX-License-Identifier: CC0-1.0

//! The concurrency ceiling a workflow may be written with, on both writes that carry it.
//!
//! RULE: `MaxConcurrentRuns` is the ceiling on the runs of a workflow that may be in flight at
//! once, so a write naming a ceiling below one run
//! ([`MIN_WORKFLOW_MAX_CONCURRENT_RUNS`]) describes a workflow nothing could ever start and is
//! refused with the operation's modelled `InvalidInputException` — the create registering
//! nothing and the update leaving the stored definition exactly as it stood — while a write
//! naming no ceiling at all states no limit and is served.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rows differ along what the rule generalises over: the ceiling the write names — one
//! below the floor, zero, a large negative one and the smallest integer the member can carry,
//! then the floor itself, the next value above it and a large one — and whether the write that
//! carries it is the create or the update.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::messages;
use service_com_amazonaws_glue_awsglue::state::MIN_WORKFLOW_MAX_CONCURRENT_RUNS;
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok};

/// The ceilings no workflow may be written with: the zero a client sends when it means "no
/// runs", which is the value one below the floor, and the extremes of the negative range
/// `MaxConcurrentRuns` (a `NullableInteger`, which the model constrains no range on) can
/// carry.
const BELOW_THE_FLOOR: [i32; 4] = [MIN_WORKFLOW_MAX_CONCURRENT_RUNS - 1, -1, -25, i32::MIN];

/// The ceilings a workflow may be written with: the floor itself, the value above it and a
/// large one.
const AT_OR_ABOVE_THE_FLOOR: [i32; 3] = [MIN_WORKFLOW_MAX_CONCURRENT_RUNS, 2, 1_000];

/// The `Workflow` structure `GetWorkflow` reports for `name`.
async fn get_workflow(router: &MultiServiceRouter, name: &str) -> Value {
    let body = ok(router, "GetWorkflow", &json!({ "Name": name })).await;
    body.get("Workflow")
        .cloned()
        .unwrap_or_else(|| panic!("GetWorkflow must report a Workflow, got {body}"))
}

/// Assert that `operation` refused `body` as the service refuses a ceiling below the floor.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) {
    let (status, answer) = call(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: {operation} must refuse with 400, got {status} with {answer}"
    );
    assert!(
        error_code(&answer).ends_with("InvalidInputException"),
        "case {case:?}: expected InvalidInputException, got {}",
        error_code(&answer)
    );
    assert_eq!(
        error_message(&answer),
        messages::WORKFLOW_MAX_CONCURRENT_RUNS_BELOW_MINIMUM,
        "case {case:?}: expected the service's own wording, got {:?}",
        error_message(&answer)
    );
}

/// A create naming a ceiling below the floor registers no workflow at all, and one naming a
/// ceiling at or above it stores exactly what it was sent.
#[tokio::test]
async fn a_create_naming_a_ceiling_below_one_run_registers_nothing() {
    let router = emulator();

    for (index, requested) in BELOW_THE_FLOOR.into_iter().enumerate() {
        let case = format!("a create asking for {requested} concurrent runs");
        let name = format!("refused-workflow-{index}");
        assert_refused(
            &router,
            &case,
            "CreateWorkflow",
            &json!({ "Name": &name, "MaxConcurrentRuns": requested }),
        )
        .await;

        // Nothing was registered: the name is still free, so a read of it misses.
        let (status, answer) = call(&router, "GetWorkflow", &json!({ "Name": &name })).await;
        assert_eq!(
            status, 400,
            "case {case:?}: the refused create registered nothing, got {status} with {answer}"
        );
        assert!(
            error_code(&answer).ends_with("EntityNotFoundException"),
            "case {case:?}: expected the workflow to be absent, got {}",
            error_code(&answer)
        );
    }

    for (index, requested) in AT_OR_ABOVE_THE_FLOOR.into_iter().enumerate() {
        let case = format!("a create asking for {requested} concurrent runs");
        let name = format!("accepted-workflow-{index}");
        ok(
            &router,
            "CreateWorkflow",
            &json!({ "Name": &name, "MaxConcurrentRuns": requested }),
        )
        .await;
        let stored = get_workflow(&router, &name).await;
        assert_eq!(
            stored.get("MaxConcurrentRuns").and_then(Value::as_i64),
            Some(i64::from(requested)),
            "case {case:?}: the create must store the ceiling it was sent, got {stored}"
        );
    }

    // A create naming no ceiling states no limit, which is a workflow with no such member.
    ok(&router, "CreateWorkflow", &json!({ "Name": "unbounded" })).await;
    let stored = get_workflow(&router, "unbounded").await;
    assert!(
        stored.get("MaxConcurrentRuns").is_none_or(Value::is_null),
        "case {:?}: a workflow naming no ceiling reports none, got {stored}",
        "a create naming no ceiling"
    );
}

/// An update naming a ceiling below the floor is refused and leaves the stored definition —
/// the ceiling the create stored, and every other member of it — exactly as it stood.
#[tokio::test]
async fn an_update_naming_a_ceiling_below_one_run_keeps_the_stored_definition() {
    let router = emulator();

    for (index, requested) in BELOW_THE_FLOOR.into_iter().enumerate() {
        let case = format!("an update asking for {requested} concurrent runs");
        let name = format!("updated-workflow-{index}");
        ok(
            &router,
            "CreateWorkflow",
            &json!({
                "Name": &name,
                "Description": "the create's description",
                "MaxConcurrentRuns": 4,
                "DefaultRunProperties": { "stage": "extract" },
            }),
        )
        .await;
        let before = get_workflow(&router, &name).await;

        assert_refused(
            &router,
            &case,
            "UpdateWorkflow",
            &json!({
                "Name": &name,
                "Description": "written nowhere",
                "MaxConcurrentRuns": requested,
            }),
        )
        .await;

        let after = get_workflow(&router, &name).await;
        assert_eq!(
            after, before,
            "case {case:?}: the refused update must leave the stored definition untouched, \
             it reports {after} where it stored {before}"
        );
    }

    // An update at the floor is served, which is what makes the refusals above about the
    // ceiling asked for rather than about the member being named at all.
    let name = "updated-workflow-accepted";
    ok(
        &router,
        "CreateWorkflow",
        &json!({ "Name": name, "MaxConcurrentRuns": 4 }),
    )
    .await;
    ok(
        &router,
        "UpdateWorkflow",
        &json!({ "Name": name, "MaxConcurrentRuns": MIN_WORKFLOW_MAX_CONCURRENT_RUNS }),
    )
    .await;
    let stored = get_workflow(&router, name).await;
    assert_eq!(
        stored.get("MaxConcurrentRuns").and_then(Value::as_i64),
        Some(i64::from(MIN_WORKFLOW_MAX_CONCURRENT_RUNS)),
        "case {:?}: the update must store the ceiling it was sent, got {stored}",
        "an update at the floor"
    );
}
