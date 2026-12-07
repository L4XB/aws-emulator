// SPDX-License-Identifier: CC0-1.0

//! The SIZE of an `UpdatePermissions` batch, end to end over HTTP.
//!
//! RULE: `UpdatePermissions` applies EVERY instruction of the
//! `updateInstructionBatch` it is given — any batch the model's published length admits —
//! to the permission records the workspace holds, answers HTTP 200 with the required
//! `errors` list, and persists the result so a later `ListPermissions` reports exactly
//! those records; a batch outside that published length is refused at the request boundary
//! with HTTP 400 and leaves the records the workspace already held untouched.
//!
//! The rows differ along what the rule generalises over: how many instructions the batch
//! carries (none, one, a few, and exactly the published maximum), how many identities each
//! instruction names, the identity kind, the role, and — on the refusal side — how far past
//! the maximum the batch reaches. Applying each batch a second time is a row too: an `ADD`
//! names the role the identity holds from then on, so a re-sent batch leaves the same
//! records rather than a second copy of them.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes.

use std::collections::BTreeMap;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::state::{
    service_state, PermissionHolder, SSO_GROUP, SSO_USER,
};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The endpoint host every request here names; its first label is the route key this
/// service claims.
const HOST: &str = "grafana.us-east-1.amazonaws.com";

/// `UpdateInstructionBatch`'s published length. Source: `smithy_query(query="operation",
/// operation="UpdatePermissions")` — `updateInstructionBatch` carries
/// `length: {min: 0, max: 20}`. Spelled out here independently of the crate so a bound the
/// handler widens or narrows fails this suite.
const BATCH_MIN: usize = 0;
const BATCH_MAX: usize = 20;

/// Every value of `Role`, the shape `UpdateInstruction$role` targets. Source:
/// `smithy_query(query="shape", shape="Role")` — `values: ["ADMIN", "EDITOR", "VIEWER"]`.
const EVERY_ROLE: [&str; 3] = ["ADMIN", "EDITOR", "VIEWER"];

/// Every value of `UserType`. Source: `smithy_query(query="shape", shape="UserType")` —
/// `values: ["SSO_USER", "SSO_GROUP"]`.
const EVERY_USER_TYPE: [&str; 2] = [SSO_USER, SSO_GROUP];

/// The code the request validator refuses a body outside the model's constraints with, and
/// the status it refuses it at.
const BAD_REQUEST: &str = "BadRequestException";
const REFUSED_STATUS: u16 = 400;

/// The emulator under test: the router a client talks to, beside the one shared engine its
/// handlers write through, so a case can read the stored records back as persisted.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // These cases exercise the service, not SigV4: the requests carry no signature.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    Emulator { router, engine }
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        self.body["__type"].as_str().unwrap_or_default()
    }

    /// The `(userType, id, role)` triples a `ListPermissions` answer reports.
    fn entries(&self) -> Vec<(String, String, String)> {
        self.body["permissions"]
            .as_array()
            .map(|entries| {
                entries
                    .iter()
                    .map(|entry| {
                        (
                            entry["user"]["type"].as_str().unwrap_or_default().to_string(),
                            entry["user"]["id"].as_str().unwrap_or_default().to_string(),
                            entry["role"].as_str().unwrap_or_default().to_string(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

async fn call(emulator: &Emulator, method: &str, path: &str, body: Option<Value>) -> Answer {
    let payload = body
        .map(|document| serde_json::to_vec(&document).expect("serialize the request body"))
        .unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(format!("https://{HOST}{path}"))
        .header("host", HOST);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = emulator.router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {path} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// A workspace to hold permissions.
async fn workspace(emulator: &Emulator) -> String {
    let created = call(
        emulator,
        "POST",
        "/workspaces",
        Some(json!({
            "accountAccessType": "CURRENT_ACCOUNT",
            "permissionType": "SERVICE_MANAGED",
            "authenticationProviders": ["AWS_SSO"],
        })),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "the workspace this case needs must be created, got {} with {:?}",
        created.status, created.body
    );
    created.body["workspace"]["id"]
        .as_str()
        .expect("CreateWorkspace answers an id")
        .to_string()
}

/// One `UpdateInstruction`: `action` on `role` for each `(userType, id)` in `users`.
fn instruction(action: &str, role: &str, users: &[(&str, String)]) -> Value {
    json!({
        "action": action,
        "role": role,
        "users": users
            .iter()
            .map(|(user_type, id)| json!({"id": id, "type": user_type}))
            .collect::<Vec<Value>>(),
    })
}

async fn update(emulator: &Emulator, workspace_id: &str, batch: Vec<Value>) -> Answer {
    call(
        emulator,
        "PATCH",
        &format!("/workspaces/{workspace_id}/permissions"),
        Some(json!({"updateInstructionBatch": batch})),
    )
    .await
}

async fn list(emulator: &Emulator, workspace_id: &str) -> Answer {
    call(
        emulator,
        "GET",
        &format!("/workspaces/{workspace_id}/permissions"),
        None,
    )
    .await
}

/// The permission records the shared store holds for `workspace_id`, as persisted.
fn stored(emulator: &Emulator, workspace_id: &str) -> BTreeMap<PermissionHolder, String> {
    let state = service_state(&*emulator.engine).expect("the grafana store is reachable");
    let store = state.lock();
    store
        .workspaces
        .get(workspace_id)
        .map(|workspace| workspace.permissions.clone())
        .unwrap_or_default()
}

/// An `SsoId` in the form `User$id` documents: an optional ten-character directory prefix
/// before a UUID. `slot` makes each one distinct, so a batch can name as many identities as
/// it has instructions.
fn sso_id(slot: usize) -> String {
    format!("{slot:08x}-1111-2222-3333-{slot:012x}")
}

/// A batch of `instructions` `ADD` instructions, the `nth` naming `1 + nth % 3` identities
/// so the rows vary the size of `UpdateInstruction$users` as well as the batch's own
/// length, and cycling through both `UserType` values and every `Role`.
///
/// Returns the batch beside the `(userType, id, role)` triples it should leave, in the
/// order `ListPermissions` reports them (by identity kind, then id).
fn add_batch(instructions: usize) -> (Vec<Value>, Vec<(String, String, String)>) {
    let mut batch = Vec::new();
    let mut expected = Vec::new();
    let mut slot = 0;
    for nth in 0..instructions {
        let user_type = EVERY_USER_TYPE[nth % EVERY_USER_TYPE.len()];
        let role = EVERY_ROLE[nth % EVERY_ROLE.len()];
        let users: Vec<(&str, String)> = (0..=nth % 3)
            .map(|_| {
                slot += 1;
                (user_type, sso_id(slot))
            })
            .collect();
        for (user_type, id) in &users {
            expected.push((user_type.to_string(), id.clone(), role.to_string()));
        }
        batch.push(instruction("ADD", role, &users));
    }
    expected.sort();
    (batch, expected)
}

/// The records of `workspace_id` as the store holds them, as `(userType, id, role)`
/// triples.
fn stored_triples(emulator: &Emulator, workspace_id: &str) -> Vec<(String, String, String)> {
    let mut triples: Vec<(String, String, String)> = stored(emulator, workspace_id)
        .into_iter()
        .map(|(holder, role)| (holder.user_type, holder.id, role))
        .collect();
    triples.sort();
    triples
}

/// RULE: every instruction of a batch the published length admits is applied, the answer
/// carries the required (and here empty) `errors` list, and the records are persisted for a
/// later `ListPermissions` — re-sending the batch leaves the same records.
#[tokio::test]
async fn every_batch_size_the_model_admits_is_applied() {
    let emulator = emulator();

    // The published bounds, the two sizes next to the minimum, and a size in between.
    for instructions in [BATCH_MIN, BATCH_MIN + 1, 2, 7, BATCH_MAX] {
        let case = format!("a batch of {instructions} instructions");
        let workspace_id = workspace(&emulator).await;
        let (batch, expected) = add_batch(instructions);

        // Sent twice: an ADD names the role the identity holds from then on, so the second
        // call must leave exactly the records the first one did.
        for attempt in [1, 2] {
            let applied = update(&emulator, &workspace_id, batch.clone()).await;
            assert_eq!(
                applied.status, 200,
                "case {case:?} (attempt {attempt}): expected HTTP 200, got {} with {:?}",
                applied.status, applied.body
            );
            assert_eq!(
                applied.body["errors"],
                json!([]),
                "case {case:?} (attempt {attempt}): every instruction was applied, so the \
                 required errors list must be present and empty, got {:?}",
                applied.body
            );

            let mut reported = list(&emulator, &workspace_id).await.entries();
            reported.sort();
            assert_eq!(
                reported, expected,
                "case {case:?} (attempt {attempt}): the listing must report exactly the \
                 identities the batch named"
            );
            assert_eq!(
                stored_triples(&emulator, &workspace_id),
                expected,
                "case {case:?} (attempt {attempt}): the records must be persisted, not just \
                 reported"
            );
        }
    }
}

/// RULE: a batch outside `updateInstructionBatch`'s published length is refused with HTTP
/// 400 at the request boundary, and the records the workspace already held are untouched.
#[tokio::test]
async fn a_batch_past_the_published_length_is_refused_and_changes_nothing() {
    let emulator = emulator();
    let workspace_id = workspace(&emulator).await;

    // A record to be left alone, so the refusal is told apart from an empty workspace.
    let held = sso_id(0);
    let (held_type, held_role) = (SSO_GROUP, "VIEWER");
    let seeded = update(
        &emulator,
        &workspace_id,
        vec![instruction(
            "ADD",
            held_role,
            &[(held_type, held.clone())],
        )],
    )
    .await;
    assert_eq!(
        seeded.status, 200,
        "the record this case keeps must be stored, got {} with {:?}",
        seeded.status, seeded.body
    );
    let kept = vec![(held_type.to_string(), held.clone(), held_role.to_string())];

    // One past the maximum, and well past it.
    for instructions in [BATCH_MAX + 1, 2 * BATCH_MAX] {
        let case = format!("a batch of {instructions} instructions");
        let (batch, _) = add_batch(instructions);
        let refused = update(&emulator, &workspace_id, batch).await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (REFUSED_STATUS, BAD_REQUEST),
            "case {case:?}: a batch past the published length must be refused with \
             {REFUSED_STATUS} {BAD_REQUEST}, got {} with {:?}",
            refused.status,
            refused.body
        );

        let mut reported = list(&emulator, &workspace_id).await.entries();
        reported.sort();
        assert_eq!(
            reported, kept,
            "case {case:?}: a refused batch must leave the records the workspace held"
        );
        assert_eq!(
            stored_triples(&emulator, &workspace_id),
            kept,
            "case {case:?}: a refused batch must store nothing"
        );
    }
}
