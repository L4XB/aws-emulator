// SPDX-License-Identifier: CC0-1.0

//! What a collection's LISTING enumerates, end to end over HTTP.
//!
//! The rule under test: every create this endpoint answers with a success has entered the app
//! environment's collection, so the listing of that collection reports a summary for it — an
//! enumeration is never short of a record the endpoint stored, whatever values that record's
//! create carried. In particular the `@length` bounds this endpoint publishes but does not
//! apply to a request (`src/service/unapplied_value_bounds.rs`) change which requests are
//! ADMITTED and therefore which records a listing has to report: a create admitted past such a
//! bound is a record like any other, and a reporting operation that dropped it would answer a
//! well-formed page that is silently short rather than an error.
//!
//! `unapplied_value_bounds.rs` asserts that such a create is served, stored and reported by its
//! collection's listing; what this suite adds is the listing's EXACTNESS — one summary per
//! stored record and no record missing from the enumeration, across a walk of bounded pages —
//! and the member set each of those summaries carries.
//!
//! Each summary a page reports carries every member that projection declares, read off the one
//! stored record: `ComponentSummary` is `appId`, `environmentName`, `id`, `name` and
//! `componentType`
//! (`smithy_query(query="shape",shape="ComponentSummary",model_path="services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json")`),
//! beside the two stamps this service reports on every summary of a stamped record
//! (`summary_stamps.rs` owns the instants themselves).
//!
//! The rows span what the rule generalises over: the member the out-of-bound value travelled in
//! (`componentType`, the entity `name`), how far outside its published bound it ran (inside it,
//! exactly at the maximum, one past it, far past it, under the minimum), the entity kind whose
//! collection is listed (components, forms, themes), and whether the page the summary arrives on
//! is the whole collection or one step of a `maxResults` walk.
//!
//! Each suite in this crate carries its own request harness, so this one does too.

use std::collections::BTreeMap;
use std::sync::Arc;

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service: it is what routes a request here.
const SIGNED_FOR_AMPLIFYUIBUILDER: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/amplifyuibuilder/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The app and backend environment every case addresses.
const APP_ID: &str = "d1234abcd";
const ENVIRONMENT: &str = "staging";

/// The published maximum of the string shapes the rows run past: `ComponentType`,
/// `ComponentName`, `FormName` and `ThemeName` are each `@length(min: 1, max: 255)`
/// (`smithy_query(query="shape",shape="ComponentType,ComponentName,FormName,ThemeName")`).
const NAME_MAX_LENGTH: usize = 255;

/// The page size the walk below asks each listing for: more than one record, so a page both
/// cuts the collection and is followed by another, and well inside `ListEntityLimit`'s
/// `@range(min: 1, max: 100)`.
const WALK_PAGE: usize = 2;

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The `id` the answer carries, or the empty string.
    fn id(&self) -> String {
        self.body["id"].as_str().unwrap_or_default().to_string()
    }

    /// The `entities` the answer reports, as a list.
    fn entities(&self) -> Vec<Value> {
        self.body["entities"].as_array().cloned().unwrap_or_default()
    }

    /// The `nextToken` the answer carries, if any.
    fn next_token(&self) -> Option<String> {
        self.body["nextToken"].as_str().map(str::to_string)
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

/// Where a collection of this app environment is created in and listed from.
fn collection_uri(collection: &str) -> String {
    format!("/app/{APP_ID}/environment/{ENVIRONMENT}/{collection}")
}

/// A name of exactly `length` characters — at least one — whose initial is upper case, which every
/// entity kind of this service admits whatever its length, so a row about a published LENGTH bound
/// is about that bound alone.
fn name_of_length(length: usize) -> String {
    let rest = length
        .checked_sub(1)
        .expect("every row below names a name of at least one character");
    format!("N{}", "n".repeat(rest))
}

/// A component create carrying `component_type` under its `@required` `componentType`.
fn component_typed(name: &str, component_type: &str) -> Value {
    json!({
        "name": name,
        "componentType": component_type,
        "properties": {},
        "variants": [],
        "overrides": {},
        "bindingProperties": {},
    })
}

/// The create payload each entity kind requires, under `name`.
fn create_data(collection: &str, name: &str) -> Value {
    match collection {
        "components" => component_typed(name, "View"),
        "forms" => json!({
            "name": name,
            "formActionType": "create",
            "dataType": {"dataSourceType": "DataStore", "dataTypeName": "Post"},
            "fields": {},
            "style": {},
            "sectionalElements": {},
            "schemaVersion": "1.0",
        }),
        _ => json!({"name": name, "values": []}),
    }
}

/// Every summary a complete walk of `collection` reports, keyed by the id it carries, following
/// `nextToken` from the head to the end under a page size of `WALK_PAGE`.
///
/// The walk is bounded by how many PAGES `expected` records can take, so a listing that answered
/// its own token forever — or answered an empty page beside one — fails here instead of hanging.
///
/// A token is interpolated into the query string as it came back: the tokens this service issues
/// are a fixed prefix followed by hex digits (`state::page_token`), so no character of one needs
/// encoding.
async fn walk(router: &MultiServiceRouter, collection: &str, expected: usize) -> Vec<Value> {
    let mut summaries: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0_usize;
    loop {
        let uri = match &token {
            Some(token) => format!(
                "{}?maxResults={WALK_PAGE}&nextToken={token}",
                collection_uri(collection)
            ),
            None => format!("{}?maxResults={WALK_PAGE}", collection_uri(collection)),
        };
        let page = call(router, "GET", &uri, None).await;
        pages += 1;
        assert_eq!(
            page.status, 200,
            "case {collection}: every page of the walk must be served, got {} with {:?}",
            page.status, page.body
        );
        let entities = page.entities();
        assert!(
            entities.len() <= WALK_PAGE,
            "case {collection}: a page must carry at most the {WALK_PAGE} records asked for, \
             got {}",
            entities.len()
        );
        summaries.extend(entities);
        match page.next_token() {
            Some(next) => token = Some(next),
            None => break,
        }
        assert!(
            pages <= expected + 1,
            "case {collection}: a walk of {expected} records under pages of {WALK_PAGE} must end \
             within {} pages, took {pages} and has {} summaries",
            expected + 1,
            summaries.len()
        );
    }
    summaries
}

/// The summaries of `collection`, keyed by id, as the whole collection comes back on one page.
async fn listed_by_id(router: &MultiServiceRouter, collection: &str) -> BTreeMap<String, Value> {
    let page = call(router, "GET", &collection_uri(collection), None).await;
    assert_eq!(
        page.status, 200,
        "case {collection}: the listing must be served, got {} with {:?}",
        page.status, page.body
    );
    page.entities()
        .into_iter()
        .map(|entity| {
            (
                entity["id"].as_str().unwrap_or_default().to_string(),
                entity,
            )
        })
        .collect()
}

/// One summary reports a date-time string under `member`, which is how this service renders the
/// instants a stamped record holds.
fn assert_stamp(case: &str, summary: &Value, member: &str) {
    let value = &summary[member];
    let text = value.as_str().unwrap_or_else(|| {
        panic!(
            "case {case:?}: the summary must carry {member} as a date-time string, got {value} \
             in {summary}"
        )
    });
    DateTime::from_str(text, Format::DateTime).unwrap_or_else(|error| {
        panic!("case {case:?}: the summary's {member} must parse as a date-time ({error}): {text:?}")
    });
}

/// RULE: `ListComponents` reports one summary for every component this endpoint stored in the
/// addressed app environment — a create admitted past a published `@length` bound included — and
/// each summary carries the members its projection declares, read off that record.
///
/// The rows differ in the member the out-of-bound value travelled in and how far outside the
/// published bound it ran.
#[tokio::test]
async fn every_admitted_component_is_reported_by_the_listing() {
    let router = emulator();

    // (case, the create payload, the name it must be listed under, the componentType with it)
    let rows: Vec<(String, Value, String, String)> = vec![
        (
            "a component type well inside the declared bound".to_string(),
            component_typed("TypeInside", "View"),
            "TypeInside".to_string(),
            "View".to_string(),
        ),
        (
            "a component type exactly at the declared maximum".to_string(),
            component_typed("TypeAtMax", &"T".repeat(NAME_MAX_LENGTH)),
            "TypeAtMax".to_string(),
            "T".repeat(NAME_MAX_LENGTH),
        ),
        (
            "a component type one past the declared maximum".to_string(),
            component_typed("TypeOverMax", &"T".repeat(NAME_MAX_LENGTH + 1)),
            "TypeOverMax".to_string(),
            "T".repeat(NAME_MAX_LENGTH + 1),
        ),
        (
            "a component type far past the declared maximum".to_string(),
            component_typed("TypeFarOverMax", &"T".repeat(NAME_MAX_LENGTH * 4)),
            "TypeFarOverMax".to_string(),
            "T".repeat(NAME_MAX_LENGTH * 4),
        ),
        (
            "a component type under the declared minimum".to_string(),
            component_typed("TypeEmpty", ""),
            "TypeEmpty".to_string(),
            String::new(),
        ),
        (
            "a component name one past the declared maximum".to_string(),
            component_typed(&name_of_length(NAME_MAX_LENGTH + 1), "View"),
            name_of_length(NAME_MAX_LENGTH + 1),
            "View".to_string(),
        ),
    ];

    // Every admitted create, in the order it was stored: the record the listing must report.
    let mut stored: Vec<(String, String, String, String)> = Vec::new();
    for (case, payload, name, component_type) in &rows {
        let created = call(
            &router,
            "POST",
            &collection_uri("components"),
            Some(payload.clone()),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the create must be served, got {} with {:?}",
            created.status, created.body
        );
        let id = created.id();
        assert!(
            !id.is_empty(),
            "case {case:?}: the create must mint an id, got {:?}",
            created.body
        );
        stored.push((case.clone(), id, name.clone(), component_type.clone()));
    }

    let listed = listed_by_id(&router, "components").await;
    assert_eq!(
        listed.len(),
        stored.len(),
        "the listing must report one summary per stored component ({}), got {:?}",
        stored.len(),
        listed.keys().collect::<Vec<_>>()
    );

    for (case, id, name, component_type) in &stored {
        let summary = listed.get(id).unwrap_or_else(|| {
            panic!(
                "case {case:?}: the listing must report the stored component {id}, got {:?}",
                listed.keys().collect::<Vec<_>>()
            )
        });
        for (member, expected) in [
            ("id", id.as_str()),
            ("name", name.as_str()),
            ("componentType", component_type.as_str()),
            ("appId", APP_ID),
            ("environmentName", ENVIRONMENT),
        ] {
            assert_eq!(
                summary[member].as_str(),
                Some(expected),
                "case {case:?}: the summary must report {member} as {expected:?}, got {:?}",
                summary[member]
            );
        }
        assert_stamp(case, summary, "createdAt");
        assert_stamp(case, summary, "modifiedAt");
    }

    // The same records come back on a walk of bounded pages: the page size decides how many
    // summaries a page holds, never which records the enumeration covers.
    let walked = walk(&router, "components", stored.len()).await;
    let walked_ids: Vec<&str> = walked
        .iter()
        .map(|summary| summary["id"].as_str().unwrap_or_default())
        .collect();
    let expected_ids: Vec<&str> = stored.iter().map(|(_, id, _, _)| id.as_str()).collect();
    assert_eq!(
        walked_ids, expected_ids,
        "a walk of maxResults={WALK_PAGE} pages must enumerate every stored component exactly \
         once, in the order they were stored, got {walked_ids:?}"
    );
}

/// RULE: the same holds for every collection this service lists — a create the endpoint admitted
/// past the published `@length` maximum of its entity name is a record of its collection, so
/// that collection's listing reports it.
///
/// The rows differ in the entity kind whose collection is listed and in how far past the
/// published maximum the admitted name ran.
#[tokio::test]
async fn every_admitted_record_is_reported_by_its_collection_listing() {
    for collection in ["components", "forms", "themes"] {
        let router = emulator();

        // (case, the name the create carries)
        let names: Vec<(String, String)> = vec![
            (
                "a name inside the declared maximum".to_string(),
                name_of_length(8),
            ),
            (
                "a name exactly at the declared maximum".to_string(),
                name_of_length(NAME_MAX_LENGTH),
            ),
            (
                "a name one past the declared maximum".to_string(),
                name_of_length(NAME_MAX_LENGTH + 1),
            ),
            (
                "a name far past the declared maximum".to_string(),
                name_of_length(NAME_MAX_LENGTH * 4),
            ),
        ];

        let mut stored: Vec<(String, String, String)> = Vec::new();
        for (case, name) in &names {
            let created = call(
                &router,
                "POST",
                &collection_uri(collection),
                Some(create_data(collection, name)),
            )
            .await;
            assert_eq!(
                created.status, 200,
                "case {collection} / {case:?}: the create must be served, got {} with {:?}",
                created.status, created.body
            );
            let id = created.id();
            assert!(
                !id.is_empty(),
                "case {collection} / {case:?}: the create must mint an id, got {:?}",
                created.body
            );
            stored.push((case.clone(), id, name.clone()));
        }

        let listed = listed_by_id(&router, collection).await;
        assert_eq!(
            listed.len(),
            stored.len(),
            "case {collection}: the listing must report one summary per stored record ({}), got \
             {:?}",
            stored.len(),
            listed.keys().collect::<Vec<_>>()
        );
        for (case, id, name) in &stored {
            let summary = listed.get(id).unwrap_or_else(|| {
                panic!(
                    "case {collection} / {case:?}: the listing must report the stored record \
                     {id}, got {:?}",
                    listed.keys().collect::<Vec<_>>()
                )
            });
            assert_eq!(
                summary["name"].as_str(),
                Some(name.as_str()),
                "case {collection} / {case:?}: the summary must report the name the create \
                 submitted, got {:?}",
                summary["name"]
            );
            assert_eq!(
                summary["appId"].as_str(),
                Some(APP_ID),
                "case {collection} / {case:?}: the summary must report its app, got {:?}",
                summary["appId"]
            );
            assert_eq!(
                summary["environmentName"].as_str(),
                Some(ENVIRONMENT),
                "case {collection} / {case:?}: the summary must report its environment, got {:?}",
                summary["environmentName"]
            );
        }
    }
}
