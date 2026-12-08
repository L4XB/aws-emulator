// SPDX-License-Identifier: CC0-1.0

//! What a stored record HOLDS, against what its readers REPORT — and the rules its own doc
//! may state about that.
//!
//! The RULE under test: a persisted record of this store holds every member of the shape
//! its readers report, plus the store's own bookkeeping — the page cursor a collection's
//! token indexes into, and the instant a pending transition is owed from — which no reader
//! reports. A doc comment over such a record therefore states its rules over the MEMBERS
//! the model declares, never over "every field" the struct declares: a universal over the
//! fields is one a reader applies to the bookkeeping field too, and of that field it is
//! false.
//!
//! Both sides are DERIVED from the crate rather than written out here: the fields a record
//! declares are read off `src/state.rs`, and the members a modelled shape declares are read
//! off the shape declarations under `src/ops/types/`, which carry one Rust field per
//! modelled member. A record, a member or a bookkeeping field added later is therefore
//! covered without a new row, and the first case requires the catalog below to name every
//! record the state file declares.
//!
//! The wire half drives every reader of every record kind the store holds — the create, the
//! read, the update, the list summary and the export entity — over collections whose
//! cursors differ (several records created, one deleted so the cursors carry a gap, another
//! created after it), and requires every reported object to carry only members of the shape
//! it reports. The last case closes the loop on the form: a create supplying every optional
//! member reports exactly the modelled member set, so the bookkeeping the record also holds
//! is reported under no name at all.
//!
//! Each suite in this crate carries its own request harness (see `form_lifecycle.rs`), so
//! this one does too.

use std::collections::BTreeSet;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::EmulatedService;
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

/// The store under test, pinned at COMPILE time rather than read from disk when the test
/// runs, so the suite checks the source it was built from and touches no filesystem.
const STATE_SOURCE: &str = include_str!("../../src/state.rs");

/// The path the assertions name, so a failure says which file to edit.
const STATE_PATH: &str = "src/state.rs";

/// The shape declarations the codec reports a record through: one Rust field per member the
/// model declares, so the member set of a shape is read off its declaration instead of
/// being restated here.
const SHAPE_SOURCES: [(&str, &str); 4] = [
    (
        "src/ops/types/shared_types.rs",
        include_str!("../../src/ops/types/shared_types.rs"),
    ),
    (
        "src/ops/types/list_components_types.rs",
        include_str!("../../src/ops/types/list_components_types.rs"),
    ),
    (
        "src/ops/types/list_forms_types.rs",
        include_str!("../../src/ops/types/list_forms_types.rs"),
    ),
    (
        "src/ops/types/list_themes_types.rs",
        include_str!("../../src/ops/types/list_themes_types.rs"),
    ),
];

/// The quantifiers that make a doc sentence a rule about EVERY field the struct declares,
/// rather than about the members the model declares. Several spellings, so what the case
/// pins is the universal and not one phrasing of it.
const FIELD_UNIVERSALS: [&str; 5] = [
    "every field",
    "each field",
    "all fields",
    "all the fields",
    "every one of the fields",
];

/// One record kind of this store: the record `src/state.rs` declares, the shape a full read
/// reports it through, the summary shape a list reports it through, and the collection
/// element its REST URIs carry (`src/../OPERATIONS.md`).
#[derive(Debug, Clone, Copy)]
struct Record {
    stored: &'static str,
    shape: &'static str,
    summary: &'static str,
    collection: &'static str,
}

/// Every record this store holds per app environment. Completeness is not taken on trust:
/// [`the_catalog_names_every_stored_record_the_state_file_declares`] reads the
/// `pub struct Stored…` declarations out of the state file and requires one row each.
const RECORDS: [Record; 4] = [
    Record {
        stored: "StoredComponent",
        shape: "Component",
        summary: "ComponentSummary",
        collection: "components",
    },
    Record {
        stored: "StoredForm",
        shape: "Form",
        summary: "FormSummary",
        collection: "forms",
    },
    Record {
        stored: "StoredTheme",
        shape: "Theme",
        summary: "ThemeSummary",
        collection: "themes",
    },
    Record {
        stored: "StoredCodegenJob",
        shape: "CodegenJob",
        summary: "CodegenJobSummary",
        collection: "codegen-jobs",
    },
];

/// The field names one `pub struct <name> { … }` declares in `source`, in declaration
/// order, or `None` when the source declares no such struct.
fn struct_fields(source: &str, name: &str) -> Option<Vec<String>> {
    let header = format!("pub struct {name} {{");
    let mut fields: Vec<String> = Vec::new();
    let mut inside = false;
    for line in source.lines() {
        let trimmed = line.trim();
        if !inside {
            inside = trimmed == header;
            continue;
        }
        if trimmed == "}" {
            return Some(fields);
        }
        if let Some(rest) = trimmed.strip_prefix("pub ") {
            if let Some((field, _)) = rest.split_once(':') {
                fields.push(field.trim().trim_start_matches("r#").to_string());
            }
        }
    }
    None
}

/// The doc comment written above one `pub struct <name>`, read through the doc-block
/// scanner the sibling [`super::sibling_census_completeness`] suite owns, so this file
/// holds no second copy of it.
fn struct_doc(source: &str, name: &str) -> Option<String> {
    let header = format!("pub struct {name} {{");
    crate::sibling_census_completeness::documented_items(source)
        .into_iter()
        .find(|item| item.signature == header)
        .map(|item| item.doc)
}

/// The universal a record's doc states over the fields the struct declares, if it states
/// one.
fn universal_over_fields(doc: &str) -> Option<&'static str> {
    let doc = doc.to_lowercase();
    FIELD_UNIVERSALS
        .into_iter()
        .find(|phrase| doc.contains(phrase))
}

/// The members one modelled shape declares, read off its Rust declaration.
fn modelled_members(shape: &str) -> Vec<String> {
    for (path, source) in SHAPE_SOURCES {
        if let Some(fields) = struct_fields(source, shape) {
            assert!(
                !fields.is_empty(),
                "case {shape:?}: {path} declares the shape with no member at all"
            );
            return fields;
        }
    }
    panic!(
        "case {shape:?}: no shape declaration under src/ops/types/ declares this shape, so \
         its member set cannot be derived"
    );
}

/// The wire name of one member, from the Rust field the shape declares it as: restJson1
/// spells these shapes' members in camel case (`schema_version` is `schemaVersion`).
fn wire_name(field: &str) -> String {
    let mut name = String::new();
    for (index, word) in field.split('_').enumerate() {
        if index == 0 {
            name.push_str(word);
            continue;
        }
        let mut characters = word.chars();
        if let Some(first) = characters.next() {
            name.extend(first.to_uppercase());
            name.push_str(characters.as_str());
        }
    }
    name
}

/// The fields one record declares that no member of its shape corresponds to: the store's
/// own bookkeeping.
fn bookkeeping_fields(record: Record) -> Vec<String> {
    let declared = struct_fields(STATE_SOURCE, record.stored).unwrap_or_else(|| {
        panic!(
            "case {:?}: {STATE_PATH} must declare this record, found none",
            record.stored
        )
    });
    let modelled = modelled_members(record.shape);
    declared
        .into_iter()
        .filter(|field| !modelled.contains(field))
        .collect()
}

/// The catalog above names exactly the records the state file declares, so no record of this
/// store goes unchecked and no row names one it does not hold.
#[test]
fn the_catalog_names_every_stored_record_the_state_file_declares() {
    let declared: BTreeSet<String> = STATE_SOURCE
        .lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix("pub struct Stored")?;
            let name = rest.strip_suffix(" {")?;
            Some(format!("Stored{name}"))
        })
        .collect();
    assert!(
        declared.len() >= 2,
        "{STATE_PATH}: expected the store's per-kind records to check, found {declared:?}"
    );

    let catalogued: BTreeSet<String> = RECORDS
        .iter()
        .map(|record| record.stored.to_string())
        .collect();
    assert_eq!(
        catalogued, declared,
        "the catalog must name exactly the records {STATE_PATH} declares, got {catalogued:?} \
         against {declared:?}"
    );
}

/// Every record holds every member of the shape it is reported through — the direction the
/// records' docs do state — and none of them states a rule over every FIELD it declares
/// while holding bookkeeping no member corresponds to.
#[test]
fn no_record_states_a_rule_its_own_bookkeeping_field_breaks() {
    for record in RECORDS {
        let declared = struct_fields(STATE_SOURCE, record.stored).unwrap_or_else(|| {
            panic!(
                "case {:?}: {STATE_PATH} must declare this record, found none",
                record.stored
            )
        });
        for shape in [record.shape, record.summary] {
            for member in modelled_members(shape) {
                assert!(
                    declared.contains(&member),
                    "case {:?}: every member of {shape} must be a field of the record, so \
                     {member:?} must be declared; got {declared:?}",
                    record.stored
                );
            }
        }

        let bookkeeping = bookkeeping_fields(record);
        let doc = struct_doc(STATE_SOURCE, record.stored).unwrap_or_else(|| {
            panic!(
                "case {:?}: the record must carry a doc comment, found none",
                record.stored
            )
        });
        if bookkeeping.is_empty() {
            continue;
        }
        if let Some(universal) = universal_over_fields(&doc) {
            panic!(
                "case {:?}: the record declares {bookkeeping:?}, which no member of {} \
                 corresponds to, so its doc may state no rule over {universal:?} — a reader \
                 applies that to the bookkeeping field too; got {doc:?}",
                record.stored, record.shape
            );
        }
    }
}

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
    /// The resource id the answer carries, or the empty string.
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

fn collection_uri(collection: &str) -> String {
    format!("/app/{APP_ID}/environment/{ENVIRONMENT}/{collection}")
}

/// The `@http` URI the export operations bind
/// (`smithy_query(query="operation", operation="ExportForms")`:
/// `/export/app/{appId}/environment/{environmentName}/forms`).
fn export_uri(collection: &str) -> String {
    format!("/export/app/{APP_ID}/environment/{ENVIRONMENT}/{collection}")
}

/// The create payload one collection's create data requires, named `name` where the kind
/// carries a name. Source: the `@required` members of `CreateComponentData`,
/// `CreateFormData`, `CreateThemeData` and `StartCodegenJobData`
/// (`smithy_query(query="shape", shape="CreateComponentData,CreateFormData,
/// CreateThemeData,StartCodegenJobData")`). A codegen job carries no name, so `name` is
/// ignored for it.
fn create_payload(collection: &str, name: &str) -> Value {
    match collection {
        "components" => json!({
            "name": name,
            "componentType": "View",
            "properties": {},
            "variants": [],
            "overrides": {},
            "bindingProperties": {},
        }),
        "forms" => json!({
            "name": name,
            "formActionType": "create",
            "dataType": {"dataSourceType": "DataStore", "dataTypeName": "Post"},
            "fields": {},
            "style": {},
            "sectionalElements": {},
            "schemaVersion": "1.0",
        }),
        "themes" => json!({
            "name": name,
            "values": [{"key": "tokens.colors.brand", "value": {"value": "#047d95"}}],
        }),
        "codegen-jobs" => json!({"renderConfig": {"react": {}}}),
        other => panic!("case {other:?}: no create payload is known for this collection"),
    }
}

/// An update payload the kind's update data accepts, or `None` where the model binds no
/// update to the kind (`UpdateThemeData$values` is `@required`, so a theme patch carries
/// the list it is to hold).
fn update_payload(collection: &str, name: &str) -> Option<Value> {
    match collection {
        "components" | "forms" => Some(json!({"name": name})),
        "themes" => Some(json!({
            "name": name,
            "values": [{"key": "tokens.colors.brand", "value": {"value": "#be123c"}}],
        })),
        // The model binds neither an update nor a delete to a codegen job.
        "codegen-jobs" => None,
        other => panic!("case {other:?}: no update payload is known for this collection"),
    }
}

/// Whether the model binds an export to the kind: the three the `Export…` operations are
/// modelled for (see this crate's `OPERATIONS.md`).
fn has_export(collection: &str) -> bool {
    matches!(collection, "components" | "forms" | "themes")
}

/// Whether the model binds an update and a delete to the kind — the same three; it binds
/// neither to a codegen job (see this crate's `OPERATIONS.md`).
fn has_update_and_delete(collection: &str) -> bool {
    matches!(collection, "components" | "forms" | "themes")
}

/// The readers of one kind this case drives, as the census below names them.
fn readers_of(collection: &str) -> BTreeSet<&'static str> {
    let mut readers = BTreeSet::from(["the create", "the read", "the list"]);
    if has_update_and_delete(collection) {
        readers.insert("the update");
    }
    if has_export(collection) {
        readers.insert("the export");
    }
    readers
}

/// The `entities` a paginated answer carries — `@required` on every list and export output
/// of this service.
fn entities(answer: &Answer, operation: &str) -> Vec<Value> {
    answer.body["entities"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "{operation} must answer a page carrying the required entities list, got {} \
                 with {:?}",
                answer.status, answer.body
            )
        })
        .clone()
}

/// The member names one reported object carries.
fn reported_members(case: &str, object: &Value) -> BTreeSet<String> {
    object
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: expected a reported object, got {object:?}"))
        .keys()
        .cloned()
        .collect()
}

/// Every reader of every record kind reports only members of the shape it reports, so the
/// bookkeeping each record also holds reaches no client — whatever position in the
/// collection's cursor order the record occupies.
#[tokio::test]
async fn no_reader_reports_a_records_bookkeeping_field() {
    for record in RECORDS {
        let bookkeeping = bookkeeping_fields(record);
        assert!(
            !bookkeeping.is_empty(),
            "case {:?}: this store holds page bookkeeping on every record, so at least one \
             field must be no member of {}; got none",
            record.stored,
            record.shape
        );
        let unreportable: Vec<String> = bookkeeping
            .iter()
            .flat_map(|field| [field.clone(), wire_name(field)])
            .collect();

        let router = emulator();
        // What the reported objects are collected against: the reader that answered it, the
        // case, the shape the object is reported through, and the object itself.
        let mut reported: Vec<(&'static str, String, &'static str, Value)> = Vec::new();

        // Three records, then a delete of the middle one where the model binds a delete, then
        // a fourth: the surviving records sit at the first, the last and a cursor position
        // past a gap, so no row's reader runs on one cursor value only.
        let mut ids: Vec<String> = Vec::new();
        for index in 0..3 {
            let name = format!("Censused{index}");
            let created = call(
                &router,
                "POST",
                &collection_uri(record.collection),
                Some(create_payload(record.collection, &name)),
            )
            .await;
            assert_eq!(
                created.status, 200,
                "case {:?} at cursor {index}: the create must succeed, got {} with {:?}",
                record.stored, created.status, created.body
            );
            reported.push((
                "the create",
                format!("the create of {name}, a {:?}", record.stored),
                record.shape,
                created.body.clone(),
            ));
            ids.push(created.id());
        }

        if has_update_and_delete(record.collection) {
            let removed = ids.remove(1);
            let deleted = call(
                &router,
                "DELETE",
                &format!("{}/{removed}", collection_uri(record.collection)),
                None,
            )
            .await;
            assert_eq!(
                deleted.status, 200,
                "case {:?}: the delete of the middle record must succeed, got {} with {:?}",
                record.stored, deleted.status, deleted.body
            );
            let created = call(
                &router,
                "POST",
                &collection_uri(record.collection),
                Some(create_payload(record.collection, "CensusedPastTheGap")),
            )
            .await;
            assert_eq!(
                created.status, 200,
                "case {:?}: a create past the deleted cursor must succeed, got {} with {:?}",
                record.stored, created.status, created.body
            );
            reported.push((
                "the create",
                format!("the create past the gap, a {:?}", record.stored),
                record.shape,
                created.body.clone(),
            ));
            ids.push(created.id());
        }

        for id in &ids {
            let read = call(
                &router,
                "GET",
                &format!("{}/{id}", collection_uri(record.collection)),
                None,
            )
            .await;
            assert_eq!(
                read.status, 200,
                "case {:?}: the read of {id} must succeed, got {} with {:?}",
                record.stored, read.status, read.body
            );
            reported.push((
                "the read",
                format!("the read of {id}, a {:?}", record.stored),
                record.shape,
                read.body.clone(),
            ));
        }

        if let Some(patch) = update_payload(record.collection, "Renamed") {
            let id = ids.first().expect("the collection holds a record");
            let updated = call(
                &router,
                "PATCH",
                &format!("{}/{id}", collection_uri(record.collection)),
                Some(patch),
            )
            .await;
            assert_eq!(
                updated.status, 200,
                "case {:?}: the update of {id} must succeed, got {} with {:?}",
                record.stored, updated.status, updated.body
            );
            reported.push((
                "the update",
                format!("the update of {id}, a {:?}", record.stored),
                record.shape,
                updated.body.clone(),
            ));
        }

        let listed = call(&router, "GET", &collection_uri(record.collection), None).await;
        assert_eq!(
            listed.status, 200,
            "case {:?}: the list must succeed, got {} with {:?}",
            record.stored, listed.status, listed.body
        );
        let summaries = entities(&listed, &format!("the list of {:?}", record.stored));
        assert_eq!(
            summaries.len(),
            ids.len(),
            "case {:?}: the list must report the surviving records, got {summaries:?}",
            record.stored
        );
        for summary in summaries {
            reported.push((
                "the list",
                format!("a listed {:?}", record.stored),
                record.summary,
                summary,
            ));
        }

        if has_export(record.collection) {
            let exported = call(&router, "GET", &export_uri(record.collection), None).await;
            assert_eq!(
                exported.status, 200,
                "case {:?}: the export must succeed, got {} with {:?}",
                record.stored, exported.status, exported.body
            );
            for entity in entities(&exported, &format!("the export of {:?}", record.stored)) {
                reported.push((
                    "the export",
                    format!("an exported {:?}", record.stored),
                    record.shape,
                    entity,
                ));
            }
        }

        // Every reader the model binds to the kind answered at least one object, so no row
        // of the table below is missing a path.
        let driven: BTreeSet<&str> = reported.iter().map(|(reader, _, _, _)| *reader).collect();
        assert_eq!(
            driven,
            readers_of(record.collection),
            "case {:?}: every reader the model binds to this kind must have been driven, got \
             {driven:?}",
            record.stored
        );

        for (_, case, shape, object) in &reported {
            let members = reported_members(case, object);
            let modelled: BTreeSet<String> = modelled_members(shape)
                .iter()
                .map(|member| wire_name(member))
                .collect();
            let unmodelled: BTreeSet<&String> = members.difference(&modelled).collect();
            assert!(
                unmodelled.is_empty(),
                "case {case:?}: a reader reports only members of {shape} ({modelled:?}), got \
                 {unmodelled:?} besides"
            );
            for name in &unreportable {
                assert!(
                    !members.contains(name),
                    "case {case:?}: the store's bookkeeping {bookkeeping:?} is reported by no \
                     reader, but the answer carries {name:?}: {members:?}"
                );
            }
        }
    }
}

/// A form created with every optional member supplied reports exactly the members `Form`
/// declares — neither fewer, so the record really is the one place a reported member is
/// read from, nor more, so the page cursor it also holds is reported under no name.
#[tokio::test]
async fn a_form_reports_exactly_the_members_the_model_declares() {
    let router = emulator();
    // The optional members of `Form`: `tags`, `cta` and `labelDecorator`. `LabelDecorator`
    // admits "none", "optional" and "required"
    // (`smithy_query(query="shape", shape="LabelDecorator")`); the row drives one the
    // required-field cases elsewhere do not, and `FormButtonsPosition` admits "bottom",
    // "top" and "top_and_bottom".
    let mut payload = create_payload("forms", "FullyMembered");
    payload
        .as_object_mut()
        .expect("the create payload is an object")
        .extend([
            ("tags".to_string(), json!({"env": "test"})),
            (
                "cta".to_string(),
                json!({
                    "position": "top_and_bottom",
                    "submit": {"excluded": false, "children": "Save"},
                }),
            ),
            ("labelDecorator".to_string(), json!("optional")),
        ]);

    let created = call(&router, "POST", &collection_uri("forms"), Some(payload)).await;
    assert_eq!(
        created.status, 200,
        "case \"a form supplying every optional member\": the create must succeed, got {} \
         with {:?}",
        created.status, created.body
    );
    let id = created.id();

    let read = call(
        &router,
        "GET",
        &format!("{}/{id}", collection_uri("forms")),
        None,
    )
    .await;
    assert_eq!(
        read.status, 200,
        "case \"a form supplying every optional member\": the read must succeed, got {} with \
         {:?}",
        read.status, read.body
    );

    let modelled: BTreeSet<String> = modelled_members("Form")
        .iter()
        .map(|member| wire_name(member))
        .collect();
    for (case, body) in [("the create", &created.body), ("the read", &read.body)] {
        let members = reported_members(case, body);
        assert_eq!(
            members, modelled,
            "case {case:?}: a form must report exactly the members Form declares, got \
             {members:?} against {modelled:?}"
        );
    }
}
