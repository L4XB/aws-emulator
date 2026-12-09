// SPDX-License-Identifier: CC0-1.0

//! WHICH trails and selectors decide a data event: the ones CloudTrail's own registry holds
//! when the call is served, never a copy of an earlier reading of it.
//!
//! RULE: "When an event occurs in your account, CloudTrail evaluates the event selectors or
//! advanced event selectors in all trails. For each trail, if the event matches any event
//! selector, the trail processes and logs the event" (`PutEventSelectors`), and that operation
//! REPLACES the set wholesale ("if you apply AdvancedEventSelectors to a trail, any existing
//! EventSelectors are overwritten"). So the set that decides a call is read from the trail's
//! own record AT THAT CALL, and a set applied a moment earlier decides every call after it —
//! whichever way it moved, and whatever an earlier reading of the registry said.
//!
//! WHAT THIS SUITE ADDS over `data_event_selector_replacement`, which drives the same rule
//! through the API alone: it puts a COPY of an earlier reading in the way. The shared
//! management-event log also carries a projection of the account's logging trails, written by
//! CloudTrail whenever a trail is created, reconfigured, started or stopped, and read by the
//! fan-out that cannot take this service's lock. A delivery decided against that copy is
//! decided against the trails as they were when the copy was taken — which is exactly the
//! defect this suite pins: each row installs a copy that DISAGREES with the trail's own
//! registry, in one direction or the other, and the delivery has to follow the registry.
//!
//! Three services are mounted on ONE engine, because the behaviour spans them: CloudTrail holds
//! the trail and decides the delivery, EventBridge serves the publications the trail logs as
//! data events, and the object store is where the log files land. Every call goes over the wire
//! the way a client makes it, and the delivered files are listed and READ through Amazon S3's
//! own API, so a record counts only if the object store answers with it.

use std::io::Read;
use std::sync::Arc;

use serde_json::{json, Value};
use service_common::data_events::{DataEventFieldSelector, DataEventSelector};
use service_common::management_events::{DeliveringTrail, ManagementEventClass};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::emulator::{cloudtrail_bucket_policy, TARGET_PREFIX};

/// The Region every call below is signed for, which is the Region the trail is homed in and so
/// the Region its log files land under.
const REGION: &str = "us-east-1";

/// EventBridge's `X-Amz-Target` prefix (that service's model declares the service shape
/// `AWSEvents`) and its `sigv4Name`.
const EVENTS_TARGET_PREFIX: &str = "AWSEvents";
const EVENTS_SIGNING_NAME: &str = "events";

/// The `eventCategory` a publication is one of, and the type an event bus is named by in a
/// record's `resources` and in a selector's `resources.type` field.
const DATA_CATEGORY: &str = "Data";
const EVENT_BUS_TYPE: &str = "AWS::Events::EventBus";

/// The `eventSource` EventBridge stamps on the records of its own calls, which is the model's
/// own `awsService.cloudTrailEventSource` for that service.
const EVENTS_EVENT_SOURCE: &str = "events.amazonaws.com";

/// The operation a publication is recorded as.
const PUT_EVENTS: &str = "PutEvents";

/// The member a log file's document holds its records in.
const RECORDS_MEMBER: &str = "Records";

/// The first segment of a log-file key under the trail's own prefix, and the segment naming the
/// service whose files it holds.
const LOG_FILE_ROOT_SEGMENT: &str = "AWSLogs";
const LOG_FILE_SERVICE_SEGMENT: &str = "CloudTrail";

/// The bucket every trail below delivers into, and a second bucket NO trail of the account
/// delivers into — the destination a stale copy names, which must receive nothing.
const LOG_BUCKET: &str = "selectors-read-per-call-logs";
const STALE_BUCKET: &str = "selectors-read-per-call-stale";

/// The two buses the rows publish onto, and the three members an entry must carry.
const FIRST_BUS: &str = "selectors-read-per-call-first";
const SECOND_BUS: &str = "selectors-read-per-call-second";
const EVENT_SOURCE_NAME: &str = "com.example.orders";
const EVENT_DETAIL_TYPE: &str = "order placed";
const EVENT_DETAIL: &str = r#"{"orderId":"A-1"}"#;

/// CloudTrail, EventBridge and the object store over one shared engine.
struct Emulator {
    router: MultiServiceRouter,
    callback: EmbeddedEmulator,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signing is not the subject here, so requests are unauthenticated; the credential
        // scope is still carried, because it is what names the Region and the caller.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_cloudtrail_cloudtrail_20131101::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_eventbridge_awsevents::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        let callback = EmbeddedEmulator::from_router(router.clone());
        Self {
            router,
            callback,
            engine,
        }
    }

    /// One `X-Amz-Target` RPC call signed for `signing_name` — its status and parsed body.
    async fn rpc(&self, signing_name: &str, target: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("x-amz-target", target)
            .header("content-type", "application/x-amz-json-1.1")
            .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}/{signing_name}\
                     /aws4_request, SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
                ),
            )
            .body(bytes::Bytes::from(body.to_string()))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        (status, parsed)
    }

    /// One CloudTrail call that has to be served.
    async fn cloudtrail(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, answered) = self
            .rpc("cloudtrail", &format!("{TARGET_PREFIX}{operation}"), body)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CloudTrail {operation}, got {status} with \
             {answered}"
        );
        answered
    }

    /// One EventBridge call that has to be served.
    async fn events(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, answered) = self
            .rpc(
                EVENTS_SIGNING_NAME,
                &format!("{EVENTS_TARGET_PREFIX}.{operation}"),
                body,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from EventBridge {operation}, got {status} with \
             {answered}"
        );
        answered
    }

    /// The Amazon S3 client, over the same in-process callback the delivery uses.
    fn s3(&self) -> aws_sdk_s3::Client {
        service_common::s3_client::s3_client(&self.callback, REGION)
    }

    /// Create `bucket` and attach the policy that lets CloudTrail deliver into it.
    async fn log_bucket(&self, bucket: &str) {
        self.s3()
            .create_bucket()
            .bucket(bucket)
            .send()
            .await
            .unwrap_or_else(|error| panic!("creating {bucket} must succeed, got {error:?}"));
        self.s3()
            .put_bucket_policy()
            .bucket(bucket)
            .policy(cloudtrail_bucket_policy(bucket))
            .send()
            .await
            .unwrap_or_else(|error| panic!("policying {bucket} must succeed, got {error:?}"));
    }

    /// Every object key `bucket` holds under `prefix`, as Amazon S3 lists them.
    async fn keys_under(&self, bucket: &str, prefix: &str) -> Vec<String> {
        let listed = self
            .s3()
            .list_objects_v2()
            .bucket(bucket)
            .prefix(prefix)
            .send()
            .await
            .unwrap_or_else(|error| panic!("listing {bucket}/{prefix} must succeed, got {error:?}"));
        let mut keys: Vec<String> = listed
            .contents()
            .iter()
            .filter_map(|object| object.key().map(str::to_string))
            .collect();
        keys.sort();
        keys
    }

    /// The records one delivered log file holds, read through `GetObject` and gunzipped.
    async fn records(&self, bucket: &str, key: &str) -> Vec<Value> {
        let object = self
            .s3()
            .get_object()
            .bucket(bucket)
            .key(key)
            .send()
            .await
            .unwrap_or_else(|error| panic!("reading {key} must succeed, got {error:?}"));
        let body = object
            .body
            .collect()
            .await
            .unwrap_or_else(|error| panic!("reading {key}'s body must succeed, got {error:?}"))
            .into_bytes();
        let mut document = String::new();
        flate2::read::GzDecoder::new(body.as_ref())
            .read_to_string(&mut document)
            .unwrap_or_else(|error| panic!("{key} must be a gzip stream, got {error}"));
        let parsed: Value = serde_json::from_str(&document)
            .unwrap_or_else(|error| panic!("{key} must gunzip to JSON, got {error}"));
        parsed
            .get(RECORDS_MEMBER)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_else(|| panic!("{key} must hold {RECORDS_MEMBER}, got {parsed}"))
    }

    /// Every publication record `bucket` holds under `prefix`.
    async fn delivered_publications(&self, bucket: &str, prefix: &str) -> Vec<Value> {
        let mut delivered = Vec::new();
        for key in self.keys_under(bucket, prefix).await {
            delivered.extend(self.records(bucket, &key).await);
        }
        delivered.retain(|record| record["eventName"] == json!(PUT_EVENTS));
        delivered
    }

    /// The buses the publications delivered under `prefix` were about, one entry per record,
    /// sorted — so a row asserts WHICH records arrived and HOW MANY of each.
    async fn delivered_buses(&self, bucket: &str, prefix: &str) -> Vec<String> {
        let mut buses: Vec<String> = self
            .delivered_publications(bucket, prefix)
            .await
            .iter()
            .flat_map(buses_named_by)
            .collect();
        buses.sort();
        buses
    }

    /// Create one custom event bus and answer the ARN EventBridge minted for it.
    async fn event_bus(&self, name: &str) -> String {
        self.events("setup", "CreateEventBus", &json!({"Name": name}))
            .await["EventBusArn"]
            .as_str()
            .unwrap_or_else(|| panic!("setup: CreateEventBus({name:?}) answers an EventBusArn"))
            .to_string()
    }

    /// Apply `selectors` to the trail `trail_arn` names and read them back, which is what a
    /// client does to confirm the configuration it asked for is the one the trail now carries.
    async fn apply_selectors(&self, case: &str, trail_arn: &str, selectors: &Value) {
        let applied = self
            .cloudtrail(
                case,
                "PutEventSelectors",
                &json!({"TrailName": trail_arn, "AdvancedEventSelectors": selectors}),
            )
            .await;
        assert_eq!(
            applied.get("AdvancedEventSelectors"),
            Some(selectors),
            "case {case:?}: expected the applied selectors echoed back, got {applied}"
        );
        let read = self
            .cloudtrail(case, "GetEventSelectors", &json!({"TrailName": trail_arn}))
            .await;
        assert_eq!(
            read.get("AdvancedEventSelectors"),
            Some(selectors),
            "case {case:?}: expected the applied selectors read back verbatim, got {read}"
        );
    }

    /// Point a trail at the log bucket under `key_prefix`, apply `selectors` to it and start it
    /// logging — the calls a client makes — and answer the trail's ARN.
    async fn logging_trail(
        &self,
        case: &str,
        trail: &str,
        key_prefix: &str,
        selectors: &Value,
    ) -> String {
        let created = self
            .cloudtrail(
                case,
                "CreateTrail",
                &json!({
                    "Name": trail,
                    "S3BucketName": LOG_BUCKET,
                    "S3KeyPrefix": key_prefix,
                    "IsMultiRegionTrail": false,
                    "IncludeGlobalServiceEvents": false,
                }),
            )
            .await;
        let trail_arn = created["TrailARN"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: CreateTrail answers a TrailARN, got {created}")
            })
            .to_string();
        self.apply_selectors(case, &trail_arn, selectors).await;
        self.cloudtrail(case, "StartLogging", &json!({"Name": trail_arn}))
            .await;
        let status = self
            .cloudtrail(case, "GetTrailStatus", &json!({"Name": trail_arn}))
            .await;
        assert_eq!(
            status.get("IsLogging"),
            Some(&json!(true)),
            "case {case:?}: expected the trail to report itself logging, got {status}"
        );
        trail_arn
    }

    /// Publish one event onto each bus `buses` names, one call per bus, in order.
    async fn publish_onto(&self, case: &str, buses: &[&str]) {
        for bus in buses {
            self.events(
                case,
                PUT_EVENTS,
                &json!({"Entries": [{
                    "Source": EVENT_SOURCE_NAME,
                    "DetailType": EVENT_DETAIL_TYPE,
                    "Detail": EVENT_DETAIL,
                    "EventBusName": bus,
                }]}),
            )
            .await;
        }
    }

    /// Put `trails` in the way as a COPY of an earlier reading of the account's trail registry,
    /// stated as taken LATER than any reading CloudTrail itself will take — so a delivery
    /// decided against the copy rather than against the registry decides it against this.
    ///
    /// This is the projection the management-event fan-out reads, which CloudTrail publishes
    /// from its own store on every call that changes what a trail logs. Writing it by hand is
    /// the only way to tell a delivery that READS the registry from one that reads a copy of
    /// it: through the API alone the two agree by construction.
    fn stale_copy(&self, trails: Vec<DeliveringTrail>) {
        let log = service_common::on_behalf_of_calls::management_event_log(&*self.engine)
            .expect("the in-memory engine carries the shared management-event log");
        log.lock().trails_delivering(u64::MAX, trails);
    }
}

/// The account every trail, bucket, bus and record below belongs to.
fn account() -> String {
    engine::emulator_account_id().to_string()
}

/// The trail's whole delivery area under the key prefix it was created with.
fn delivery_prefix(key_prefix: &str) -> String {
    format!(
        "{key_prefix}/{LOG_FILE_ROOT_SEGMENT}/{}/{LOG_FILE_SERVICE_SEGMENT}/",
        account()
    )
}

/// One field selector stating `Equals` over `values`.
fn equals(field: &str, values: &[&str]) -> Value {
    json!({"Field": field, "Equals": values})
}

/// A data-event selector over the event-bus resource type, narrowed to the buses `bus_arns`
/// names.
fn bus_selector(bus_arns: &[&str]) -> Value {
    json!([{
        "Name": "the row's selector",
        "FieldSelectors": [
            equals("eventCategory", &[DATA_CATEGORY]),
            equals("resources.type", &[EVENT_BUS_TYPE]),
            equals("resources.ARN", bus_arns),
        ],
    }])
}

/// The same selector as the projection carries it: the field selectors a copy of a reading of
/// the registry holds, over the buses `bus_arns` names.
fn projected_bus_selector(bus_arns: &[&str]) -> Vec<DataEventSelector> {
    let selects = |field: &str, values: &[&str]| DataEventFieldSelector {
        field: field.to_string(),
        equals: values.iter().map(ToString::to_string).collect(),
        ..DataEventFieldSelector::default()
    };
    vec![DataEventSelector {
        field_selectors: vec![
            selects(
                service_common::data_events::EVENT_CATEGORY_FIELD,
                &[DATA_CATEGORY],
            ),
            selects(
                service_common::data_events::RESOURCES_TYPE_FIELD,
                &[EVENT_BUS_TYPE],
            ),
            selects(service_common::data_events::RESOURCES_ARN_FIELD, bus_arns),
        ],
    }]
}

/// One trail as a copy of a reading of the registry holds it: delivering into `bucket` under
/// `key_prefix`, logging the data events of the buses `bus_arns` names.
fn projected_trail(
    trail_arn: &str,
    bucket: &str,
    key_prefix: &str,
    bus_arns: &[&str],
) -> DeliveringTrail {
    DeliveringTrail {
        trail_arn: trail_arn.to_string(),
        home_region: REGION.to_string(),
        s3_bucket_name: bucket.to_string(),
        s3_key_prefix: Some(key_prefix.to_string()),
        multi_region: false,
        global_service_events: false,
        management_events: false,
        event_class: ManagementEventClass::All,
        data_event_selectors: projected_bus_selector(bus_arns),
    }
}

/// The buses a record names, by the ARN of each resource it carries of the event-bus type.
fn buses_named_by(record: &Value) -> Vec<String> {
    record["resources"]
        .as_array()
        .map(|resources| {
            resources
                .iter()
                .filter(|resource| resource["type"] == json!(EVENT_BUS_TYPE))
                .filter_map(|resource| resource["ARN"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The buses a row expects records for, sorted the way [`Emulator::delivered_buses`] answers.
fn expected(buses: &[&str]) -> Vec<String> {
    let mut expected: Vec<String> = buses.iter().map(ToString::to_string).collect();
    expected.sort();
    expected
}

/// How a row's stale copy disagrees with the trail's own registry.
#[derive(Clone, Copy, PartialEq, Eq)]
enum StaleCopy {
    /// The copy holds no logging trail at all — the reading taken before the trail existed.
    NoTrail,
    /// The copy holds the trail with the buses `Row::stale_selected` names, which is the set it
    /// carried before the row applied its own.
    OlderSelectors,
    /// The copy holds the trail delivering into another bucket, which must receive nothing.
    OtherBucket,
}

/// One row: the set the trail carries when the publications are made, the copy put in the way,
/// what is published, and the records the trail must have delivered.
struct Row {
    case: &'static str,
    /// Whether the row's set WIDENS or NARROWS what the stale copy says, stated by the buses
    /// the trail's own set names.
    selected: Vec<usize>,
    /// The copy of an earlier reading the delivery must not consult.
    stale: StaleCopy,
    /// The buses that copy names, for the kinds that carry a selector set.
    stale_selected: Vec<usize>,
    /// The buses published onto, by index into the row's bus list.
    published: Vec<usize>,
    /// The buses the delivered records must be about.
    delivered: Vec<usize>,
}

/// RULE: the selectors that decide a data event are read from the trail's own registry when the
/// call is served, so a set applied a moment earlier decides every later call — whichever way
/// it moved, and whatever a copy of an earlier reading of the registry says.
#[tokio::test]
async fn the_selectors_that_decide_a_data_event_are_read_from_the_registry_per_call() {
    let emulator = Emulator::new();
    emulator.log_bucket(LOG_BUCKET).await;
    emulator.log_bucket(STALE_BUCKET).await;
    let first = emulator.event_bus(FIRST_BUS).await;
    let second = emulator.event_bus(SECOND_BUS).await;
    let buses = [(FIRST_BUS, first.clone()), (SECOND_BUS, second.clone())];

    let rows: Vec<Row> = vec![
        Row {
            // The reopened defect: the set is WIDENED on a trail that is already logging while
            // a copy of the reading taken before the widening is in the way.
            case: "widened past a copy that still names only the first bus",
            selected: vec![0, 1],
            stale: StaleCopy::OlderSelectors,
            stale_selected: vec![0],
            published: vec![0, 1],
            delivered: vec![0, 1],
        },
        Row {
            // And the other direction: a copy that names MORE than the trail now does must not
            // make the trail log what its own set no longer names.
            case: "narrowed past a copy that still names both buses",
            selected: vec![0],
            stale: StaleCopy::OlderSelectors,
            stale_selected: vec![0, 1],
            published: vec![0, 1],
            delivered: vec![0],
        },
        Row {
            case: "a copy holding no logging trail at all",
            selected: vec![1],
            stale: StaleCopy::NoTrail,
            stale_selected: Vec::new(),
            published: vec![0, 1],
            delivered: vec![1],
        },
        Row {
            case: "a copy naming another destination bucket",
            selected: vec![0, 1],
            stale: StaleCopy::OtherBucket,
            stale_selected: vec![0, 1],
            published: vec![1],
            delivered: vec![1],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        // One trail per row, each under a key prefix of its own, stopped and removed once the
        // row has been read — so what one row delivered is never read as another's.
        let key_prefix = format!("row-{index}");
        let selected: Vec<&str> = row
            .selected
            .iter()
            .map(|bus| buses[*bus].1.as_str())
            .collect();
        let trail_arn = emulator
            .logging_trail(
                row.case,
                &format!("row-{index}-trail"),
                &key_prefix,
                &bus_selector(&selected),
            )
            .await;

        // The copy of an earlier reading, written AFTER the trail was configured and started,
        // so nothing CloudTrail does later replaces it.
        let stale_selected: Vec<&str> = row
            .stale_selected
            .iter()
            .map(|bus| buses[*bus].1.as_str())
            .collect();
        let stale = match row.stale {
            StaleCopy::NoTrail => Vec::new(),
            StaleCopy::OlderSelectors => vec![projected_trail(
                &trail_arn,
                LOG_BUCKET,
                &key_prefix,
                &stale_selected,
            )],
            StaleCopy::OtherBucket => vec![projected_trail(
                &trail_arn,
                STALE_BUCKET,
                &key_prefix,
                &stale_selected,
            )],
        };
        emulator.stale_copy(stale);

        let published: Vec<&str> = row.published.iter().map(|bus| buses[*bus].0).collect();
        emulator.publish_onto(row.case, &published).await;

        let delivered = emulator
            .delivered_buses(LOG_BUCKET, &delivery_prefix(&key_prefix))
            .await;
        let wanted = expected(
            &row.delivered
                .iter()
                .map(|bus| buses[*bus].1.as_str())
                .collect::<Vec<&str>>(),
        );
        assert_eq!(
            delivered, wanted,
            "case {:?}: expected the records the trail's own set admits ({wanted:?}), got \
             {delivered:?}",
            row.case
        );
        let elsewhere = emulator
            .delivered_buses(STALE_BUCKET, &delivery_prefix(&key_prefix))
            .await;
        assert!(
            elsewhere.is_empty(),
            "case {:?}: expected nothing delivered to a destination no trail of the account \
             carries, got {elsewhere:?}",
            row.case
        );

        // The record of a bus the set names carries what a publication's data event reports:
        // the serving service, the category, that it is no management event, the bus it acted
        // on and the account it was served for.
        for record in emulator
            .delivered_publications(LOG_BUCKET, &delivery_prefix(&key_prefix))
            .await
        {
            for (member, want) in [
                ("eventSource", json!(EVENTS_EVENT_SOURCE)),
                ("eventCategory", json!(DATA_CATEGORY)),
                ("managementEvent", json!(false)),
                ("recipientAccountId", json!(account())),
            ] {
                assert_eq!(
                    record.get(member),
                    Some(&want),
                    "case {:?}: expected {member} == {want} on the delivered record, got \
                     {record}",
                    row.case
                );
            }
        }

        emulator
            .cloudtrail(row.case, "StopLogging", &json!({"Name": trail_arn}))
            .await;
        emulator
            .cloudtrail(row.case, "DeleteTrail", &json!({"Name": trail_arn}))
            .await;
    }
}
