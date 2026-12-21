// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the one cross-member rule the two default run-storage settings
//! of a workflow obey.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is
//! what a signed AWS SDK request observes. The HTTP harness is the one
//! `private_workflow_runs` owns and the version/update routes are `resource_updates`'.
//!
//! The rule under test: an operation that sets the default run storage of a workflow, or of
//! one of its versions, refuses a request that names DYNAMIC storage together with a storage
//! capacity — DYNAMIC storage scales itself, so there is no fixed size to choose — with the
//! modelled `ValidationException` (HTTP 400) and the fixed sentence the service states that
//! condition with, and the refused call writes nothing. The same request without the capacity
//! is accepted and reads back DYNAMIC with no capacity at all, and a capacity named beside
//! STATIC storage is accepted and read back.
//!
//! A RUN is not covered by it: `StartRun`'s own `storageCapacity` documents that "the system
//! ignores any value that you enter" when the storage type is DYNAMIC, which
//! `private_workflow_runs` pins.
//!
//! The rows differ along what the rule generalises over: which of the four operations carries
//! the pair, whether the record is being created or updated, whether it is a workflow or one
//! of its versions, and the capacity's value across the published bounds of its range.

use serde_json::{json, Value};
use service_com_amazonaws_omics_omics::state::DYNAMIC_STORAGE_CAPACITY_MESSAGE;
use smithy_server_runtime::MultiServiceRouter;

use crate::private_workflow_runs::{
    create_workflow, created_id, emulator, error_code, get_workflow, items, list_workflows,
};
use crate::resource_updates::{create_version, get_version, update_version, update_workflow};

/// The capacities each row is exercised with: both published bounds of the modelled
/// `storageCapacity` range and one value between them. Source: the `storageCapacity` member
/// of `CreateWorkflowRequest` — `@range(min: 0, max: 100000)`.
const CAPACITIES: &[i64] = &[0, 1200, 100_000];

/// The storage settings the update rows start from, so a refused update is seen to have left
/// BOTH members as they stood rather than only the one it named.
const STARTING_TYPE: &str = "STATIC";
const STARTING_CAPACITY: i64 = 500;

/// Assert a refusal is the modelled 400 for this rule, carrying the service's own fixed
/// wording for it.
fn assert_capacity_refusal(case: &str, operation: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400 from {operation}, got {body:?}"
    );
    assert_eq!(
        error_code(body),
        "ValidationException",
        "case {case:?}: expected ValidationException from {operation}, got {body:?}"
    );
    assert_eq!(
        body.get("message").and_then(Value::as_str),
        Some(DYNAMIC_STORAGE_CAPACITY_MESSAGE),
        "case {case:?}: expected the service's own wording from {operation}, got {body:?}"
    );
}

/// The two storage members a record reports: `(storageType, storageCapacity)`.
fn storage_settings(body: &Value) -> (Option<&str>, Option<i64>) {
    (
        body.get("storageType").and_then(Value::as_str),
        body.get("storageCapacity").and_then(Value::as_i64),
    )
}

/// A workflow carrying the starting storage settings, and one version of it carrying the
/// same: what the update rows aim at.
async fn update_targets(router: &MultiServiceRouter) -> (String, String) {
    let (status, body) = create_workflow(
        router,
        &json!({
            "requestId": "update-target",
            "name": "update target",
            "storageType": STARTING_TYPE,
            "storageCapacity": STARTING_CAPACITY,
        }),
    )
    .await;
    let workflow = created_id("update target", status, &body);
    let version = "target".to_string();
    let (status, body) = create_version(
        router,
        &workflow,
        &json!({
            "versionName": version,
            "requestId": "update-target-version",
            "storageType": STARTING_TYPE,
            "storageCapacity": STARTING_CAPACITY,
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "the update target's version must be created, got {body:?}"
    );
    (workflow, version)
}

#[tokio::test]
async fn a_storage_capacity_named_with_dynamic_run_storage_is_refused() {
    let router = emulator();
    let (workflow, version) = update_targets(&router).await;

    for capacity in CAPACITIES {
        // 1. CreateWorkflow: the refused call creates nothing, so no workflow is listed
        //    under the name it carried.
        let case = format!("CreateWorkflow with a capacity of {capacity}");
        let name = format!("dynamic-create-{capacity}");
        let (status, body) = create_workflow(
            &router,
            &json!({
                "requestId": format!("create-{capacity}"),
                "name": name,
                "storageType": "DYNAMIC",
                "storageCapacity": capacity,
            }),
        )
        .await;
        assert_capacity_refusal(&case, "CreateWorkflow", status, &body);
        let (status, listed) = list_workflows(&router, &format!("?name={name}")).await;
        let page = items(&case, status, &listed);
        assert!(
            page.is_empty(),
            "case {case:?}: a refused create must leave no workflow behind, got {listed:?}"
        );

        // 2. CreateWorkflowVersion: likewise, the version it named is not one the workflow
        //    holds afterwards.
        let case = format!("CreateWorkflowVersion with a capacity of {capacity}");
        let version_name = format!("dynamic-{capacity}");
        let (status, body) = create_version(
            &router,
            &workflow,
            &json!({
                "versionName": version_name,
                "requestId": format!("create-version-{capacity}"),
                "storageType": "DYNAMIC",
                "storageCapacity": capacity,
            }),
        )
        .await;
        assert_capacity_refusal(&case, "CreateWorkflowVersion", status, &body);
        let (status, body) = get_version(&router, &workflow, &version_name).await;
        assert_eq!(
            status, 404,
            "case {case:?}: a refused create must leave no version behind, got {body:?}"
        );

        // 3. UpdateWorkflow: the workflow still reports the settings it was created with.
        let case = format!("UpdateWorkflow with a capacity of {capacity}");
        let (status, body) = update_workflow(
            &router,
            &workflow,
            &json!({ "storageType": "DYNAMIC", "storageCapacity": capacity }),
        )
        .await;
        assert_capacity_refusal(&case, "UpdateWorkflow", status, &body);
        let (status, body) = get_workflow(&router, &workflow).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the workflow must still read back, got {body:?}"
        );
        assert_eq!(
            storage_settings(&body),
            (Some(STARTING_TYPE), Some(STARTING_CAPACITY)),
            "case {case:?}: a refused update must leave both storage members, got {body:?}"
        );

        // 4. UpdateWorkflowVersion: the same, one level down.
        let case = format!("UpdateWorkflowVersion with a capacity of {capacity}");
        let (status, body) = update_version(
            &router,
            &workflow,
            &version,
            &json!({ "storageType": "DYNAMIC", "storageCapacity": capacity }),
        )
        .await;
        assert_capacity_refusal(&case, "UpdateWorkflowVersion", status, &body);
        let (status, body) = get_version(&router, &workflow, &version).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the version must still read back, got {body:?}"
        );
        assert_eq!(
            storage_settings(&body),
            (Some(STARTING_TYPE), Some(STARTING_CAPACITY)),
            "case {case:?}: a refused update must leave both storage members, got {body:?}"
        );
    }
}

#[tokio::test]
async fn dynamic_run_storage_is_accepted_when_no_capacity_is_named() {
    let router = emulator();

    // The control the refusal is about: the same request WITHOUT the capacity is served, and
    // the record reads back DYNAMIC with no capacity at all.
    let (status, body) = create_workflow(
        &router,
        &json!({
            "requestId": "dynamic-only",
            "name": "dynamic only",
            "storageType": "DYNAMIC",
        }),
    )
    .await;
    let workflow = created_id("a DYNAMIC workflow", status, &body);
    let (status, body) = get_workflow(&router, &workflow).await;
    assert_eq!(
        status, 200,
        "a DYNAMIC workflow must read back, got {body:?}"
    );
    assert_eq!(
        storage_settings(&body),
        (Some("DYNAMIC"), None),
        "a DYNAMIC workflow must report no capacity, got {body:?}"
    );

    let (status, body) = create_version(
        &router,
        &workflow,
        &json!({
            "versionName": "dynamic-only",
            "requestId": "dynamic-only-version",
            "storageType": "DYNAMIC",
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "a DYNAMIC version must be created, got {body:?}"
    );
    let (status, body) = get_version(&router, &workflow, "dynamic-only").await;
    assert_eq!(status, 200, "a DYNAMIC version must read back, got {body:?}");
    assert_eq!(
        storage_settings(&body),
        (Some("DYNAMIC"), None),
        "a DYNAMIC version must report no capacity, got {body:?}"
    );

    // And a capacity is what STATIC storage takes: every value of the range is accepted
    // beside it, on the create and on the update alike, and read back.
    for capacity in CAPACITIES {
        let case = format!("STATIC with a capacity of {capacity}");
        let (status, body) = create_workflow(
            &router,
            &json!({
                "requestId": format!("static-{capacity}"),
                "name": format!("static-{capacity}"),
                "storageType": "STATIC",
                "storageCapacity": capacity,
            }),
        )
        .await;
        let id = created_id(&case, status, &body);
        let (status, body) = get_workflow(&router, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the workflow must read back, got {body:?}"
        );
        assert_eq!(
            storage_settings(&body),
            (Some("STATIC"), Some(*capacity)),
            "case {case:?}: a STATIC workflow must report the capacity it was given, got \
             {body:?}"
        );

        let (status, body) = update_workflow(
            &router,
            &id,
            &json!({ "storageType": "STATIC", "storageCapacity": capacity }),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected 202 from UpdateWorkflow, got {body:?}"
        );
        let (status, body) = get_workflow(&router, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the updated workflow must read back, got {body:?}"
        );
        assert_eq!(
            storage_settings(&body),
            (Some("STATIC"), Some(*capacity)),
            "case {case:?}: the update must have been applied, got {body:?}"
        );
    }
}
