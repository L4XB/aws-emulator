// SPDX-License-Identifier: CC0-1.0

//! The primary keys a dataset load needs of its target dataset, driven over the wire
//! (restJson1, signing name `scn`) through the same `MultiServiceRouter` the emulator's
//! front door uses — so every assertion here is about what a real client observes.
//!
//! THE RULE UNDER TEST: a `datasetTarget` asking a load that acts on records BY primary key
//! is a load only a dataset whose schema declares primary keys can perform, so the send is
//! judged against the SCHEMA of the dataset the identifier resolved to: such a send against
//! a dataset declaring none is refused `ValidationException` (400) and records nothing,
//! while the load that appends records as-is is accepted whatever the schema declares. An
//! accepted send is read back reporting the operation it asked and its load status.
//!
//! The table spans every value of the modelled `DataIntegrationEventDatasetOperationType`
//! (source: `DATA_INTEGRATION_EVENT_DATASET_OPERATION_TYPE_VALUES`, the model's own enum, so
//! no value rides on another's row) crossed with what the target dataset's schema declares:
//! no `primaryKeys` member at all, one primary key field, and several — the sizes the
//! member's `@length(min: 1, max: 20)` admits beside its absence.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_supplychain_galaxypublicapigateway::ops::types::DATA_INTEGRATION_EVENT_DATASET_OPERATION_TYPE_VALUES;
use service_com_amazonaws_supplychain_galaxypublicapigateway::state::{
    service_state, DATASET_LOAD_STATUS_SUCCEEDED,
};use service_com_amazonaws_supplychain_galaxypublicapigateway::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region these cases sign for.
const REGION: &str = "us-east-1";

/// The `eventType` whose payload goes to a dataset the request names (source: the
/// `eventType` member's documentation, "scn.data.dataset - Send data directly to any
/// specified dataset").
const DATASET_EVENT_TYPE: &str = "scn.data.dataset";

/// The sentence a send asking a primary-key load of a dataset that declares none is refused
/// with, written out HERE rather than read from the crate: the wording is the requirement,
/// so a drift in the function the handler answers from fails this suite instead of
/// travelling with it. Its variable parts are the operation the request asked and the
/// identifier it named.
fn needs_primary_keys_sentence(operation_type: &str, dataset_identifier: &str) -> String {
    format!(
        "operationType {operation_type} is not allowed for target dataset resource arn: \
         {dataset_identifier} without primary keys configured"
    )
}

/// The emulator under test: one engine, one service, driven through the router.
struct Emulator {
    router: MultiServiceRouter,
    /// The SAME engine the service was built from, so a case can read the store back and
    /// assert what a refused send left behind as well as what it reported.
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Keep the test independent of how this process was launched: no authenticator, so a
        // request routes on its credential scope alone.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// How many event records the store holds for `instance_id`.
    fn stored_events(&self, instance_id: &str) -> usize {
        service_state(&*self.engine)
            .expect("the supplychain store is reachable on this engine")
            .lock()
            .data_integration_event_count(instance_id)
    }

    /// Send one request and return its HTTP status and JSON body.
    async fn send(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let body_bytes = match &body {
            Some(value) => Bytes::from(serde_json::to_vec(value).expect("serialize request body")),
            None => Bytes::new(),
        };
        // A SigV4 `Authorization` header whose credential scope names this service (`scn`),
        // which is how the router picks the service that claims the request.
        let credential = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/scn/aws4_request, \
             SignedHeaders=host, Signature=00"
        );
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://scn.{REGION}.amazonaws.com{path}"))
            .header("host", format!("scn.{REGION}.amazonaws.com"))
            .header("authorization", credential)
            .header("content-type", "application/json")
            .body(body_bytes)
            .expect("build the request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                panic!(
                    "{method} {path}: body is not JSON ({error}): {}",
                    String::from_utf8_lossy(&bytes)
                )
            })
        };
        (status, parsed)
    }

    /// A live instance of this account, created through `CreateInstance`.
    async fn given_instance(&self) -> String {
        let (status, body) = self.send("POST", "/api/instance", Some(json!({}))).await;
        assert_eq!(
            status, 200,
            "CreateInstance expected 200, got {status} with {body}"
        );
        body.get("instance")
            .and_then(|instance| instance.get("instanceId"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("CreateInstance carried no instanceId: {body}"))
            .to_string()
    }

    /// `CreateDataLakeDataset` with the schema `schema`, returning the ARN the create
    /// reported — the identifier a `datasetTarget` names that dataset by.
    async fn given_dataset(
        &self,
        case: &str,
        instance_id: &str,
        name: &str,
        schema: Value,
    ) -> String {
        let (status, body) = self
            .send(
                "PUT",
                &format!("/api/datalake/instance/{instance_id}/namespaces/default/datasets/{name}"),
                Some(json!({ "schema": schema })),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateDataLakeDataset expected 200, got {status} with {body}"
        );
        body.get("dataset")
            .and_then(|dataset| dataset.get("arn"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: the create carried no dataset arn: {body}"))
            .to_string()
    }

    /// `SendDataIntegrationEvent` with the request body `request`.
    async fn send_event(&self, instance_id: &str, request: Value) -> (u16, Value) {
        self.send("POST", &events_path(instance_id), Some(request))
            .await
    }

    /// `GetDataIntegrationEvent` for one `eventId`.
    async fn get_event(&self, instance_id: &str, event_id: &str) -> (u16, Value) {
        self.send(
            "GET",
            &format!("{}/{event_id}", events_path(instance_id)),
            None,
        )
        .await
    }

    /// `ListDataIntegrationEvents` for one instance.
    async fn list_events(&self, instance_id: &str) -> (u16, Value) {
        self.send("GET", &events_path(instance_id), None).await
    }
}

/// The URI `SendDataIntegrationEvent` and `ListDataIntegrationEvents` bind.
fn events_path(instance_id: &str) -> String {
    format!("/api-data/data-integration/instance/{instance_id}/data-integration-events")
}

/// The `message` member of a refusal, as a client reads it.
fn message_of(case: &str, body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: the refusal carries no `message`: {body}"))
        .to_string()
}

/// The wire error code of a refusal (`__type` on restJson1).
fn error_code(case: &str, body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: the refusal carries no `__type`: {body}"))
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// One record, in the `JsonObject` form the `data` member documents for a single record.
fn one_record() -> Value {
    json!({ "id": "sim-1", "sku": "sku-1" })
}

/// A schema over two fields, carrying `primary_keys` as its `primaryKeys` member — and
/// carrying no such member at all when it is empty, the form a dataset that declares no
/// primary key is created with.
fn schema_with_primary_keys(primary_keys: &[&str]) -> Value {
    let mut schema = json!({
        "name": "SimSchema",
        "fields": [
            { "name": "id", "type": "STRING", "isRequired": true },
            { "name": "sku", "type": "STRING", "isRequired": false },
        ],
    });
    if !primary_keys.is_empty() {
        schema["primaryKeys"] = Value::Array(
            primary_keys
                .iter()
                .map(|field| json!({ "name": field }))
                .collect(),
        );
    }
    schema
}

/// The load the modelled operation type performs without primary keys: source — the
/// `operationType` member's documentation, "APPEND - Add new records to the dataset. Noted
/// that this operation type will just try to append records as-is without any primary key or
/// partition constraints".
const APPEND: &str = "APPEND";

/// RULE: a dataset load that acts on records by primary key (every value of the modelled
/// operation type beside the one documented to append records as-is) is accepted only when
/// the target dataset's schema declares primary keys; against a dataset declaring none it is
/// refused `ValidationException` (400) with the service's sentence and records no event,
/// while an accepted send is read back reporting the operation it asked.
#[tokio::test]
async fn a_primary_key_load_needs_primary_keys_on_the_target_dataset() {
    let emulator = Emulator::new();
    let instance = emulator.given_instance().await;

    // The target datasets, differing only in what their schema declares: no `primaryKeys`
    // member, one primary key field, and several.
    let mut targets: Vec<(&str, &[&str], String)> = Vec::new();
    for (schema_case, primary_keys) in [
        ("no primaryKeys at all", &[][..]),
        ("one primary key", &["id"][..]),
        ("several primary keys", &["id", "sku"][..]),
    ] {
        let name = match primary_keys.len() {
            0 => "no_keys",
            1 => "one_key",
            _ => "two_keys",
        };
        let arn = emulator
            .given_dataset(
                schema_case,
                &instance,
                name,
                schema_with_primary_keys(primary_keys),
            )
            .await;
        targets.push((schema_case, primary_keys, arn));
    }

    let mut recorded = 0_usize;
    let mut group = 0_usize;
    for (schema_case, primary_keys, arn) in &targets {
        for operation_type in DATA_INTEGRATION_EVENT_DATASET_OPERATION_TYPE_VALUES
            .iter()
            .copied()
        {
            group += 1;
            let case = format!("{operation_type} into a dataset with {schema_case}");
            let event_group_id = format!("group-{group}");
            let (status, body) = emulator
                .send_event(
                    &instance,
                    json!({
                        "eventType": DATASET_EVENT_TYPE,
                        "eventGroupId": event_group_id.clone(),
                        "data": one_record().to_string(),
                        "datasetTarget": {
                            "datasetIdentifier": arn,
                            "operationType": operation_type,
                        },
                    }),
                )
                .await;

            // The load that appends records as-is needs no primary key; every other load
            // does, so it is refused for the dataset that declares none.
            let needs_keys = operation_type != APPEND;
            if needs_keys && primary_keys.is_empty() {
                assert_eq!(
                    status, 400,
                    "case {case:?}: a load needing primary keys expected 400, got {status} with \
                     {body}"
                );
                assert_eq!(
                    error_code(&case, &body),
                    "ValidationException",
                    "case {case:?}: expected a ValidationException envelope, got {body}"
                );
                let expected = needs_primary_keys_sentence(operation_type, arn);
                let message = message_of(&case, &body);
                assert_eq!(
                    message, expected,
                    "case {case:?}: expected {expected:?}, got {message:?}"
                );

                // The refusal recorded nothing: no event of this instance names the group,
                // and the store holds only what the accepted sends put there. The listing's
                // own `eventGroupId` members are compared whole, so one group id being a
                // prefix of another cannot hide a recorded event.
                let (status, listing) = emulator.list_events(&instance).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: ListDataIntegrationEvents expected 200, got {status} with \
                     {listing}"
                );
                let listed_groups: Vec<&str> = listing
                    .get("events")
                    .and_then(Value::as_array)
                    .map(|events| {
                        events
                            .iter()
                            .filter_map(|event| {
                                event.get("eventGroupId").and_then(Value::as_str)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                assert!(
                    !listed_groups.contains(&event_group_id.as_str()),
                    "case {case:?}: the refused send must record no event, got the groups \
                     {listed_groups:?}"
                );
            } else {
                assert_eq!(
                    status, 200,
                    "case {case:?}: SendDataIntegrationEvent expected 200, got {status} with \
                     {body}"
                );
                let event_id = body
                    .get("eventId")
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: the send carried no `eventId`: {body}")
                    })
                    .to_string();
                recorded += 1;

                let (status, body) = emulator.get_event(&instance, &event_id).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: GetDataIntegrationEvent expected 200, got {status} with {body}"
                );
                let details = body
                    .get("event")
                    .and_then(|event| event.get("datasetTargetDetails"))
                    .cloned()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: the event reports no dataset load: {body}")
                    });
                assert_eq!(
                    (
                        details.get("datasetIdentifier").and_then(Value::as_str),
                        details.get("operationType").and_then(Value::as_str),
                        details
                            .get("datasetLoadExecution")
                            .and_then(|execution| execution.get("status"))
                            .and_then(Value::as_str),
                    ),
                    (
                        Some(arn.as_str()),
                        Some(operation_type),
                        Some(DATASET_LOAD_STATUS_SUCCEEDED),
                    ),
                    "case {case:?}: the accepted load must report the target and operation the \
                     send named, got {details}"
                );
            }

            assert_eq!(
                emulator.stored_events(&instance),
                recorded,
                "case {case:?}: only a send describing a load the schema admits records an event"
            );
        }
    }

    // Seven of the nine rows describe a load their target admits: the appending load for all
    // three schemas, and the two primary-key loads for each of the two schemas that declare
    // primary keys.
    assert_eq!(
        recorded, 7,
        "every row whose load the target dataset admits recorded exactly one event"
    );
}

/// RULE: the judgement is about the SCHEMA of the dataset the identifier resolved to, not
/// about the request — so the same send is refused before the dataset declares primary keys
/// and accepted once a dataset that declares them is the one it names, and an identifier
/// resolving to no dataset at all is still the target not-found rather than this refusal.
#[tokio::test]
async fn the_refusal_follows_the_resolved_dataset_not_the_request() {
    let emulator = Emulator::new();
    let instance = emulator.given_instance().await;

    // Rows differing along the load asked: both loads that act on records by primary key.
    for operation_type in DATA_INTEGRATION_EVENT_DATASET_OPERATION_TYPE_VALUES
        .iter()
        .copied()
        .filter(|operation_type| *operation_type != APPEND)
    {
        let case = format!("{operation_type} across two datasets");
        // `DataLakeDatasetName` admits `^[a-z0-9_]+$`, so the row's own name is spelled in
        // that alphabet.
        let suffix = operation_type.to_lowercase();
        let without = emulator
            .given_dataset(
                &case,
                &instance,
                &format!("plain_{suffix}"),
                schema_with_primary_keys(&[]),
            )
            .await;
        let with = emulator
            .given_dataset(
                &case,
                &instance,
                &format!("keyed_{suffix}"),
                schema_with_primary_keys(&["id"]),
            )
            .await;
        // An identifier of this instance's lake that no dataset was created under: its send
        // is the target's own not-found, the identifier resolving to no schema to judge.
        let absent = format!("{without}_never_created");

        for (row, arn, expected_status) in [
            ("a dataset declaring no primary key", &without, 400),
            ("a dataset declaring one", &with, 200),
            ("an identifier naming no dataset", &absent, 404),
        ] {
            let row_case = format!("{case} / {row}");
            let (status, body) = emulator
                .send_event(
                    &instance,
                    json!({
                        "eventType": DATASET_EVENT_TYPE,
                        "eventGroupId": format!("group-{operation_type}-{row}"),
                        "data": one_record().to_string(),
                        "datasetTarget": {
                            "datasetIdentifier": arn,
                            "operationType": operation_type,
                        },
                    }),
                )
                .await;
            assert_eq!(
                status, expected_status,
                "case {row_case:?}: expected {expected_status}, got {status} with {body}"
            );
            if expected_status == 400 {
                let expected = needs_primary_keys_sentence(operation_type, arn);
                let message = message_of(&row_case, &body);
                assert_eq!(
                    message, expected,
                    "case {row_case:?}: expected {expected:?}, got {message:?}"
                );
            }
            if expected_status == 404 {
                let message = message_of(&row_case, &body);
                assert_eq!(
                    message,
                    format!("Target dataset resource arn: {arn} is not valid"),
                    "case {row_case:?}: an unresolved identifier is the target not-found, got \
                     {message:?}"
                );
            }
        }
    }
}
