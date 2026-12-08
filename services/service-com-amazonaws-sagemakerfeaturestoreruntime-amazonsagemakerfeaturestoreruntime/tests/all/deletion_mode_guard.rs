// SPDX-License-Identifier: CC0-1.0

//! The `DeletionMode` guard, read through the crate's ONE "value outside the modelled
//! enum" lookup — the same lookup every `TargetStores` guard of this data plane reads.
//!
//! The rule both guards state: an enum-typed wire member arrives as a plain string, and a
//! value the model's value list does not declare is refused with a 400 rather than read as
//! "not the value I compare against" — so a typo can never silently turn a `HardDelete`
//! into a tombstone or a write into a no-op success. This suite asserts that one rule over
//! both members, from the operation each was stated in before the two statements were
//! joined: `DeletionMode` (`DeleteRecord`) and `TargetStores` (`PutRecord` and
//! `DeleteRecord`).
//!
//! Nothing a client sees changes: the declared values of `DeletionMode` are served exactly
//! as before — the ordering decision included — which the first table here pins.

use std::sync::Arc;

use serde_json::{json, Value};
use service_common::feature_store_groups::{FeatureGroupDirectory, FeatureGroupRecord};
use smithy_server_runtime::{http, MultiServiceRouter};

use service_com_amazonaws_sagemakerfeaturestoreruntime_amazonsagemakerfeaturestoreruntime::EmulatedService;

/// The feature group every case works in, and the two feature names its definition fixes.
const GROUP: &str = "customers";
const IDENTIFIER_FEATURE: &str = "record_id";
const EVENT_TIME_FEATURE: &str = "event_time";

/// The record each case seeds, and the event time it is seeded at.
const RECORD: &str = "R1";
const SEEDED_EVENT_TIME: &str = "2026-10-23T18:20:13Z";
/// The same instant one day later, and one day earlier.
const LATER_EVENT_TIME: &str = "2026-10-24T18:20:13Z";
const OLDER_EVENT_TIME: &str = "2026-10-22T18:20:13Z";

/// The values the model's `DeletionMode` enum declares, and the model's `TargetStore`
/// ones.
///
/// Sources: `smithy_query(query="shape", shape="DeletionMode")` and
/// `smithy_query(query="shape", shape="TargetStore")` on this crate's `smithy-model/` —
/// rendered as `DELETION_MODE_VALUES` and `TARGET_STORE_VALUES` in
/// `ops::types::shared_types`.
const DELETION_MODES: [&str; 2] = ["SoftDelete", "HardDelete"];
const TARGET_STORES: [&str; 2] = ["OnlineStore", "OfflineStore"];

/// A booted emulator holding this service only.
struct Emulator {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
}

impl Emulator {
    /// A booted emulator with [`GROUP`] already created and [`RECORD`] ingested at
    /// [`SEEDED_EVENT_TIME`], so every case below reaches the guard with a record standing
    /// behind it.
    async fn seeded() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        let emulator = Self { engine, router };
        emulator.create_feature_group(GROUP);
        let (status, body) = emulator
            .put_record(json!({ "Record": [
                feature(IDENTIFIER_FEATURE, RECORD),
                feature(EVENT_TIME_FEATURE, SEEDED_EVENT_TIME),
                feature("feature_a", "original")
            ] }))
            .await;
        assert_eq!(
            status, 200,
            "the seeding PutRecord must be served, got {status} with {body:?}"
        );
        emulator
    }

    /// Create a feature group with an OnlineStore, the way the SageMaker control plane's
    /// `CreateFeatureGroup` does: by registering its definition in the ONE shared
    /// feature-group directory this data plane resolves names against.
    fn create_feature_group(&self, name: &str) {
        self.engine
            .state::<FeatureGroupDirectory>()
            .lock()
            .register(FeatureGroupRecord {
                name: name.to_owned(),
                arn: format!("arn:aws:sagemaker:us-east-1:000000000000:feature-group/{name}"),
                record_identifier_feature_name: IDENTIFIER_FEATURE.to_owned(),
                event_time_feature_name: EVENT_TIME_FEATURE.to_owned(),
                // No `FeatureDefinitions` are recorded for this group: the rule this suite
                // asserts holds whatever schema it declares.
                feature_definitions: Vec::new(),
                online_store_enabled: true,
                // Online-only: no offline store to replicate into.
                offline_store: None,
                default_ttl_seconds: None,
                creation_failed: false,
            });
    }

    /// Send one request and return its status and parsed JSON body.
    async fn send(&self, method: &str, uri: &str, body: Option<Value>) -> (u16, Value) {
        // The SigV4 credential scope is how the router picks the claiming service: the
        // 4th field is this service's signing name.
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20240101/us-east-1/sagemaker/\
                 aws4_request, SignedHeaders=host, Signature=0000",
            )
            .header(
                "host",
                "featurestore-runtime.sagemaker.us-east-1.amazonaws.com",
            )
            .header("content-type", "application/json")
            .body(
                body.map(|value| bytes::Bytes::from(value.to_string()))
                    .unwrap_or_default(),
            )
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = serde_json::from_slice::<Value>(response.body()).unwrap_or(Value::Null);
        (status, parsed)
    }

    /// `PutRecord` against [`GROUP`], with whatever body the row states.
    async fn put_record(&self, body: Value) -> (u16, Value) {
        self.send("PUT", &format!("/FeatureGroup/{GROUP}"), Some(body))
            .await
    }

    /// `DeleteRecord` against [`GROUP`], with whatever query the row states.
    async fn delete_record(&self, query: &str) -> (u16, Value) {
        self.send("DELETE", &format!("/FeatureGroup/{GROUP}?{query}"), None)
            .await
    }

    /// Whether `GetRecord` still serves [`RECORD`] — false for a record this data plane
    /// removed and for one it left a tombstone for, which is what a deletion that OCCURRED
    /// leaves behind either way.
    async fn record_is_served(&self) -> bool {
        let (_, body) = self
            .send(
                "GET",
                &format!("/FeatureGroup/{GROUP}?RecordIdentifierValueAsString={RECORD}"),
                None,
            )
            .await;
        body.get("Record")
            .and_then(Value::as_array)
            .is_some_and(|features| !features.is_empty())
    }
}

/// One `FeatureValue` with a scalar value.
fn feature(name: &str, value: &str) -> Value {
    json!({ "FeatureName": name, "ValueAsString": value })
}

/// The wire error code of an error response: restJson1 carries it as the body's `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// Whether `code` is one of the two 400 client-refusal codes this emulator answers: the
/// boundary validator's synthetic `ValidationException` or this service's own modelled
/// `ValidationError`.
fn is_client_refusal(code: &str) -> bool {
    matches!(code, "ValidationError" | "ValidationException")
}

/// The `DeletionMode` values the guard REFUSES, spanning the FORM an undeclared value
/// takes: a truncation of a declared value, a case variant, a declared value with a
/// suffix, a value of another enum of this service, and the empty string.
///
/// (case, the value the request carries)
fn undeclared_modes() -> Vec<(&'static str, &'static str)> {
    vec![
        ("a truncation of a declared value", "Hard"),
        ("a lowercase spelling", "harddelete"),
        ("an uppercase spelling", "SOFTDELETE"),
        ("a declared value with a suffix", "HardDeleted"),
        ("a value of another enum of this service", "OnlineStore"),
        ("the empty value", ""),
    ]
}

/// The crate's ONE statement of the `DeletionMode` guard, read directly: the lookup
/// `DeleteRecord` reads the member through.
///
/// Over the wire the framework's boundary validator refuses an undeclared enum value
/// before any handler runs, so this is where the handler's own guard — and the single
/// wording it states — is observable at all.
#[test]
fn the_one_deletion_mode_guard_admits_the_declared_values_and_names_any_other() {
    use service_com_amazonaws_sagemakerfeaturestoreruntime_amazonsagemakerfeaturestoreruntime::state::undeclared_deletion_mode;

    let absent = undeclared_deletion_mode(None);
    assert!(
        absent.is_none(),
        "case \"no DeletionMode at all\": expected the guard to admit an absent member, got \
         {absent:?}"
    );
    for mode in DELETION_MODES {
        let stated = undeclared_deletion_mode(Some(mode));
        assert!(
            stated.is_none(),
            "case {mode:?}: expected the guard to admit the declared value, got {stated:?}"
        );
    }

    for (case, mode) in undeclared_modes() {
        let stated = undeclared_deletion_mode(Some(mode)).unwrap_or_default();
        // One wording, the same shape the sibling guards state: the member, the value the
        // request supplied and the values the enum declares, so a client reads which value
        // was refused and what it may send instead.
        assert!(
            stated.starts_with("DeletionMode: ")
                && stated.contains(&format!("'{mode}'"))
                && DELETION_MODES.iter().all(|value| stated.contains(value)),
            "case {case:?}: expected the guard to state the DeletionMode member, the value \
             {mode:?} and the declared values {DELETION_MODES:?}, got {stated:?}"
        );
    }
}

/// Every declared `DeletionMode`, end to end: the value is admitted and the deletion is
/// decided exactly as the operation's own rule says — the deletion occurs for an
/// `EventTime` at or after the record's, a `SoftDelete` older than the record leaves it
/// standing, and a `HardDelete` older than the record answers 400.
///
/// The rows span the declared values and the absent member, crossed with the ordering, so
/// moving the guard is shown to change no answer this operation gives.
#[tokio::test]
async fn delete_record_serves_every_declared_deletion_mode() {
    // (case, the DeletionMode the request carries, its EventTime, the status, whether
    // GetRecord still serves the record afterwards)
    let rows: Vec<(&str, Option<&str>, &str, u16, bool)> = vec![
        (
            "no DeletionMode at all, at the record's own event time",
            None,
            SEEDED_EVENT_TIME,
            200,
            false,
        ),
        (
            "no DeletionMode at all, older than the record",
            None,
            OLDER_EVENT_TIME,
            200,
            true,
        ),
        (
            "SoftDelete at a later event time",
            Some("SoftDelete"),
            LATER_EVENT_TIME,
            200,
            false,
        ),
        (
            "SoftDelete older than the record",
            Some("SoftDelete"),
            OLDER_EVENT_TIME,
            200,
            true,
        ),
        (
            "HardDelete at the record's own event time",
            Some("HardDelete"),
            SEEDED_EVENT_TIME,
            200,
            false,
        ),
        (
            "HardDelete at a later event time",
            Some("HardDelete"),
            LATER_EVENT_TIME,
            200,
            false,
        ),
        (
            "HardDelete older than the record",
            Some("HardDelete"),
            OLDER_EVENT_TIME,
            400,
            true,
        ),
    ];

    for (case, mode, event_time, expected_status, still_served) in rows {
        let emulator = Emulator::seeded().await;
        let query = format!(
            "RecordIdentifierValueAsString={RECORD}&EventTime={event_time}{}",
            mode.map(|mode| format!("&DeletionMode={mode}"))
                .unwrap_or_default()
        );
        let (status, body) = emulator.delete_record(&query).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status} with {body:?}"
        );
        let served = emulator.record_is_served().await;
        assert_eq!(
            served, still_served,
            "case {case:?}: expected the record to be served afterwards = {still_served}, \
             got {served}"
        );
    }
}

/// Both enum-typed members `DeleteRecord` guards, and the sibling write that guards the
/// same `TargetStores` list, refused through the one lookup: a value the model's value
/// list does not declare is a 400 client refusal, whichever member carried it and
/// whichever operation it reached, and nothing is written.
#[tokio::test]
async fn each_enum_member_of_a_write_refuses_an_undeclared_value_through_the_one_lookup() {
    // The `DeletionMode` member, through the operation its guard used to be written out
    // in.
    for (case, mode) in undeclared_modes() {
        let emulator = Emulator::seeded().await;
        let query = format!(
            "RecordIdentifierValueAsString={RECORD}&EventTime={LATER_EVENT_TIME}\
             &DeletionMode={mode}"
        );
        let (status, body) = emulator.delete_record(&query).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for a DeletionMode the DeletionMode enum does \
             not declare, got {status} with {body:?}"
        );
        let code = error_code(&body);
        assert!(
            is_client_refusal(&code),
            "case {case:?}: expected a client refusal code, got {code:?} with {body:?}"
        );
        // The deletion did not occur: a refused request writes nothing, so the record the
        // caller asked to delete still stands.
        let served = emulator.record_is_served().await;
        assert!(
            served,
            "case {case:?}: expected the refused deletion to leave the record standing, got \
             a record GetRecord no longer serves"
        );
    }

    // The `TargetStores` member, through the two writes that carry it differently — one
    // query-bound, one in the body — reading the SAME lookup.
    for (case, store) in [
        ("a truncation of a declared value", "Online"),
        ("a lowercase spelling", "onlinestore"),
        ("a value of another enum of this service", "SoftDelete"),
    ] {
        let emulator = Emulator::seeded().await;
        let (status, body) = emulator
            .delete_record(&format!(
                "RecordIdentifierValueAsString={RECORD}&EventTime={LATER_EVENT_TIME}\
                 &TargetStores={store}"
            ))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}/DeleteRecord: expected HTTP 400 for a TargetStores value the \
             TargetStore enum does not declare, got {status} with {body:?}"
        );
        let code = error_code(&body);
        assert!(
            is_client_refusal(&code),
            "case {case:?}/DeleteRecord: expected a client refusal code, got {code:?} with \
             {body:?}"
        );

        let (status, body) = emulator
            .put_record(json!({
                "Record": [
                    feature(IDENTIFIER_FEATURE, RECORD),
                    feature(EVENT_TIME_FEATURE, LATER_EVENT_TIME)
                ],
                "TargetStores": [store]
            }))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}/PutRecord: expected HTTP 400 for a TargetStores value the \
             TargetStore enum does not declare, got {status} with {body:?}"
        );
        let code = error_code(&body);
        assert!(
            is_client_refusal(&code),
            "case {case:?}/PutRecord: expected a client refusal code, got {code:?} with \
             {body:?}"
        );
        assert!(
            TARGET_STORES.iter().all(|value| value != &store),
            "case {case:?}: the row's value must be one the TargetStore enum does not \
             declare, got {store:?} among {TARGET_STORES:?}"
        );

        // Neither refused write touched the record: it still stands, as it was seeded.
        let served = emulator.record_is_served().await;
        assert!(
            served,
            "case {case:?}: expected the refused writes to leave the record standing, got a \
             record GetRecord no longer serves"
        );
    }
}
