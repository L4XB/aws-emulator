// SPDX-License-Identifier: CC0-1.0

//! The instants a FORM carries, end to end over HTTP.
//!
//! The rule under test: every `Form` this service reports — the payload of `CreateForm`,
//! `GetForm` and `UpdateForm`, and every entity of an `ExportForms` page — carries the
//! instant the form was created and the instant it last changed, rendered as date-time
//! instants and read off the one stored record. `createdAt` is the instant the create
//! applied and nothing moves it; `modifiedAt` begins there, because creating the form is
//! the change that first set it, and moves to the instant of each applied update. This is
//! what the service being emulated reports for a form, so the two members are reported
//! although the modelled `Form` declares no timestamp member at all.
//!
//! What the rule generalises over, and so what the rows span: the READER that reports the
//! form, the content of the form (only the required members, every optional member, maps of
//! several entries, maps of none), how many forms the app environment holds, whether the
//! form has been updated since its create, how often it has been updated, and whether the
//! create was a first call or the retry of one carrying the same `clientToken`.
//!
//! Both halves of each case are checked: the instants the STORE holds, at full precision,
//! and the date-time text every reader renders them as — so a reader that reported an
//! instant of its own, or rendered one as a number, fails here.
//!
//! Each suite in this crate carries its own request harness (see `form_lifecycle.rs`), so
//! this one does too.

use std::sync::Arc;
use std::time::SystemTime;

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use bytes::Bytes;
use serde_json::{json, Map, Value};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder as amplifyuibuilder;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service: it is what routes a request here.
const SIGNED_FOR_AMPLIFYUIBUILDER: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/amplifyuibuilder/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The app and backend environment every case addresses. `AppId` is
/// `@length(min: 1, max: 20)` with pattern `^d[a-z0-9]+$`
/// (`smithy_query(query="shape", shape="AppId")`).
const APP_ID: &str = "d1234abcd";
const ENVIRONMENT: &str = "staging";

/// The two members every reader of a form reports beside the modelled ones.
const STAMPS: [&str; 2] = ["createdAt", "modifiedAt"];

/// One emulator: a router carrying only this service, over one shared engine the test keeps
/// a handle on, so a case can read this service's own store.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(amplifyuibuilder::EmulatedService::new(Arc::clone(&engine)));
    Emulator { router, engine }
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The form id the answer carries, or the empty string. `CreateForm`, `GetForm` and
    /// `UpdateForm` bind their form to `@httpPayload`, so the body IS the `Form`.
    fn id(&self) -> String {
        self.body["id"].as_str().unwrap_or_default().to_string()
    }
}

async fn call(emulator: &Emulator, method: &str, uri: &str, body: Option<Value>) -> Answer {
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

fn forms_uri() -> String {
    format!("/app/{APP_ID}/environment/{ENVIRONMENT}/forms")
}

/// The `@http` URI `ExportForms` binds
/// (`smithy_query(query="operation", operation="ExportForms")`:
/// `/export/app/{appId}/environment/{environmentName}/forms`).
fn export_uri() -> String {
    format!("/export/app/{APP_ID}/environment/{ENVIRONMENT}/forms")
}

async fn create(emulator: &Emulator, data: Value) -> Answer {
    call(emulator, "POST", &forms_uri(), Some(data)).await
}

async fn create_with_token(emulator: &Emulator, data: Value, token: &str) -> Answer {
    let uri = format!("{}?clientToken={token}", forms_uri());
    call(emulator, "POST", &uri, Some(data)).await
}

async fn get(emulator: &Emulator, id: &str) -> Answer {
    let uri = format!("{}/{id}", forms_uri());
    call(emulator, "GET", &uri, None).await
}

async fn update(emulator: &Emulator, id: &str, patch: Value) -> Answer {
    let uri = format!("{}/{id}", forms_uri());
    call(emulator, "PATCH", &uri, Some(patch)).await
}

async fn export(emulator: &Emulator) -> Answer {
    call(emulator, "GET", &export_uri(), None).await
}

/// The entity an export page carries for one form id.
fn exported(page: &Answer, case: &str, id: &str) -> Value {
    page.body["entities"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: ExportForms must answer a page carrying entities, got {:?}",
                page.body
            )
        })
        .iter()
        .find(|entity| entity["id"] == json!(id))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the export must carry the form {id}, got {:?}",
                page.body
            )
        })
        .clone()
}

/// The create payloads the rows drive. `CreateFormData` requires `name`, `formActionType`,
/// `dataType`, `fields`, `style`, `sectionalElements` and `schemaVersion`
/// (`smithy_query(query="shape", shape="CreateFormData")`), so every row carries those and
/// the rows differ in what they carry beside them.
fn form_payloads() -> Vec<(&'static str, Value)> {
    let required_only = json!({
        "name": "Required",
        "formActionType": "create",
        "dataType": {"dataSourceType": "DataStore", "dataTypeName": "Order"},
        "fields": {},
        "style": {},
        "sectionalElements": {},
        "schemaVersion": "1.0",
    });

    let mut every_member = required_only.clone();
    every_member
        .as_object_mut()
        .expect("the payload is an object")
        .extend([
            ("name".to_string(), json!("EveryMember")),
            ("tags".to_string(), json!({"env": "test"})),
            (
                "cta".to_string(),
                json!({"position": "bottom", "submit": {"children": "Save"}}),
            ),
            ("labelDecorator".to_string(), json!("optional")),
            (
                "style".to_string(),
                json!({"horizontalGap": {"value": "16px"}}),
            ),
            (
                "sectionalElements".to_string(),
                json!({"heading": {"type": "Heading", "level": 1, "text": "Order"}}),
            ),
            (
                "fields".to_string(),
                json!({"title": {"label": "Title", "position": {"fixed": "first"}}}),
            ),
        ]);

    let mut many_fields = Map::new();
    for index in 0..7 {
        many_fields.insert(
            format!("field{index}"),
            json!({"label": format!("Field {index}")}),
        );
    }
    let mut several_entries = required_only.clone();
    several_entries
        .as_object_mut()
        .expect("the payload is an object")
        .extend([
            ("name".to_string(), json!("SeveralEntries")),
            ("fields".to_string(), Value::Object(many_fields)),
            ("formActionType".to_string(), json!("update")),
        ]);

    vec![
        ("only the required members", required_only),
        ("every optional member supplied", every_member),
        ("a fields map of several entries", several_entries),
    ]
}

/// The patches the update rows apply, in order: each one is a change, so each applied merge
/// dates the record again.
fn patches() -> Vec<(&'static str, Value)> {
    vec![
        ("a rename", json!({"name": "Renamed"})),
        ("a new schemaVersion", json!({"schemaVersion": "2.0"})),
        ("an empty patch", json!({})),
    ]
}

/// The instants this service's own store holds for one form, at full precision.
fn stored_stamps(emulator: &Emulator, case: &str, id: &str) -> (SystemTime, SystemTime) {
    let state = amplifyuibuilder::state::service_state(&*emulator.engine)
        .expect("the in-memory engine carries this service's store");
    let store = state.lock();
    let form = store
        .form(APP_ID, ENVIRONMENT, id)
        .unwrap_or_else(|| panic!("case {case:?}: the store holds form {id}"));
    (form.created_at, form.modified_at)
}

/// A stored instant as the wire carries it: a form's stamps are rendered as date-time
/// instants, the way this service renders every other stamp it reports.
fn as_wire(instant: SystemTime) -> String {
    DateTime::from(instant)
        .fmt(Format::DateTime)
        .expect("a stored instant renders as a date-time")
}

/// One stamp a reported form carries, parsed as the date-time it must be. Panics when the
/// member is absent or is no date-time string, which is itself the defect under test.
fn stamp(case: &str, what: &str, object: &Value, member: &str) -> DateTime {
    let value = &object[member];
    let text = value.as_str().unwrap_or_else(|| {
        panic!(
            "case {case:?}: {what} must carry {member} as a date-time string, got {value} in \
             {object}"
        )
    });
    DateTime::from_str(text, Format::DateTime).unwrap_or_else(|error| {
        panic!("case {case:?}: {what}'s {member} must parse as a date-time ({error}): {text:?}")
    })
}

/// Every reader reports the two instants the store holds for the form, as the date-time text
/// the store's values render as.
fn assert_reports_stored_stamps(
    case: &str,
    what: &str,
    object: &Value,
    created_at: SystemTime,
    modified_at: SystemTime,
) {
    for (member, instant) in [("createdAt", created_at), ("modifiedAt", modified_at)] {
        // Parsing first: a member absent, or reported as restJson1's default epoch number,
        // fails here rather than as a text mismatch.
        stamp(case, what, object, member);
        assert_eq!(
            object[member],
            json!(as_wire(instant)),
            "case {case:?}: {what} must report the {member} the store holds ({:?}), got {:?}",
            as_wire(instant),
            object[member]
        );
    }
}

/// Every reader of a form reports the stamps the one stored record holds: the create sets
/// them to the same instant, each applied update moves `modifiedAt` on and leaves
/// `createdAt` where the create put it, and the read and the export report what the write
/// left.
#[tokio::test]
async fn every_form_reader_reports_the_stamps_the_stored_record_holds() {
    for (row, (case, payload)) in form_payloads().into_iter().enumerate() {
        let emulator = emulator();
        // A form name identifies a form within its app environment, so each row names its
        // own form.
        let mut data = payload.clone();
        data["name"] = json!(format!("StampedForm{row}"));

        let created = create(&emulator, data).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateForm expected HTTP 200, got {} with {:?}",
            created.status, created.body
        );
        let id = created.id();
        let (created_at, modified_at) = stored_stamps(&emulator, case, &id);
        assert_eq!(
            modified_at, created_at,
            "case {case:?}: creating the form is the change that first set its modifiedAt, so \
             the record must hold the two at one instant, got {modified_at:?} against \
             {created_at:?}"
        );
        assert_reports_stored_stamps(case, "CreateForm", &created.body, created_at, modified_at);

        let read = get(&emulator, &id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetForm expected HTTP 200, got {} with {:?}",
            read.status, read.body
        );
        assert_reports_stored_stamps(case, "GetForm", &read.body, created_at, modified_at);

        let page = export(&emulator).await;
        assert_eq!(
            page.status, 200,
            "case {case:?}: ExportForms expected HTTP 200, got {} with {:?}",
            page.status, page.body
        );
        let entity = exported(&page, case, &id);
        assert_reports_stored_stamps(
            case,
            "an ExportForms entity",
            &entity,
            created_at,
            modified_at,
        );

        // Each applied update dates the record again, and leaves the instant it was created
        // at alone — so a client can tell the form changed since the last export.
        let mut previous = modified_at;
        for (patch_case, patch) in patches() {
            let case = format!("{case}, then {patch_case}");
            let updated = update(&emulator, &id, patch).await;
            assert_eq!(
                updated.status, 200,
                "case {case:?}: UpdateForm expected HTTP 200, got {} with {:?}",
                updated.status, updated.body
            );
            let (after_created, after_modified) = stored_stamps(&emulator, &case, &id);
            assert_eq!(
                after_created, created_at,
                "case {case:?}: an update must not move createdAt, got {after_created:?} \
                 against {created_at:?}"
            );
            assert!(
                after_modified > previous,
                "case {case:?}: an applied update dates the record at the instant it was \
                 applied, so after {previous:?}, got {after_modified:?}"
            );
            previous = after_modified;

            assert_reports_stored_stamps(
                &case,
                "UpdateForm",
                &updated.body,
                after_created,
                after_modified,
            );
            let read = get(&emulator, &id).await;
            assert_reports_stored_stamps(
                &case,
                "GetForm after the update",
                &read.body,
                after_created,
                after_modified,
            );
            let page = export(&emulator).await;
            let entity = exported(&page, &case, &id);
            assert_reports_stored_stamps(
                &case,
                "an ExportForms entity after the update",
                &entity,
                after_created,
                after_modified,
            );
        }
    }
}

/// An export page carries the stamps of EVERY form it reports, whatever the page holds: the
/// forms are stamped in the order they were stored, an untouched form reports its create
/// instant twice, and an update moves the stamps of that form alone.
#[tokio::test]
async fn an_export_page_carries_the_stamps_of_every_form_it_reports() {
    // Rows differ in how many forms the app environment holds, so no case runs on a page of
    // one entity only.
    for count in [1usize, 2, 5] {
        let case = format!("{count} forms in the app environment");
        let emulator = emulator();

        let mut ids: Vec<String> = Vec::new();
        for index in 0..count {
            let created = create(
                &emulator,
                json!({
                    "name": format!("Exported{index}"),
                    "formActionType": "create",
                    "dataType": {"dataSourceType": "DataStore", "dataTypeName": "Order"},
                    "fields": {},
                    "style": {},
                    "sectionalElements": {},
                    "schemaVersion": "1.0",
                }),
            )
            .await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: CreateForm {index} expected HTTP 200, got {} with {:?}",
                created.status, created.body
            );
            ids.push(created.id());
        }

        let page = export(&emulator).await;
        assert_eq!(
            page.status, 200,
            "case {case:?}: ExportForms expected HTTP 200, got {} with {:?}",
            page.status, page.body
        );
        let entities = page.body["entities"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no entities in {:?}", page.body))
            .clone();
        assert_eq!(
            entities.len(),
            count,
            "case {case:?}: the export must report every form once, got {:?}",
            entities.len()
        );

        // `ExportForms` serves an app environment's forms in the order they were stored, so
        // the stamps along that order are the stamps in creation order.
        let mut earlier: Option<DateTime> = None;
        for (position, entity) in entities.iter().enumerate() {
            let created_at = stamp(&case, "an exported form", entity, "createdAt");
            let modified_at = stamp(&case, "an exported form", entity, "modifiedAt");
            assert_eq!(
                entity["modifiedAt"], entity["createdAt"],
                "case {case:?}: nothing has updated the form at position {position}, so its \
                 modifiedAt must be its createdAt ({:?}), got {:?}",
                entity["createdAt"], entity["modifiedAt"]
            );
            if let Some(earlier) = earlier {
                assert!(
                    (created_at.secs(), created_at.subsec_nanos())
                        >= (earlier.secs(), earlier.subsec_nanos()),
                    "case {case:?}: the form at position {position} was stored after the one \
                     before it, so its createdAt ({created_at:?}) cannot be earlier than \
                     {earlier:?}"
                );
            }
            earlier = Some(modified_at);
        }

        // One form updated: its entity reports the new instant, every other entity reports
        // exactly what it did before.
        let before = entities.clone();
        let target = ids
            .last()
            .expect("every row creates at least one form")
            .clone();
        let updated = update(&emulator, &target, json!({"schemaVersion": "9.9"})).await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: UpdateForm expected HTTP 200, got {} with {:?}",
            updated.status, updated.body
        );
        let after = export(&emulator).await;
        for entity in before {
            let id = entity["id"].as_str().expect("an entity carries its id");
            let now = exported(&after, &case, id);
            if id == target {
                assert_eq!(
                    now["createdAt"], entity["createdAt"],
                    "case {case:?}: the updated form keeps its createdAt ({:?}), got {:?}",
                    entity["createdAt"], now["createdAt"]
                );
                assert_ne!(
                    now["modifiedAt"], entity["modifiedAt"],
                    "case {case:?}: the updated form must report the instant the update was \
                     applied, got the one it carried before it ({:?})",
                    entity["modifiedAt"]
                );
                continue;
            }
            for member in STAMPS {
                assert_eq!(
                    now[member], entity[member],
                    "case {case:?}: updating one form must leave the {member} of form {id} \
                     alone ({:?}), got {:?}",
                    entity[member], now[member]
                );
            }
        }
    }
}

/// A retried create reports the form the token already created, stamps included: the retry
/// mints nothing and re-stamps nothing.
#[tokio::test]
async fn a_retried_create_reports_the_stamps_of_the_form_its_token_already_created() {
    // Rows differ in how often the create is retried under the one token.
    for retries in [1usize, 3] {
        let case = format!("a create retried {retries} times under one clientToken");
        let emulator = emulator();
        let token = format!("token-{retries}");
        let data = json!({
            "name": "Tokened",
            "formActionType": "create",
            "dataType": {"dataSourceType": "DataStore", "dataTypeName": "Order"},
            "fields": {},
            "style": {},
            "sectionalElements": {},
            "schemaVersion": "1.0",
        });

        let first = create_with_token(&emulator, data.clone(), &token).await;
        assert_eq!(
            first.status, 200,
            "case {case:?}: CreateForm expected HTTP 200, got {} with {:?}",
            first.status, first.body
        );
        let id = first.id();
        let (created_at, modified_at) = stored_stamps(&emulator, &case, &id);

        for retry in 0..retries {
            let again = create_with_token(&emulator, data.clone(), &token).await;
            assert_eq!(
                again.status, 200,
                "case {case:?}: retry {retry} expected HTTP 200, got {} with {:?}",
                again.status, again.body
            );
            assert_eq!(
                again.body, first.body,
                "case {case:?}: retry {retry} must report the form the token already created, \
                 got {:?} against {:?}",
                again.body, first.body
            );
            let (after_created, after_modified) = stored_stamps(&emulator, &case, &id);
            assert_eq!(
                (after_created, after_modified),
                (created_at, modified_at),
                "case {case:?}: retry {retry} must leave the record's stamps alone, got \
                 {after_created:?}/{after_modified:?} against {created_at:?}/{modified_at:?}"
            );
        }
    }
}
