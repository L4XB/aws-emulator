// SPDX-License-Identifier: CC0-1.0

//! `SendDataIntegrationEvent`'s dataset target, driven over the wire (restJson1, signing
//! name `scn`) through the same `MultiServiceRouter` the emulator's front door uses — so
//! every assertion here is about what a real client observes, not about a handler's
//! internals.
//!
//! THE RULE UNDER TEST: a `datasetTarget` is a reference to a dataset the data lake must
//! already hold, so the send resolves it against persisted state BEFORE it records
//! anything — an identifier that resolves to no such dataset is refused
//! `ResourceNotFoundException` (404) with the service's "Target dataset resource arn:
//! <arn> is not valid", carrying the ARN the request sent and nothing else, and no event
//! is recorded for it; once the identifier resolves, the send records exactly one event
//! and every read answers from that record. An event of any OTHER type names no target of
//! its own, because the service keeps one dataset per entity type for it, so its event
//! reports the load into THAT dataset of the addressed instance's data lake — succeeded
//! while the lake holds it, failed while it does not. An `instanceId` naming no instance of
//! this account is refused by the gateway's authorization step before the target is looked up
//! at all, and an `eventId` an instance holds no event under is a not-found.
//!
//! WHICH event the target belongs to is the `eventType`, not the member's presence: the
//! member configures the one type documented for it, so that type must carry a target and
//! no other type may, and a send whose pair describes no load is refused before any
//! identifier is resolved.
//!
//! The tables span what the rule generalises over: the namespace the target names
//! (pre-defined, created, never created), the dataset name, every value of the
//! `operationType` enum, a dataset the instance held and deleted, the payload form (one
//! record as a JSON object, several as a JSON array), whether the send stamped its own
//! `eventTimestamp`, and which instance an `eventId` belongs to.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_supplychain_galaxypublicapigateway::ops::types::{
    DATA_INTEGRATION_EVENT_DATASET_OPERATION_TYPE_VALUES, DATA_INTEGRATION_EVENT_TYPE_VALUES,
};
use service_com_amazonaws_supplychain_galaxypublicapigateway::state::{
    is_modelled_uuid, service_state, DATASET_LOAD_STATUS_SUCCEEDED,
};
use service_com_amazonaws_supplychain_galaxypublicapigateway::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region these cases sign for, and so the region every ARN they mint carries.
const REGION: &str = "us-east-1";

/// The `eventType` whose payload goes to a dataset the request names (source: the
/// `eventType` member's documentation, "scn.data.dataset - Send data directly to any
/// specified dataset").
const DATASET_EVENT_TYPE: &str = "scn.data.dataset";

/// The sentence a send whose `datasetTarget` resolves to no dataset is refused with,
/// written out HERE rather than read from the crate: the wording is the requirement, so a
/// drift in the function the handler answers from fails this suite instead of travelling
/// with it. Its SOURCE is the recorded wire response of such a send; the only variable
/// part is the ARN the request carried.
fn target_not_valid_sentence(dataset_identifier: &str) -> String {
    format!("Target dataset resource arn: {dataset_identifier} is not valid")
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
        // Keep the test independent of how this process was launched: no authenticator,
        // so a request routes on its credential scope alone.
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
        // A SigV4 `Authorization` header whose credential scope names this service
        // (`scn`), which is how the router picks the service that claims the request.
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
    async fn given_instance(&self, case: &str) -> String {
        let (status, body) = self.send("POST", "/api/instance", Some(json!({}))).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateInstance expected 200, got {status} with {body}"
        );
        body.get("instance")
            .and_then(|instance| instance.get("instanceId"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: CreateInstance carried no instanceId: {body}"))
            .to_string()
    }

    /// `CreateDataLakeNamespace` for `name`, asserted to succeed.
    async fn given_namespace(&self, case: &str, instance_id: &str, name: &str) {
        let (status, body) = self
            .send(
                "PUT",
                &format!("/api/datalake/instance/{instance_id}/namespaces/{name}"),
                Some(json!({})),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateDataLakeNamespace expected 200, got {status} with {body}"
        );
    }

    /// `CreateDataLakeDataset` for one triple, returning the ARN the create reported —
    /// the identifier a `datasetTarget` names that dataset by.
    async fn given_dataset(
        &self,
        case: &str,
        instance_id: &str,
        namespace: &str,
        name: &str,
    ) -> String {
        let (status, body) = self
            .send(
                "PUT",
                &format!(
                    "/api/datalake/instance/{instance_id}/namespaces/{namespace}/datasets/{name}"
                ),
                Some(json!({
                    "schema": {
                        "name": "SimSchema",
                        "fields": [{ "name": "id", "type": "STRING", "isRequired": true }],
                        // A primary key is declared so that EVERY value of `operationType`
                        // names a load this dataset admits: the loads that act on records by
                        // primary key are refused for a dataset declaring none, which is a
                        // rule of its own (`data_integration_event_dataset_primary_keys`)
                        // and would otherwise turn this suite's UPSERT and DELETE rows into
                        // refusals about something other than the target resolution under
                        // test here.
                        "primaryKeys": [{ "name": "id" }],
                    }
                })),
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

    /// `GetDataLakeDataset` for one triple — what the data lake itself reports about the
    /// dataset a load claims to have written.
    async fn get_dataset(&self, instance_id: &str, namespace: &str, name: &str) -> (u16, Value) {
        self.send(
            "GET",
            &format!("/api/datalake/instance/{instance_id}/namespaces/{namespace}/datasets/{name}"),
            None,
        )
        .await
    }

    /// `DeleteDataLakeDataset` for one triple.
    async fn delete_dataset(&self, instance_id: &str, namespace: &str, name: &str) -> (u16, Value) {
        self.send(
            "DELETE",
            &format!("/api/datalake/instance/{instance_id}/namespaces/{namespace}/datasets/{name}"),
            None,
        )
        .await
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

/// The ARN form `DataIntegrationDatasetArn` fixes
/// (`^arn:aws:scn:([a-z0-9-]+):([0-9]+):instance/<uuid>/namespaces/[^/]+/datasets/[^/]+$`),
/// built for a triple the data lake need not hold — which is how a case names a target
/// that resolves to nothing.
fn dataset_arn(instance_id: &str, namespace: &str, name: &str) -> String {
    dataset_arn_of(engine::emulator_account_id(), instance_id, namespace, name)
}

/// The same ARN form as [`dataset_arn`], with the ACCOUNT spelled out — the field a case
/// varies to name a dataset of an account whose resources this emulator holds none of.
fn dataset_arn_of(account: &str, instance_id: &str, namespace: &str, name: &str) -> String {
    format!(
        "arn:aws:scn:{REGION}:{account}:instance/{instance_id}/namespaces/{namespace}/datasets/\
         {name}"
    )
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

/// The `event` member of an event read, which the model declares `@required`.
fn event_of(case: &str, body: &Value) -> Value {
    body.get("event")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the response carries no `event`: {body}"))
}

/// The `eventId` a send answers with, checked against the modelled `UUID` shape.
fn event_id_of(case: &str, body: &Value) -> String {
    let event_id = body
        .get("eventId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: the send carried no `eventId`: {body}"))
        .to_string();
    assert!(
        is_modelled_uuid(&event_id),
        "case {case:?}: the eventId must be a modelled UUID, got {event_id:?}"
    );
    event_id
}

/// One record, in the `JsonObject` form the `data` member documents for a single record.
fn one_record() -> Value {
    json!({ "id": "sim-1" })
}

/// The data-lake dataset the service keeps for each event type that names no target of its
/// own, written out HERE rather than read from the crate: which dataset an entity event is
/// loaded into is the requirement, so a drift in the catalog the handler answers from fails
/// this suite instead of travelling with it.
///
/// SOURCE: the `eventType` member's own documentation
/// (`smithy_query(query="doc", shape="SendDataIntegrationEventRequest", member="eventType")`),
/// which carries one "Send data to <name> dataset" line per type. The one type documented as
/// sending "data directly to any specified dataset" has no entry: its event names its own
/// target.
const ENTITY_DATASETS: [(&str, &str); 15] = [
    ("scn.data.forecast", "forecast"),
    ("scn.data.inboundorder", "inbound_order"),
    ("scn.data.inboundorderline", "inbound_order_line"),
    (
        "scn.data.inboundorderlineschedule",
        "inbound_order_line_schedule",
    ),
    ("scn.data.inventorylevel", "inv_level"),
    ("scn.data.outboundorderline", "outbound_order_line"),
    ("scn.data.outboundshipment", "outbound_shipment"),
    ("scn.data.processheader", "process_header"),
    ("scn.data.processoperation", "process_operation"),
    ("scn.data.processproduct", "process_product"),
    ("scn.data.reservation", "reservation"),
    ("scn.data.shipment", "shipment"),
    ("scn.data.shipmentstop", "shipment_stop"),
    ("scn.data.shipmentstoporder", "shipment_stop_order"),
    ("scn.data.supplyplan", "supply_plan"),
];

/// `FAILED` of the modelled `DataIntegrationEventDatasetLoadStatus`
/// (`smithy_query(query="shape", shape="DataIntegrationEventDatasetLoadStatus")`): the status
/// a load that had no dataset to write reports.
const DATASET_LOAD_STATUS_FAILED: &str = "FAILED";

/// The sentence a load reports when the data lake holds no dataset of the `asc` namespace
/// for the event's type, written out HERE rather than read from the crate: it is this
/// service's one sentence for a dataset the lake does not hold — the recorded wording of a
/// dataset read's 404 — with the dataset's own name and its namespace interpolated.
fn dataset_not_held_sentence(name: &str) -> String {
    format!("Dataset {name} not exist in namespace asc")
}

/// The `datasetTargetDetails` of one event: the load it drove, as a client reads it.
fn load_of(case: &str, event: &Value) -> Value {
    event
        .get("datasetTargetDetails")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the event reports no dataset load: {event}"))
}

/// The `datasetTargetDetails.datasetLoadExecution.message` of one event, absent for a load
/// with no failure to report.
fn load_message(event: &Value) -> Option<String> {
    event
        .get("datasetTargetDetails")
        .and_then(|details| details.get("datasetLoadExecution"))
        .and_then(|execution| execution.get("message"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The `datasetTargetDetails.datasetLoadExecution.status` of one event.
fn load_status(case: &str, event: &Value) -> String {
    event
        .get("datasetTargetDetails")
        .and_then(|details| details.get("datasetLoadExecution"))
        .and_then(|execution| execution.get("status"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: the event carries no load status: {event}"))
        .to_string()
}

/// RULE: a `datasetTarget` whose `datasetIdentifier` resolves to no dataset of the data
/// lake is refused `ResourceNotFoundException` (404) with the service's sentence carrying
/// that ARN verbatim, and the send records nothing — so the event is absent from both the
/// listing and the store.
#[tokio::test]
async fn a_target_naming_no_dataset_is_refused_and_records_nothing() {
    let emulator = Emulator::new();
    let instance = emulator.given_instance("missing target").await;
    emulator
        .given_namespace("missing target", &instance, "orders")
        .await;

    // A dataset of THIS instance that is created and then deleted: its ARN is a target
    // the store no longer resolves.
    let deleted_arn = emulator
        .given_dataset("deleted dataset", &instance, "default", "gone")
        .await;
    let (status, body) = emulator.delete_dataset(&instance, "default", "gone").await;
    assert_eq!(
        status, 200,
        "the dataset must be deleted first, got {status} with {body}"
    );

    // Rows differing along the namespace the target names (one the instance comes with,
    // one a caller created, one nobody created), the dataset name, and the
    // `operationType` — every value of the modelled enum.
    let mut rows: Vec<(String, String, &str)> = Vec::new();
    for (namespace_case, namespace, name) in [
        ("pre-defined namespace", "default", "never_created"),
        ("the other pre-defined namespace", "asc", "inbound_order"),
        ("a namespace this caller created", "orders", "lines_2026"),
        ("a namespace nobody created", "shipments", "l"),
    ] {
        for operation_type in DATA_INTEGRATION_EVENT_DATASET_OPERATION_TYPE_VALUES.iter().copied()
        {
            rows.push((
                format!("{namespace_case} / {operation_type}"),
                dataset_arn(&instance, namespace, name),
                operation_type,
            ));
        }
    }
    rows.push((
        "a dataset this instance deleted".to_string(),
        deleted_arn,
        "APPEND",
    ));

    for (case, arn, operation_type) in rows {
        let group = format!("group-{case}");
        let (status, body) = emulator
            .send_event(
                &instance,
                json!({
                    "eventType": DATASET_EVENT_TYPE,
                    "eventGroupId": group,
                    "data": one_record().to_string(),
                    "datasetTarget": {
                        "datasetIdentifier": arn,
                        "operationType": operation_type,
                    },
                }),
            )
            .await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404, got {status} with {body}"
        );
        assert_eq!(
            error_code(&case, &body),
            "ResourceNotFoundException",
            "case {case:?}: expected a ResourceNotFoundException envelope, got {body}"
        );
        let expected = target_not_valid_sentence(&arn);
        let message = message_of(&case, &body);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );

        // The refusal recorded nothing: no event of this instance names the group.
        let (status, body) = emulator.list_events(&instance).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListDataIntegrationEvents expected 200, got {status} with {body}"
        );
        assert!(
            !body.to_string().contains(group.as_str()),
            "case {case:?}: the refused send must record no event, got {body}"
        );
        assert_eq!(
            emulator.stored_events(&instance),
            0,
            "case {case:?}: the refused send must store no event"
        );
    }
}

/// One accepted send: the dataset its target names, the load operation, the payload form
/// and the `eventTimestamp` the send stamped (or none, so the service assigns one).
struct AcceptedSend {
    case: &'static str,
    namespace: &'static str,
    name: &'static str,
    operation_type: &'static str,
    data: Value,
    stamp: Option<f64>,
}

/// RULE: once the target resolves, the send records the event and answers with its
/// `eventId`, and the reads report exactly what it persisted — which is also what makes
/// the same send acceptable after the dataset is created.
#[tokio::test]
async fn a_send_against_a_dataset_the_instance_holds_is_recorded_and_read_back() {
    let emulator = Emulator::new();
    let instance = emulator.given_instance("recorded send").await;
    emulator
        .given_namespace("recorded send", &instance, "orders")
        .await;

    // Rows differing along the namespace, the dataset name, the `operationType`, the
    // payload form (one record as a JSON object, several as a JSON array) and whether the
    // send stamped its own `eventTimestamp`.
    let rows = vec![
        AcceptedSend {
            case: "one record, created namespace, APPEND, no stamp",
            namespace: "orders",
            name: "lines",
            operation_type: "APPEND",
            data: one_record(),
            stamp: None,
        },
        AcceptedSend {
            case: "several records, pre-defined namespace, UPSERT, stamped",
            namespace: "default",
            name: "l",
            operation_type: "UPSERT",
            data: json!([{ "id": "sim-1" }, { "id": "sim-2" }]),
            stamp: Some(1_767_225_600.0),
        },
        AcceptedSend {
            case: "one record, the other pre-defined namespace, DELETE, stamped",
            namespace: "asc",
            name: "inbound_order",
            operation_type: "DELETE",
            data: one_record(),
            stamp: Some(1_700_000_000.0),
        },
    ];

    for AcceptedSend {
        case,
        namespace,
        name,
        operation_type,
        data,
        stamp,
    } in rows
    {
        // The identical send is refused while the dataset does not exist, which is the
        // other half of the rule: the target is resolved against stored state, not parsed.
        let arn = dataset_arn(&instance, namespace, name);
        let mut request = json!({
            "eventType": DATASET_EVENT_TYPE,
            "eventGroupId": format!("group-{name}"),
            "data": data.to_string(),
            "datasetTarget": {
                "datasetIdentifier": arn,
                "operationType": operation_type,
            },
        });
        if let Some(stamp) = stamp {
            request["eventTimestamp"] = json!(stamp);
        }
        let (status, body) = emulator.send_event(&instance, request.clone()).await;
        assert_eq!(
            status, 404,
            "case {case:?}: the send must be refused before the dataset exists, got {status} \
             with {body}"
        );

        let created = emulator
            .given_dataset(case, &instance, namespace, name)
            .await;
        assert_eq!(
            created, arn,
            "case {case:?}: the dataset's own ARN is the identifier a target names it by"
        );

        let (status, body) = emulator.send_event(&instance, request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: SendDataIntegrationEvent expected 200, got {status} with {body}"
        );
        let event_id = event_id_of(case, &body);

        // The read answers from the stored record: every member the send supplied, and
        // the target it resolved.
        let (status, body) = emulator.get_event(&instance, &event_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetDataIntegrationEvent expected 200, got {status} with {body}"
        );
        let event = event_of(case, &body);
        assert_eq!(
            (
                event.get("instanceId").and_then(Value::as_str),
                event.get("eventId").and_then(Value::as_str),
                event.get("eventType").and_then(Value::as_str),
                event.get("eventGroupId").and_then(Value::as_str),
            ),
            (
                Some(instance.as_str()),
                Some(event_id.as_str()),
                Some(DATASET_EVENT_TYPE),
                Some(format!("group-{name}").as_str()),
            ),
            "case {case:?}: the event must report what the send carried, got {event}"
        );
        let target = event
            .get("datasetTargetDetails")
            .unwrap_or_else(|| panic!("case {case:?}: the event carries no target: {event}"));
        assert_eq!(
            (
                target.get("datasetIdentifier").and_then(Value::as_str),
                target.get("operationType").and_then(Value::as_str),
            ),
            (Some(arn.as_str()), Some(operation_type)),
            "case {case:?}: the target must be the one the send named, got {target}"
        );
        assert_eq!(
            load_status(case, &event),
            DATASET_LOAD_STATUS_SUCCEEDED,
            "case {case:?}: the load of an accepted event reports its status, got {event}"
        );
        if let Some(stamp) = stamp {
            assert_eq!(
                event.get("eventTimestamp").and_then(Value::as_f64),
                Some(stamp),
                "case {case:?}: a stamped send keeps its eventTimestamp, got {event}"
            );
        } else {
            assert!(
                event.get("eventTimestamp").and_then(Value::as_f64).is_some(),
                "case {case:?}: an unstamped send is assigned a timestamp, got {event}"
            );
        }

        // A second read reports the same record: recording an event changes nothing a
        // later caller sees.
        let (_, again) = emulator.get_event(&instance, &event_id).await;
        assert_eq!(
            event_of(case, &again),
            event,
            "case {case:?}: a repeated read must report the same event, got {again}"
        );

        // And the listing reports the same event the read does.
        let (status, body) = emulator.list_events(&instance).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListDataIntegrationEvents expected 200, got {status} with {body}"
        );
        let listed = body
            .get("events")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: the listing carries no events: {body}"));
        assert!(
            listed
                .iter()
                .any(|event| event.get("eventId").and_then(Value::as_str)
                    == Some(event_id.as_str())),
            "case {case:?}: the recorded event must be listed, got {body}"
        );
    }

    assert_eq!(
        emulator.stored_events(&instance),
        3,
        "each accepted send records exactly one event"
    );
}

/// RULE: the catalog of datasets the service keeps — the one the handler answers from —
/// covers every modelled `eventType` that names no target of its own, and no other: the
/// `eventType` member documents one "Send data to <name> dataset" line per such type, so a
/// type the enum carries and the catalog misses would be a load into nothing.
#[tokio::test]
async fn every_modelled_entity_event_type_names_the_dataset_it_is_loaded_into() {
    let modelled: Vec<&str> = DATA_INTEGRATION_EVENT_TYPE_VALUES
        .iter()
        .copied()
        .filter(|event_type| *event_type != DATASET_EVENT_TYPE)
        .collect();
    let catalogued: Vec<&str> = ENTITY_DATASETS
        .iter()
        .map(|(event_type, _)| *event_type)
        .collect();
    let mut sorted = catalogued.clone();
    sorted.sort_unstable();
    assert_eq!(
        sorted, modelled,
        "the catalog must name exactly the modelled entity event types, got {catalogued:?} \
         against {modelled:?}"
    );

    // And every name it keeps is one dataset of its own: two types sharing a dataset would
    // make one type's load unobservable through the other's.
    let mut datasets: Vec<&str> = ENTITY_DATASETS.iter().map(|(_, name)| *name).collect();
    datasets.sort_unstable();
    let total = datasets.len();
    datasets.dedup();
    assert_eq!(
        datasets.len(),
        total,
        "each entity event type is loaded into a dataset of its own, got {datasets:?}"
    );
}

/// RULE: an event type that names no target of its own is loaded into the data-lake dataset
/// the service keeps for that type — the `asc`-namespace dataset the `eventType` member
/// documents for it — so the load the event reports is a projection of THAT dataset: it
/// reports the APPEND operation the load performs and, WITHOUT a `datasetIdentifier` because
/// no client addresses that dataset, the status the load reached — succeeded while the
/// addressed instance's data lake holds the dataset, failed with the service's sentence for a
/// dataset the lake does not hold while it does not. The send itself is accepted either way,
/// the event being recorded before it is processed into the data lake.
///
/// The table spans every modelled entity event type, and for each one the two states of the
/// dataset it is loaded into: not in the lake, and in it.
#[tokio::test]
async fn an_event_of_an_entity_type_reports_the_load_into_the_dataset_the_service_keeps() {
    let emulator = Emulator::new();
    let instance = emulator.given_instance("event types").await;

    let mut recorded = 0;
    for (event_type, dataset) in ENTITY_DATASETS {
        // A brand-new instance comes with the `asc` namespace and no dataset in it, so the
        // dataset this type is loaded into is not there yet: the send is accepted and the
        // load it drove reports the failure, naming the dataset it had nothing to write to.
        let before = format!("{event_type} / the lake holds no such dataset");
        let (status, body) = emulator
            .send_event(
                &instance,
                json!({
                    "eventType": event_type,
                    "eventGroupId": format!("group-{event_type}"),
                    "data": one_record().to_string(),
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {before:?}: expected 200, got {status} with {body}"
        );
        let unloaded_event_id = event_id_of(&before, &body);
        recorded += 1;

        let (status, body) = emulator.get_event(&instance, &unloaded_event_id).await;
        assert_eq!(
            status, 200,
            "case {before:?}: GetDataIntegrationEvent expected 200, got {status} with {body}"
        );
        let unloaded = event_of(&before, &body);
        assert_eq!(
            load_status(&before, &unloaded),
            DATASET_LOAD_STATUS_FAILED,
            "case {before:?}: a load with no dataset to write cannot have succeeded, got \
             {unloaded}"
        );
        assert_eq!(
            load_message(&unloaded),
            Some(dataset_not_held_sentence(dataset)),
            "case {before:?}: the failed load must name the dataset the lake does not hold, got \
             {unloaded}"
        );
        // The data lake agrees with the load: it holds no such dataset.
        let (status, body) = emulator.get_dataset(&instance, "asc", dataset).await;
        assert_eq!(
            status, 404,
            "case {before:?}: GetDataLakeDataset expected 404, got {status} with {body}"
        );

        // Once the dataset the type is loaded into is in the lake, the load succeeds and has
        // no failure to report.
        let after = format!("{event_type} / the lake holds the dataset");
        emulator
            .given_dataset(&after, &instance, "asc", dataset)
            .await;
        let (status, body) = emulator
            .send_event(
                &instance,
                json!({
                    "eventType": event_type,
                    "eventGroupId": format!("group-{event_type}"),
                    "data": one_record().to_string(),
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {after:?}: expected 200, got {status} with {body}"
        );
        let event_id = event_id_of(&after, &body);
        recorded += 1;

        let (status, body) = emulator.get_event(&instance, &event_id).await;
        assert_eq!(
            status, 200,
            "case {after:?}: GetDataIntegrationEvent expected 200, got {status} with {body}"
        );
        let event = event_of(&after, &body);
        assert_eq!(
            event.get("eventType").and_then(Value::as_str),
            Some(event_type),
            "case {after:?}: the event must report the type it was sent as, got {event}"
        );
        let details = load_of(&after, &event);
        assert!(
            details.get("datasetIdentifier").is_none(),
            "case {after:?}: a load into a dataset no client addressed names none, got {details}"
        );
        // `APPEND` of the modelled `DataIntegrationEventDatasetOperationType`: the load adds
        // the event's records to that dataset.
        assert_eq!(
            details.get("operationType").and_then(Value::as_str),
            Some(DATA_INTEGRATION_EVENT_DATASET_OPERATION_TYPE_VALUES[0]),
            "case {after:?}: an entity event's load appends, got {details}"
        );
        assert_eq!(
            load_status(&after, &event),
            DATASET_LOAD_STATUS_SUCCEEDED,
            "case {after:?}: an accepted event's load must reach its terminal status, got {event}"
        );
        assert_eq!(
            load_message(&event),
            None,
            "case {after:?}: a load with no failure reports no message, got {event}"
        );
        // The dataset the succeeded load wrote is one the data lake itself reports.
        let (status, body) = emulator.get_dataset(&instance, "asc", dataset).await;
        assert_eq!(
            status, 200,
            "case {after:?}: GetDataLakeDataset expected 200, got {status} with {body}"
        );
        assert_eq!(
            body.get("dataset")
                .and_then(|held| held.get("name"))
                .and_then(Value::as_str),
            Some(dataset),
            "case {after:?}: the lake must hold the dataset the load wrote, got {body}"
        );

        // The load was read once, by the send that drove it: the event recorded before the
        // dataset existed still reports its failure.
        let (_, body) = emulator.get_event(&instance, &unloaded_event_id).await;
        let again = event_of(&before, &body);
        assert_eq!(
            again, unloaded,
            "case {before:?}: a recorded event's load cannot change under a later create, got \
             {again}"
        );
    }

    assert_eq!(
        emulator.stored_events(&instance),
        recorded,
        "every accepted send recorded exactly one event"
    );
}

/// RULE: the same projection the other way round — a dataset the data lake held and no longer
/// holds is a load the event reports as failed, so the status follows the store at the moment
/// the send drove the load rather than a value fixed per event type. The row is an entity type
/// the reported defect did not cite.
#[tokio::test]
async fn an_entity_load_into_a_dataset_the_lake_no_longer_holds_fails() {
    let emulator = Emulator::new();
    let instance = emulator.given_instance("deleted entity dataset").await;
    let (event_type, dataset) = ("scn.data.processoperation", "process_operation");

    emulator
        .given_dataset("deleted entity dataset", &instance, "asc", dataset)
        .await;
    let (status, body) = emulator.delete_dataset(&instance, "asc", dataset).await;
    assert_eq!(
        status, 200,
        "the dataset must be deleted first, got {status} with {body}"
    );

    let (status, body) = emulator
        .send_event(
            &instance,
            json!({
                "eventType": event_type,
                "eventGroupId": "group-deleted",
                "data": one_record().to_string(),
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {event_type:?}: expected 200, got {status} with {body}"
    );
    let event_id = event_id_of(event_type, &body);

    let (_, body) = emulator.get_event(&instance, &event_id).await;
    let event = event_of(event_type, &body);
    assert_eq!(
        (load_status(event_type, &event), load_message(&event)),
        (
            DATASET_LOAD_STATUS_FAILED.to_string(),
            Some(dataset_not_held_sentence(dataset))
        ),
        "case {event_type:?}: a load into a deleted dataset must report its failure, got {event}"
    );
}

/// RULE: a `GetDataIntegrationEvent` for an `eventId` the addressed instance holds no
/// event under is refused `ResourceNotFoundException` (404) — an `eventId` of another
/// instance is no event of this one.
#[tokio::test]
async fn reading_an_event_the_instance_does_not_hold_is_not_found() {
    let emulator = Emulator::new();
    let instance = emulator.given_instance("absent event").await;
    let other = emulator.given_instance("other instance").await;
    let arn = emulator
        .given_dataset("other instance", &other, "default", "lines")
        .await;
    let (status, body) = emulator
        .send_event(
            &other,
            json!({
                "eventType": DATASET_EVENT_TYPE,
                "eventGroupId": "group-other",
                "data": one_record().to_string(),
                "datasetTarget": { "datasetIdentifier": arn, "operationType": "APPEND" },
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "the other instance's send must succeed, got {status} with {body}"
    );
    let other_event = event_id_of("other instance", &body);

    // Rows: an id nobody minted, and one another instance's send minted.
    for (case, event_id) in [
        (
            "an eventId nobody minted",
            "11111111-2222-3333-4444-555555555555",
        ),
        ("an eventId of another instance", other_event.as_str()),
    ] {
        let (status, body) = emulator.get_event(&instance, event_id).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404, got {status} with {body}"
        );
        assert_eq!(
            error_code(case, &body),
            "ResourceNotFoundException",
            "case {case:?}: expected a ResourceNotFoundException envelope, got {body}"
        );
    }
}

/// RULE: a send whose `instanceId` names no instance of this account is refused by the
/// gateway's authorization step — before the target is looked up at all — so it answers
/// `AccessDeniedException` (403) and records nothing.
#[tokio::test]
async fn a_send_naming_an_unknown_instance_is_refused_by_authorization() {
    let emulator = Emulator::new();
    let instance = emulator.given_instance("authorization").await;
    let arn = emulator
        .given_dataset("authorization", &instance, "default", "lines")
        .await;

    // A well-formed `UUID` (the modelled shape) that names no instance of this account.
    let unknown = "11111111-2222-3333-4444-555555555555";
    let (status, body) = emulator
        .send_event(
            unknown,
            json!({
                "eventType": DATASET_EVENT_TYPE,
                "eventGroupId": "group-unknown",
                "data": one_record().to_string(),
                "datasetTarget": { "datasetIdentifier": arn, "operationType": "APPEND" },
            }),
        )
        .await;
    assert_eq!(
        status, 403,
        "case \"unknown instance\": expected 403, got {status} with {body}"
    );
    assert_eq!(
        error_code("unknown instance", &body),
        "AccessDeniedException",
        "case \"unknown instance\": expected an AccessDeniedException envelope, got {body}"
    );
    let message = message_of("unknown instance", &body);
    assert!(
        message.contains(unknown),
        "case \"unknown instance\": the gateway sentence must name the instanceId, got {message:?}"
    );
    assert_eq!(
        emulator.stored_events(unknown),
        0,
        "case \"unknown instance\": the refused send must record nothing"
    );
    assert_eq!(
        emulator.stored_events(&instance),
        0,
        "case \"unknown instance\": the refused send must record nothing for the real instance"
    );
}

/// The sentence a send whose `data` payload is not the JSON its member documents is refused
/// with, written out HERE rather than read from the crate: the wording is the requirement.
/// Its SOURCE is the recorded wire response of such a send — the whole sentence is fixed,
/// and no part of the payload (which is `@sensitive`) appears in it.
const MALFORMED_DATA_SENTENCE: &str =
    "Schema validation failed: Invalid JSON: Malformed JSON structure";

/// RULE: the `data` member carries records as JSON — "To send single data record, use
/// JsonObject format; to send multiple data records, use JsonArray format" — so a payload
/// that is not well-formed JSON, or is JSON that is neither an object nor an array, carries
/// no record at all: the send is refused `ValidationException` (400) with the service's
/// sentence and records nothing. A payload of either documented form is accepted.
#[tokio::test]
async fn a_payload_that_is_not_the_documented_json_is_refused() {
    let emulator = Emulator::new();
    let instance = emulator.given_instance("payload").await;

    // Rows spanning the forms a payload takes: both documented ones, JSON that is a scalar
    // rather than a record or a list of them, JSON truncated at each end, JSON with a
    // syntax error inside it, and text that is not JSON at all.
    let rows: Vec<(&str, &str, bool)> = vec![
        ("one record, the documented JsonObject form", "{\"id\": \"sim-1\"}", true),
        ("the empty record, still an object", "{}", true),
        (
            "several records, the documented JsonArray form",
            "[{\"id\": \"sim-1\"}, {\"id\": \"sim-2\"}]",
            true,
        ),
        ("the empty list, still an array", "[]", true),
        ("a JSON string, which is no record", "\"sim-1\"", false),
        ("a JSON number, which is no record", "42", false),
        ("a JSON boolean, which is no record", "true", false),
        ("JSON null, which is no record", "null", false),
        ("an object truncated at its end", "{\"id\": \"sim-1\"", false),
        ("an object truncated at its start", "\"id\": \"sim-1\"}", false),
        ("a list truncated at its end", "[{\"id\": \"sim-1\"}", false),
        ("an object with a missing value", "{\"id\": }", false),
        ("an object with an unquoted key", "{id: \"sim-1\"}", false),
        ("two records with no list around them", "{\"a\": 1} {\"b\": 2}", false),
        ("text that is not JSON at all", "id=sim-1", false),
        ("a single brace", "{", false),
    ];

    let mut accepted = 0;
    for (case, data, well_formed) in rows {
        let (status, body) = emulator
            .send_event(
                &instance,
                json!({
                    "eventType": "scn.data.inventorylevel",
                    "eventGroupId": format!("group-{accepted}"),
                    "data": data,
                }),
            )
            .await;
        if well_formed {
            assert_eq!(
                status, 200,
                "case {case:?}: a documented payload form expected 200, got {status} with {body}"
            );
            accepted += 1;
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: a payload carrying no record must be refused, got {status} with \
                 {body}"
            );
            assert_eq!(
                error_code(case, &body),
                "ValidationException",
                "case {case:?}: expected a ValidationException envelope, got {body}"
            );
            assert_eq!(
                message_of(case, &body),
                MALFORMED_DATA_SENTENCE,
                "case {case:?}: the refusal must carry the service's sentence, got {body}"
            );
        }
        // Only the accepted sends recorded anything, so a refused payload leaves the store
        // exactly as it was.
        assert_eq!(
            emulator.stored_events(&instance),
            accepted,
            "case {case:?}: only an accepted send records an event"
        );
    }
}

/// RULE: a `datasetTarget` is resolved against the data lake of the INSTANCE the send
/// addresses, so an identifier naming a dataset of another instance's lake names nothing
/// this one holds and is refused exactly as an identifier nothing was ever created under is
/// — while the same identifier, sent to the instance that owns the dataset, is accepted.
///
/// The rows differ along the namespace the other instance's dataset lives in: the two
/// namespaces every instance comes with and one the caller created.
#[tokio::test]
async fn a_target_naming_another_instances_dataset_is_refused_and_records_nothing() {
    let emulator = Emulator::new();
    let addressed = emulator.given_instance("addressed instance").await;
    let owner = emulator.given_instance("owning instance").await;
    emulator
        .given_namespace("owning instance", &owner, "orders")
        .await;

    let mut rows: Vec<(&str, String)> = Vec::new();
    for (case, namespace, name) in [
        ("a pre-defined namespace", "default", "product"),
        ("the service's own namespace", "asc", "inbound_order"),
        ("a namespace this caller created", "orders", "lines"),
    ] {
        rows.push((
            case,
            emulator.given_dataset(case, &owner, namespace, name).await,
        ));
    }

    let mut accepted = 0;
    for (case, arn) in rows {
        // Sent to the instance the identifier does NOT belong to: refused, and nothing
        // recorded.
        let group = format!("group-{case}");
        let (status, body) = emulator
            .send_event(
                &addressed,
                json!({
                    "eventType": DATASET_EVENT_TYPE,
                    "eventGroupId": group,
                    "data": one_record().to_string(),
                    "datasetTarget": {
                        "datasetIdentifier": arn,
                        "operationType": "APPEND",
                    },
                }),
            )
            .await;
        assert_eq!(
            status, 404,
            "case {case:?}: a target of another instance's lake expected 404, got {status} with \
             {body}"
        );
        assert_eq!(
            error_code(case, &body),
            "ResourceNotFoundException",
            "case {case:?}: expected a ResourceNotFoundException envelope, got {body}"
        );
        let expected = target_not_valid_sentence(&arn);
        let message = message_of(case, &body);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        assert_eq!(
            emulator.stored_events(&addressed),
            0,
            "case {case:?}: the refused send must record no event"
        );

        // The SAME identifier, sent to the instance whose lake holds that dataset: accepted,
        // so the refusal above is about the instance boundary and not about the ARN.
        let (status, body) = emulator
            .send_event(
                &owner,
                json!({
                    "eventType": DATASET_EVENT_TYPE,
                    "eventGroupId": format!("owned-{case}"),
                    "data": one_record().to_string(),
                    "datasetTarget": {
                        "datasetIdentifier": arn,
                        "operationType": "APPEND",
                    },
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the owning instance's own target expected 200, got {status} with \
             {body}"
        );
        let event_id = event_id_of(case, &body);
        accepted += 1;
        assert_eq!(
            emulator.stored_events(&owner),
            accepted,
            "case {case:?}: the accepted send must record exactly one event"
        );

        let (status, body) = emulator.get_event(&owner, &event_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetDataIntegrationEvent expected 200, got {status} with {body}"
        );
        let event = event_of(case, &body);
        assert_eq!(
            event
                .get("datasetTargetDetails")
                .and_then(|details| details.get("datasetIdentifier"))
                .and_then(Value::as_str),
            Some(arn.as_str()),
            "case {case:?}: the recorded event must name the dataset it was loaded into, got \
             {event}"
        );
        assert_eq!(
            load_status(case, &event),
            DATASET_LOAD_STATUS_SUCCEEDED,
            "case {case:?}: the load into a dataset the lake holds must have succeeded, got \
             {event}"
        );

        // The refused send is not readable from the instance it addressed either: that
        // instance holds no event at all.
        let (status, body) = emulator.list_events(&addressed).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListDataIntegrationEvents expected 200, got {status} with {body}"
        );
        assert!(
            !body.to_string().contains(group.as_str()),
            "case {case:?}: the refused send must leave no event to list, got {body}"
        );
    }
}

/// RULE: a `datasetTarget.datasetIdentifier` is resolved against the data lake of the
/// instance the send ADDRESSES, keyed by the dataset's own identity — the account, the
/// instance, the namespace and the name the ARN spells — so an identifier whose account or
/// instance segment is not the addressed instance's names a dataset of another account or
/// another tenant, resolves to nothing here, and is refused exactly as a name the addressed
/// lake never held.
///
/// The rows differ along WHICH field of the identifier is moved away from a dataset the
/// addressed lake really holds: none, the account, the instance, and the dataset name. The
/// instance row points at a LIVE second instance holding a dataset of the very same
/// namespace and name, so only the instance segment distinguishes its identifier from the
/// accepted one.
#[tokio::test]
async fn a_target_is_resolved_by_the_addressed_instance_and_its_account() {
    let emulator = Emulator::new();
    let addressed = emulator.given_instance("addressed instance").await;
    let owner = emulator.given_instance("owning instance").await;
    // The same namespace and name in both lakes, so the two ARNs differ in one field only.
    let namespace = "default";
    let name = "shipments";
    emulator
        .given_dataset("addressed instance", &addressed, namespace, name)
        .await;
    emulator
        .given_dataset("owning instance", &owner, namespace, name)
        .await;

    let account = engine::emulator_account_id();
    // An account that is not the one this emulator's resources belong to, and so one whose
    // datasets it holds none of. The modelled `DataIntegrationDatasetArn` pattern admits any
    // account (its `([0-9]+)` field), so the row reaches the handler rather than the shape's
    // own validation.
    let other_account = "123456789012";
    let rows = [
        (
            "the addressed lake's own dataset",
            dataset_arn_of(account, &addressed, namespace, name),
            200,
        ),
        (
            "that same dataset spelled under another account",
            dataset_arn_of(other_account, &addressed, namespace, name),
            404,
        ),
        (
            "a live instance's dataset of the same namespace and name",
            dataset_arn_of(account, &owner, namespace, name),
            404,
        ),
        (
            "a name the addressed lake never held",
            dataset_arn_of(account, &addressed, namespace, "never_created"),
            404,
        ),
    ];

    let mut recorded = 0;
    for (case, arn, expected) in rows {
        let (status, body) = emulator
            .send_event(
                &addressed,
                json!({
                    "eventType": DATASET_EVENT_TYPE,
                    "eventGroupId": format!("group-{case}"),
                    "data": one_record().to_string(),
                    "datasetTarget": {
                        "datasetIdentifier": arn,
                        "operationType": "APPEND",
                    },
                }),
            )
            .await;
        assert_eq!(
            status, expected,
            "case {case:?}: expected {expected}, got {status} with {body}"
        );
        if expected == 200 {
            // The accepted send recorded exactly one event, and the read answers from that
            // record: the load names the identifier the request carried and succeeded.
            recorded += 1;
            let event_id = event_id_of(case, &body);
            let (status, body) = emulator.get_event(&addressed, &event_id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: GetDataIntegrationEvent expected 200, got {status} with {body}"
            );
            let event = event_of(case, &body);
            assert_eq!(
                event
                    .get("datasetTargetDetails")
                    .and_then(|details| details.get("datasetIdentifier"))
                    .and_then(Value::as_str),
                Some(arn.as_str()),
                "case {case:?}: the recorded event must name the target the send carried, got \
                 {event}"
            );
            assert_eq!(
                load_status(case, &event),
                DATASET_LOAD_STATUS_SUCCEEDED,
                "case {case:?}: the load into a dataset the addressed lake holds must have \
                 succeeded, got {event}"
            );
        } else {
            assert_eq!(
                error_code(case, &body),
                "ResourceNotFoundException",
                "case {case:?}: expected a ResourceNotFoundException envelope, got {body}"
            );
            let expected_message = target_not_valid_sentence(&arn);
            let message = message_of(case, &body);
            assert_eq!(
                message, expected_message,
                "case {case:?}: expected {expected_message:?}, got {message:?}"
            );
        }
        assert_eq!(
            emulator.stored_events(&addressed),
            recorded,
            "case {case:?}: only a send whose target the addressed lake holds records an event"
        );
        // Nothing was ever sent to the second instance, so no send addressed to its
        // neighbour may leave an event in its store.
        assert_eq!(
            emulator.stored_events(&owner),
            0,
            "case {case:?}: a send addressed to one instance must record nothing for another"
        );
    }
}

/// The sentence a send of the one type that names its own target dataset is refused with
/// when it carries none, written out HERE rather than read from the crate: the wording is
/// the requirement, so a drift in the function the handler answers from fails this suite
/// instead of travelling with it. Its only variable part is the `eventType` the member
/// belongs to.
fn target_required_sentence() -> String {
    format!("datasetTarget is required when eventType is {DATASET_EVENT_TYPE}")
}

/// The sentence a send of any OTHER type is refused with when it carries a target: written
/// out here for the same reason, its only variable part being the `eventType` the request
/// named.
fn target_unsupported_sentence(event_type: &str) -> String {
    format!("datasetTarget is not supported when eventType is {event_type}")
}

/// What one row of the pairing table must be answered with.
enum Expected {
    /// The pair describes one load: the send is recorded.
    Accepted,
    /// The `eventType` and the `datasetTarget` describe no load: `ValidationException`
    /// (400) carrying this sentence.
    PairRefused(String),
    /// The pair is the one the member configures, but the identifier names no dataset of
    /// this instance's lake: the target's own `ResourceNotFoundException` (404).
    TargetNotFound(String),
}

/// RULE: `datasetTarget` is the target configuration of exactly ONE `eventType` — the one
/// documented as "Send data directly to any specified dataset" — so the pair a request
/// carries decides the send: that type must name a target, having no other way to say which
/// dataset its payload is loaded into, and no other type may name one, each of those being
/// loaded into the dataset the service keeps for it. A send whose pair describes no load is
/// refused `ValidationException` (400) and records nothing, whatever the target it carried
/// would have resolved to: the pairing is settled before any identifier is looked up, so
/// such a send is never answered the target's own not-found.
///
/// The rows span every modelled `DataIntegrationEventType` (source:
/// `DATA_INTEGRATION_EVENT_TYPE_VALUES`, the model's own enum, so no type rides on
/// another's row) crossed with what the send carries for a target — none, one naming a
/// dataset this instance's lake holds, one naming a dataset nothing created — and along the
/// `operationType` such a target names, every value of the modelled enum.
#[tokio::test]
async fn the_dataset_target_member_belongs_to_the_dataset_event_type_alone() {
    let emulator = Emulator::new();
    let instance = emulator.given_instance("the target pairing").await;
    let held = emulator
        .given_dataset("the target pairing", &instance, "default", "lines")
        .await;
    // Every entity type is loaded into the dataset the service keeps for it, so this lake is
    // given each of those datasets: these rows are about the PAIRING of `eventType` and
    // `datasetTarget`, while whether an entity load's destination exists is the subject of
    // `an_event_of_an_entity_type_reports_the_load_into_the_dataset_the_service_keeps`.
    for (_, dataset) in ENTITY_DATASETS {
        emulator
            .given_dataset("the target pairing", &instance, "asc", dataset)
            .await;
    }
    // A well-formed identifier of the same instance's lake that no dataset was created
    // under, so a row can carry a target that resolves to nothing.
    let absent = dataset_arn(&instance, "default", "never_created");

    let mut recorded = 0_usize;
    let mut row_index = 0_usize;
    for event_type in DATA_INTEGRATION_EVENT_TYPE_VALUES.iter().copied() {
        let names_own_target = event_type == DATASET_EVENT_TYPE;
        for (target_case, target) in [
            ("no target at all", None),
            ("a target this lake holds", Some(held.as_str())),
            ("a target nothing created", Some(absent.as_str())),
        ] {
            // Every value of `DataIntegrationEventDatasetOperationType` is carried by some
            // row, so the pairing decision cannot depend on which operation was asked.
            let operation_type = DATA_INTEGRATION_EVENT_DATASET_OPERATION_TYPE_VALUES
                [row_index % DATA_INTEGRATION_EVENT_DATASET_OPERATION_TYPE_VALUES.len()];
            row_index += 1;
            let case = format!("{event_type} with {target_case} / {operation_type}");

            let expected = match (names_own_target, target) {
                (true, None) => Expected::PairRefused(target_required_sentence()),
                (false, Some(_)) => Expected::PairRefused(target_unsupported_sentence(event_type)),
                (true, Some(arn)) if arn == absent => {
                    Expected::TargetNotFound(target_not_valid_sentence(arn))
                }
                _ => Expected::Accepted,
            };

            let mut request = json!({
                "eventType": event_type,
                "eventGroupId": format!("group-{row_index}"),
                "data": one_record().to_string(),
            });
            if let Some(arn) = target {
                request["datasetTarget"] = json!({
                    "datasetIdentifier": arn,
                    "operationType": operation_type,
                });
            }
            let (status, body) = emulator.send_event(&instance, request).await;

            match expected {
                Expected::PairRefused(sentence) => {
                    assert_eq!(
                        status, 400,
                        "case {case:?}: a pair describing no load expected 400, got {status} \
                         with {body}"
                    );
                    assert_eq!(
                        error_code(&case, &body),
                        "ValidationException",
                        "case {case:?}: expected a ValidationException envelope, got {body}"
                    );
                    let message = message_of(&case, &body);
                    assert_eq!(
                        message, sentence,
                        "case {case:?}: expected {sentence:?}, got {message:?}"
                    );
                }
                Expected::TargetNotFound(sentence) => {
                    assert_eq!(
                        status, 404,
                        "case {case:?}: a target naming no dataset expected 404, got {status} \
                         with {body}"
                    );
                    assert_eq!(
                        error_code(&case, &body),
                        "ResourceNotFoundException",
                        "case {case:?}: expected a ResourceNotFoundException envelope, got {body}"
                    );
                    let message = message_of(&case, &body);
                    assert_eq!(
                        message, sentence,
                        "case {case:?}: expected {sentence:?}, got {message:?}"
                    );
                }
                Expected::Accepted => {
                    assert_eq!(
                        status, 200,
                        "case {case:?}: a pair describing one load expected 200, got {status} \
                         with {body}"
                    );
                    let event_id = event_id_of(&case, &body);
                    recorded += 1;

                    // The accepted send is readable back, and the load it reports is the one
                    // its EVENT TYPE drives: the type that names its own target reports that
                    // dataset and the operation the request asked, and every other type
                    // reports the service's own dataset, which it names not at all.
                    let (status, body) = emulator.get_event(&instance, &event_id).await;
                    assert_eq!(
                        status, 200,
                        "case {case:?}: GetDataIntegrationEvent expected 200, got {status} with \
                         {body}"
                    );
                    let event = event_of(&case, &body);
                    assert_eq!(
                        event.get("eventType").and_then(Value::as_str),
                        Some(event_type),
                        "case {case:?}: the event must report the type it was sent as, got {event}"
                    );
                    let details = event.get("datasetTargetDetails").unwrap_or_else(|| {
                        panic!("case {case:?}: the event reports no dataset load: {event}")
                    });
                    let identifier = details.get("datasetIdentifier").and_then(Value::as_str);
                    if names_own_target {
                        assert_eq!(
                            identifier,
                            target,
                            "case {case:?}: the load must name the dataset the request named, \
                             got {details}"
                        );
                        assert_eq!(
                            details.get("operationType").and_then(Value::as_str),
                            Some(operation_type),
                            "case {case:?}: the load must report the operation the request \
                             asked, got {details}"
                        );
                    } else {
                        assert_eq!(
                            identifier, None,
                            "case {case:?}: a load into a dataset no client addressed names \
                             none, got {details}"
                        );
                        // `APPEND`: the load adds the event's records to the service's own
                        // dataset, the request having named no operation.
                        assert_eq!(
                            details.get("operationType").and_then(Value::as_str),
                            Some(DATA_INTEGRATION_EVENT_DATASET_OPERATION_TYPE_VALUES[0]),
                            "case {case:?}: an entity event's load appends, got {details}"
                        );
                    }
                    assert_eq!(
                        load_status(&case, &event),
                        DATASET_LOAD_STATUS_SUCCEEDED,
                        "case {case:?}: an accepted event's load must reach its terminal \
                         status, got {event}"
                    );
                }
            }

            // Only the accepted sends recorded anything: a refused pair leaves the store
            // exactly as it was, so no hollow event is left behind for a read to report.
            assert_eq!(
                emulator.stored_events(&instance),
                recorded,
                "case {case:?}: only a send describing one load records an event"
            );
        }
    }

    // Exactly one pairing per event type describes a load: the dataset type's own target,
    // and no target at all for each of the others.
    assert_eq!(
        recorded,
        DATA_INTEGRATION_EVENT_TYPE_VALUES.len(),
        "every modelled event type has exactly one accepted pairing in the table"
    );
}
