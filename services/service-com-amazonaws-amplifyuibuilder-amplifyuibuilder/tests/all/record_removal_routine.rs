// SPDX-License-Identifier: CC0-1.0

//! The ONE routine every delete of this service's (appId, environmentName)-keyed records
//! runs, driven end to end over HTTP through a delete of EVERY kind this service models one
//! for.
//!
//! The RULE: removing a stored record of one of those kinds is one routine over the one
//! collection shape the store keeps them in — take the record out of the list its app
//! environment holds, drop that app environment's entry once the list it held became empty,
//! and forget every `clientToken` entry of the kind that named the removed id — and a
//! delete that resolves no such record runs none of it, so neither map changes. The three
//! kinds `DeleteComponent`, `DeleteForm` and `DeleteTheme` remove are addressed by the same
//! identifier triple and held in the same shape
//! (`smithy_query(query="operation",operation="DeleteComponent,DeleteForm,DeleteTheme")`),
//! so one routine serves all three.
//!
//! The rows span what the rule generalises over: the KIND deleted, how many records the app
//! environment held, WHICH of them the delete addresses (the only one, the first, one from
//! the middle, the last) — so the empty-entry step is exercised and so is the step that
//! keeps an entry the delete left records in — and, for the no-op half, the FORM of the id
//! that resolves no record of the kind under the app environment addressed.
//!
//! Each case drives the store through the router — routing, deserialization, the handler,
//! the persisted state and serialization, the same path a client takes — and then reads
//! both maps off the shared engine's state, the way `client_token_release_under_the_quota.rs`
//! does, because the empty-entry step is a property of the collection map rather than of one
//! response. Each suite in this crate carries its own request harness (see
//! `client_token_bookkeeping.rs`), so this one does too.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::state::{
    service_state, EnvironmentKey,
};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service: it is what routes a request to the
/// amplifyuibuilder service.
const SIGNED_FOR_AMPLIFYUIBUILDER: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/amplifyuibuilder/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The app environment every delete addresses. The app id is spelled for `AppId`'s
/// `^d[a-z0-9]+$` pattern (`smithy_query(query="shape",shape="AppId")`).
const APP_ID: &str = "d1234abcd";
const ENVIRONMENT: &str = "staging";

/// A second app environment, which every case also fills: its entry and its token must
/// still be there after a delete addressed at the first one, whichever step that delete
/// ran.
const BYSTANDER_APP_ID: &str = "d9999zzzz";
const BYSTANDER_ENVIRONMENT: &str = "production";

/// The token the bystander record is created under.
const BYSTANDER_TOKEN: &str = "token-bystander";

/// An id nothing created, in the version 4 UUID form this service mints ids in.
const UNKNOWN_UUID: &str = "44444444-4444-4444-8444-444444444444";

/// A stored kind of this service a delete removes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Component,
    Form,
    Theme,
}

impl Kind {
    /// Every kind this service models a delete for: `DeleteComponent`, `DeleteForm` and
    /// `DeleteTheme` (`smithy_query(query="digest")` binds no delete for a codegen job).
    const ALL: [Self; 3] = [Self::Component, Self::Form, Self::Theme];

    /// The collection segment of the kind's URIs, as the model's `@http` uri spells it.
    fn collection(self) -> &'static str {
        match self {
            Self::Component => "components",
            Self::Form => "forms",
            Self::Theme => "themes",
        }
    }

    /// A create payload the kind's create accepts: every member its `...ToCreate` shape
    /// requires, and nothing a case is not about.
    fn payload(self, name: &str) -> Value {
        match self {
            Self::Component => json!({
                "name": name,
                "componentType": "View",
                "properties": {},
                "variants": [],
                "overrides": {},
                "bindingProperties": {},
            }),
            Self::Form => json!({
                "name": name,
                "formActionType": "create",
                "dataType": {"dataSourceType": "DataStore", "dataTypeName": "Post"},
                "fields": {},
                "style": {},
                "sectionalElements": {},
                "schemaVersion": "1.0",
            }),
            Self::Theme => json!({"name": name, "values": []}),
        }
    }
}

/// What the store holds of one kind: the ids each app environment's entry holds, in
/// creation order, and how many `clientToken` entries the kind's map holds.
///
/// An app environment the collection map holds NO entry for is absent from `scopes`, which
/// is what makes the empty-entry step observable: an entry holding an empty list and no
/// entry at all are two different stores.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Held {
    scopes: BTreeMap<EnvironmentKey, Vec<String>>,
    remembered: usize,
}

/// The ids one of the store's collection maps holds, by app environment, in the order the
/// records stand in. Generic over the record type, so the three kinds are read alike.
fn ids_by_scope<T>(
    collections: &HashMap<EnvironmentKey, Vec<T>>,
    record_id: impl Fn(&T) -> &str,
) -> BTreeMap<EnvironmentKey, Vec<String>> {
    collections
        .iter()
        .map(|(key, records)| {
            (
                key.clone(),
                records
                    .iter()
                    .map(|record| record_id(record).to_string())
                    .collect(),
            )
        })
        .collect()
}

/// One emulator whose state the case can read: a router carrying only this service, over an
/// engine the test keeps a handle on.
struct Probed {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Probed {
    /// Both of the kind's maps, as the store holds them right now.
    fn held(&self, kind: Kind) -> Held {
        let state = service_state(&*self.engine)
            .expect("the in-memory engine carries this service's store");
        let store = state.lock();
        match kind {
            Kind::Component => Held {
                scopes: ids_by_scope(&store.components, |component| &component.id),
                remembered: store.component_tokens.remembered(),
            },
            Kind::Form => Held {
                scopes: ids_by_scope(&store.forms, |form| &form.id),
                remembered: store.form_tokens.remembered(),
            },
            Kind::Theme => Held {
                scopes: ids_by_scope(&store.themes, |theme| &theme.id),
                remembered: store.theme_tokens.remembered(),
            },
        }
    }
}

fn probed_emulator() -> Probed {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    Probed { router, engine }
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The record id the answer carries, or the empty string. Every create and every read of
    /// these kinds binds its record to `@httpPayload`, so the body IS the record.
    fn id(&self) -> String {
        self.body["id"].as_str().unwrap_or_default().to_string()
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "amplifyuibuilder.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_AMPLIFYUIBUILDER);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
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

fn collection_uri(kind: Kind, app_id: &str, environment: &str) -> String {
    format!(
        "/app/{app_id}/environment/{environment}/{}",
        kind.collection()
    )
}

fn record_uri(kind: Kind, app_id: &str, environment: &str, id: &str) -> String {
    format!("{}/{id}", collection_uri(kind, app_id, environment))
}

/// Create one record of `kind` under `token`, and assert the create succeeded, reporting the
/// id it minted.
async fn create_ok(
    probed: &Probed,
    case: &str,
    kind: Kind,
    app_id: &str,
    environment: &str,
    name: &str,
    token: &str,
) -> String {
    let uri = format!(
        "{}?clientToken={token}",
        collection_uri(kind, app_id, environment)
    );
    let answer = call(&probed.router, "POST", &uri, Some(kind.payload(name))).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: a create of {kind:?} under {app_id:?}/{environment:?} with token \
         {token:?} must answer HTTP 200, got {} with {:?}",
        answer.status, answer.body
    );
    let id = answer.id();
    assert!(
        !id.is_empty(),
        "case {case:?}: a create of {kind:?} must report the id it minted, got {:?}",
        answer.body
    );
    id
}

async fn read(probed: &Probed, kind: Kind, app_id: &str, environment: &str, id: &str) -> Answer {
    call(
        &probed.router,
        "GET",
        &record_uri(kind, app_id, environment, id),
        None,
    )
    .await
}

async fn delete(probed: &Probed, kind: Kind, app_id: &str, environment: &str, id: &str) -> Answer {
    call(
        &probed.router,
        "DELETE",
        &record_uri(kind, app_id, environment, id),
        None,
    )
    .await
}

/// The token the record at `index` of the addressed app environment was created under.
fn token_of(index: usize) -> String {
    format!("token-{index}")
}

/// The name the record at `index` of the addressed app environment was created under. A name
/// identifies a record of its kind within its app environment, so each record carries its
/// own.
fn name_of(index: usize) -> String {
    format!("Record{index}")
}

/// The app environment every delete addresses, as the store keys it.
fn home_scope() -> EnvironmentKey {
    (APP_ID.to_string(), ENVIRONMENT.to_string())
}

/// The second app environment, as the store keys it.
fn bystander_scope() -> EnvironmentKey {
    (
        BYSTANDER_APP_ID.to_string(),
        BYSTANDER_ENVIRONMENT.to_string(),
    )
}

/// Fill one emulator: `count` records of `kind` in the app environment under test, each
/// under its own token, plus one record of the same kind in the second app environment.
/// Reports the ids of the first app environment's records, in creation order, and the
/// bystander's id.
async fn filled(probed: &Probed, case: &str, kind: Kind, count: usize) -> (Vec<String>, String) {
    let mut ids = Vec::new();
    for index in 0..count {
        ids.push(
            create_ok(
                probed,
                case,
                kind,
                APP_ID,
                ENVIRONMENT,
                &name_of(index),
                &token_of(index),
            )
            .await,
        );
    }
    let bystander = create_ok(
        probed,
        case,
        kind,
        BYSTANDER_APP_ID,
        BYSTANDER_ENVIRONMENT,
        "Bystander",
        BYSTANDER_TOKEN,
    )
    .await;

    let held = probed.held(kind);
    assert_eq!(
        held.scopes.get(&home_scope()),
        Some(&ids),
        "case {case:?}: the app environment under test must hold the {count} records \
         created in it, in creation order, got {:?}",
        held.scopes
    );
    assert_eq!(
        held.scopes.get(&bystander_scope()),
        Some(&vec![bystander.clone()]),
        "case {case:?}: the second app environment must hold its own record \
         {bystander:?}, got {:?}",
        held.scopes
    );
    assert_eq!(
        held.remembered,
        count + 1,
        "case {case:?}: the kind's token map must hold one entry per create, got {}",
        held.remembered
    );

    (ids, bystander)
}

/// Assert the record `id` names reads back under the app environment that created it.
async fn assert_reads_back(
    probed: &Probed,
    case: &str,
    kind: Kind,
    app_id: &str,
    environment: &str,
    id: &str,
) {
    let answer = read(probed, kind, app_id, environment, id).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the {kind:?} {id:?} must read back under \
         {app_id:?}/{environment:?}, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.id(),
        id,
        "case {case:?}: the read must report the id addressed, got {:?}",
        answer.body
    );
}

/// A delete of any of these kinds runs the same routine: the addressed record leaves its app
/// environment's list, the list's entry is dropped once it became empty, the removed id's
/// token is forgotten — and nothing else of the store moves.
///
/// The rows differ in how many records the app environment held and which of them the delete
/// addresses, so the empty-entry step and the keep-the-entry step are both exercised on
/// every kind.
#[tokio::test]
async fn a_delete_takes_its_record_out_prunes_an_emptied_entry_and_releases_its_token() {
    // (case, records created in the app environment under test, the index deleted)
    let rows: [(&str, usize, usize); 5] = [
        ("the only record of its app environment", 1, 0),
        ("the first of two", 2, 0),
        ("the last of two", 2, 1),
        ("one from the middle of three", 3, 1),
        ("the last of four", 4, 3),
    ];

    for kind in Kind::ALL {
        for (row, count, target) in rows {
            let case = format!("{kind:?}: {row}");
            let probed = probed_emulator();
            let (ids, bystander) = filled(&probed, &case, kind, count).await;
            let doomed = ids[target].clone();
            let survivors: Vec<String> = ids
                .iter()
                .filter(|id| **id != doomed)
                .cloned()
                .collect();

            let answer = delete(&probed, kind, APP_ID, ENVIRONMENT, &doomed).await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: the delete of {doomed:?} must answer HTTP 200, got {} with \
                 {:?}",
                answer.status, answer.body
            );

            // The record left the list, in place, and the entry is dropped exactly when the
            // list it held became empty.
            let held = probed.held(kind);
            let expected = (!survivors.is_empty()).then(|| survivors.clone());
            assert_eq!(
                held.scopes.get(&home_scope()),
                expected.as_ref(),
                "case {case:?}: the app environment must hold the surviving records \
                 {survivors:?} in order, and no entry at all once the delete emptied it, \
                 got {:?}",
                held.scopes
            );
            assert_eq!(
                held.scopes.get(&bystander_scope()),
                Some(&vec![bystander.clone()]),
                "case {case:?}: a delete addressed at one app environment leaves the other's \
                 entry holding {bystander:?}, got {:?}",
                held.scopes
            );
            assert_eq!(
                held.remembered,
                survivors.len() + 1,
                "case {case:?}: the delete forgets the one token that named {doomed:?} and \
                 no other, so the map must hold {} entries, got {}",
                survivors.len() + 1,
                held.remembered
            );

            // The same three steps, as the wire sees them.
            let gone = read(&probed, kind, APP_ID, ENVIRONMENT, &doomed).await;
            assert_eq!(
                gone.status, 404,
                "case {case:?}: the deleted {doomed:?} must no longer read back, got {} with \
                 {:?}",
                gone.status, gone.body
            );
            for id in &survivors {
                assert_reads_back(&probed, &case, kind, APP_ID, ENVIRONMENT, id).await;
            }
            assert_reads_back(
                &probed,
                &case,
                kind,
                BYSTANDER_APP_ID,
                BYSTANDER_ENVIRONMENT,
                &bystander,
            )
            .await;

            // The released token names nothing, so it mints a NEW record — which also puts
            // back the entry an emptied app environment lost.
            let reminted = create_ok(
                &probed,
                &case,
                kind,
                APP_ID,
                ENVIRONMENT,
                &name_of(target),
                &token_of(target),
            )
            .await;
            assert_ne!(
                reminted, doomed,
                "case {case:?}: the token of the deleted record was released with it, so \
                 using it again must mint a new record rather than report {doomed:?}"
            );
            assert_reads_back(&probed, &case, kind, APP_ID, ENVIRONMENT, &reminted).await;

            // No surviving record's token was released: each still names its own record.
            for (index, id) in ids.iter().enumerate() {
                if *id == doomed {
                    continue;
                }
                let replayed = create_ok(
                    &probed,
                    &case,
                    kind,
                    APP_ID,
                    ENVIRONMENT,
                    &name_of(index),
                    &token_of(index),
                )
                .await;
                assert_eq!(
                    &replayed, id,
                    "case {case:?}: the surviving record {id:?} keeps the token that created \
                     it, so a create under {:?} must report it, got {replayed:?}",
                    token_of(index)
                );
            }
            let replayed_bystander = create_ok(
                &probed,
                &case,
                kind,
                BYSTANDER_APP_ID,
                BYSTANDER_ENVIRONMENT,
                "Bystander",
                BYSTANDER_TOKEN,
            )
            .await;
            assert_eq!(
                replayed_bystander, bystander,
                "case {case:?}: the second app environment's token still names its own \
                 record {bystander:?}, got {replayed_bystander:?}"
            );
        }
    }
}

/// A delete that resolves no record of its kind under the app environment addressed runs
/// none of the routine's steps: both of the kind's maps are exactly what they were.
///
/// The rows differ in the FORM of the id that resolves no such record, and the last of them
/// addresses an app environment the collection map holds no entry for at all — the state a
/// delete that emptied an entry leaves behind.
#[tokio::test]
async fn a_delete_that_resolves_no_record_changes_neither_map() {
    for kind in Kind::ALL {
        let probed = probed_emulator();
        let setup = format!("{kind:?}: the store a no-op delete is attempted against");
        let (ids, bystander) = filled(&probed, &setup, kind, 2).await;

        // An id of the kind the store holds, but under the OTHER app environment of the
        // case; an id nothing created; an id that is not a uuid; and an id addressed under
        // an app environment the map holds nothing for. Each row carries the status the
        // refusal class it falls in answers: an id that resolves under an app environment
        // the request does not address is a wrong-scope request
        // (`InvalidParameterException`, 400) and an id that resolves for no record of the
        // kind is absent (`ResourceNotFoundException`, 404) — the classes
        // `read_and_delete_scope_classes.rs` owns.
        let rows: [(&str, &str, &str, &str, u16); 4] = [
            (
                "an id the second app environment owns",
                &bystander,
                APP_ID,
                ENVIRONMENT,
                400,
            ),
            (
                "a uuid nothing created",
                UNKNOWN_UUID,
                APP_ID,
                ENVIRONMENT,
                404,
            ),
            (
                "an id that is not a uuid at all",
                "no-such-record",
                APP_ID,
                ENVIRONMENT,
                404,
            ),
            (
                "an id of a held record, under an app environment the map is empty for",
                &ids[0],
                "d7777vvvv",
                "qa",
                400,
            ),
        ];

        for (row, id, app_id, environment, refused_with) in rows {
            let case = format!("{kind:?}: {row}");
            let before = probed.held(kind);
            let answer = delete(&probed, kind, app_id, environment, id).await;
            assert_eq!(
                answer.status, refused_with,
                "case {case:?}: a delete that resolves no record must be refused with \
                 HTTP {refused_with}, got {} with {:?}",
                answer.status, answer.body
            );
            let after = probed.held(kind);
            assert_eq!(
                after, before,
                "case {case:?}: a refused delete removes no record, drops no app \
                 environment's entry and releases no token, so the store must be unchanged; \
                 it held {before:?} and now holds {after:?}"
            );
        }

        // Every record the setup created is still served, and every token still names it.
        for (index, id) in ids.iter().enumerate() {
            assert_reads_back(&probed, &setup, kind, APP_ID, ENVIRONMENT, id).await;
            let replayed = create_ok(
                &probed,
                &setup,
                kind,
                APP_ID,
                ENVIRONMENT,
                &name_of(index),
                &token_of(index),
            )
            .await;
            assert_eq!(
                &replayed, id,
                "case {setup:?}: no token was released, so a create under {:?} must still \
                 report {id:?}, got {replayed:?}",
                token_of(index)
            );
        }
        assert_reads_back(
            &probed,
            &setup,
            kind,
            BYSTANDER_APP_ID,
            BYSTANDER_ENVIRONMENT,
            &bystander,
        )
        .await;
    }
}
