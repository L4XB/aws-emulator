// SPDX-License-Identifier: CC0-1.0

//! One reading of "a live bearer credential of this workspace" serves both the read and
//! the use of it.
//!
//! The rule under test: a bearer credential of a workspace is live exactly when it is one
//! of that workspace's API keys whose lifetime has not run out, or a token of one of its
//! ENABLED service accounts whose lifetime has not run out — one question, answered the
//! same way wherever the data plane asks it. The plane asks it twice on one request: once
//! to decide the request is the addressed workspace's business at all (before anything
//! about that workspace's record is reported), and once to take the USE of the credential
//! a service-account token reports as its `lastUsedAt` (after the workspace's lifecycle
//! status has answered). Both readings therefore agree on every credential: one the
//! workspace holds live is served (or told the status of a workspace whose Grafana server
//! is not serving), and every other one is refused with the same `Unauthorized` and told
//! nothing.
//!
//! The rows differ along the ways a presented credential can be or fail to be a live
//! credential of the addressed workspace: a live API key, a key that was deleted, a key
//! past its lifetime, a live token of an enabled service account, a token of a disabled
//! account, a token past its lifetime, and a credential this emulator never minted. Each
//! is driven through both operations the two former readings sat in — the workspace's
//! Grafana HTTP API addressed by its own path and addressed by the credential alone — and
//! the use it records is read back through `ListWorkspaceServiceAccountTokens`.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::state::{
    self, OwedChange, PendingTransition, LIFECYCLE_TRANSITION, WORKSPACE_ACTIVE,
    WORKSPACE_CREATING,
};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The address this case reaches the emulator at, which is the address every workspace of
/// it is announced at.
const EMULATOR_HOST: &str = "127.0.0.1:9297";

/// A SigV4 credential scope naming this service: it is what routes a control-plane request
/// here. The data-plane requests carry no SigV4 credential at all — a Grafana client has
/// none.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/grafana/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// How long this case waits for a status the clock owes a workspace before giving up. Far
/// above the transition span, so a loaded host still reaches it; nothing asserts on how
/// long it actually took.
const CLOCK_DEADLINE: Duration = LIFECYCLE_TRANSITION.saturating_mul(40);

/// How often such a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The one answer the workspace's Grafana HTTP API refuses a credential with: it says
/// nothing about the workspace, the credential, or which of them was at fault.
fn unauthorized() -> Value {
    json!({ "message": "Unauthorized" })
}

/// The emulator under test, with the shared engine the service was built from, so this case
/// can hold a workspace in a lifecycle status and age a credential in the store instead of
/// racing the clock for either.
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

/// One request through the router, with an explicit `Host` and `Authorization`.
async fn request(
    emulator: &Emulator,
    method: &str,
    uri: &str,
    host: &str,
    authorization: Option<&str>,
    body: Option<Value>,
) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder().method(method).uri(uri);
    builder = builder.header("host", host);
    if let Some(authorization) = authorization {
        builder = builder.header("authorization", authorization);
    }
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

/// A control-plane call, signed for this service.
async fn control(emulator: &Emulator, method: &str, uri: &str, body: Option<Value>) -> Answer {
    request(
        emulator,
        method,
        uri,
        EMULATOR_HOST,
        Some(SIGNED_FOR_EU_WEST_1),
        body,
    )
    .await
}

/// `GET /api/org` of the workspace's own Grafana HTTP API, reached the way a Grafana client
/// reaches it: no SigV4 credential, only the bearer `authorization` given.
///
/// `endpoint` is either the announced endpoint (the bare address, where the credential is
/// what names the workspace) or the workspace's own path beneath it.
async fn native(emulator: &Emulator, endpoint: &str, authorization: Option<&str>) -> Answer {
    match endpoint.split_once('/') {
        Some((host, path)) => {
            request(
                emulator,
                "GET",
                &format!("/{path}/api/org"),
                host,
                authorization,
                None,
            )
            .await
        }
        None => request(emulator, "GET", "/api/org", endpoint, authorization, None).await,
    }
}

/// The path this emulator answers a workspace's Grafana API at for a client that names the
/// workspace in the ADDRESS.
fn workspace_path_endpoint(id: &str) -> String {
    format!("{EMULATOR_HOST}/_aws/grafana/{id}")
}

/// The `Authorization` header a client presents a bearer credential in.
fn bearer(token: &str) -> String {
    format!("Bearer {token}")
}

/// An ACTIVE workspace, with the address its Grafana API is announced at.
async fn active_workspace(emulator: &Emulator, name: &str) -> (String, String) {
    let created = control(
        emulator,
        "POST",
        "/workspaces",
        Some(json!({
            "accountAccessType": "CURRENT_ACCOUNT",
            "permissionType": "SERVICE_MANAGED",
            "authenticationProviders": ["SAML"],
            "workspaceName": name,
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
        .expect("CreateWorkspace answers an id")
        .to_string();
    let endpoint = created.body["workspace"]["endpoint"]
        .as_str()
        .expect("CreateWorkspace answers an endpoint")
        .to_string();

    // The workspace is CREATING until the transition the clock owes it falls due; nothing
    // is done here but look again until it is ACTIVE.
    let deadline = Instant::now() + CLOCK_DEADLINE;
    loop {
        let described = control(emulator, "GET", &format!("/workspaces/{id}"), None).await;
        if described.body["workspace"]["status"] == json!(WORKSPACE_ACTIVE) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "workspace {id} never reached ACTIVE, last read {} with {:?}",
            described.status,
            described.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    (id, endpoint)
}

/// A workspace API key, as `CreateWorkspaceApiKey` minted it.
async fn api_key(emulator: &Emulator, workspace_id: &str, key_name: &str) -> String {
    let created = control(
        emulator,
        "POST",
        &format!("/workspaces/{workspace_id}/apikeys"),
        Some(json!({ "keyName": key_name, "keyRole": "ADMIN", "secondsToLive": 3_600 })),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "CreateWorkspaceApiKey must mint {key_name:?}, got {} with {:?}",
        created.status, created.body
    );
    created.body["key"]
        .as_str()
        .expect("CreateWorkspaceApiKey answers a key")
        .to_string()
}

/// A service account of the workspace, by its minted id.
async fn service_account(emulator: &Emulator, workspace_id: &str, name: &str) -> String {
    let created = control(
        emulator,
        "POST",
        &format!("/workspaces/{workspace_id}/serviceaccounts"),
        Some(json!({ "name": name, "grafanaRole": "ADMIN" })),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "CreateWorkspaceServiceAccount must mint {name:?}, got {} with {:?}",
        created.status, created.body
    );
    created.body["id"]
        .as_str()
        .expect("CreateWorkspaceServiceAccount answers an id")
        .to_string()
}

/// A token of that service account, as `CreateWorkspaceServiceAccountToken` minted it.
async fn service_account_token(
    emulator: &Emulator,
    workspace_id: &str,
    account_id: &str,
    name: &str,
) -> String {
    let created = control(
        emulator,
        "POST",
        &format!("/workspaces/{workspace_id}/serviceaccounts/{account_id}/tokens"),
        Some(json!({ "name": name, "secondsToLive": 3_600 })),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "CreateWorkspaceServiceAccountToken must mint {name:?}, got {} with {:?}",
        created.status, created.body
    );
    created.body["serviceAccountToken"]["key"]
        .as_str()
        .expect("CreateWorkspaceServiceAccountToken answers a key")
        .to_string()
}

/// What `ListWorkspaceServiceAccountTokens` reports as the `lastUsedAt` of the token named
/// `name`, which is `Value::Null` until something authorizes with it.
async fn last_used_at(
    emulator: &Emulator,
    workspace_id: &str,
    account_id: &str,
    name: &str,
) -> Value {
    let listed = control(
        emulator,
        "GET",
        &format!("/workspaces/{workspace_id}/serviceaccounts/{account_id}/tokens"),
        None,
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "ListWorkspaceServiceAccountTokens must report the account's tokens, got {} with {:?}",
        listed.status, listed.body
    );
    let tokens = listed.body["serviceAccountTokens"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let summary = tokens
        .iter()
        .find(|token| token["name"] == json!(name))
        .unwrap_or_else(|| panic!("the token {name:?} must be reported, got {:?}", listed.body));
    summary["lastUsedAt"].clone()
}

/// Hold the workspace in `status`, with whatever the clock owes it held far enough out that
/// this case never reaches it: the answer given WHILE a workspace's Grafana server is not
/// serving, pinned in the store instead of raced for.
fn pin_status(emulator: &Emulator, id: &str, status: &str) {
    let held = SystemTime::now() + Duration::from_secs(3_600);
    let service_state =
        state::service_state(&*emulator.engine).expect("the workspace store is mounted");
    let mut store = service_state.lock();
    let workspace = store
        .workspaces
        .get_mut(id)
        .unwrap_or_else(|| panic!("workspace {id} must have been created by this case"));
    workspace.status = status.to_string();
    workspace.pending = Some(PendingTransition {
        due: held,
        owed: OwedChange::Status(WORKSPACE_ACTIVE.to_string()),
    });
}

/// Age the API key `key_name` and the service-account token `token_name` past their
/// lifetimes, and disable the service account `disabled_account`.
///
/// None of the three is reachable through a modelled operation — a `secondsToLive` that has
/// run out is the clock's doing, and enabling or disabling a service account is done in the
/// Amazon Managed Grafana console — so this case writes the record the data plane then
/// reads, rather than waiting for a lifetime or inventing an operation.
fn age_credentials(
    emulator: &Emulator,
    workspace_id: &str,
    key_name: &str,
    account_id: &str,
    token_name: &str,
    disabled_account: &str,
) {
    let expired = SystemTime::now() - Duration::from_secs(60);
    let service_state =
        state::service_state(&*emulator.engine).expect("the workspace store is mounted");
    let mut store = service_state.lock();
    let workspace = store
        .workspaces
        .get_mut(workspace_id)
        .unwrap_or_else(|| panic!("workspace {workspace_id} must have been created by this case"));
    workspace
        .api_keys
        .get_mut(key_name)
        .unwrap_or_else(|| panic!("the key {key_name:?} must have been minted by this case"))
        .expires = expired;
    for account in &mut workspace.service_accounts {
        if account.id == disabled_account {
            account.disabled = true;
        }
        if account.id != account_id {
            continue;
        }
        account
            .tokens
            .iter_mut()
            .find(|token| token.name == token_name)
            .unwrap_or_else(|| {
                panic!("the token {token_name:?} must have been minted by this case")
            })
            .expires = expired;
    }
}

/// One presented credential, and whether the workspace holds it live.
struct Presented {
    case: &'static str,
    authorization: String,
    live: bool,
}

/// Both readings of the rule agree on every credential, in both of the operations they sit
/// in — and the use is recorded on exactly the credential the reading found.
#[tokio::test]
async fn one_reading_of_a_live_bearer_credential_serves_the_read_and_the_use() {
    let emulator = emulator();
    let (id, announced) = active_workspace(&emulator, "shared-reading").await;
    let addressed = workspace_path_endpoint(&id);

    let live_key = api_key(&emulator, &id, "live").await;
    let deleted_key = api_key(&emulator, &id, "deleted").await;
    let expired_key = api_key(&emulator, &id, "expiring").await;
    let deleted = control(
        &emulator,
        "DELETE",
        &format!("/workspaces/{id}/apikeys/deleted"),
        None,
    )
    .await;
    assert_eq!(
        deleted.status, 200,
        "DeleteWorkspaceApiKey must revoke the key this case needs, got {} with {:?}",
        deleted.status, deleted.body
    );

    let account = service_account(&emulator, &id, "enabled").await;
    let disabled_account = service_account(&emulator, &id, "disabled").await;
    let live_token = service_account_token(&emulator, &id, &account, "live").await;
    let expired_token = service_account_token(&emulator, &id, &account, "expiring").await;
    // Used by nothing until the workspace is held in a status its Grafana server does not
    // serve in, which is where the ORDER of the two readings shows.
    let held_token = service_account_token(&emulator, &id, &account, "held").await;
    let disabled_token =
        service_account_token(&emulator, &id, &disabled_account, "disabled").await;

    age_credentials(
        &emulator,
        &id,
        "expiring",
        &account,
        "expiring",
        &disabled_account,
    );

    let presented = [
        Presented {
            case: "a live API key of this workspace",
            authorization: bearer(&live_key),
            live: true,
        },
        Presented {
            case: "an API key that was deleted",
            authorization: bearer(&deleted_key),
            live: false,
        },
        Presented {
            case: "an API key past its secondsToLive",
            authorization: bearer(&expired_key),
            live: false,
        },
        Presented {
            case: "a live token of an enabled service account",
            authorization: bearer(&live_token),
            live: true,
        },
        Presented {
            case: "a token of a disabled service account",
            authorization: bearer(&disabled_token),
            live: false,
        },
        Presented {
            case: "a service-account token past its secondsToLive",
            authorization: bearer(&expired_token),
            live: false,
        },
        Presented {
            case: "a credential this emulator never minted",
            authorization: bearer("not-a-credential-this-emulator-minted"),
            live: false,
        },
    ];

    // The workspace is serving: a live credential of it reaches the organization read off
    // its record, and every other one is refused with the one `Unauthorized`. A reading
    // that admitted a credential the other refuses would show here as a request that got
    // past the first gate and was refused by the second.
    for Presented {
        case,
        authorization,
        live,
    } in &presented
    {
        for (addressing, endpoint) in [
            ("the workspace's own path", &addressed),
            ("the announced endpoint", &announced),
        ] {
            let answered = native(&emulator, endpoint, Some(authorization)).await;
            let expected = if *live { 200 } else { 401 };
            assert_eq!(
                answered.status, expected,
                "case {case:?} addressed by {addressing}: expected HTTP {expected} from the \
                 workspace's Grafana API, got {} with {:?}",
                answered.status, answered.body
            );
            if *live {
                assert_eq!(
                    answered.body["id"],
                    json!(1),
                    "case {case:?} addressed by {addressing}: the organization must be \
                     reported, got {:?}",
                    answered.body
                );
            } else {
                assert_eq!(
                    answered.body,
                    unauthorized(),
                    "case {case:?} addressed by {addressing}: the refusal must report \
                     nothing about the workspace, expected {:?}, got {:?}",
                    unauthorized(),
                    answered.body
                );
            }
        }
    }

    // The USE is recorded on the credential the reading found, and on no other: the token
    // that authorized reports when it was last used, while the tokens that authorized
    // nothing report no use at all.
    let used = last_used_at(&emulator, &id, &account, "live").await;
    assert!(
        used.is_number(),
        "the token that authorized must report when it was last used, got {used:?}"
    );
    for (case, account_id, token_name) in [
        ("a token past its secondsToLive", &account, "expiring"),
        ("a token of a disabled account", &disabled_account, "disabled"),
    ] {
        let reported = last_used_at(&emulator, &id, account_id, token_name).await;
        assert_eq!(
            reported,
            Value::Null,
            "case {case:?}: a token that authorized nothing must report no use, got \
             {reported:?}"
        );
    }

    // And while the workspace's Grafana server is not serving, the two readings still agree
    // — a live credential of it is told the status, every other one is told nothing — and
    // the use is taken only once the request is served, so the credential that reached the
    // status answer records none.
    pin_status(&emulator, &id, WORKSPACE_CREATING);
    let held = native(&emulator, &addressed, Some(&bearer(&held_token))).await;
    assert_eq!(
        held.status, 503,
        "a live credential of a workspace whose Grafana server is not serving must be told \
         its status, got {} with {:?}",
        held.status, held.body
    );
    let message = held.body["message"].as_str().unwrap_or_default().to_string();
    assert!(
        message.contains(WORKSPACE_CREATING) && message.contains(&id),
        "the 503 must name the workspace and the status it is in, got {message:?}"
    );
    let unused = last_used_at(&emulator, &id, &account, "held").await;
    assert_eq!(
        unused,
        Value::Null,
        "a credential whose request was answered before it was used must record no use, got \
         {unused:?}"
    );

    for Presented {
        case,
        authorization,
        live,
    } in &presented
    {
        let answered = native(&emulator, &addressed, Some(authorization)).await;
        let expected = if *live { 503 } else { 401 };
        assert_eq!(
            answered.status, expected,
            "case {case:?} against a workspace in {WORKSPACE_CREATING}: expected HTTP \
             {expected}, got {} with {:?}",
            answered.status, answered.body
        );
        if !*live {
            assert_eq!(
                answered.body,
                unauthorized(),
                "case {case:?} against a workspace in {WORKSPACE_CREATING}: the refusal must \
                 report nothing about the workspace, expected {:?}, got {:?}",
                unauthorized(),
                answered.body
            );
        }
    }
}
