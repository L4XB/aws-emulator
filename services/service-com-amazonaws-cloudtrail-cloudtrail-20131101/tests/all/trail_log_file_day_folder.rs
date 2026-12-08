// SPDX-License-Identifier: CC0-1.0

//! WHERE in a trail's delivery area a delivered log file lands: the DAY folder, as the consumer
//! that lists for it computes that folder.
//!
//! RULE: a delivered log file lands directly in the folder of the UTC CALENDAR DAY of the records
//! it carries — `<key-prefix>/AWSLogs/<account-id>/CloudTrail/<region>/<yyyy>/<mm>/<dd>/`, each
//! field zero-padded — so a consumer that computes that day from its own clock and lists only
//! that prefix finds every file the trail delivered for the calls it just made. The folder is the
//! same whichever CATEGORY the record is (a control-plane call of the account, or a call on the
//! CONTENTS of a resource an advanced selector names) and whatever key prefix the trail carries.
//!
//! WHAT THIS SUITE ADDS to the delivery suites beside it: they list a trail's whole area
//! (`…/CloudTrail/<region>/`) and read the day out of the keys they find, so a file delivered
//! into the wrong day folder would still be found by them. A consumer of a trail bucket does the
//! opposite — it computes the day prefix BEFORE it lists, because that is the only prefix that
//! bounds a long-lived bucket to the files it cares about — and such a consumer sees nothing at
//! all if the day folder is not the day it computed. So the day folder is asserted from BOTH
//! sides here: against the day the consumer computed around the calls, and against the instant
//! each delivered record itself carries (`eventTime`), which is the day that folder is named for.
//! Neither side reads the key's own text for the answer.
//!
//! The rows span what the rule generalises over: the KEY PREFIX the trail delivers under (none,
//! one segment, two) — the part of the layout that goes AHEAD of the day folder — and, within
//! each row, both CATEGORIES of record, so the day folder is pinned for a management call and for
//! a data call of the same trail.
//!
//! Three services are mounted on one engine, because the behaviour spans them: CloudTrail holds
//! the trail and decides the delivery, Amazon Cognito Identity serves an identity pool's
//! administration and its data plane, and the object store is where the log files land. The
//! bucket is created, policied, listed and read through Amazon S3's own API over the same
//! in-process callback a handler uses, so a file counts only if the object store answers with it.

use std::io::Read;
use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::emulator::{AMBIENT_ACCESS_KEY_ID, TARGET_PREFIX};

/// The Region every call below is signed for, which is the Region the trail is homed in and so
/// the Region whose subprefix its log files land under.
const REGION: &str = "us-east-1";

/// Amazon Cognito Identity's `X-Amz-Target` prefix (that service's model declares the service
/// shape `AWSCognitoIdentityService`) and its `sigv4Name`.
const COGNITO_TARGET_PREFIX: &str = "AWSCognitoIdentityService";
const COGNITO_SIGNING_NAME: &str = "cognito-identity";

/// The two event categories a record carries, and the resource type an identity pool is named by
/// in a record's `resources` and in an advanced selector's `resources.type` field.
const DATA_CATEGORY: &str = "Data";
const MANAGEMENT_CATEGORY: &str = "Management";
const IDENTITY_POOL_TYPE: &str = "AWS::Cognito::IdentityPool";

/// The segments of a CloudTrail log-file key, the member a log file's document holds its records
/// in, and what such a file's name ends with.
const LOG_FILE_ROOT_SEGMENT: &str = "AWSLogs";
const LOG_FILE_SERVICE_SEGMENT: &str = "CloudTrail";
const LOG_FILE_SUFFIX: &str = ".json.gz";
const RECORDS_MEMBER: &str = "Records";

/// The public login provider the fixture pool declares and the token presented under it.
const LOGIN_PROVIDER: &str = "graph.facebook.com";
const LOGIN_TOKEN: &str = "a-live-provider-token-that-must-never-be-delivered";

/// The tag the management call of each row writes on the pool its data calls act on.
const MARKER_TAG_KEY: &str = "delivery";
const MARKER_TAG_VALUE: &str = "day-folder-marker";

/// CloudTrail, Amazon Cognito Identity and the object store over one shared engine.
struct Emulator {
    router: MultiServiceRouter,
    callback: EmbeddedEmulator,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signing is not the subject here, so requests are unauthenticated; a credential scope is
        // still carried, because it is what names the Region and the caller.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_cloudtrail_cloudtrail_20131101::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_cognitoidentity_awscognitoidentityservice::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        let callback = EmbeddedEmulator::from_router(router.clone());
        Self { router, callback }
    }

    /// One signed `X-Amz-Target` RPC call: its status and its parsed body.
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
                    "AWS4-HMAC-SHA256 \
                     Credential={AMBIENT_ACCESS_KEY_ID}/20260101/{REGION}/{signing_name}/aws4_request, \
                     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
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

    /// One Amazon Cognito Identity call that has to be served.
    async fn cognito(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, answered) = self
            .rpc(
                COGNITO_SIGNING_NAME,
                &format!("{COGNITO_TARGET_PREFIX}.{operation}"),
                body,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {operation}, got {status} with {answered}"
        );
        answered
    }

    /// The Amazon S3 client, over the same in-process callback the delivery writes through.
    fn s3(&self) -> aws_sdk_s3::Client {
        service_common::s3_client::s3_client(&self.callback, REGION)
    }

    /// The log bucket as a client prepares it: created, and carrying the policy CloudTrail's own
    /// documentation states — the ACL check on the bucket, and the object write granted over the
    /// account's own log-file area.
    async fn log_bucket(&self, case: &str, bucket: &str, key_prefix: Option<&str>) {
        self.s3()
            .create_bucket()
            .bucket(bucket)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: creating {bucket} must succeed, got {error:?}")
            });
        self.s3()
            .put_bucket_policy()
            .bucket(bucket)
            .policy(documented_bucket_policy(bucket, key_prefix))
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: policying {bucket} must succeed, got {error:?}")
            });
    }

    /// Every object key the bucket holds under `prefix`, as Amazon S3 lists them.
    async fn keys_under(&self, case: &str, bucket: &str, prefix: &str) -> Vec<String> {
        let listed = self
            .s3()
            .list_objects_v2()
            .bucket(bucket)
            .prefix(prefix)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: listing {bucket}/{prefix} must succeed, got {error:?}")
            });
        let mut keys: Vec<String> = listed
            .contents()
            .iter()
            .filter_map(|object| object.key().map(str::to_string))
            .collect();
        keys.sort();
        keys
    }

    /// The records one delivered log file holds, read back through `GetObject` and gunzipped.
    async fn records(&self, case: &str, bucket: &str, key: &str) -> Vec<Value> {
        let object = self
            .s3()
            .get_object()
            .bucket(bucket)
            .key(key)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: reading {key} must succeed, got {error:?}")
            });
        let body = object
            .body
            .collect()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: reading {key}'s body must succeed, got {error:?}")
            })
            .into_bytes();
        let mut document = String::new();
        flate2::read::GzDecoder::new(body.as_ref())
            .read_to_string(&mut document)
            .unwrap_or_else(|error| {
                panic!("case {case:?}: {key} must be a gzip stream, got {error}")
            });
        let parsed: Value = serde_json::from_str(&document)
            .unwrap_or_else(|error| panic!("case {case:?}: {key} must gunzip to JSON, got {error}"));
        parsed
            .get(RECORDS_MEMBER)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: {key} must hold {RECORDS_MEMBER}, got {parsed}"))
    }
}

/// The account every trail, bucket, pool and record below belongs to.
fn account() -> String {
    engine::emulator_account_id().to_string()
}

/// The whole delivery area of a trail carrying `key_prefix`, down to the Region: the prefix a
/// delivery suite lists, one level ABOVE the day folder this one is about.
fn delivery_area(key_prefix: Option<&str>) -> String {
    let prefix = key_prefix.map(|prefix| format!("{prefix}/")).unwrap_or_default();
    format!(
        "{prefix}{LOG_FILE_ROOT_SEGMENT}/{}/{LOG_FILE_SERVICE_SEGMENT}/{REGION}/",
        account()
    )
}

/// The bucket policy CloudTrail's own documentation states for a trail's destination: the ACL
/// check on the bucket, and the object write granted over the ACCOUNT's log-file area —
/// `arn:aws:s3:::<bucket>/[<key-prefix>/]AWSLogs/<account-id>/*` — under the canned ACL the
/// delivery names, behind the trail's own key prefix where it carries one.
fn documented_bucket_policy(bucket: &str, key_prefix: Option<&str>) -> String {
    let prefix = key_prefix
        .map(|prefix| format!("{prefix}/"))
        .unwrap_or_default();
    json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Sid": "AWSCloudTrailAclCheck",
                "Effect": "Allow",
                "Principal": {"Service": "cloudtrail.amazonaws.com"},
                "Action": "s3:GetBucketAcl",
                "Resource": format!("arn:aws:s3:::{bucket}"),
            },
            {
                "Sid": "AWSCloudTrailWrite",
                "Effect": "Allow",
                "Principal": {"Service": "cloudtrail.amazonaws.com"},
                "Action": "s3:PutObject",
                "Resource": format!(
                    "arn:aws:s3:::{bucket}/{prefix}{LOG_FILE_ROOT_SEGMENT}/{}/*",
                    account()
                ),
                "Condition": {
                    "StringEquals": {"s3:x-amz-acl": "bucket-owner-full-control"},
                },
            },
        ],
    })
    .to_string()
}

/// The ARN of the identity pool `pool_id`, which is how a record names the resource a data call
/// acted on and how a client addresses the pool in a tagging call.
fn pool_arn(pool_id: &str) -> String {
    format!(
        "arn:aws:cognito-identity:{REGION}:{}:identitypool/{pool_id}",
        account()
    )
}

/// The text a record holds at `member`, or `""` for one that holds none.
fn text(record: &Value, member: &str) -> String {
    record
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The `<yyyy>/<mm>/<dd>` of the instant `at`, as a consumer of a trail bucket computes the day
/// folder it lists: the UTC date, with the separators the key layout uses.
///
/// The instant is rendered by the very type the model's timestamps are
/// (`aws_smithy_types::DateTime`, `Format::DateTime` — RFC 3339, always UTC), so the date is that
/// type's and nothing here does calendar arithmetic.
fn day_folder(at: SystemTime) -> String {
    let rendered = aws_smithy_types::DateTime::from(at)
        .fmt(aws_smithy_types::date_time::Format::DateTime)
        .expect("an instant renders in the date-time form");
    day_of(&rendered)
}

/// The `<yyyy>/<mm>/<dd>` an RFC 3339 instant falls on — the form a record's `eventTime` carries
/// it in, which is the day the folder its file lands in is named for.
fn day_of(instant: &str) -> String {
    instant
        .split('T')
        .next()
        .unwrap_or_default()
        .replace('-', "/")
}

/// The two advanced event selectors each row installs, so the one trail delivers BOTH
/// categories: the `Data` category together with the identity-pool resource type, and the
/// `Management` category on its own.
fn both_categories() -> Value {
    json!([
        {
            "Name": "identity-pool-data",
            "FieldSelectors": [
                {"Field": "eventCategory", "Equals": [DATA_CATEGORY]},
                {"Field": "resources.type", "Equals": [IDENTITY_POOL_TYPE]},
            ],
        },
        {
            "Name": "management",
            "FieldSelectors": [{"Field": "eventCategory", "Equals": [MANAGEMENT_CATEGORY]}],
        },
    ])
}

/// One row: the key prefix the trail delivers under, which is what goes ahead of the day folder.
struct Row {
    case: &'static str,
    key_prefix: Option<&'static str>,
}

#[tokio::test]
async fn a_delivered_log_file_lands_in_the_day_folder_a_consumer_computes() {
    let rows = [
        Row {
            case: "a trail carrying no key prefix, delivering at the bucket's root",
            key_prefix: None,
        },
        Row {
            case: "a trail carrying a one-segment key prefix",
            key_prefix: Some("audit"),
        },
        Row {
            case: "a trail carrying a nested key prefix",
            key_prefix: Some("logs/prod"),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let bucket = format!("day-folder-trail-logs-{index}");
        let trail = format!("day-folder-trail-{index}");
        emulator.log_bucket(case, &bucket, row.key_prefix).await;

        let mut create = json!({
            "Name": &trail,
            "S3BucketName": &bucket,
            "IsMultiRegionTrail": false,
            "IncludeGlobalServiceEvents": false,
        });
        if let Some(key_prefix) = row.key_prefix {
            create["S3KeyPrefix"] = json!(key_prefix);
        }
        emulator.cloudtrail(case, "CreateTrail", &create).await;
        emulator
            .cloudtrail(case, "StartLogging", &json!({"Name": &trail}))
            .await;
        let selectors = both_categories();
        emulator
            .cloudtrail(
                case,
                "PutEventSelectors",
                &json!({"TrailName": &trail, "AdvancedEventSelectors": &selectors}),
            )
            .await;

        // The pool the calls act on, created before the day is read so the reading brackets the
        // calls whose records are looked for and nothing else.
        let created = emulator
            .cognito(
                case,
                "CreateIdentityPool",
                &json!({
                    "IdentityPoolName": format!("day-folder-pool-{index}"),
                    "AllowUnauthenticatedIdentities": false,
                    "SupportedLoginProviders": {LOGIN_PROVIDER: "declared-app-id"},
                }),
            )
            .await;
        let pool_id = created["IdentityPoolId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: CreateIdentityPool must answer an id, got {created}")
            })
            .to_string();

        // The day the consumer computes, read on both sides of the calls: a run that crosses
        // midnight has two candidate folders, and the files are then under one of them.
        let opened = day_folder(SystemTime::now());
        emulator
            .cognito(
                case,
                "TagResource",
                &json!({
                    "ResourceArn": pool_arn(&pool_id),
                    "Tags": {MARKER_TAG_KEY: MARKER_TAG_VALUE},
                }),
            )
            .await;
        let minted = emulator
            .cognito(
                case,
                "GetId",
                &json!({
                    "IdentityPoolId": &pool_id,
                    "Logins": {LOGIN_PROVIDER: LOGIN_TOKEN},
                }),
            )
            .await;
        let identity_id = minted["IdentityId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: GetId must answer an IdentityId, got {minted}"))
            .to_string();
        emulator
            .cognito(
                case,
                "GetOpenIdToken",
                &json!({
                    "IdentityId": &identity_id,
                    "Logins": {LOGIN_PROVIDER: LOGIN_TOKEN},
                }),
            )
            .await;
        let closed = day_folder(SystemTime::now());

        // Everything the trail's whole area holds, read FIRST — a listing of a bucket is itself a
        // management call this trail logs, so the area only ever grows, and the files read here
        // are a subset of what any later listing reports.
        let area = delivery_area(row.key_prefix);
        let whole_area = emulator.keys_under(case, &bucket, &area).await;
        assert!(
            !whole_area.is_empty(),
            "case {case:?}: expected the calls delivered into the area {area:?}, got nothing"
        );

        // What a consumer that computes the day folder BEFORE it lists finds there. Taken after
        // the area's own listing, so every file that listing reported has to be among these: a
        // consumer bounded to the day folder misses none of them.
        let mut found: Vec<String> = Vec::new();
        for day in [&opened, &closed] {
            for key in emulator
                .keys_under(case, &bucket, &format!("{area}{day}/"))
                .await
            {
                if !found.contains(&key) {
                    found.push(key);
                }
            }
        }
        found.sort();
        for key in &whole_area {
            assert!(
                found.contains(key),
                "case {case:?}: expected {key:?} under the day folder {:?}, which holds {found:?}",
                format!("{area}{opened}/")
            );
        }

        // Each file sits DIRECTLY in the folder of the day its own records carry, under the name
        // a log file takes — so the folder is the records' day and not the day of the write.
        let mut categories: Vec<String> = Vec::new();
        for key in &whole_area {
            let records = emulator.records(case, &bucket, key).await;
            assert!(
                !records.is_empty(),
                "case {case:?}: expected {key:?} to carry records, got none"
            );
            for record in &records {
                let event_time = text(record, "eventTime");
                let expected = format!("{area}{}/", day_of(&event_time));
                let Some(name) = key.strip_prefix(&expected) else {
                    panic!(
                        "case {case:?}: expected the file of a record served at {event_time:?} \
                         under {expected:?}, got {key:?}"
                    );
                };
                assert!(
                    !name.contains('/') && name.ends_with(LOG_FILE_SUFFIX),
                    "case {case:?}: expected a {LOG_FILE_SUFFIX} file directly in {expected:?}, \
                     got {name:?}"
                );
                categories.push(format!(
                    "{}:{}",
                    text(record, "eventName"),
                    text(record, "eventCategory")
                ));
            }
        }

        // Both categories really were delivered into that one folder, so the rule above was
        // asserted for a management record and for a data record of the same trail.
        for expected in [
            format!("TagResource:{MANAGEMENT_CATEGORY}"),
            format!("GetId:{DATA_CATEGORY}"),
            format!("GetOpenIdToken:{DATA_CATEGORY}"),
        ] {
            assert!(
                categories.contains(&expected),
                "case {case:?}: expected a delivered {expected} record, got {categories:?}"
            );
        }
    }
}
