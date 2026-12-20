// SPDX-License-Identifier: CC0-1.0

//! The RESOLUTION Amazon Textract's control-plane reads report their instants at, over the
//! wire (`awsJson1_1`, `POST /` with `X-Amz-Target: Textract.<Operation>`).
//!
//! Every timestamp member of this API targets `com.amazonaws.textract#DateTime`, a plain
//! `timestamp` with no `@timestampFormat` override (`smithy_query(query="shape",
//! shape="DateTime")`), so `awsJson1_1` carries one as a JSON number of seconds since the
//! epoch whose fractional part is the sub-second remainder — and an AWS timestamp states
//! that remainder down to the MILLISECOND and no finer.
//!
//! RULE: whatever remainder the clock a record was stamped from read, every instant a read
//! reports is the whole millisecond that instant FALLS IN, so the epoch-seconds number on
//! the wire carries at most three fractional digits.
//!
//! The table below asserts that rule over the sub-second remainders a clock can hand over,
//! across every control-plane read path that reports an instant — projects, blueprints
//! (versioned and not), adapters and adapter versions, read singly and through their
//! listings — against instants PLANTED in the store, so each member is checked against the
//! stored instant it projects rather than against whatever the host clock happened to read.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_textract_textract::state;
use service_com_amazonaws_textract_textract::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The most fractional digits the epoch-seconds number of a reported instant may carry:
/// millisecond resolution.
const MAX_FRACTIONAL_DIGITS: usize = 3;

/// Nanoseconds in one millisecond.
const NANOS_PER_MILLISECOND: u64 = 1_000_000;

/// The whole second every planted instant below is offset from.
const BASE_SECONDS: u64 = 1_700_000_000;

/// The emulator with this one service mounted, plus the engine its store lives in.
fn harness() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("Textract.{operation}"))
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice::<Value>(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

fn string_member(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// An instant `offset` seconds after [`BASE_SECONDS`], carrying `remainder_nanos` of
/// sub-second remainder.
fn at(offset: u64, remainder_nanos: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(BASE_SECONDS + offset) + Duration::from_nanos(remainder_nanos)
}

/// The epoch MILLISECONDS a reported instant must report `at` as: its whole second and the
/// whole millisecond it falls in.
fn expected_millis(at: SystemTime) -> i64 {
    let since_epoch = at.duration_since(UNIX_EPOCH).expect("an instant after the epoch");
    i64::try_from(since_epoch.as_millis()).expect("an instant inside the epoch-millis range")
}

/// The epoch milliseconds the JSON number `value` names, as a client reading this response
/// into a millisecond-resolution type would.
fn reported_millis(value: f64) -> i64 {
    (value * 1_000.0).round() as i64
}

/// How many fractional digits the rendered number `rendered` carries.
fn fractional_digits(rendered: &str) -> usize {
    rendered
        .split_once('.')
        .map_or(0, |(_whole, fraction)| fraction.len())
}

/// Where in a response body the instants under test sit: on the body itself, or on the one
/// entry of a listing whose `id` member carries `value`.
enum Carrier {
    Body,
    Entry {
        list: &'static str,
        id: &'static str,
        value: String,
    },
}

/// One control-plane read, and the stored instants each of its timestamp members projects.
struct ReadPath {
    label: String,
    operation: &'static str,
    request: Value,
    carrier: Carrier,
    expected: Vec<(&'static str, SystemTime)>,
}

/// The resources these reads are taken over.
struct Planted {
    project_arn: String,
    bare_blueprint_arn: String,
    versioned_blueprint_arn: String,
    adapter_id: String,
}

/// An `ExtractionConfiguration`, which `CreateProject` requires along with its three
/// required members (`smithy_query(query="shape", shape="ExtractionConfiguration")`).
fn extraction() -> Value {
    json!({
        "BoundingBox": { "State": "ENABLED" },
        "Granularity": { "Types": ["PAGE", "LINE"] },
        "OutputFormat": {
            "AdditionalFileFormat": { "State": "DISABLED" },
            "TextFormat": { "Types": ["PLAIN_TEXT"] },
        },
    })
}

/// A blueprint schema naming one field, the form `CreateBlueprint` accepts.
fn schema() -> String {
    json!({ "class": "document", "properties": { "InvoiceNumber": { "type": "string" } } })
        .to_string()
}

/// Create one project, two blueprints (one of them versioned) and one adapter carrying one
/// version, through the wire the same way a caller would.
async fn plant(router: &MultiServiceRouter, case: &str) -> Planted {
    let (status, body) = call(
        router,
        "CreateProject",
        &json!({ "ProjectName": "instant-precision", "ExtractionConfiguration": extraction() }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateProject, got {status} with {body}"
    );
    let project_arn = string_member(&body, "ProjectArn");

    let mut blueprint_arns = Vec::new();
    for name in ["bare-blueprint", "versioned-blueprint"] {
        let (status, body) = call(
            router,
            "CreateBlueprint",
            &json!({ "BlueprintName": name, "Schema": schema() }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateBlueprint for {name:?}, \
             got {status} with {body}"
        );
        blueprint_arns.push(string_member(&body, "BlueprintArn"));
    }
    let versioned_blueprint_arn = blueprint_arns.pop().expect("the versioned blueprint");
    let bare_blueprint_arn = blueprint_arns.pop().expect("the unversioned blueprint");

    let (status, body) = call(
        router,
        "CreateBlueprintVersion",
        &json!({ "BlueprintArn": versioned_blueprint_arn.clone() }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateBlueprintVersion, got {status} with {body}"
    );

    let (status, body) = call(
        router,
        "CreateAdapter",
        &json!({ "AdapterName": "instant-precision-adapter", "FeatureTypes": ["QUERIES"] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateAdapter, got {status} with {body}"
    );

    Planted {
        project_arn,
        bare_blueprint_arn,
        versioned_blueprint_arn,
        adapter_id: string_member(&body, "AdapterId"),
    }
}

/// Stamp every planted record with an instant carrying `remainder_nanos`, and give the
/// adapter a version stamped the same way.
///
/// Each record's instants sit a minute apart, so a member that reported another record's
/// instant — or its sibling member's — would be caught rather than pass.
fn stamp(engine: &engine::InMemoryEngine, planted: &Planted, remainder_nanos: u64) {
    let store = state::service_state(engine).expect("the textract store");
    let mut store = store.lock();

    let project = store
        .project_by_arn_mut(&planted.project_arn)
        .expect("the planted project");
    project.created_at = at(0, remainder_nanos);
    project.last_modified_at = at(60, remainder_nanos);

    let bare = store
        .blueprint_by_arn_mut(&planted.bare_blueprint_arn)
        .expect("the planted unversioned blueprint");
    bare.created_at = at(120, remainder_nanos);
    bare.last_modified_at = at(180, remainder_nanos);

    let versioned = store
        .blueprint_by_arn_mut(&planted.versioned_blueprint_arn)
        .expect("the planted versioned blueprint");
    versioned.created_at = at(240, remainder_nanos);
    versioned.last_modified_at = at(300, remainder_nanos);
    for version in versioned.versions.values_mut() {
        version.created_at = at(360, remainder_nanos);
    }

    let adapter = store
        .adapters
        .get_mut(&planted.adapter_id)
        .expect("the planted adapter");
    adapter.created_at = at(420, remainder_nanos);
    let feature_types = adapter.feature_types.clone();
    adapter.versions.insert(
        "1".to_string(),
        state::AdapterVersionRecord {
            adapter_id: planted.adapter_id.clone(),
            adapter_version: "1".to_string(),
            created_at: at(480, remainder_nanos),
            feature_types,
            settles_at: at(480, remainder_nanos),
            settled_status: "ACTIVE".to_string(),
            settled_status_message: None,
        },
    );
}

/// Every control-plane read that reports an instant, with the stored instant each of its
/// timestamp members projects.
fn read_paths(planted: &Planted, remainder_nanos: u64) -> Vec<ReadPath> {
    vec![
        ReadPath {
            label: "GetProject".to_string(),
            operation: "GetProject",
            request: json!({ "ProjectArn": planted.project_arn.clone() }),
            carrier: Carrier::Body,
            expected: vec![
                ("CreationTime", at(0, remainder_nanos)),
                ("LastModifiedTime", at(60, remainder_nanos)),
            ],
        },
        ReadPath {
            label: "ListProjects".to_string(),
            operation: "ListProjects",
            request: json!({}),
            carrier: Carrier::Entry {
                list: "Projects",
                id: "ProjectArn",
                value: planted.project_arn.clone(),
            },
            expected: vec![
                ("CreationTime", at(0, remainder_nanos)),
                ("LastModifiedTime", at(60, remainder_nanos)),
            ],
        },
        ReadPath {
            label: "GetBlueprint of a blueprint with no version".to_string(),
            operation: "GetBlueprint",
            request: json!({ "BlueprintArn": planted.bare_blueprint_arn.clone() }),
            carrier: Carrier::Body,
            expected: vec![
                ("CreationTime", at(120, remainder_nanos)),
                ("LastModifiedTime", at(180, remainder_nanos)),
            ],
        },
        ReadPath {
            // With no version named AWS returns the latest state of the blueprint — its own
            // live record, which an update replaces — so the instants reported are the
            // blueprint's own, at the number of the latest cut.
            label: "GetBlueprint of a versioned blueprint".to_string(),
            operation: "GetBlueprint",
            request: json!({ "BlueprintArn": planted.versioned_blueprint_arn.clone() }),
            carrier: Carrier::Body,
            expected: vec![
                ("CreationTime", at(240, remainder_nanos)),
                ("LastModifiedTime", at(300, remainder_nanos)),
            ],
        },
        ReadPath {
            // A pinned version is the immutable cut, so it reports when that cut was taken.
            label: "GetBlueprint of a pinned version".to_string(),
            operation: "GetBlueprint",
            request: json!({
                "BlueprintArn": planted.versioned_blueprint_arn.clone(),
                "BlueprintVersion": "1",
            }),
            carrier: Carrier::Body,
            expected: vec![
                ("CreationTime", at(240, remainder_nanos)),
                ("LastModifiedTime", at(360, remainder_nanos)),
            ],
        },
        ReadPath {
            label: "ListBlueprints".to_string(),
            operation: "ListBlueprints",
            request: json!({}),
            carrier: Carrier::Entry {
                list: "Blueprints",
                id: "BlueprintArn",
                value: planted.versioned_blueprint_arn.clone(),
            },
            expected: vec![
                ("CreationTime", at(240, remainder_nanos)),
                ("LastModifiedTime", at(300, remainder_nanos)),
            ],
        },
        ReadPath {
            label: "GetAdapter".to_string(),
            operation: "GetAdapter",
            request: json!({ "AdapterId": planted.adapter_id.clone() }),
            carrier: Carrier::Body,
            expected: vec![("CreationTime", at(420, remainder_nanos))],
        },
        ReadPath {
            label: "ListAdapters".to_string(),
            operation: "ListAdapters",
            request: json!({}),
            carrier: Carrier::Entry {
                list: "Adapters",
                id: "AdapterId",
                value: planted.adapter_id.clone(),
            },
            expected: vec![("CreationTime", at(420, remainder_nanos))],
        },
        ReadPath {
            label: "ListAdapterVersions".to_string(),
            operation: "ListAdapterVersions",
            request: json!({ "AdapterId": planted.adapter_id.clone() }),
            carrier: Carrier::Entry {
                list: "AdapterVersions",
                id: "AdapterVersion",
                value: "1".to_string(),
            },
            expected: vec![("CreationTime", at(480, remainder_nanos))],
        },
        ReadPath {
            // An update answers the adapter back, creation instant included; it is last
            // because it is the one call here that changes anything.
            label: "UpdateAdapter".to_string(),
            operation: "UpdateAdapter",
            request: json!({
                "AdapterId": planted.adapter_id.clone(),
                "Description": "a described adapter",
            }),
            carrier: Carrier::Body,
            expected: vec![("CreationTime", at(420, remainder_nanos))],
        },
    ]
}

/// The object a read path's timestamps sit on.
fn carried<'a>(case: &str, label: &str, body: &'a Value, carrier: &Carrier) -> &'a Value {
    match carrier {
        Carrier::Body => body,
        Carrier::Entry { list, id, value } => body
            .get(*list)
            .and_then(Value::as_array)
            .and_then(|entries| {
                entries
                    .iter()
                    .find(|entry| string_member(entry, id) == *value)
            })
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: {label} must report the {list} entry whose {id} is \
                     {value:?}, got {body}"
                )
            }),
    }
}

/// RULE: every instant a control-plane read reports is the whole millisecond the stored
/// instant falls in, serialized as an epoch-seconds number carrying at most three
/// fractional digits.
///
/// The rows differ along the sub-second remainder the clock that stamped the record handed
/// over — none at all, a whole millisecond, a microsecond remainder, a nanosecond remainder
/// and the largest remainder a second holds — which is what the rule generalises over, and
/// each row is asserted over every read path that reports an instant.
#[tokio::test]
async fn every_reported_instant_is_the_whole_millisecond_its_stored_instant_falls_in() {
    let remainders: [(&str, u64); 5] = [
        ("no remainder at all", 0),
        ("a whole millisecond", 12 * NANOS_PER_MILLISECOND),
        ("a microsecond remainder", 12_345_000),
        ("a nanosecond remainder", 12_345_678),
        ("the largest remainder a second holds", 999_999_999),
    ];

    for (case, remainder_nanos) in remainders {
        let (router, engine) = harness();
        let planted = plant(&router, case).await;
        stamp(&engine, &planted, remainder_nanos);

        for path in read_paths(&planted, remainder_nanos) {
            let (status, body) = call(&router, path.operation, &path.request).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from {}, got {status} with {body}",
                path.label
            );
            let carrier = carried(case, &path.label, &body, &path.carrier);
            for (member, planted_at) in path.expected {
                let number = carrier
                    .get(member)
                    .and_then(Value::as_number)
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: {} must report {member} as an epoch-seconds \
                             number, got {body}",
                            path.label
                        )
                    });
                let rendered = number.to_string();
                assert!(
                    fractional_digits(&rendered) <= MAX_FRACTIONAL_DIGITS,
                    "case {case:?}: {}'s {member} must carry at most millisecond \
                     resolution ({MAX_FRACTIONAL_DIGITS} fractional digits), got {rendered}",
                    path.label
                );
                let reported = reported_millis(number.as_f64().unwrap_or_default());
                assert_eq!(
                    reported,
                    expected_millis(planted_at),
                    "case {case:?}: {}'s {member} must report the whole millisecond the \
                     stored instant falls in ({} epoch milliseconds), got {rendered}",
                    path.label,
                    expected_millis(planted_at)
                );
            }
        }
    }
}

/// RULE: a read is a read — reporting an instant at millisecond resolution does not move
/// the stored instant, so repeating a read answers the same number.
///
/// The rows differ along the read path repeated, so the rule is checked on a single read
/// and on a listing alike.
#[tokio::test]
async fn repeating_a_read_reports_the_same_instant() {
    let (router, engine) = harness();
    let planted = plant(&router, "a repeated read").await;
    stamp(&engine, &planted, 12_345_678);

    for path in read_paths(&planted, 12_345_678) {
        // `UpdateAdapter` is a mutation, so repeating it is not a repeated READ.
        if path.operation == "UpdateAdapter" {
            continue;
        }
        let (_, first) = call(&router, path.operation, &path.request).await;
        let (_, again) = call(&router, path.operation, &path.request).await;
        assert_eq!(
            first, again,
            "case {:?}: a read must answer the same body however often it is repeated, \
             got {first} then {again}",
            path.label
        );
    }
}
