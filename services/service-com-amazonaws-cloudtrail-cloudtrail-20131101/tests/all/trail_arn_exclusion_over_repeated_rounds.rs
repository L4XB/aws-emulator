// SPDX-License-Identifier: CC0-1.0

//! What a trail whose `resources.ARN` field selector carries BOTH a positive and a negative
//! operator delivers for the S3 object calls of an account, round after round, beside a
//! sibling trail that carries only the positive one.
//!
//! RULE: a negative operator stated on the same field selector as the positive one it narrows
//! EXCLUDES exactly what it matches from what that positive admits — anchored where the
//! operator says (`StartsWith`/`NotStartsWith` match the BEGINNING of the field's value, so a
//! value that merely contains the operand is not matched) — and it keeps excluding it for
//! every later call: the absence under the excluded scope still holds once the LAST call of a
//! round, issued after the excluded ones, has itself been delivered to that trail. The sibling
//! trail carrying only the positive operator receives every one of those calls, which is what
//! makes the absence evidence of the exclusion rather than of a dead delivery.
//!
//! The rows span what the rule generalises over rather than one call: WHERE a key sits
//! relative to the excluded scope (outside it, under it, nested deeper under it, containing its
//! text without beginning with it, beginning with its text but not with the scope), the
//! operation that addressed it (a write, a read), and the ROUND the call belongs to — the
//! exclusion is a standing property of the trail, so it is read again after each round's own
//! barrier call has landed. `tests/all/trail_log_file_delivery_of_s3_object_data_events.rs` is
//! where ONE round of this is pinned per negative operator; this suite is the one that pins the
//! ordering (the absence read after the barrier) and the anchoring over repeated rounds.
//!
//! Two services are mounted on ONE engine, because the behaviour spans them: CloudTrail holds
//! the trails and decides the delivery, and Amazon S3 serves the object calls and holds the log
//! bucket both trails deliver into — each under its own `S3KeyPrefix`, so what arrived for one
//! selector is never read as the other's. Every delivered file is listed, fetched and gunzipped
//! through Amazon S3's own API, so a record counts only if the object store answers with it.

use std::io::Read;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::emulator::TARGET_PREFIX;

/// The Region every call below is signed for, which is the Region both trails are homed in and
/// so the Region their log files land under.
const REGION: &str = "us-east-1";

/// The bucket both trails deliver into, and the bucket whose objects the calls act on.
const LOG_BUCKET: &str = "arn-exclusion-rounds-logs";
const DATA_BUCKET: &str = "arn-exclusion-rounds-subject";

/// The key prefix each trail delivers under, and the trail delivering there: the one whose
/// selector carries the exclusion, and the one whose selector carries only the narrowing.
const EXCLUDING_PREFIX: &str = "excl";
const CONTROL_PREFIX: &str = "ctrl";
const EXCLUDING_TRAIL: &str = "arn-exclusion-rounds-excluding";
const CONTROL_TRAIL: &str = "arn-exclusion-rounds-control";

/// The key prefix of the data bucket the excluding trail's selector leaves out. It ends in the
/// separator, which is what makes the operand name a FOLDER of the bucket rather than every key
/// whose name begins with that text.
const EXCLUDED_SCOPE: &str = "excluded/";

/// How many rounds of calls are made. The exclusion is a standing property of the trail, so
/// what the rule generalises over includes "and again": each round is read after its own
/// barrier call has been delivered.
const ROUNDS: usize = 3;

/// The `eventSource` CloudTrail stamps on an Amazon S3 record, the `eventCategory` of a data
/// event, and the type an object is named by in a record's `resources` and in a selector's
/// `resources.type` field.
const S3_EVENT_SOURCE: &str = "s3.amazonaws.com";
const DATA_CATEGORY: &str = "Data";
const OBJECT_RESOURCE_TYPE: &str = "AWS::S3::Object";

/// The member a log file's document holds its records in, the segments of a log-file key, and
/// what such a file's name ends with.
const RECORDS_MEMBER: &str = "Records";
const LOG_FILE_ROOT_SEGMENT: &str = "AWSLogs";
const LOG_FILE_SERVICE_SEGMENT: &str = "CloudTrail";
const LOG_FILE_SUFFIX: &str = ".json.gz";

/// One call of a round: what it is about, how it is made, the key it addresses, and whether the
/// excluding trail's selector admits it.
struct Call {
    case: &'static str,
    method: &'static str,
    key: String,
    admitted: bool,
}

impl Call {
    /// The operation CloudTrail records this call under.
    fn event_name(&self) -> &'static str {
        match self.method {
            "PUT" => "PutObject",
            _ => "GetObject",
        }
    }
}

/// The calls of round `round`, each key carrying the round it belongs to so one round's records
/// are never read as another's.
///
/// The rows differ along where the key sits relative to the excluded scope and along the
/// operation that addressed it; the LAST row is the round's barrier — a call outside the scope,
/// issued after the excluded ones, whose own delivery is what makes the absence of the others
/// readable rather than merely not-yet-arrived.
fn round_calls(round: usize) -> Vec<Call> {
    vec![
        Call {
            case: "a write outside the excluded scope",
            method: "PUT",
            key: format!("included/report-{round}.csv"),
            admitted: true,
        },
        Call {
            case: "a read outside the excluded scope",
            method: "GET",
            key: format!("included/report-{round}.csv"),
            admitted: true,
        },
        Call {
            case: "a write whose key only CONTAINS the excluded scope",
            method: "PUT",
            key: format!("shared/{EXCLUDED_SCOPE}report-{round}.csv"),
            admitted: true,
        },
        Call {
            case: "a write beginning with the scope's text but not with the scope",
            method: "PUT",
            key: format!("excluded-elsewhere/report-{round}.csv"),
            admitted: true,
        },
        Call {
            case: "a write under the excluded scope",
            method: "PUT",
            key: format!("{EXCLUDED_SCOPE}secret-{round}.csv"),
            admitted: false,
        },
        Call {
            case: "a read under the excluded scope",
            method: "GET",
            key: format!("{EXCLUDED_SCOPE}secret-{round}.csv"),
            admitted: false,
        },
        Call {
            case: "a write nested deeper under the excluded scope",
            method: "PUT",
            key: format!("{EXCLUDED_SCOPE}deeper/secret-{round}.csv"),
            admitted: false,
        },
        Call {
            case: "the round's barrier, outside the excluded scope",
            method: "PUT",
            key: format!("included/barrier-{round}.csv"),
            admitted: true,
        },
    ]
}

/// CloudTrail and Amazon S3 over one shared engine.
struct Emulator {
    router: MultiServiceRouter,
    callback: EmbeddedEmulator,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signing is not the subject here, so requests are unauthenticated; a credential
        // scope is still carried, because it is what names the Region and the caller.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_cloudtrail_cloudtrail_20131101::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_s3_amazons3::EmulatedService::new(Arc::clone(&engine)),
        );
        let callback = EmbeddedEmulator::from_router(router.clone());
        Self { router, callback }
    }

    /// One CloudTrail call that has to be served, answered as its body document.
    async fn cloudtrail(&self, case: &str, operation: &str, body: &Value) -> Value {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("x-amz-target", format!("{TARGET_PREFIX}{operation}"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("host", format!("cloudtrail.{REGION}.amazonaws.com"))
            .header("authorization", authorization("cloudtrail"))
            .body(bytes::Bytes::from(body.to_string()))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let answered = String::from_utf8_lossy(response.body()).into_owned();
        assert_eq!(
            status, 200,
            "case {case:?}: CloudTrail {operation} must answer 200, got {status} with {answered}"
        );
        serde_json::from_str(&answered).unwrap_or(Value::Null)
    }

    /// One call on an OBJECT, made the way a client makes it: a path-style request to the
    /// Regional endpoint, signed for `s3`.
    async fn object_call(&self, method: &str, key: &str, body: &str) -> (u16, String) {
        let request = http::Request::builder()
            .method(method)
            .uri(format!("/{DATA_BUCKET}/{key}"))
            .header("host", format!("s3.{REGION}.amazonaws.com"))
            .header("content-type", "text/plain")
            .header("authorization", authorization("s3"))
            .body(bytes::Bytes::from(body.to_string()))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        (status, String::from_utf8_lossy(response.body()).into_owned())
    }

    /// The Amazon S3 client, over the same in-process callback the delivery uses.
    fn s3(&self) -> aws_sdk_s3::Client {
        service_common::s3_client::s3_client(&self.callback, REGION)
    }

    /// Create `bucket`.
    async fn bucket(&self, bucket: &str) {
        self.s3()
            .create_bucket()
            .bucket(bucket)
            .send()
            .await
            .unwrap_or_else(|error| panic!("creating {bucket} must succeed, got {error:?}"));
    }

    /// Create the log bucket and attach the policy CloudTrail's own documentation states for
    /// one — the ACL check over the bucket, and the object write under EACH trail's own
    /// delivery area, which is what a client running two trails in one bucket attaches.
    async fn log_bucket(&self) {
        self.bucket(LOG_BUCKET).await;
        let mut statements = vec![json!({
            "Sid": "AWSCloudTrailAclCheck",
            "Effect": "Allow",
            "Principal": {"Service": "cloudtrail.amazonaws.com"},
            "Action": "s3:GetBucketAcl",
            "Resource": format!("arn:aws:s3:::{LOG_BUCKET}"),
        })];
        for key_prefix in [EXCLUDING_PREFIX, CONTROL_PREFIX] {
            statements.push(json!({
                "Sid": format!("AWSCloudTrailWrite{key_prefix}"),
                "Effect": "Allow",
                "Principal": {"Service": "cloudtrail.amazonaws.com"},
                "Action": "s3:PutObject",
                "Resource": format!(
                    "arn:aws:s3:::{LOG_BUCKET}/{key_prefix}/{LOG_FILE_ROOT_SEGMENT}/{}/*",
                    account()
                ),
                "Condition": {"StringEquals": {"s3:x-amz-acl": "bucket-owner-full-control"}},
            }));
        }
        let document = json!({"Version": "2012-10-17", "Statement": statements}).to_string();
        self.s3()
            .put_bucket_policy()
            .bucket(LOG_BUCKET)
            .policy(document)
            .send()
            .await
            .unwrap_or_else(|error| panic!("policying {LOG_BUCKET} must succeed, got {error:?}"));
    }

    /// Every object key the log bucket holds under `prefix`, as Amazon S3 lists them.
    async fn keys_under(&self, prefix: &str) -> Vec<String> {
        let listed = self
            .s3()
            .list_objects_v2()
            .bucket(LOG_BUCKET)
            .prefix(prefix)
            .send()
            .await
            .unwrap_or_else(|error| panic!("listing {prefix} must succeed, got {error:?}"));
        let mut keys: Vec<String> = listed
            .contents()
            .iter()
            .filter_map(|object| object.key().map(str::to_string))
            .collect();
        keys.sort();
        keys
    }

    /// Every S3 DATA record the trail delivering under `key_prefix` has delivered, with the
    /// log-file key each one arrived in — each file read through `GetObject` and gunzipped.
    ///
    /// The keys are listed FIRST and then read, so the files this reading itself might cause
    /// are not part of what it reports.
    async fn delivered(&self, key_prefix: &str) -> Vec<(String, Value)> {
        let mut delivered = Vec::new();
        for key in self.keys_under(&delivery_prefix(key_prefix)).await {
            let object = self
                .s3()
                .get_object()
                .bucket(LOG_BUCKET)
                .key(&key)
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
            let records = parsed
                .get(RECORDS_MEMBER)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_else(|| panic!("{key} must hold {RECORDS_MEMBER}, got {parsed}"));
            for record in records {
                if text(&record, "eventSource") == S3_EVENT_SOURCE
                    && text(&record, "eventCategory") == DATA_CATEGORY
                {
                    delivered.push((key.clone(), record));
                }
            }
        }
        delivered
    }
}

/// The `Authorization` header a request signed for `signing_name` in [`REGION`] carries.
/// Neither the key id nor the signature is verified — the harness turns request
/// authentication off — but the credential SCOPE is what names the service and the Region.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host, Signature=not-verified"
    )
}

/// The account every trail, bucket and record below belongs to.
fn account() -> String {
    engine::emulator_account_id().to_string()
}

/// The whole delivery area of the trail delivering under `key_prefix`, which is where a
/// consumer of that trail looks for its files.
fn delivery_prefix(key_prefix: &str) -> String {
    format!(
        "{key_prefix}/{LOG_FILE_ROOT_SEGMENT}/{}/{LOG_FILE_SERVICE_SEGMENT}/",
        account()
    )
}

/// The ARN of the object `key` in the data bucket, which is how a record names the resource the
/// call acted on and what a `resources.ARN` operand is written over:
/// `arn:aws:s3:::<bucket>/<key>` carries no Region and no account, because a bucket name is
/// globally unique.
fn object_arn(key: &str) -> String {
    format!("arn:aws:s3:::{DATA_BUCKET}/{key}")
}

/// The text a record holds at `member`, or `""` for one that holds none.
fn text(record: &Value, member: &str) -> String {
    record
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The advanced event selector that admits the object data events of the data bucket, with
/// `exclusion` — a `NotStartsWith` operand — stated on the SAME `resources.ARN` field selector
/// as the positive narrowing when there is one.
fn object_selector(name: &str, exclusion: Option<String>) -> Value {
    let mut narrowing = json!({
        "Field": "resources.ARN",
        "StartsWith": [format!("arn:aws:s3:::{DATA_BUCKET}/")],
    });
    if let Some(operand) = exclusion {
        narrowing["NotStartsWith"] = json!([operand]);
    }
    json!([{
        "Name": name,
        "FieldSelectors": [
            {"Field": "eventCategory", "Equals": [DATA_CATEGORY]},
            {"Field": "resources.type", "Equals": [OBJECT_RESOURCE_TYPE]},
            narrowing,
        ],
    }])
}

/// Point a trail at the log bucket under `key_prefix`, install `selectors` on it addressed by
/// the ARN its create answered, read them back and start it logging — the calls a client
/// installs such a configuration with.
async fn logging_trail(emulator: &Emulator, trail: &str, key_prefix: &str, selectors: &Value) {
    let created = emulator
        .cloudtrail(
            trail,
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
            panic!("case {trail:?}: CreateTrail must report a TrailARN, got {created}")
        })
        .to_string();
    emulator
        .cloudtrail(
            trail,
            "PutEventSelectors",
            &json!({"TrailName": trail_arn, "AdvancedEventSelectors": selectors}),
        )
        .await;
    let read = emulator
        .cloudtrail(trail, "GetEventSelectors", &json!({"TrailName": trail_arn}))
        .await;
    assert_eq!(
        read.get("AdvancedEventSelectors"),
        Some(selectors),
        "case {trail:?}: GetEventSelectors must report the selectors as submitted, got {read}"
    );
    emulator
        .cloudtrail(trail, "StartLogging", &json!({"Name": trail_arn}))
        .await;
    let status = emulator
        .cloudtrail(trail, "GetTrailStatus", &json!({"Name": trail_arn}))
        .await;
    assert_eq!(
        status["IsLogging"],
        json!(true),
        "case {trail:?}: the trail must report it is logging, got {status}"
    );
}

/// The `(eventName, key)` pairs a trail has delivered, as a consumer of its bucket reads them
/// off the records.
fn delivered_pairs(delivered: &[(String, Value)]) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = delivered
        .iter()
        .map(|(_, record)| (text(record, "eventName"), addressed_key(record)))
        .collect();
    pairs.sort();
    pairs
}

/// The key a record says its call addressed.
fn addressed_key(record: &Value) -> String {
    record
        .pointer("/requestParameters/key")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The records of `call` among `delivered`, by the operation and the key they name.
fn records_of<'a>(delivered: &'a [(String, Value)], call: &Call) -> Vec<&'a (String, Value)> {
    delivered
        .iter()
        .filter(|(_, record)| {
            text(record, "eventName") == call.event_name() && addressed_key(record) == call.key
        })
        .collect()
}

/// Assert that the record of `call` carries what a consumer of the trail reads it by: the
/// category, the serving service, the bucket and key the call addressed, and the one object
/// resource it acted on — and that the file it arrived in is under the delivery area of the
/// trail delivering beneath `key_prefix`.
fn assert_record(case: &str, key_prefix: &str, call: &Call, file: &str, record: &Value) {
    assert_eq!(
        (
            text(record, "eventCategory"),
            text(record, "eventSource"),
            record.pointer("/requestParameters/bucketName").cloned(),
            record.pointer("/requestParameters/key").cloned(),
        ),
        (
            DATA_CATEGORY.to_string(),
            S3_EVENT_SOURCE.to_string(),
            Some(json!(DATA_BUCKET)),
            Some(json!(call.key.clone())),
        ),
        "case {case:?}: the record must name the data event and the object the call addressed, \
         got {record}"
    );
    let resources = record
        .get("resources")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let objects: Vec<&Value> = resources
        .iter()
        .filter(|resource| text(resource, "type") == OBJECT_RESOURCE_TYPE)
        .collect();
    assert_eq!(
        objects.len(),
        1,
        "case {case:?}: the record must name exactly one {OBJECT_RESOURCE_TYPE} resource, got \
         {resources:?}"
    );
    assert_eq!(
        objects[0].get("ARN").cloned(),
        Some(json!(object_arn(&call.key))),
        "case {case:?}: the resource must be named by the object's own ARN, got {:?}",
        objects[0]
    );
    assert!(
        file.starts_with(&delivery_prefix(key_prefix)) && file.ends_with(LOG_FILE_SUFFIX),
        "case {case:?}: expected the record in a {LOG_FILE_SUFFIX} file under {:?}, got {file:?}",
        delivery_prefix(key_prefix)
    );
}

/// RULE: the negative operator withholds exactly the calls it matches, anchored at the
/// beginning of the resource ARN, and keeps doing so for every round — while the sibling trail
/// carrying only the positive operator receives all of them.
#[tokio::test(flavor = "multi_thread")]
async fn a_negative_arn_operator_keeps_withholding_only_its_own_scope_round_after_round() {
    let emulator = Emulator::new();
    emulator.log_bucket().await;
    emulator.bucket(DATA_BUCKET).await;
    logging_trail(
        &emulator,
        EXCLUDING_TRAIL,
        EXCLUDING_PREFIX,
        &object_selector(
            "objects-except-the-excluded-scope",
            Some(format!("arn:aws:s3:::{DATA_BUCKET}/{EXCLUDED_SCOPE}")),
        ),
    )
    .await;
    logging_trail(
        &emulator,
        CONTROL_TRAIL,
        CONTROL_PREFIX,
        &object_selector("all-objects-in-the-bucket", None),
    )
    .await;

    for round in 0..ROUNDS {
        let calls = round_calls(round);
        for call in &calls {
            let body = if call.method == "PUT" { "ledger" } else { "" };
            let (status, answered) = emulator.object_call(call.method, &call.key, body).await;
            assert_eq!(
                status, 200,
                "case {:?} (round {round}): {} {:?} must be served, got {status} with {answered}",
                call.case, call.method, call.key
            );
        }

        // The round is read only once its BARRIER call has been delivered to the excluding
        // trail: the absence of the excluded calls is then an absence after their chance, not
        // before it.
        let excluding = emulator.delivered(EXCLUDING_PREFIX).await;
        let barrier = calls
            .last()
            .expect("every round carries a barrier call as its last row");
        assert_eq!(
            records_of(&excluding, barrier).len(),
            1,
            "case {:?} (round {round}): the barrier call must be delivered to the excluding \
             trail before the absence is read, got {:?}",
            barrier.case,
            delivered_pairs(&excluding)
        );

        let control = emulator.delivered(CONTROL_PREFIX).await;
        for call in &calls {
            let wanted = (call.event_name(), call.key.clone());

            // The control trail, whose selector narrows the bucket and excludes nothing,
            // receives every call of the round — which is what makes the absence below
            // evidence of the exclusion.
            let on_control = records_of(&control, call);
            assert_eq!(
                on_control.len(),
                1,
                "case {:?} (round {round}): the trail excluding nothing must hold exactly one \
                 record of {wanted:?}, got {:?}",
                call.case,
                delivered_pairs(&control)
            );
            assert_record(
                call.case,
                CONTROL_PREFIX,
                call,
                &on_control[0].0,
                &on_control[0].1,
            );

            let on_excluding = records_of(&excluding, call);
            if call.admitted {
                assert_eq!(
                    on_excluding.len(),
                    1,
                    "case {:?} (round {round}): the excluding trail must hold exactly one record \
                     of {wanted:?}, got {:?}",
                    call.case,
                    delivered_pairs(&excluding)
                );
                assert_record(
                    call.case,
                    EXCLUDING_PREFIX,
                    call,
                    &on_excluding[0].0,
                    &on_excluding[0].1,
                );
            } else {
                assert!(
                    on_excluding.is_empty(),
                    "case {:?} (round {round}): the excluding trail must hold no record of \
                     {wanted:?}, got {:?}",
                    call.case,
                    delivered_pairs(&excluding)
                );
            }
        }

        // And nothing under the excluded scope reached that trail at all, however it was
        // addressed: the whole set is read rather than the rows asked for one by one.
        let leaked: Vec<(String, String)> = delivered_pairs(&excluding)
            .into_iter()
            .filter(|(_, key)| key.starts_with(EXCLUDED_SCOPE))
            .collect();
        assert_eq!(
            leaked,
            Vec::<(String, String)>::new(),
            "case \"the excluded scope after round {round}\": expected no record under \
             {EXCLUDED_SCOPE:?} on the excluding trail, got {leaked:?}"
        );
    }
}
