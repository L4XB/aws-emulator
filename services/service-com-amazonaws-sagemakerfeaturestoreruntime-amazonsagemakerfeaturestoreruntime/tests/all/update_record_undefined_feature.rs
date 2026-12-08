// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the rule EVERY write of this data plane holds a posted
//! record's feature NAMES to: the features a feature group has are the
//! `FeatureDefinitions` the SageMaker control plane recorded with it, so a write naming
//! any other feature is refused rather than stored.
//!
//! The partial write is the one these tests drive — `UpdateRecord`, "Updates one or more
//! feature values for an existing record in the specified feature group"
//! (`smithy_query(query="doc", shape="UpdateRecord")`) — because it is the write that
//! GROWS a stored record, so a name the group does not declare would otherwise become a
//! column of the record that no read of the plane admits exists. The same name is posted
//! through the two whole-record writes (`PutRecord`, `BatchWriteRecord`) in the same
//! cases, so the three write paths are asserted to state ONE rule.
//!
//! What the rows span: which stray name is posted (a word, a near-miss of a declared
//! name, a name only ANOTHER group declares), how many of them, which value member states
//! it, whether it is posted once or twice, what sound values stand beside it, and which
//! feature group the update targets — the refusal names the group the write was made to.
//! The counterpart row is also asserted: a group for which NO schema was recorded has
//! nothing to hold a posted name against, so every name is taken there.
//!
//! Every case goes through the real front door — the multi-service router, the restJson1
//! protocol and the modelled constraint validation — so what is asserted is the wire
//! behaviour a client sees.

use std::sync::Arc;

use serde_json::{json, Value};
use service_common::feature_store_groups::{
    FeatureDefinitionRecord, FeatureGroupDirectory, FeatureGroupRecord,
};
use smithy_server_runtime::{http, MultiServiceRouter};

use service_com_amazonaws_sagemakerfeaturestoreruntime_amazonsagemakerfeaturestoreruntime::EmulatedService;

/// The feature group most rows write to, with the two feature names its definition fixes.
const GROUP: &str = "orders";
const IDENTIFIER_FEATURE: &str = "sku";
const EVENT_TIME_FEATURE: &str = "placed";

/// A SECOND feature group, fixing two OTHER feature names and declaring features the first
/// group does not: no row below can be served by reading one group's schema for another.
const OTHER_GROUP: &str = "sightings";
const OTHER_IDENTIFIER_FEATURE: &str = "event_id";
const OTHER_EVENT_TIME_FEATURE: &str = "seen_at";

/// A THIRD feature group for which the control plane recorded NO `FeatureDefinitions`, so
/// there is no schema to hold a posted name against.
const SCHEMALESS_GROUP: &str = "legacy";

/// The event time every sound record states, well in the future so nothing expires while a
/// case reads it back.
const EVENT_TIME: &str = "2035-01-01T00:00:00Z";

/// The same instant in epoch seconds, the spelling a `Fractional` event-time feature takes
/// ("Fractional: EventTime feature values must be a Unix timestamp in seconds",
/// `EventTimeFeatureName`).
const EVENT_TIME_SECS: &str = "2051222400";

/// The record identifier every case updates.
const IDENTIFIER: &str = "U1";

/// A booted emulator holding this service, with the three feature groups above created.
struct Emulator {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        let emulator = Self { engine, router };
        emulator.create_feature_group(
            GROUP,
            IDENTIFIER_FEATURE,
            EVENT_TIME_FEATURE,
            vec![
                scalar(IDENTIFIER_FEATURE, "String"),
                scalar(EVENT_TIME_FEATURE, "String"),
                scalar("units", "Integral"),
                scalar("ratio", "Fractional"),
                scalar("label", "String"),
                collection("tags", "String", "List"),
            ],
        );
        emulator.create_feature_group(
            OTHER_GROUP,
            OTHER_IDENTIFIER_FEATURE,
            OTHER_EVENT_TIME_FEATURE,
            vec![
                scalar(OTHER_IDENTIFIER_FEATURE, "String"),
                scalar(OTHER_EVENT_TIME_FEATURE, "Fractional"),
                scalar("weight", "Fractional"),
                scalar("colour", "String"),
            ],
        );
        emulator.create_feature_group(
            SCHEMALESS_GROUP,
            IDENTIFIER_FEATURE,
            EVENT_TIME_FEATURE,
            Vec::new(),
        );
        emulator
    }

    /// Create a feature group the way the SageMaker control plane's `CreateFeatureGroup`
    /// does: by registering its definition — the two feature names it fixes and the
    /// `FeatureDefinitions` it was created with — in the ONE shared feature-group directory
    /// this data plane resolves names against.
    fn create_feature_group(
        &self,
        name: &str,
        identifier_feature: &str,
        event_time_feature: &str,
        feature_definitions: Vec<FeatureDefinitionRecord>,
    ) {
        self.engine
            .state::<FeatureGroupDirectory>()
            .lock()
            .register(FeatureGroupRecord {
                name: name.to_owned(),
                arn: format!("arn:aws:sagemaker:us-east-1:123456789012:feature-group/{name}"),
                record_identifier_feature_name: identifier_feature.to_owned(),
                event_time_feature_name: event_time_feature.to_owned(),
                feature_definitions,
                online_store_enabled: true,
                offline_store: None,
                default_ttl_seconds: None,
                creation_failed: false,
            });
    }

    async fn send(&self, method: &str, uri: &str, body: Option<Value>) -> (u16, Value) {
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20240101/us-east-1/sagemaker/aws4_request, \
                 SignedHeaders=host, Signature=0000",
            )
            .header("host", "featurestore-runtime.sagemaker.us-east-1.amazonaws.com")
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

    /// The PARTIAL write: `UpdateRecord` of the record `IDENTIFIER` of `group`.
    async fn update_record(&self, group: &str, features: &Value) -> (u16, Value) {
        self.send(
            "POST",
            &format!("/FeatureGroup/{group}/Record"),
            Some(json!({
                "RecordIdentifierValueAsString": IDENTIFIER,
                "Features": features
            })),
        )
        .await
    }

    /// The whole-record write: `PutRecord` of `record` into `group`.
    async fn put_record(&self, group: &str, record: &Value) -> (u16, Value) {
        self.send(
            "PUT",
            &format!("/FeatureGroup/{group}"),
            Some(json!({ "Record": record })),
        )
        .await
    }

    /// The bulk write: one `BatchWriteRecord` entry carrying `record`.
    async fn batch_write_record(&self, group: &str, record: &Value) -> (u16, Value) {
        self.send(
            "POST",
            "/BatchWriteRecord",
            Some(json!({ "Entries": [{ "FeatureGroupName": group, "Record": record }] })),
        )
        .await
    }

    /// The `(FeatureName, value)` pairs `GetRecord` serves for `IDENTIFIER` of `group`,
    /// empty for a record the store does not hold.
    async fn served_record(&self, group: &str) -> Vec<(String, Value)> {
        let (status, body) = self
            .send(
                "GET",
                &format!("/FeatureGroup/{group}?RecordIdentifierValueAsString={IDENTIFIER}"),
                None,
            )
            .await;
        if status != 200 {
            return Vec::new();
        }
        body.get("Record")
            .and_then(Value::as_array)
            .map(|record| {
                record
                    .iter()
                    .map(|held| {
                        let name = held["FeatureName"].as_str().unwrap_or_default().to_owned();
                        let value = held
                            .get("ValueAsString")
                            .or_else(|| held.get("ValueAsStringList"))
                            .cloned()
                            .unwrap_or(Value::Null);
                        (name, value)
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The value the served record of `group` holds for `name`, or `Value::Null` for one it
    /// holds no value for.
    async fn served_value(&self, group: &str, name: &str) -> Value {
        self.served_record(group)
            .await
            .into_iter()
            .find(|(held, _)| held == name)
            .map(|(_, value)| value)
            .unwrap_or(Value::Null)
    }

    /// Seed the record every case updates, in each of the three groups.
    async fn seed(&self) {
        for (group, record) in [
            (GROUP, sound_record()),
            (OTHER_GROUP, other_sound_record()),
            (SCHEMALESS_GROUP, schemaless_sound_record()),
        ] {
            let (status, body) = self.put_record(group, &record).await;
            assert_eq!(
                status, 200,
                "seeding {group}: expected the record to be stored, got {status} with body \
                 {body:?}"
            );
        }
    }
}

/// One `FeatureDefinition` of a group's schema holding ONE value of `feature_type`.
fn scalar(name: &str, feature_type: &str) -> FeatureDefinitionRecord {
    FeatureDefinitionRecord {
        feature_name: name.to_owned(),
        feature_type: feature_type.to_owned(),
        collection_type: None,
    }
}

/// One `FeatureDefinition` of a group's schema holding a COLLECTION of `feature_type`
/// values.
fn collection(name: &str, feature_type: &str, collection_type: &str) -> FeatureDefinitionRecord {
    FeatureDefinitionRecord {
        feature_name: name.to_owned(),
        feature_type: feature_type.to_owned(),
        collection_type: Some(collection_type.to_owned()),
    }
}

/// One `FeatureValue` whose value is in `ValueAsString`.
fn feature(name: &str, value: &str) -> Value {
    json!({ "FeatureName": name, "ValueAsString": value })
}

/// One `FeatureValue` whose value is in `ValueAsStringList`.
fn list_feature(name: &str, values: &[&str]) -> Value {
    json!({ "FeatureName": name, "ValueAsStringList": values })
}

/// A record of [`GROUP`] every feature of which the group declares.
fn sound_record() -> Value {
    json!([
        feature(IDENTIFIER_FEATURE, IDENTIFIER),
        feature(EVENT_TIME_FEATURE, EVENT_TIME),
        feature("units", "3"),
        feature("label", "gold")
    ])
}

/// A record of [`OTHER_GROUP`], whose event-time feature is declared `Fractional`.
fn other_sound_record() -> Value {
    json!([
        feature(OTHER_IDENTIFIER_FEATURE, IDENTIFIER),
        feature(OTHER_EVENT_TIME_FEATURE, EVENT_TIME_SECS),
        feature("weight", "1.5")
    ])
}

/// A record of [`SCHEMALESS_GROUP`], which declares nothing beyond the two names its
/// definition fixes.
fn schemaless_sound_record() -> Value {
    json!([
        feature(IDENTIFIER_FEATURE, IDENTIFIER),
        feature(EVENT_TIME_FEATURE, EVENT_TIME),
        feature("label", "gold")
    ])
}

/// The two key features of `group`, which a whole-record write states beside the features
/// under test (`PutRecord` and `BatchWriteRecord` refuse a record that states neither).
fn key_features(group: &str) -> Vec<Value> {
    if group == OTHER_GROUP {
        vec![
            feature(OTHER_IDENTIFIER_FEATURE, IDENTIFIER),
            feature(OTHER_EVENT_TIME_FEATURE, EVENT_TIME_SECS),
        ]
    } else {
        vec![
            feature(IDENTIFIER_FEATURE, IDENTIFIER),
            feature(EVENT_TIME_FEATURE, EVENT_TIME),
        ]
    }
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

/// The message an error response carries.
fn error_message(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// The `(ErrorCode, ErrorMessage)` pairs a `BatchWriteRecord` response reports.
fn reported_errors(body: &Value) -> Vec<(String, String)> {
    body.get("Errors")
        .and_then(Value::as_array)
        .map(|errors| {
            errors
                .iter()
                .map(|error| {
                    (
                        error["ErrorCode"].as_str().unwrap_or_default().to_owned(),
                        error["ErrorMessage"].as_str().unwrap_or_default().to_owned(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The statement a write naming a feature its group's schema does not declare earns, naming
/// the feature group the write was made to.
///
/// The wording is the data plane's one statement of this rule
/// (`crate::state::record_schema::undefined_features`), which the whole-record writes of the
/// crate already answer.
fn undefined_features(group: &str) -> String {
    format!(
        "Validation Error: Provided values for Feature(s) contain invalid entries which \
         don't exist in FeatureGroup [{group}]."
    )
}

/// One row of the stray-name table: the case, the feature group the update targets, the
/// `Features` it posts, and the names no store may end up holding a value under.
type StrayCase<'a> = (&'a str, &'a str, Value, Vec<&'a str>);

/// The class the rule spans: which stray name is posted, how many, in which value member,
/// how often, what stands beside it, and which group the update targets.
fn stray_rows() -> Vec<StrayCase<'static>> {
    vec![
        (
            "a stray scalar name on its own",
            GROUP,
            json!([feature("colour", "teal")]),
            vec!["colour"],
        ),
        (
            "a stray name beside a value of a declared feature",
            GROUP,
            json!([feature("label", "silver"), feature("colour", "teal")]),
            vec!["colour"],
        ),
        (
            "two stray names",
            GROUP,
            json!([feature("colour", "teal"), feature("size", "XL")]),
            vec!["colour", "size"],
        ),
        (
            // The member a value is stated in is a property of the feature, so a name no
            // feature of the group belongs to is refused for the name, whichever member
            // carries its value.
            "a stray name stated as a list",
            GROUP,
            json!([list_feature("colour", &["teal", "blue"])]),
            vec!["colour"],
        ),
        (
            // A repeated name states the stray twice; it is still one name the group does
            // not declare.
            "the same stray name posted twice",
            GROUP,
            json!([feature("colour", "teal"), feature("colour", "blue")]),
            vec!["colour"],
        ),
        (
            "a near-miss of a declared feature name",
            GROUP,
            json!([feature("labels", "gold")]),
            vec!["labels"],
        ),
        (
            // `weight` is a feature of the OTHER group: a record is held against the group
            // it is written to, so a name another group declares is no name of this one.
            "a name only the other group declares",
            GROUP,
            json!([feature("weight", "1.5")]),
            vec!["weight"],
        ),
        (
            "a stray name beside both key features of the group",
            GROUP,
            json!([
                feature(IDENTIFIER_FEATURE, IDENTIFIER),
                feature(EVENT_TIME_FEATURE, EVENT_TIME),
                feature("colour", "teal")
            ]),
            vec!["colour"],
        ),
        (
            // The refusal names the group the write was made to, so the same reading of the
            // OTHER group's schema reports that group.
            "a name only the first group declares, posted to the other group",
            OTHER_GROUP,
            json!([feature("label", "gold")]),
            vec!["label"],
        ),
        (
            "a stray name posted to the other group",
            OTHER_GROUP,
            json!([feature("units", "3")]),
            vec!["units"],
        ),
    ]
}

#[tokio::test]
async fn an_update_naming_a_feature_the_groups_schema_does_not_declare_is_refused() {
    for (case, group, features, stray_names) in stray_rows() {
        let emulator = Emulator::new();
        emulator.seed().await;
        let before = emulator.served_record(group).await;

        let (status, body) = emulator.update_record(group, &features).await;
        let code = error_code(&body);
        let text = error_message(&body);
        assert_eq!(
            (status, code.as_str(), text.as_str()),
            (400, "ValidationError", undefined_features(group).as_str()),
            "case {case:?}: expected HTTP 400 ValidationError stating the rule, got {status} \
             {code:?} with message {text:?}"
        );

        let after = emulator.served_record(group).await;
        assert_eq!(
            after, before,
            "case {case:?}: expected the refused update to leave the record as it was \
             ({before:?}), got {after:?}"
        );
        for name in stray_names {
            let served = emulator.served_value(group, name).await;
            assert_eq!(
                served,
                Value::Null,
                "case {case:?}: expected the store to hold no value under {name:?}, got \
                 {served:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_same_undeclared_name_is_refused_by_every_write_of_the_plane() {
    for (case, group, features, _) in stray_rows() {
        let emulator = Emulator::new();
        emulator.seed().await;
        let expected = undefined_features(group);

        // The whole-record write: the same names, with the two features the group requires
        // stated so the only rule left to break is this one.
        let mut record = key_features(group);
        for posted in features.as_array().expect("the posted features") {
            let name = posted["FeatureName"].as_str().expect("a feature name");
            if record
                .iter()
                .all(|held| held["FeatureName"].as_str() != Some(name))
            {
                record.push(posted.clone());
            }
        }
        let record = Value::Array(record);

        let (status, body) = emulator.put_record(group, &record).await;
        let code = error_code(&body);
        let text = error_message(&body);
        assert_eq!(
            (status, code.as_str(), text.as_str()),
            (400, "ValidationError", expected.as_str()),
            "case {case:?}: expected PutRecord to state the same rule, got {status} {code:?} \
             with message {text:?}"
        );

        // The bulk write reports it as that one entry's failure, with the rest of the batch
        // written — the same statement, carried per entry.
        let (status, body) = emulator.batch_write_record(group, &record).await;
        let errors = reported_errors(&body);
        assert_eq!(
            (status, errors.as_slice()),
            (
                200,
                [("ValidationError".to_owned(), expected.clone())].as_slice()
            ),
            "case {case:?}: expected BatchWriteRecord to report the same rule for the entry, \
             got {status} with body {body:?}"
        );

        // And the partial write, which is what this file is about.
        let (status, body) = emulator.update_record(group, &features).await;
        let code = error_code(&body);
        let text = error_message(&body);
        assert_eq!(
            (status, code.as_str(), text.as_str()),
            (400, "ValidationError", expected.as_str()),
            "case {case:?}: expected UpdateRecord to state the same rule, got {status} \
             {code:?} with message {text:?}"
        );
    }
}

/// One row of the accepted table: the case, the group, the `Features` posted, and the
/// `(name, value)` pairs the record must hold afterwards.
type AcceptedCase<'a> = (&'a str, &'a str, Value, Vec<(&'a str, Value)>);

#[tokio::test]
async fn an_update_naming_only_features_the_group_holds_is_applied() {
    let rows: Vec<AcceptedCase> = vec![
        (
            "a declared feature the record already carries",
            GROUP,
            json!([feature("label", "silver")]),
            vec![("label", json!("silver")), ("units", json!("3"))],
        ),
        (
            // The one write of this plane that GROWS a record still grows it — by a column
            // the group DECLARES.
            "a declared feature the record does not carry yet",
            GROUP,
            json!([feature("ratio", "-0.125")]),
            vec![("ratio", json!("-0.125")), ("label", json!("gold"))],
        ),
        (
            "a declared collection feature the record does not carry yet",
            GROUP,
            json!([list_feature("tags", &["new", "eu"])]),
            vec![("tags", json!(["new", "eu"]))],
        ),
        (
            "a declared feature of the other group",
            OTHER_GROUP,
            json!([feature("colour", "teal")]),
            vec![("colour", json!("teal")), ("weight", json!("1.5"))],
        ),
        (
            // Where the control plane recorded NO `FeatureDefinitions` there is nothing to
            // hold a posted name against, so the name is taken — the same reading of an
            // empty schema a whole-record write makes.
            "a name nothing declares, in a group with no recorded schema",
            SCHEMALESS_GROUP,
            json!([feature("colour", "teal")]),
            vec![("colour", json!("teal")), ("label", json!("gold"))],
        ),
    ];

    for (case, group, features, expected) in rows {
        let emulator = Emulator::new();
        emulator.seed().await;

        let (status, body) = emulator.update_record(group, &features).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the update to be applied, got {status} with body {body:?}"
        );
        for (name, want) in expected {
            let actual = emulator.served_value(group, name).await;
            assert_eq!(
                actual, want,
                "case {case:?}: expected {name} to hold {want:?}, got {actual:?}"
            );
        }
    }
}
