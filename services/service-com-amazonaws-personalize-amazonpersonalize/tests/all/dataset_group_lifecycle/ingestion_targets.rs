// SPDX-License-Identifier: CC0-1.0

//! The Personalize ingestion hand-off: the CONTROL plane (`personalize`) mints the
//! targets, the DATA plane (`personalize-events`) ingests into them.
//!
//! RULE: a target the control plane mints over the wire is a target the data plane
//! resolves, because the create RECORDS it in the registry the ingesting service reads —
//! the dataset ARN `CreateDataset` answers with, the tracking id it provides with an
//! Action interactions dataset ("The ID of the event tracker for an Action interactions
//! dataset. You specify the tracker's ID in the `PutActionInteractions` API operation"),
//! and the tracking id `CreateEventTracker` answers with ("The ID of the event tracker.
//! Include this ID in requests to the PutEvents API"). A delete un-records it, and a
//! target no create ever minted is refused as the input fault it is:
//! `InvalidInputException` (400), never a not-found.
//!
//! So NO kind of target needs in-process seeding of the ingestion registry: each one is
//! obtainable over the wire from the control-plane create that mints it, and withdrawn by
//! the delete that destroys it — `CreateDataset`/`DeleteDataset` for a dataset ARN,
//! `CreateEventTracker`/`DeleteEventTracker` for a tracker's tracking id.
//!
//! The ingestion API carries no dataset definition — a `PutItems` names an ARN and
//! nothing else — so the two services can only agree because the control plane recorded
//! what it minted. This suite drives both halves through ONE router over ONE engine, the
//! way the emulator mounts them, which is the only place that agreement is observable:
//! with the control plane absent, nothing creates a dataset at all.
//!
//! The rows span the class the rule covers: every metadata dataset type and its put, the
//! Action interactions dataset addressed by its tracking id, a dataset of the wrong type
//! for the put, an ARN never created, and a dataset that was deleted.
//!
//! It lives in THIS crate rather than in `core/router/tests/all/`: the two services it
//! mounts are this control plane and the ingestion plane it already depends on, and this
//! crate's test target links those two rather than every service crate of the workspace,
//! whose compiled code has to stay inside the link budget the x86-64 release links under.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_personalizeevents_amazonpersonalizeevents::state::{
    service_state as ingestion_state, MetadataKind, ACTION_INTERACTIONS_NOT_SUPPORTED_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header scoped to the signing name the whole Personalize family
/// shares. The signature is never checked: the router here runs with request
/// authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIAIOSFODNN7EXAMPLE/20260101/us-east-1/personalize/aws4_request, \
     SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000";

/// What a metadata put answers for a `datasetArn` that resolves to NO dataset. Written
/// out here rather than taken from the ingesting crate's constant, so this suite grades
/// the wording itself: it is the whole message, fixed text naming the offending input
/// member.
const UNSERVABLE_DATASET_ARN_MESSAGE: &str = "Invalid datasetArn";

/// What a metadata put answers for a `datasetArn` that RESOLVES but names a dataset whose
/// type is not the one the operation ingests.
///
/// That is a different fault from the one above, and it shares its status (400) and error
/// class, so the message is the only thing that tells them apart. It is worded by the
/// operation carrying the records: the actions put identifies the dataset the caller named
/// and the dataset type it requires, while the items and users puts state the field-level
/// refusal of the input member here too. Written out here, independently of the ingesting
/// crate, so this suite grades the wording itself.
fn type_mismatch_message(route: &str, dataset_arn: &str) -> String {
    match route {
        "/actions" => format!("{dataset_arn} is not a valid ACTIONS dataset."),
        _ => UNSERVABLE_DATASET_ARN_MESSAGE.to_string(),
    }
}

/// How long a case waits for a create to complete before calling it stuck. Far above the
/// control plane's own create span, so a slow machine does not fail the suite.
const ACTIVE_DEADLINE: Duration = Duration::from_secs(10);

/// One answer: the status and the parsed JSON body (`Null` for the empty 200 every
/// ingestion operation answers with).
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error code: both protocols carry it as the body's `__type`.
    fn error_code(&self) -> String {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_owned()
    }

    /// The `message` an error body carries, or `""`.
    fn message(&self) -> &str {
        self.body
            .get("message")
            .or_else(|| self.body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
    }
}

/// The control plane and the ingestion data plane, mounted on one engine as
/// `core/router/src/lib.rs` mounts them.
fn build_router(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_personalize_amazonpersonalize::EmulatedService::new(Arc::clone(
            engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_personalizeevents_amazonpersonalizeevents::EmulatedService::new(
            Arc::clone(engine),
        ),
    );
    router
}

/// One request through the whole router.
async fn dispatch(
    router: &MultiServiceRouter,
    path: &str,
    target: Option<&str>,
    body: &Value,
) -> Answer {
    let mut builder = http::Request::builder()
        .method("POST")
        .uri(format!("https://emulator.local{path}"))
        .header("host", "emulator.local")
        .header("authorization", AUTHORIZATION);
    builder = match target {
        Some(target) => builder
            .header("x-amz-target", format!("AmazonPersonalize.{target}"))
            .header("content-type", "application/x-amz-json-1.1"),
        None => builder.header("content-type", "application/json"),
    };
    let request = builder
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    Answer {
        status: response.status().as_u16(),
        body: serde_json::from_slice::<Value>(response.body()).unwrap_or(Value::Null),
    }
}

/// An awsJson1_1 control-plane call.
async fn control(router: &MultiServiceRouter, operation: &str, body: Value) -> Answer {
    dispatch(router, "/", Some(operation), &body).await
}

/// A restJson1 ingestion call.
async fn ingest(router: &MultiServiceRouter, path: &str, body: Value) -> Answer {
    dispatch(router, path, None, &body).await
}

/// The columns a schema written for `dataset_type` declares, each with the Avro type it
/// holds: the identifier(s) a dataset of that type is keyed by, and for an interactions
/// type the time and the event of the interaction. Source: the per-dataset-type
/// required-field sets the control plane checks a document against
/// (`REQUIRED_SCHEMA_FIELDS` in its `src/state.rs`), which it reads off the Avro record's
/// own `name`.
fn schema_columns(dataset_type: &str) -> Vec<(&'static str, &'static str)> {
    match dataset_type {
        "Items" => vec![("ITEM_ID", "string")],
        "Users" => vec![("USER_ID", "string")],
        "Actions" => vec![("ACTION_ID", "string")],
        "Action_Interactions" => vec![
            ("USER_ID", "string"),
            ("ACTION_ID", "string"),
            ("TIMESTAMP", "long"),
            ("EVENT_TYPE", "string"),
        ],
        _ => vec![
            ("USER_ID", "string"),
            ("ITEM_ID", "string"),
            ("TIMESTAMP", "long"),
        ],
    }
}

/// A minimal Avro record schema for `dataset_type`, in the format `CreateSchema` takes:
/// the columns a schema written for that type declares ([`schema_columns`]) and nothing
/// else.
fn avro_schema(dataset_type: &str) -> String {
    let fields: Vec<Value> = schema_columns(dataset_type)
        .into_iter()
        .map(|(name, declared)| json!({ "name": name, "type": declared }))
        .collect();
    json!({
        "type": "record",
        "name": dataset_type,
        "namespace": "com.amazonaws.personalize.schema",
        "fields": fields,
        "version": "1.0",
    })
    .to_string()
}

/// Create the schema a dataset of `dataset_type` is created with, and return its ARN. A
/// dataset carries the schema written for ITS OWN type: the ingested records are that
/// type's records, and the control plane reads which type a document is written for off the
/// record's `name`.
async fn create_schema(router: &MultiServiceRouter, dataset_type: &str) -> String {
    let created = control(
        router,
        "CreateSchema",
        json!({
            "name": format!("wire-ingestion-{}", dataset_type.to_ascii_lowercase()),
            "schema": avro_schema(dataset_type),
        }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {dataset_type:?}: expected CreateSchema to answer 200, got {} with body {}",
        created.status, created.body
    );
    created.body["schemaArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {dataset_type:?}: expected a schemaArn, got {}",
                created.body
            )
        })
        .to_owned()
}

/// Poll `operation` until the resource it describes reports `ACTIVE`, and return the last
/// description. A create is not instant: "CREATE PENDING > CREATE IN_PROGRESS > ACTIVE".
async fn await_active(
    router: &MultiServiceRouter,
    operation: &str,
    member: &str,
    resource: &str,
    arn: &str,
    case: &str,
) -> Value {
    let deadline = Instant::now() + ACTIVE_DEADLINE;
    loop {
        let described = control(router, operation, json!({ member: arn })).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: expected {operation} to answer 200, got {} with body {}",
            described.status, described.body
        );
        let status = described.body[resource]["status"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        if status == "ACTIVE" {
            return described.body[resource].clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {operation} never reported ACTIVE (last status {status:?})"
        );
        // The wait is the create clock's, so it is awaited rather than slept through: a
        // blocking sleep would hold the runtime worker this test's dispatches run on.
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Start a dataset group create and return its ARN, WITHOUT waiting for the clock that
/// create starts: a table that needs one group per row starts them all before awaiting
/// any, so the rows share one span instead of queueing one span each.
async fn start_dataset_group(router: &MultiServiceRouter, name: &str) -> String {
    let created = control(router, "CreateDatasetGroup", json!({"name": name})).await;
    assert_eq!(
        created.status, 200,
        "case {name:?}: expected CreateDatasetGroup to answer 200, got {} with body {}",
        created.status, created.body
    );
    created.body["datasetGroupArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name:?}: expected a datasetGroupArn, got {}", created.body))
        .to_owned()
}

/// Create a dataset group, wait for it to be `ACTIVE`, and return its ARN.
async fn create_active_group(router: &MultiServiceRouter, name: &str) -> String {
    let arn = start_dataset_group(router, name).await;
    await_active(
        router,
        "DescribeDatasetGroup",
        "datasetGroupArn",
        "datasetGroup",
        &arn,
        name,
    )
    .await;
    arn
}

/// Create a dataset of `dataset_type` and return its ARN, WITHOUT waiting for the clock
/// that create starts — what a caller does when it only needs the dataset to EXIST, as
/// `CreateEventTracker`'s Item interactions precondition does.
async fn start_dataset(
    router: &MultiServiceRouter,
    group_arn: &str,
    schema_arn: &str,
    dataset_type: &str,
) -> String {
    let created = control(
        router,
        "CreateDataset",
        json!({
            "name": format!("ds-{}", dataset_type.to_ascii_lowercase()),
            "schemaArn": schema_arn,
            "datasetGroupArn": group_arn,
            "datasetType": dataset_type,
        }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {dataset_type:?}: expected CreateDataset to answer 200, got {} with body {}",
        created.status, created.body
    );
    created.body["datasetArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {dataset_type:?}: expected a datasetArn, got {}",
                created.body
            )
        })
        .to_owned()
}

/// Create a dataset of `dataset_type`, wait for it to be `ACTIVE`, and return its ARN
/// together with the `trackingId` the describe reports for it (absent for every type but
/// Action interactions).
async fn create_active_dataset(
    router: &MultiServiceRouter,
    group_arn: &str,
    schema_arn: &str,
    dataset_type: &str,
) -> (String, Option<String>) {
    let arn = start_dataset(router, group_arn, schema_arn, dataset_type).await;
    let described = await_active(
        router,
        "DescribeDataset",
        "datasetArn",
        "dataset",
        &arn,
        dataset_type,
    )
    .await;
    let tracking_id = described["trackingId"].as_str().map(ToOwned::to_owned);
    (arn, tracking_id)
}

/// The metadata puts, as (dataset type, route, the member carrying the batch, the member
/// carrying one record's id).
const METADATA_PUTS: [(&str, &str, &str, &str); 3] = [
    ("Items", "/items", "items", "itemId"),
    ("Users", "/users", "users", "userId"),
    ("Actions", "/actions", "actions", "actionId"),
];

/// The metadata collection a route writes into, for reading the store back.
fn kind_of(route: &str) -> MetadataKind {
    match route {
        "/items" => MetadataKind::Items,
        "/users" => MetadataKind::Users,
        _ => MetadataKind::Actions,
    }
}

/// One batch of metadata records for `route`.
fn metadata_body(dataset_arn: &str, batch_member: &str, id_member: &str, ids: &[&str]) -> Value {
    json!({
        "datasetArn": dataset_arn,
        batch_member: ids
            .iter()
            .map(|id| json!({ id_member: id, "properties": r#"{"price":9.99}"# }))
            .collect::<Vec<_>>(),
    })
}

#[tokio::test]
async fn the_data_plane_ingests_into_the_targets_the_control_plane_minted_and_refuses_the_rest() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = build_router(&engine);

    let group = create_active_group(&router, "wire-ingestion-dsg").await;

    // Every metadata dataset type: created over the wire with the schema written for that
    // type, then ingested into over the wire — and the records are in the store the service
    // keeps, which is the whole result of a call whose response body is empty.
    let mut created: Vec<(&str, String)> = Vec::new();
    for (dataset_type, route, batch_member, id_member) in METADATA_PUTS {
        let schema_arn = create_schema(&router, dataset_type).await;
        let (dataset_arn, tracking_id) =
            create_active_dataset(&router, &group, &schema_arn, dataset_type).await;
        assert_eq!(
            tracking_id, None,
            "case {dataset_type:?}: only an Action interactions dataset carries a trackingId, \
             got {tracking_id:?}"
        );

        let put = ingest(
            &router,
            route,
            metadata_body(&dataset_arn, batch_member, id_member, &["record-1", "record-2"]),
        )
        .await;
        assert_eq!(
            (put.status, put.error_code().as_str()),
            (200, ""),
            "case {dataset_type:?}: expected {route} into the dataset the control plane just \
             created to answer HTTP 200, got {} {:?} with body {}",
            put.status,
            put.error_code(),
            put.body
        );

        let stored: Vec<String> = ingestion_state(&*engine)
            .expect("the ingestion store")
            .lock()
            .dataset_mut(&dataset_arn)
            .map(|dataset| dataset.records(kind_of(route)).keys().cloned().collect())
            .unwrap_or_default();
        assert_eq!(
            stored,
            vec!["record-1".to_string(), "record-2".to_string()],
            "case {dataset_type:?}: expected both records ingested into {dataset_arn}, got \
             {stored:?}"
        );
        created.push((dataset_type, dataset_arn));
    }

    // A put into a dataset of ANOTHER type is refused with HTTP 400 in the
    // `InvalidInputException` class, worded by the operation that carries the records: the
    // actions put names the dataset and the type it requires, the other two name the
    // offending input member only.
    for (dataset_type, dataset_arn) in &created {
        for (_, route, batch_member, id_member) in METADATA_PUTS {
            let required = route.trim_start_matches('/').to_ascii_uppercase();
            if required.eq_ignore_ascii_case(dataset_type) {
                continue;
            }
            let case = format!("{route} into the {dataset_type} dataset");
            let put = ingest(
                &router,
                route,
                metadata_body(dataset_arn, batch_member, id_member, &["record-x"]),
            )
            .await;
            assert_eq!(
                (put.status, put.error_code().as_str()),
                (400, "InvalidInputException"),
                "case {case:?}: expected HTTP 400 InvalidInputException, got {} {:?} with body {}",
                put.status,
                put.error_code(),
                put.body
            );
            let expected = type_mismatch_message(route, dataset_arn);
            assert_eq!(
                put.message(),
                expected,
                "case {case:?}: expected the message {expected:?}, got {:?}",
                put.message()
            );
            if route == "/actions" {
                // The dataset the caller named and the type this operation ingests are
                // what this refusal identifies, so both belong in the message.
                assert!(
                    put.message().contains(dataset_arn.as_str())
                        && put.message().contains(&required),
                    "case {case:?}: the refusal must state the submitted ARN and the dataset \
                     type it requires, got {:?}",
                    put.message()
                );
            } else {
                assert!(
                    !put.message().contains(dataset_arn.as_str())
                        && !put.message().contains(&required),
                    "case {case:?}: the refusal must state neither the submitted ARN nor a \
                     dataset type, got {:?}",
                    put.message()
                );
            }
        }
    }

    // An Action interactions dataset is addressed on the data plane by the tracking id the
    // control plane provides with it, and that tracker ingests.
    let action_interactions_schema = create_schema(&router, "Action_Interactions").await;
    let (action_interactions_arn, tracking_id) =
        create_active_dataset(&router, &group, &action_interactions_schema, "Action_Interactions")
            .await;
    let tracking_id = tracking_id.unwrap_or_else(|| {
        panic!("expected DescribeDataset to report a trackingId for {action_interactions_arn}")
    });
    let interactions = ingest(
        &router,
        "/action-interactions",
        json!({
            "trackingId": tracking_id,
            "actionInteractions": [{
                "actionId": "action-1",
                "sessionId": "session-1",
                "timestamp": 1_764_000_000,
                "eventType": "Taken",
            }],
        }),
    )
    .await;
    assert_eq!(
        (interactions.status, interactions.error_code().as_str()),
        (200, ""),
        "case \"the tracking id the dataset was created with\": expected HTTP 200, got {} {:?} \
         with body {}",
        interactions.status,
        interactions.error_code(),
        interactions.body
    );
    let ingested = ingestion_state(&*engine)
        .expect("the ingestion store")
        .lock()
        .event_tracker_mut(&tracking_id)
        .map(|tracker| tracker.action_interactions.len())
        .unwrap_or_default();
    assert_eq!(
        ingested, 1,
        "case \"the tracking id the dataset was created with\": expected the interaction \
         ingested, got {ingested} record(s)"
    );

    // A dataset ARN no create ever minted resolves to nothing: an input fault that names
    // the member and does not echo the ARN.
    let never_created = format!("{}-nope/ITEMS", created[0].1);
    let unknown = ingest(
        &router,
        "/items",
        metadata_body(&never_created, "items", "itemId", &["record-1"]),
    )
    .await;
    assert_eq!(
        (unknown.status, unknown.error_code().as_str(), unknown.message()),
        (400, "InvalidInputException", "Invalid datasetArn"),
        "case \"an ARN never created\": expected HTTP 400 InvalidInputException \"Invalid \
         datasetArn\", got {} {:?} with body {}",
        unknown.status,
        unknown.error_code(),
        unknown.body
    );

    // Deleting a target un-records it: the ARN the control plane no longer holds is
    // refused exactly as one that never existed, and the Action interactions dataset's
    // tracking id stops resolving with it.
    for (dataset_type, dataset_arn) in &created {
        let deleted = control(
            &router,
            "DeleteDataset",
            json!({"datasetArn": dataset_arn}),
        )
        .await;
        assert_eq!(
            deleted.status, 200,
            "case {dataset_type:?}: expected DeleteDataset to answer 200, got {} with body {}",
            deleted.status, deleted.body
        );
        let route = METADATA_PUTS
            .iter()
            .find(|(candidate, _, _, _)| candidate == dataset_type)
            .expect("the row this dataset was created from");
        let put = ingest(
            &router,
            route.1,
            metadata_body(dataset_arn, route.2, route.3, &["record-3"]),
        )
        .await;
        assert_eq!(
            (put.status, put.error_code().as_str(), put.message()),
            (400, "InvalidInputException", "Invalid datasetArn"),
            "case {dataset_type:?}: expected a put into a DELETED dataset to be refused as an \
             unresolvable datasetArn, got {} {:?} with body {}",
            put.status,
            put.error_code(),
            put.body
        );
    }

    let deleted = control(
        &router,
        "DeleteDataset",
        json!({"datasetArn": action_interactions_arn}),
    )
    .await;
    assert_eq!(
        deleted.status, 200,
        "case \"delete the Action interactions dataset\": expected HTTP 200, got {} with body {}",
        deleted.status, deleted.body
    );
    let interactions = ingest(
        &router,
        "/action-interactions",
        json!({
            "trackingId": tracking_id,
            "actionInteractions": [{
                "actionId": "action-2",
                "sessionId": "session-1",
                "timestamp": 1_764_000_001,
                "eventType": "Taken",
            }],
        }),
    )
    .await;
    // A tracking id the data plane can ingest no action-interaction stream through is the
    // same input fault as an unresolvable `datasetArn`, worded the way that put words it.
    assert_eq!(
        (
            interactions.status,
            interactions.error_code().as_str(),
            interactions.message()
        ),
        (
            400,
            "InvalidInputException",
            ACTION_INTERACTIONS_NOT_SUPPORTED_MESSAGE
        ),
        "case \"the tracking id of a deleted dataset\": expected the tracker to stop resolving \
         and the put to be refused as an input fault, got {} {:?} with body {}",
        interactions.status,
        interactions.error_code(),
        interactions.body
    );
}

/// The rows of the TRACKER half: the tracker's name, the dataset group it is created in,
/// and how many events one `PutEvents` call streams through it.
///
/// They differ along what the rule generalises over. The names span the forms the create's
/// member allows (`CreateEventTracker$name`, `Name`, len 1..63, pattern
/// `^[a-zA-Z0-9][a-zA-Z0-9\-_]*$`): a hyphenated name, an underscored one with capitals,
/// and a single character. The batch sizes span the modelled batch
/// (`PutEvents$eventList`, len 1..10): one event, several, and the maximum. One group per
/// row, because "only one event tracker can be associated with a dataset group".
const TRACKER_ROWS: [(&str, &str, usize); 3] = [
    ("tracker-alpha", "wire-tracker-dsg-alpha", 1),
    ("Tracker_Beta", "wire-tracker-dsg-beta", 4),
    ("g", "wire-tracker-dsg-gamma", 10),
];

/// One event tracker created over the wire, and what this suite has streamed through it.
struct WireTracker {
    /// The row it was created from, for the assertion messages.
    case: &'static str,
    /// The ARN `DeleteEventTracker` withdraws it by.
    arn: String,
    /// The id `PutEvents` addresses it by.
    tracking_id: String,
    /// The dataset group the create associated it with.
    group: String,
    /// How many events have been streamed through it so far.
    streamed: usize,
}

/// One `PutEvents` body: `count` item interactions for `tracking_id`, each carrying the two
/// members the model requires of an event (`eventType` and `sentAt`).
fn events_body(tracking_id: &str, count: usize) -> Value {
    json!({
        "trackingId": tracking_id,
        "sessionId": "session-1",
        "userId": "user-1",
        "eventList": (0..count)
            .map(|index| json!({
                "eventType": "click",
                "sentAt": 1_764_000_000.0 + index as f64,
                "itemId": format!("item-{index}"),
            }))
            .collect::<Vec<_>>(),
    })
}

/// What the ingestion store holds for `tracking_id`: how many events arrived through it and
/// the dataset group whoever registered it recorded. `None` when the registry does not
/// resolve the id at all.
fn ingested_through(
    engine: &Arc<engine::InMemoryEngine>,
    tracking_id: &str,
) -> Option<(usize, Option<String>)> {
    ingestion_state(&**engine)
        .expect("the ingestion store")
        .lock()
        .event_tracker_mut(tracking_id)
        .map(|tracker| (tracker.events.len(), tracker.dataset_group_arn.clone()))
}

#[tokio::test]
async fn put_events_ingests_through_a_tracking_id_create_event_tracker_minted_over_the_wire() {
    // What a put answers for a `trackingId` the registry does not resolve. Written out here
    // rather than taken from the ingesting crate, so this suite grades the wording itself:
    // fixed text naming the member, with the account the call is authenticated to as its one
    // variable part — never the submitted id.
    let refusal = format!(
        "Invalid trackingId in account {}",
        engine::emulator_account_id()
    );

    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = build_router(&engine);

    // One dataset group per row. All of them are started before any is awaited, so the rows
    // share one create span instead of queueing one span each.
    let mut groups: Vec<(&str, usize, String)> = Vec::new();
    for (tracker_name, group_name, events) in TRACKER_ROWS {
        groups.push((
            tracker_name,
            events,
            start_dataset_group(&router, group_name).await,
        ));
    }
    for (case, _, group) in &groups {
        await_active(
            &router,
            "DescribeDatasetGroup",
            "datasetGroupArn",
            "datasetGroup",
            group,
            case,
        )
        .await;
    }

    // "Amazon Personalize then appends the event data to the Item interactions dataset of the
    // dataset group you specify in your event tracker", so the tracker's create wants that
    // dataset in the group. ONE schema serves all three groups: a schema belongs to the
    // account and states the Interactions fields, not a group.
    let schema = create_schema(&router, "Interactions").await;
    for (_, _, group) in &groups {
        start_dataset(&router, group, &schema, "Interactions").await;
    }

    // The create answers a tracking id, and that id RESOLVES on the data plane straight
    // away: the whole batch is ingested through it with nothing seeded in process.
    let mut trackers: Vec<WireTracker> = Vec::new();
    for (case, events, group) in groups {
        let created = control(
            &router,
            "CreateEventTracker",
            json!({"name": case, "datasetGroupArn": group}),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected CreateEventTracker to answer 200, got {} with body {}",
            created.status, created.body
        );
        let tracking_id = created.body["trackingId"].as_str().unwrap_or_default().to_owned();
        let arn = created.body["eventTrackerArn"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        assert!(
            !tracking_id.is_empty() && !arn.is_empty(),
            "case {case:?}: expected the create to answer both a trackingId and an \
             eventTrackerArn, got {}",
            created.body
        );
        assert!(
            trackers
                .iter()
                .all(|earlier: &WireTracker| earlier.tracking_id != tracking_id),
            "case {case:?}: expected a tracking id of its own, got {tracking_id:?} again"
        );

        let put = ingest(&router, "/events", events_body(&tracking_id, events)).await;
        assert_eq!(
            (put.status, put.error_code().as_str()),
            (200, ""),
            "case {case:?}: expected {events} event(s) through the tracking id the control \
             plane just minted to answer HTTP 200, got {} {:?} with body {}",
            put.status,
            put.error_code(),
            put.body
        );
        let stored = ingested_through(&engine, &tracking_id);
        assert_eq!(
            stored,
            Some((events, Some(group.clone()))),
            "case {case:?}: expected the registry to hold {events} event(s) against the \
             tracker's own dataset group, got {stored:?}"
        );

        trackers.push(WireTracker {
            case,
            arn,
            tracking_id,
            group,
            streamed: events,
        });
    }

    // The delete withdraws exactly the tracker it names: its tracking id stops resolving and
    // is refused as the input fault it is, while every tracker still created goes on
    // ingesting.
    for index in 0..trackers.len() {
        let (case, arn, tracking_id) = {
            let deleted = &trackers[index];
            (
                deleted.case,
                deleted.arn.clone(),
                deleted.tracking_id.clone(),
            )
        };
        let deleted = control(
            &router,
            "DeleteEventTracker",
            json!({"eventTrackerArn": arn}),
        )
        .await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected DeleteEventTracker to answer 200, got {} with body {}",
            deleted.status, deleted.body
        );

        let put = ingest(&router, "/events", events_body(&tracking_id, 1)).await;
        assert_eq!(
            (put.status, put.error_code().as_str(), put.message()),
            (400, "InvalidInputException", refusal.as_str()),
            "case {case:?}: expected a put through the DELETED tracker to be refused as an \
             unresolvable trackingId, got {} {:?} with body {}",
            put.status,
            put.error_code(),
            put.body
        );
        let gone = ingested_through(&engine, &tracking_id);
        assert!(
            gone.is_none(),
            "case {case:?}: expected the delete to withdraw the tracking id from the registry, \
             got {gone:?}"
        );

        for surviving in trackers.iter_mut().skip(index + 1) {
            let still_there = surviving.case;
            let put = ingest(&router, "/events", events_body(&surviving.tracking_id, 1)).await;
            assert_eq!(
                (put.status, put.error_code().as_str()),
                (200, ""),
                "case {still_there:?}: expected a tracker that was NOT deleted to go on \
                 ingesting, got {} {:?} with body {}",
                put.status,
                put.error_code(),
                put.body
            );
            surviving.streamed += 1;
            let expected = surviving.streamed;
            let stored = ingested_through(&engine, &surviving.tracking_id);
            assert_eq!(
                stored,
                Some((expected, Some(surviving.group.clone()))),
                "case {still_there:?}: expected {expected} event(s) ingested through it, got \
                 {stored:?}"
            );
        }
    }
}
