// SPDX-License-Identifier: CC0-1.0

//! The identifiers a workspace sub-resource call reports, end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! The rule under test: every identifying member of a response is read off the stored
//! record the call resolved or wrote, never echoed from the request — so the reported id
//! of a released sub-resource is the id the store held for it right before the call, and
//! is gone from the store right after.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::state::{
    service_state, LIFECYCLE_TRANSITION,
};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service: it is what routes a request here.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/grafana/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The bounds of `ApiKeyName` (`@length(min: 1, max: 100)`). Source:
/// `smithy_query(query="shape",shape="ApiKeyName")`.
const MIN_KEY_NAME_LENGTH: usize = 1;
const MAX_KEY_NAME_LENGTH: usize = 100;

/// How long a case waits for a status the clock owes a workspace before giving up, and how
/// often it looks again. Nothing asserts on how long it actually took.
const CLOCK_DEADLINE: Duration = LIFECYCLE_TRANSITION.saturating_mul(40);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The emulator under test: the router a client talks to, beside the one shared engine its
/// handlers write through, so a case can read the state back as stored.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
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
    fn string(&self, member: &str) -> String {
        self.body[member].as_str().unwrap_or_default().to_string()
    }
}

async fn call(emulator: &Emulator, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "grafana.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_EU_WEST_1);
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
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// Percent-encode one path segment the way a client sends a non-greedy `@httpLabel`
/// carrying characters a URI path reserves.
fn encode_segment(segment: &str) -> String {
    percent_encoding::utf8_percent_encode(segment, percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// A workspace the clock has settled into ACTIVE, so a change to one of its
/// sub-resources is not refused as a conflict.
async fn workspace(emulator: &Emulator) -> String {
    let created = call(
        emulator,
        "POST",
        "/workspaces",
        Some(json!({
            "accountAccessType": "CURRENT_ACCOUNT",
            "permissionType": "CUSTOMER_MANAGED",
            "authenticationProviders": ["AWS_SSO"],
            "workspaceRoleArn": "arn:aws:iam::000000000000:role/GrafanaFixture",
        })),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "the workspace this case needs must be created, got {} with {:?}",
        created.status, created.body
    );
    let id = created.body["workspace"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateWorkspace must report an id: {:?}", created.body))
        .to_string();
    await_active(emulator, &id).await;
    id
}

/// Look again at the workspace `id` until it is ACTIVE, or the deadline passes.
async fn await_active(emulator: &Emulator, id: &str) {
    let deadline = std::time::Instant::now() + CLOCK_DEADLINE;
    loop {
        let described = call(emulator, "GET", &format!("/workspaces/{id}"), None).await;
        if described.body["workspace"]["status"] == json!("ACTIVE") {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "workspace {id} never reached ACTIVE, last read {} with {:?}",
            described.status,
            described.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

async fn service_account(emulator: &Emulator, workspace_id: &str, name: &str) -> String {
    let created = call(
        emulator,
        "POST",
        &format!("/workspaces/{workspace_id}/serviceaccounts"),
        Some(json!({"name": name, "grafanaRole": "ADMIN"})),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the service account this case needs must be created, got {} with {:?}",
        created.status, created.body
    );
    created.string("id")
}

async fn create_token(
    emulator: &Emulator,
    workspace_id: &str,
    account_id: &str,
    name: &str,
) -> String {
    let created = call(
        emulator,
        "POST",
        &format!("/workspaces/{workspace_id}/serviceaccounts/{account_id}/tokens"),
        Some(json!({"name": name, "secondsToLive": 3_600})),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the token this case needs must be created, got {} with {:?}",
        created.status, created.body
    );
    created.body["serviceAccountToken"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("the create must report a token id: {:?}", created.body))
        .to_string()
}

/// The token ids the shared store holds for one service account, as persisted.
fn stored_token_ids(emulator: &Emulator, workspace_id: &str, account_id: &str) -> Vec<String> {
    let state = service_state(&*emulator.engine).expect("the grafana store is reachable");
    let store = state.lock();
    store
        .workspaces
        .get(workspace_id)
        .and_then(|workspace| workspace.service_account(account_id))
        .map(|account| {
            account
                .tokens
                .iter()
                .map(|token| token.id.clone())
                .collect()
        })
        .unwrap_or_default()
}

/// The API key names the shared store holds for one workspace, as persisted — read off
/// each record's own `name`, not off the map key.
fn stored_key_names(emulator: &Emulator, workspace_id: &str) -> Vec<String> {
    let state = service_state(&*emulator.engine).expect("the grafana store is reachable");
    let store = state.lock();
    store
        .workspaces
        .get(workspace_id)
        .map(|workspace| {
            workspace
                .api_keys
                .values()
                .map(|key| key.name.clone())
                .collect()
        })
        .unwrap_or_default()
}

/// The workspace id the store holds, as persisted.
fn stored_workspace_id(emulator: &Emulator, workspace_id: &str) -> String {
    let state = service_state(&*emulator.engine).expect("the grafana store is reachable");
    let store = state.lock();
    store
        .workspaces
        .get(workspace_id)
        .map(|workspace| workspace.id.clone())
        .unwrap_or_default()
}

/// `DeleteWorkspaceServiceAccountToken` reports the id the store held for the token it
/// released: the reported id is one of the ids persisted right before the call, and is
/// the only one missing right after.
///
/// The rows differ along what the rule generalises over: how many tokens the account
/// holds, which of them is released, and the decimal id the released token carries — ids
/// are minted per account, so earlier creates and deletes move the released record's id
/// away from the first one.
#[tokio::test]
async fn releasing_a_token_reports_the_id_the_store_held() {
    // (case, tokens minted before the target, tokens minted after it, extra creates and
    // deletes run first to advance the account's id counter)
    let cases: [(&str, usize, usize, usize); 5] = [
        ("the only token the account holds", 0, 0, 0),
        ("the first of three", 0, 2, 0),
        ("one in the middle of five", 2, 2, 0),
        ("the last of four", 3, 0, 0),
        ("a token whose id the counter reached after earlier releases", 1, 1, 3),
    ];

    for (case, before, after, churn) in cases {
        let emulator = emulator();
        let workspace_id = workspace(&emulator).await;
        let account_id = service_account(&emulator, &workspace_id, "automation").await;

        // Mint and release `churn` tokens first, so the target's id is not the one a
        // first create would hand out.
        for index in 0..churn {
            let id = create_token(
                &emulator,
                &workspace_id,
                &account_id,
                &format!("churn-{index}"),
            )
            .await;
            let released = call(
                &emulator,
                "DELETE",
                &format!(
                    "/workspaces/{workspace_id}/serviceaccounts/{account_id}/tokens/{id}"
                ),
                None,
            )
            .await;
            assert_eq!(
                released.status, 200,
                "case {case:?}: the churn delete must answer HTTP 200, got {} with {:?}",
                released.status, released.body
            );
        }

        for index in 0..before {
            create_token(
                &emulator,
                &workspace_id,
                &account_id,
                &format!("kept-before-{index}"),
            )
            .await;
        }
        let target = create_token(&emulator, &workspace_id, &account_id, "target").await;
        for index in 0..after {
            create_token(
                &emulator,
                &workspace_id,
                &account_id,
                &format!("kept-after-{index}"),
            )
            .await;
        }

        let held_before = stored_token_ids(&emulator, &workspace_id, &account_id);
        assert!(
            held_before.contains(&target),
            "case {case:?}: the store must hold the target token {target:?} before the \
             delete, got {held_before:?}"
        );

        let deleted = call(
            &emulator,
            "DELETE",
            &format!("/workspaces/{workspace_id}/serviceaccounts/{account_id}/tokens/{target}"),
            None,
        )
        .await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected HTTP 200, got {} with {:?}",
            deleted.status, deleted.body
        );

        let reported = deleted.string("tokenId");
        let held_after = stored_token_ids(&emulator, &workspace_id, &account_id);
        assert!(
            held_before.contains(&reported),
            "case {case:?}: the reported tokenId must be one the store held before the \
             delete, got {reported:?} against {held_before:?}"
        );
        assert!(
            !held_after.contains(&reported),
            "case {case:?}: the reported tokenId must name the record that was released, \
             but the store still holds {reported:?}: {held_after:?}"
        );
        let released: Vec<String> = held_before
            .iter()
            .filter(|id| !held_after.contains(id))
            .cloned()
            .collect();
        assert_eq!(
            released,
            vec![reported.clone()],
            "case {case:?}: exactly the reported token must be the one missing from the \
             store, got {released:?} for {reported:?}"
        );
        assert_eq!(
            (
                deleted.string("serviceAccountId"),
                deleted.string("workspaceId"),
            ),
            (
                account_id.clone(),
                stored_workspace_id(&emulator, &workspace_id),
            ),
            "case {case:?}: the other ids must be the stored ones too, got {:?}",
            deleted.body
        );
    }
}

/// `CreateWorkspaceApiKey` and `DeleteWorkspaceApiKey` report the name the store holds
/// for the key, read off the record: the create's answer matches the persisted record,
/// and the delete's answer is the name that was persisted right before it and gone right
/// after.
///
/// The rows differ along the form of the key name the rule generalises over: a plain
/// name, the shortest and longest the model admits, a name carrying bytes a client must
/// percent-encode in the path, and a non-ASCII name.
#[tokio::test]
async fn api_key_calls_report_the_name_the_store_holds() {
    let shortest = "k".repeat(MIN_KEY_NAME_LENGTH);
    let longest = "l".repeat(MAX_KEY_NAME_LENGTH);
    // (case, the key name)
    let cases: Vec<(&str, String)> = vec![
        ("a plain name", "ci-runner".to_string()),
        ("the shortest name the model admits", shortest),
        ("the longest name the model admits", longest),
        (
            "a name carrying bytes a client must percent-encode",
            "nightly reporting/job".to_string(),
        ),
        ("a non-ASCII name", "обзор-ключ".to_string()),
    ];

    for (case, name) in cases {
        let emulator = emulator();
        let workspace_id = workspace(&emulator).await;
        // A key beside it, which neither call may reach.
        let bystander = "bystander".to_string();

        for key_name in [&bystander, &name] {
            let created = call(
                &emulator,
                "POST",
                &format!("/workspaces/{workspace_id}/apikeys"),
                Some(json!({
                    "keyName": key_name,
                    "keyRole": "EDITOR",
                    "secondsToLive": 3_600,
                })),
            )
            .await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: the key {key_name:?} must be created, got {} with {:?}",
                created.status, created.body
            );
            assert_eq!(
                (created.string("keyName"), created.string("workspaceId")),
                (
                    key_name.to_string(),
                    stored_workspace_id(&emulator, &workspace_id)
                ),
                "case {case:?}: the create must report the record it stored, got {:?}",
                created.body
            );
        }

        let held_before = stored_key_names(&emulator, &workspace_id);
        assert!(
            held_before.contains(&name),
            "case {case:?}: the store must hold {name:?} before the delete, got \
             {held_before:?}"
        );

        let deleted = call(
            &emulator,
            "DELETE",
            &format!(
                "/workspaces/{workspace_id}/apikeys/{}",
                encode_segment(&name)
            ),
            None,
        )
        .await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected HTTP 200, got {} with {:?}",
            deleted.status, deleted.body
        );

        let reported = deleted.string("keyName");
        let held_after = stored_key_names(&emulator, &workspace_id);
        assert!(
            held_before.contains(&reported),
            "case {case:?}: the reported keyName must be one the store held before the \
             delete, got {reported:?} against {held_before:?}"
        );
        let released: Vec<String> = held_before
            .iter()
            .filter(|key| !held_after.contains(key))
            .cloned()
            .collect();
        assert_eq!(
            released,
            vec![reported.clone()],
            "case {case:?}: exactly the reported key must be the one missing from the \
             store, got {released:?} for {reported:?}"
        );
        assert_eq!(
            held_after,
            vec![bystander.clone()],
            "case {case:?}: the delete must leave the key beside it alone, got \
             {held_after:?}"
        );
        assert_eq!(
            deleted.string("workspaceId"),
            stored_workspace_id(&emulator, &workspace_id),
            "case {case:?}: the reported workspaceId must be the stored one, got {:?}",
            deleted.body
        );
    }
}
