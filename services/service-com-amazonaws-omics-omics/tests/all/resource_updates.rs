// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the `Update*` family of this service: `UpdateWorkflow`,
//! `UpdateWorkflowVersion`, `UpdateRunCache` and `UpdateSequenceStore`.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is
//! what a signed AWS SDK request observes. The HTTP harness is the one
//! `private_workflow_runs` owns.
//!
//! The rule under test: an update writes every member its request names through to the one
//! stored record its path identifies and leaves every member it does not name exactly as it
//! stood, so each later read of that resource — whichever operation reads it — reports the
//! values last written and nothing else about the record moves.
//!
//! Asserted over the class rather than over one request:
//!
//! * one table per updatable resource, whose rows vary which members the update names, how
//!   many, whether the create had set them, the catalog value named (every `StorageType`,
//!   every `CacheBehavior`) and both published bounds of the `storageCapacity` range;
//! * every reader of a resource agrees with every other, which is why the run cache is read
//!   back through `GetRunCache` AND `ListRunCaches`;
//! * successive updates accumulate: the value a read reports for a member is the one the
//!   last update naming it wrote;
//! * a sequence store reports `updateTime` only once an update has changed it, and that
//!   instant is no earlier than its `creationTime`;
//! * a value outside a published constraint is refused and changes nothing;
//! * an id no resource holds is the modelled 404, however the id is shaped, and stores
//!   nothing.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::private_workflow_runs::{
    assert_absent, assert_members, assert_timestamp, call, create_workflow, created_id, emulator,
    error_code, get_workflow, items, tag_map, CAPACITY_RANGE, STORAGE_TYPES,
};
// The sequence-store routes are that suite's, so each is declared once for the whole slice.
use crate::sequence_stores::{create_store, get_store};

/// An S3 location satisfying the modelled `S3UriForBucketOrObject` pattern a run cache's
/// `cacheS3Uri` must match.
const CACHE_LOCATION: &str = "s3://omics-emulator-cache/cache/";

/// An S3 location satisfying the modelled `FallbackLocation` pattern.
const FALLBACK_LOCATION: &str = "s3://omics-emulator-fallback/failed/";

/// An S3 location satisfying the modelled `AccessLogLocation` pattern.
const ACCESS_LOG_LOCATION: &str = "s3://omics-emulator-logs/access/";

/// Every value the modelled `CacheBehavior` enum admits.
/// Source: `smithy_query(query="shape",shape="CacheBehavior")` -> CACHE_ON_FAILURE |
/// CACHE_ALWAYS.
const CACHE_BEHAVIORS: &[&str] = &["CACHE_ON_FAILURE", "CACHE_ALWAYS"];

/// The published bounds of the modelled `WorkflowName` length (1..128).
/// Source: the `name` member of `UpdateWorkflowRequest`.
const WORKFLOW_NAME_LENGTH: (usize, usize) = (1, 128);

/// The members of a stored workflow no update can move: `UpdateWorkflowRequest` models
/// none of them, so each must read back after an update exactly as it did before.
/// Source: `UpdateWorkflowRequest` -> id | name | description | storageType |
/// storageCapacity | readmeMarkdown, against `GetWorkflowResponse`.
const WORKFLOW_UNTOUCHED: &[&str] = &[
    "arn",
    "id",
    "uuid",
    "type",
    "engine",
    "definition",
    "digest",
    "main",
    "accelerators",
    "creationTime",
    "tags",
];

/// The same, for a stored workflow version against `UpdateWorkflowVersionRequest`.
const VERSION_UNTOUCHED: &[&str] = &[
    "arn",
    "workflowId",
    "versionName",
    "uuid",
    "type",
    "engine",
    "definition",
    "digest",
    "main",
    "accelerators",
    "creationTime",
    "tags",
];

/// The same, for a stored run cache against `UpdateRunCacheRequest`.
const RUN_CACHE_UNTOUCHED: &[&str] = &[
    "arn",
    "id",
    "cacheS3Uri",
    "cacheBucketOwnerId",
    "status",
    "creationTime",
    "tags",
];

/// The same, for a stored sequence store against `UpdateSequenceStoreRequest`. `updateTime`
/// is excluded because an update is exactly what stamps it.
const SEQUENCE_STORE_UNTOUCHED: &[&str] = &[
    "arn",
    "id",
    "status",
    "creationTime",
    "eTagAlgorithmFamily",
    "sseConfig",
];

// ---------------------------------------------------------------------------
// Routes
// ---------------------------------------------------------------------------

/// `POST /workflow/{id}` — the modelled `UpdateWorkflow` binding.
///
/// This module owns the update harness, so the routes a suite asserting an update's own
/// refusals reuses are `pub(crate)`.
pub(crate) async fn update_workflow(
    router: &MultiServiceRouter,
    id: &str,
    body: &Value,
) -> (u16, Value) {
    call(router, "POST", &format!("/workflow/{id}"), Some(body)).await
}

/// `POST /workflow/{workflowId}/version`.
pub(crate) async fn create_version(
    router: &MultiServiceRouter,
    workflow_id: &str,
    body: &Value,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!("/workflow/{workflow_id}/version"),
        Some(body),
    )
    .await
}

/// `GET /workflow/{workflowId}/version/{versionName}`.
pub(crate) async fn get_version(
    router: &MultiServiceRouter,
    workflow_id: &str,
    version_name: &str,
) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("/workflow/{workflow_id}/version/{version_name}"),
        None,
    )
    .await
}

/// `POST /workflow/{workflowId}/version/{versionName}` — the modelled
/// `UpdateWorkflowVersion` binding.
pub(crate) async fn update_version(
    router: &MultiServiceRouter,
    workflow_id: &str,
    version_name: &str,
    body: &Value,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!("/workflow/{workflow_id}/version/{version_name}"),
        Some(body),
    )
    .await
}

/// `POST /runCache`.
async fn create_cache(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "POST", "/runCache", Some(body)).await
}

/// `GET /runCache/{id}`.
async fn get_cache(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    call(router, "GET", &format!("/runCache/{id}"), None).await
}

/// `POST /runCache/{id}` — the modelled `UpdateRunCache` binding.
async fn update_cache(router: &MultiServiceRouter, id: &str, body: &Value) -> (u16, Value) {
    call(router, "POST", &format!("/runCache/{id}"), Some(body)).await
}

/// `GET /runCache`.
async fn list_caches(router: &MultiServiceRouter) -> (u16, Value) {
    call(router, "GET", "/runCache", None).await
}

/// `PATCH /sequencestore/{id}` — the modelled `UpdateSequenceStore` binding.
async fn update_store(router: &MultiServiceRouter, id: &str, body: &Value) -> (u16, Value) {
    call(router, "PATCH", &format!("/sequencestore/{id}"), Some(body)).await
}

// ---------------------------------------------------------------------------
// Shared assertions
// ---------------------------------------------------------------------------

/// A row of an update table: what the resource was created with, what one update names, and
/// what every later read must then report.
struct UpdateCase {
    /// How the row is reported in a failure, and the resource's idempotency token.
    case: &'static str,
    /// The create body, without the token the row's `case` fills in.
    create: Value,
    /// The update body, which carries no id: the id travels in the path.
    update: Value,
    /// Every member a read must carry with exactly this value after the update.
    expected: Value,
    /// Members a read must NOT carry after the update: an update invents nothing for a
    /// member neither it nor the create named.
    absent: &'static [&'static str],
}

/// `body` with `member` set to `value`.
fn with_member(body: &Value, member: &str, value: Value) -> Value {
    let mut object: Map<String, Value> = body.as_object().cloned().unwrap_or_default();
    object.insert(member.to_string(), value);
    Value::Object(object)
}

/// Assert the modelled 202-with-no-body a successful update of a workflow, a version or a
/// run cache answers.
fn assert_accepted(case: &str, operation: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 202,
        "case {case:?}: expected 202 from {operation}, got {body:?}"
    );
    assert_eq!(
        body,
        &Value::Null,
        "case {case:?}: expected no response body from {operation}, got {body:?}"
    );
}

/// Assert every member of `untouched` reads the same before and after an update.
fn assert_untouched(case: &str, untouched: &[&str], before: &Value, after: &Value) {
    for member in untouched {
        assert_eq!(
            after.get(*member),
            before.get(*member),
            "case {case:?}: expected {member} to stay {:?}, got {:?}",
            before.get(*member),
            after.get(*member)
        );
    }
}

// ---------------------------------------------------------------------------
// UpdateWorkflow -> GetWorkflow
// ---------------------------------------------------------------------------

/// The workflow table. The rows differ along what the rule generalises over: which members
/// the update names, how many, whether the create had set them, every value of the
/// `storageType` catalog and both published bounds of the `storageCapacity` range.
fn workflow_cases() -> Vec<UpdateCase> {
    let (low, high) = CAPACITY_RANGE;
    vec![
        UpdateCase {
            case: "the name alone, leaving every other member as created",
            create: json!({ "name": "tally workflow", "description": "before the update" }),
            update: json!({ "name": "tally workflow (renamed)" }),
            expected: json!({
                "name": "tally workflow (renamed)",
                "description": "before the update",
                // The create named no storage type, so the read reports the default a
                // workflow's own storage selection has.
                "storageType": "DYNAMIC",
            }),
            absent: &["storageCapacity"],
        },
        UpdateCase {
            case: "the description alone",
            create: json!({ "name": "stable name", "description": "before the update" }),
            update: json!({ "description": "after the update" }),
            expected: json!({
                "name": "stable name",
                "description": "after the update",
                "storageType": "DYNAMIC",
            }),
            absent: &["storageCapacity"],
        },
        UpdateCase {
            case: "a storage type and capacity the create never set",
            create: json!({ "name": "unsized workflow" }),
            update: json!({ "storageType": STORAGE_TYPES[0], "storageCapacity": 1200 }),
            expected: json!({
                "name": "unsized workflow",
                "storageType": STORAGE_TYPES[0],
                "storageCapacity": 1200,
            }),
            absent: &["description"],
        },
        UpdateCase {
            case: "every updatable member at once, over the created values",
            create: json!({
                "name": "resized workflow",
                "description": "before the update",
                // A capacity goes with the STATIC storage type: one named beside DYNAMIC
                // storage is refused (see the dynamic-storage suite).
                "storageType": STORAGE_TYPES[0],
                "storageCapacity": 100,
            }),
            update: json!({
                "name": "resized workflow (revised)",
                "description": "after the update",
                "storageType": STORAGE_TYPES[0],
                "storageCapacity": 2400,
            }),
            expected: json!({
                "name": "resized workflow (revised)",
                "description": "after the update",
                "storageType": STORAGE_TYPES[0],
                "storageCapacity": 2400,
            }),
            absent: &[],
        },
        UpdateCase {
            case: "the capacity at the published lower bound of its range",
            create: json!({ "name": "floor workflow", "storageCapacity": 500 }),
            update: json!({ "storageCapacity": low }),
            expected: json!({
                "name": "floor workflow",
                "storageCapacity": low,
                "storageType": "DYNAMIC",
            }),
            absent: &["description"],
        },
        UpdateCase {
            case: "the capacity at the published upper bound of its range",
            create: json!({ "name": "ceiling workflow", "storageCapacity": 500 }),
            update: json!({ "storageCapacity": high }),
            expected: json!({
                "name": "ceiling workflow",
                "storageCapacity": high,
                "storageType": "DYNAMIC",
            }),
            absent: &["description"],
        },
        UpdateCase {
            case: "the storage type alone, leaving the created capacity",
            create: json!({
                "name": "retyped workflow",
                "storageType": STORAGE_TYPES[0],
                "storageCapacity": 800,
            }),
            update: json!({ "storageType": STORAGE_TYPES[1] }),
            expected: json!({
                "name": "retyped workflow",
                "storageType": STORAGE_TYPES[1],
                "storageCapacity": 800,
            }),
            absent: &["description"],
        },
        UpdateCase {
            case: "a name at each published length bound",
            create: json!({ "name": "x".repeat(WORKFLOW_NAME_LENGTH.1) }),
            update: json!({ "name": "y".repeat(WORKFLOW_NAME_LENGTH.0) }),
            expected: json!({
                "name": "y".repeat(WORKFLOW_NAME_LENGTH.0),
                "storageType": "DYNAMIC",
            }),
            absent: &["description", "storageCapacity"],
        },
        UpdateCase {
            case: "an update naming nothing changes nothing",
            create: json!({ "name": "untouched workflow", "description": "as created" }),
            update: json!({}),
            expected: json!({
                "name": "untouched workflow",
                "description": "as created",
                "storageType": "DYNAMIC",
            }),
            absent: &["storageCapacity"],
        },
    ]
}

/// Create one workflow from `row`, with the members every row shares, and answer its id.
async fn workflow_for(router: &MultiServiceRouter, row: &UpdateCase) -> String {
    let mut body: Map<String, Value> = row.create.as_object().cloned().unwrap_or_default();
    body.insert("requestId".to_string(), json!(row.case));
    // Members no update can name travel on every create, so they are part of what an
    // update must leave alone.
    body.insert("engine".to_string(), json!("WDL"));
    body.insert("main".to_string(), json!("main.wdl"));
    body.insert(
        "definitionUri".to_string(),
        json!("s3://omics-emulator-bucket/definition.zip"),
    );
    body.insert("accelerators".to_string(), json!("GPU"));
    body.insert("tags".to_string(), tag_map(2));
    let (status, created) = create_workflow(router, &Value::Object(body)).await;
    created_id(row.case, status, &created)
}

/// Read a workflow back, asserting the 200 every stored workflow answers.
async fn stored_workflow(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, body) = get_workflow(router, id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetWorkflow, got {body:?}"
    );
    body
}

#[tokio::test]
async fn a_workflow_update_persists_what_it_names_and_leaves_the_rest() {
    let router = emulator();
    // Every row's workflow lives in the same store, so an update that reached past its own
    // record would show up as another row's read-back changing.
    let cases = workflow_cases();
    let mut workflows = Vec::with_capacity(cases.len());
    for row in &cases {
        let id = workflow_for(&router, row).await;
        let before = stored_workflow(&router, row.case, &id).await;
        assert_timestamp(row.case, "creationTime", &before);
        workflows.push((id, before));
    }

    for (row, (id, _)) in cases.iter().zip(&workflows) {
        let (status, answered) = update_workflow(&router, id, &row.update).await;
        assert_accepted(row.case, "UpdateWorkflow", status, &answered);
    }

    for (row, (id, before)) in cases.iter().zip(&workflows) {
        let after = stored_workflow(&router, row.case, id).await;
        assert_members(row.case, "GetWorkflow", &row.expected, &after);
        assert_absent(row.case, row.absent, &after);
        assert_untouched(row.case, WORKFLOW_UNTOUCHED, before, &after);
    }
}

#[tokio::test]
async fn successive_workflow_updates_accumulate_per_member() {
    let router = emulator();
    let id = workflow_for(
        &router,
        &UpdateCase {
            case: "accumulating updates",
            create: json!({ "name": "rolling workflow", "storageCapacity": 100 }),
            update: json!({}),
            expected: json!({}),
            absent: &[],
        },
    )
    .await;

    // Each step names a different subset; the expected read-back after it is the value the
    // last update naming each member wrote, never a value an earlier step carried.
    let steps = [
        (
            "first step renames and sets a storage type",
            json!({ "name": "rolling workflow II", "storageType": STORAGE_TYPES[0] }),
            json!({
                "name": "rolling workflow II",
                "storageType": STORAGE_TYPES[0],
                "storageCapacity": 100,
            }),
        ),
        (
            "second step resizes alone",
            json!({ "storageCapacity": 4800 }),
            json!({
                "name": "rolling workflow II",
                "storageType": STORAGE_TYPES[0],
                "storageCapacity": 4800,
            }),
        ),
        (
            "third step describes and retypes",
            json!({ "description": "the third edit", "storageType": STORAGE_TYPES[1] }),
            json!({
                "name": "rolling workflow II",
                "description": "the third edit",
                "storageType": STORAGE_TYPES[1],
                "storageCapacity": 4800,
            }),
        ),
    ];
    for (case, update, expected) in steps {
        let (status, answered) = update_workflow(&router, &id, &update).await;
        assert_accepted(case, "UpdateWorkflow", status, &answered);
        let after = stored_workflow(&router, case, &id).await;
        assert_members(case, "GetWorkflow", &expected, &after);
    }
}

// ---------------------------------------------------------------------------
// UpdateWorkflowVersion -> GetWorkflowVersion
// ---------------------------------------------------------------------------

/// The workflow-version table, over the three members `UpdateWorkflowVersionRequest`
/// models. The rows vary the same way the workflow's do.
fn version_cases() -> Vec<UpdateCase> {
    let (low, high) = CAPACITY_RANGE;
    vec![
        UpdateCase {
            case: "1.0.0",
            create: json!({ "description": "version before the update" }),
            update: json!({ "description": "version after the update" }),
            expected: json!({
                "description": "version after the update",
                // The create named no storage type, so the read reports the default a
                // version's own storage selection has.
                "storageType": "DYNAMIC",
            }),
            absent: &["storageCapacity"],
        },
        UpdateCase {
            case: "2.0.0",
            create: json!({}),
            update: json!({ "storageType": STORAGE_TYPES[0], "storageCapacity": 1200 }),
            expected: json!({
                "storageType": STORAGE_TYPES[0],
                "storageCapacity": 1200,
            }),
            absent: &["description"],
        },
        UpdateCase {
            case: "3.0.0",
            create: json!({
                "description": "version before the update",
                // A capacity goes with the STATIC storage type, for the same reason as on
                // the workflow table.
                "storageType": STORAGE_TYPES[0],
                "storageCapacity": 100,
            }),
            update: json!({
                "description": "version after the update",
                "storageType": STORAGE_TYPES[0],
                "storageCapacity": low,
            }),
            expected: json!({
                "description": "version after the update",
                "storageType": STORAGE_TYPES[0],
                "storageCapacity": low,
            }),
            absent: &[],
        },
        UpdateCase {
            case: "4.0.0",
            create: json!({ "storageType": STORAGE_TYPES[0], "storageCapacity": 500 }),
            update: json!({ "storageCapacity": high }),
            expected: json!({
                "storageType": STORAGE_TYPES[0],
                "storageCapacity": high,
            }),
            absent: &["description"],
        },
        UpdateCase {
            case: "5.0.0",
            create: json!({ "description": "unchanged version" }),
            update: json!({}),
            expected: json!({
                "description": "unchanged version",
                "storageType": "DYNAMIC",
            }),
            absent: &["storageCapacity"],
        },
    ]
}

/// Read a version back, asserting the 200 every stored version answers.
async fn stored_version(
    router: &MultiServiceRouter,
    case: &str,
    workflow_id: &str,
    version_name: &str,
) -> Value {
    let (status, body) = get_version(router, workflow_id, version_name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetWorkflowVersion, got {body:?}"
    );
    body
}

#[tokio::test]
async fn a_version_update_persists_what_it_names_and_leaves_the_rest() {
    let router = emulator();
    let (status, created) =
        create_workflow(&router, &json!({ "requestId": "versions", "engine": "WDL" })).await;
    let workflow_id = created_id("the versions' workflow", status, &created);

    let cases = version_cases();
    let mut versions = Vec::with_capacity(cases.len());
    for row in &cases {
        let mut body: Map<String, Value> = row.create.as_object().cloned().unwrap_or_default();
        body.insert("versionName".to_string(), json!(row.case));
        body.insert("requestId".to_string(), json!(row.case));
        // Members no update can name travel on every create, so they are part of what an
        // update must leave alone.
        body.insert("engine".to_string(), json!("WDL"));
        body.insert("main".to_string(), json!("main.wdl"));
        body.insert(
            "definitionUri".to_string(),
            json!("s3://omics-emulator-bucket/version.zip"),
        );
        body.insert("accelerators".to_string(), json!("GPU"));
        body.insert("tags".to_string(), tag_map(2));
        let (status, answered) = create_version(&router, &workflow_id, &Value::Object(body)).await;
        assert_eq!(
            status, 201,
            "case {:?}: expected 201 from CreateWorkflowVersion, got {answered:?}",
            row.case
        );
        let before = stored_version(&router, row.case, &workflow_id, row.case).await;
        versions.push(before);
    }

    for row in &cases {
        let (status, answered) =
            update_version(&router, &workflow_id, row.case, &row.update).await;
        assert_accepted(row.case, "UpdateWorkflowVersion", status, &answered);
    }

    for (row, before) in cases.iter().zip(&versions) {
        let after = stored_version(&router, row.case, &workflow_id, row.case).await;
        assert_members(row.case, "GetWorkflowVersion", &row.expected, &after);
        assert_absent(row.case, row.absent, &after);
        assert_untouched(row.case, VERSION_UNTOUCHED, before, &after);
    }

    // The version's own update reached no further than the version: the workflow it belongs
    // to still reads as it was created — whose own storage selection is the default, since
    // its create named none.
    let workflow = stored_workflow(&router, "the versions' workflow", &workflow_id).await;
    assert_absent(
        "the versions' workflow",
        &["description", "storageCapacity"],
        &workflow,
    );
    assert_members(
        "the versions' workflow",
        "GetWorkflow",
        &json!({ "storageType": "DYNAMIC" }),
        &workflow,
    );
}

// ---------------------------------------------------------------------------
// UpdateRunCache -> GetRunCache / ListRunCaches
// ---------------------------------------------------------------------------

/// The run-cache table, over the three members `UpdateRunCacheRequest` models. The rows
/// vary which members the update names and name every value of the `cacheBehavior` catalog,
/// in both directions.
fn cache_cases() -> Vec<UpdateCase> {
    vec![
        UpdateCase {
            case: "the behavior alone, away from the created one",
            create: json!({
                "name": "nightly cache",
                "description": "before the update",
                "cacheBehavior": CACHE_BEHAVIORS[0],
            }),
            update: json!({ "cacheBehavior": CACHE_BEHAVIORS[1] }),
            expected: json!({
                "name": "nightly cache",
                "description": "before the update",
                "cacheBehavior": CACHE_BEHAVIORS[1],
            }),
            absent: &[],
        },
        UpdateCase {
            case: "the behavior alone, back to the other value",
            create: json!({ "name": "rollback cache", "cacheBehavior": CACHE_BEHAVIORS[1] }),
            update: json!({ "cacheBehavior": CACHE_BEHAVIORS[0] }),
            expected: json!({
                "name": "rollback cache",
                "cacheBehavior": CACHE_BEHAVIORS[0],
            }),
            absent: &["description"],
        },
        UpdateCase {
            case: "a rename and a behavior change together",
            create: json!({
                "name": "weekly cache",
                "description": "before the update",
                "cacheBehavior": CACHE_BEHAVIORS[0],
            }),
            update: json!({
                "name": "weekly cache (renamed)",
                "cacheBehavior": CACHE_BEHAVIORS[1],
            }),
            expected: json!({
                "name": "weekly cache (renamed)",
                "description": "before the update",
                "cacheBehavior": CACHE_BEHAVIORS[1],
            }),
            absent: &[],
        },
        UpdateCase {
            case: "every settable member at once",
            create: json!({ "name": "full cache", "cacheBehavior": CACHE_BEHAVIORS[0] }),
            update: json!({
                "name": "full cache (revised)",
                "description": "described by the update",
                "cacheBehavior": CACHE_BEHAVIORS[1],
            }),
            expected: json!({
                "name": "full cache (revised)",
                "description": "described by the update",
                "cacheBehavior": CACHE_BEHAVIORS[1],
            }),
            absent: &[],
        },
        UpdateCase {
            case: "a description where the create named none",
            create: json!({ "name": "undescribed cache" }),
            update: json!({ "description": "described after the fact" }),
            // The create named no behavior, so the documented default stands: an update
            // that does not name one does not move it.
            expected: json!({
                "name": "undescribed cache",
                "description": "described after the fact",
                "cacheBehavior": CACHE_BEHAVIORS[0],
            }),
            absent: &[],
        },
        UpdateCase {
            case: "an update naming nothing changes nothing",
            create: json!({
                "name": "untouched cache",
                "description": "as created",
                "cacheBehavior": CACHE_BEHAVIORS[1],
            }),
            update: json!({}),
            expected: json!({
                "name": "untouched cache",
                "description": "as created",
                "cacheBehavior": CACHE_BEHAVIORS[1],
            }),
            absent: &[],
        },
    ]
}

/// Read a run cache back, asserting the 200 every stored cache answers.
async fn stored_cache(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, body) = get_cache(router, id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetRunCache, got {body:?}"
    );
    body
}

#[tokio::test]
async fn a_run_cache_update_is_reported_by_every_reader() {
    let router = emulator();
    let cases = cache_cases();
    let mut caches = Vec::with_capacity(cases.len());
    for row in &cases {
        let mut body: Map<String, Value> = row.create.as_object().cloned().unwrap_or_default();
        body.insert("requestId".to_string(), json!(row.case));
        body.insert("cacheS3Location".to_string(), json!(CACHE_LOCATION));
        body.insert("tags".to_string(), tag_map(2));
        let (status, created) = create_cache(&router, &Value::Object(body)).await;
        let id = created_id(row.case, status, &created);
        let before = stored_cache(&router, row.case, &id).await;
        caches.push((id, before));
    }

    for (row, (id, _)) in cases.iter().zip(&caches) {
        let (status, answered) = update_cache(&router, id, &row.update).await;
        assert_accepted(row.case, "UpdateRunCache", status, &answered);
    }

    let (status, listed) = list_caches(&router).await;
    let listed = items("the whole listing", status, &listed);
    for (row, (id, before)) in cases.iter().zip(&caches) {
        let after = stored_cache(&router, row.case, id).await;
        assert_members(row.case, "GetRunCache", &row.expected, &after);
        assert_absent(row.case, row.absent, &after);
        assert_untouched(row.case, RUN_CACHE_UNTOUCHED, before, &after);

        // The listing reads the same one record, so every member it models agrees with the
        // read-back; `RunCacheListItem` models no `description`, so that one is asserted
        // only through `GetRunCache`.
        let item = listed
            .iter()
            .find(|item| item.get("id").and_then(Value::as_str) == Some(id.as_str()))
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: cache {id} is missing from the listing {listed:?}",
                    row.case
                )
            });
        let mut expected: Map<String, Value> = row.expected.as_object().cloned().unwrap_or_default();
        expected.remove("description");
        assert_members(row.case, "ListRunCaches", &Value::Object(expected), item);
    }
}

// ---------------------------------------------------------------------------
// UpdateSequenceStore -> GetSequenceStore
// ---------------------------------------------------------------------------

/// The sequence-store table, over the parameters `UpdateSequenceStoreRequest` models. The
/// rows vary which parameters the update names, whether the create had set them, and the
/// size of the propagated key set — the empty list included, which asks for no propagation
/// at all rather than naming no list.
fn store_cases() -> Vec<UpdateCase> {
    vec![
        UpdateCase {
            case: "the name alone",
            create: json!({ "name": "original store", "description": "original description" }),
            update: json!({ "name": "renamed store" }),
            expected: json!({
                "name": "renamed store",
                "description": "original description",
            }),
            absent: &["fallbackLocation"],
        },
        UpdateCase {
            case: "the description alone",
            create: json!({ "name": "stable store", "description": "original description" }),
            update: json!({ "description": "updated description" }),
            expected: json!({
                "name": "stable store",
                "description": "updated description",
            }),
            absent: &["fallbackLocation"],
        },
        UpdateCase {
            case: "a name and a description together",
            create: json!({ "name": "renamed and redescribed", "description": "before" }),
            update: json!({ "name": "after the rename", "description": "after" }),
            expected: json!({ "name": "after the rename", "description": "after" }),
            absent: &["fallbackLocation"],
        },
        UpdateCase {
            case: "a description where the create named none",
            create: json!({ "name": "undescribed store" }),
            update: json!({ "description": "described after the fact" }),
            expected: json!({
                "name": "undescribed store",
                "description": "described after the fact",
            }),
            absent: &["fallbackLocation"],
        },
        UpdateCase {
            case: "a fallback location the create never named",
            create: json!({ "name": "fallback store" }),
            update: json!({ "fallbackLocation": FALLBACK_LOCATION }),
            expected: json!({
                "name": "fallback store",
                "fallbackLocation": FALLBACK_LOCATION,
            }),
            absent: &["description"],
        },
        UpdateCase {
            case: "the propagated key set, replacing the default",
            create: json!({ "name": "propagating store" }),
            update: json!({ "propagatedSetLevelTags": ["cohort", "assay"] }),
            // The keys are a SET, so they are reported in one order however the request
            // listed them.
            expected: json!({
                "name": "propagating store",
                "propagatedSetLevelTags": ["assay", "cohort"],
            }),
            absent: &["description"],
        },
        UpdateCase {
            case: "the empty propagated key set, asking for no propagation",
            create: json!({ "name": "unpropagating store" }),
            update: json!({ "propagatedSetLevelTags": [] }),
            expected: json!({
                "name": "unpropagating store",
                "propagatedSetLevelTags": [],
            }),
            absent: &["description"],
        },
        UpdateCase {
            case: "every parameter at once",
            create: json!({ "name": "full store", "description": "before" }),
            update: json!({
                "name": "full store (revised)",
                "description": "after",
                "fallbackLocation": FALLBACK_LOCATION,
                "propagatedSetLevelTags": ["omics:sampleId"],
            }),
            expected: json!({
                "name": "full store (revised)",
                "description": "after",
                "fallbackLocation": FALLBACK_LOCATION,
                "propagatedSetLevelTags": ["omics:sampleId"],
            }),
            absent: &[],
        },
        UpdateCase {
            case: "an update naming no parameter leaves every one as created",
            create: json!({ "name": "untouched store", "description": "as created" }),
            update: json!({}),
            expected: json!({ "name": "untouched store", "description": "as created" }),
            absent: &["fallbackLocation"],
        },
    ]
}

/// Read a sequence store back, asserting the 200 every stored store answers.
async fn stored_store(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, body) = get_store(router, id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetSequenceStore, got {body:?}"
    );
    body
}

#[tokio::test]
async fn a_sequence_store_update_persists_what_it_names_and_stamps_the_update_time() {
    let router = emulator();
    let cases = store_cases();
    let mut stores = Vec::with_capacity(cases.len());
    for row in &cases {
        let mut body: Map<String, Value> = row.create.as_object().cloned().unwrap_or_default();
        body.insert("clientToken".to_string(), json!(row.case));
        body.insert("tags".to_string(), tag_map(2));
        let (status, created) = create_store(&router, &Value::Object(body)).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from CreateSequenceStore, got {created:?}",
            row.case
        );
        let id = created
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {:?}: no id in {created:?}", row.case))
            .to_string();
        let before = stored_store(&router, row.case, &id).await;
        // A create is not an update, so nothing has stamped this store yet.
        assert_absent(row.case, &["updateTime"], &before);
        stores.push((id, before));
    }

    for (row, (id, before)) in cases.iter().zip(&stores) {
        let (status, answered) = update_store(&router, id, &row.update).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from UpdateSequenceStore, got {answered:?}",
            row.case
        );
        // The update answers with the store as it now stands, read off the same record the
        // later read answers from.
        assert_members(row.case, "UpdateSequenceStore", &row.expected, &answered);
        let created_at = assert_timestamp(row.case, "creationTime", &answered);
        let updated_at = assert_timestamp(row.case, "updateTime", &answered);
        assert!(
            updated_at >= created_at,
            "case {:?}: expected updateTime {updated_at} no earlier than creationTime \
             {created_at}",
            row.case
        );

        let after = stored_store(&router, row.case, id).await;
        assert_members(row.case, "GetSequenceStore", &row.expected, &after);
        assert_absent(row.case, row.absent, &after);
        assert_untouched(row.case, SEQUENCE_STORE_UNTOUCHED, before, &after);
        assert_eq!(
            after.get("updateTime"),
            answered.get("updateTime"),
            "case {:?}: expected the read-back to report the update's own updateTime {:?}, \
             got {:?}",
            row.case,
            answered.get("updateTime"),
            after.get("updateTime")
        );
    }
}

#[tokio::test]
async fn a_sequence_store_access_configuration_update_moves_only_the_access_log_location() {
    let router = emulator();
    let (status, created) = create_store(
        &router,
        &json!({ "name": "logging store", "clientToken": "logging" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "logging store: expected 200 from CreateSequenceStore, got {created:?}"
    );
    let id = created
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("logging store: no id in {created:?}"))
        .to_string();
    let before = stored_store(&router, "logging store", &id).await;
    let access_before = before.get("s3Access").cloned().unwrap_or(Value::Null);

    let (status, answered) = update_store(
        &router,
        &id,
        &json!({ "s3AccessConfig": { "accessLogLocation": ACCESS_LOG_LOCATION } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "logging store: expected 200 from UpdateSequenceStore, got {answered:?}"
    );

    let after = stored_store(&router, "logging store", &id).await;
    let expected_access = with_member(
        &access_before,
        "accessLogLocation",
        json!(ACCESS_LOG_LOCATION),
    );
    assert_eq!(
        after.get("s3Access"),
        Some(&expected_access),
        "logging store: expected s3Access {expected_access:?}, got {:?}",
        after.get("s3Access")
    );
}

// ---------------------------------------------------------------------------
// Refusals
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_update_outside_a_published_constraint_is_refused_and_changes_nothing() {
    let router = emulator();
    let (low, high) = CAPACITY_RANGE;
    let created = json!({
        "name": "constrained workflow",
        "description": "as created",
        "storageType": STORAGE_TYPES[0],
        "storageCapacity": 500,
    });
    let workflow_id = workflow_for(
        &router,
        &UpdateCase {
            case: "constrained workflow",
            create: created.clone(),
            update: json!({}),
            expected: json!({}),
            absent: &[],
        },
    )
    .await;

    // Each value below is one step outside a bound the model publishes for the member it is
    // sent in, so each is refused before the handler runs and nothing is written.
    let rejected: Vec<(String, Value)> = vec![
        (
            format!("a storage capacity of {}", low - 1),
            json!({ "storageCapacity": low - 1 }),
        ),
        (
            format!("a storage capacity of {}", high + 1),
            json!({ "storageCapacity": high + 1 }),
        ),
        (
            format!("a name {} characters long", WORKFLOW_NAME_LENGTH.0 - 1),
            json!({ "name": "" }),
        ),
        (
            format!("a name {} characters long", WORKFLOW_NAME_LENGTH.1 + 1),
            json!({ "name": "z".repeat(WORKFLOW_NAME_LENGTH.1 + 1) }),
        ),
        (
            "a storage type outside the modelled enum".to_string(),
            json!({ "storageType": "ELASTIC" }),
        ),
    ];
    for (case, update) in rejected {
        let (status, body) = update_workflow(&router, &workflow_id, &update).await;
        assert_eq!(status, 400, "case {case:?}: expected 400, got {body:?}");
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {body:?}"
        );
        // A refused update is not a partial one: the record still reads as created.
        let after = stored_workflow(&router, &case, &workflow_id).await;
        assert_members(&case, "GetWorkflow", &created, &after);
    }

    // The same for the run cache's own enum member.
    let (status, cache) = create_cache(
        &router,
        &json!({
            "requestId": "constrained cache",
            "name": "constrained cache",
            "cacheS3Location": CACHE_LOCATION,
            "cacheBehavior": CACHE_BEHAVIORS[0],
        }),
    )
    .await;
    let cache_id = created_id("constrained cache", status, &cache);
    for (case, update) in [
        (
            "a cache behavior outside the modelled enum",
            json!({ "cacheBehavior": "CACHE_NEVER" }),
        ),
        ("an empty cache name", json!({ "name": "" })),
    ] {
        let (status, body) = update_cache(&router, &cache_id, &update).await;
        assert_eq!(status, 400, "case {case:?}: expected 400, got {body:?}");
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {body:?}"
        );
        let after = stored_cache(&router, case, &cache_id).await;
        assert_members(
            case,
            "GetRunCache",
            &json!({ "name": "constrained cache", "cacheBehavior": CACHE_BEHAVIORS[0] }),
            &after,
        );
    }
}

#[tokio::test]
async fn an_update_of_an_id_no_resource_holds_is_not_found() {
    let router = emulator();
    let workflow_id = workflow_for(
        &router,
        &UpdateCase {
            case: "the only workflow",
            create: json!({ "name": "lonely workflow" }),
            update: json!({}),
            expected: json!({}),
            absent: &[],
        },
    )
    .await;
    let minted: u64 = workflow_id.parse().expect("a decimal workflow id");

    // Every id below is admissible for the modelled `^[0-9]+$` ids these operations take
    // and names no stored resource: the shortest decimal, one the counter has not reached,
    // one at the widest the pattern allows, and one far past it. A sequence store's id is
    // 10..36 digits, so its row is padded to that width.
    let unheld = [
        "0".to_string(),
        "9".to_string(),
        (minted + 1).to_string(),
        "9".repeat(18),
        (minted + 1_000_000).to_string(),
    ];
    for id in &unheld {
        for (operation, (status, body)) in [
            (
                "UpdateWorkflow",
                update_workflow(&router, id, &json!({ "name": "nobody" })).await,
            ),
            (
                "UpdateWorkflowVersion",
                update_version(&router, id, "1.0.0", &json!({ "description": "nobody" })).await,
            ),
            (
                "UpdateRunCache",
                update_cache(&router, id, &json!({ "name": "nobody" })).await,
            ),
            (
                "UpdateSequenceStore",
                update_store(
                    &router,
                    &format!("{id:0>10}"),
                    &json!({ "name": "nobody" }),
                )
                .await,
            ),
        ] {
            assert_eq!(
                status, 404,
                "case {id:?}: expected 404 from {operation}, got {body:?}"
            );
            assert_eq!(
                error_code(&body),
                "ResourceNotFoundException",
                "case {id:?}: expected ResourceNotFoundException from {operation}, got {body:?}"
            );
        }
    }

    // A version of a workflow this emulator DOES hold, under a name it does not, is the
    // same refusal.
    let (status, body) = update_version(
        &router,
        &workflow_id,
        "9.9.9",
        &json!({ "description": "nobody" }),
    )
    .await;
    assert_eq!(
        status, 404,
        "an unheld version name: expected 404, got {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ResourceNotFoundException",
        "an unheld version name: expected ResourceNotFoundException, got {body:?}"
    );

    // A refused update stored nothing and left the one stored workflow as created.
    let after = stored_workflow(&router, "the only workflow", &workflow_id).await;
    assert_members(
        "the only workflow",
        "GetWorkflow",
        &json!({ "id": workflow_id, "name": "lonely workflow" }),
        &after,
    );
}
