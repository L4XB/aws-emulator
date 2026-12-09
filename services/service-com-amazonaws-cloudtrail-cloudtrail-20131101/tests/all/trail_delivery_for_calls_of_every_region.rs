// SPDX-License-Identifier: CC0-1.0

//! What a logging trail delivers for the management calls of ANOTHER service: the Region such
//! a call is attributed to, and the delivery of every call served at once.
//!
//! RULE: a management call of the account is delivered into a logging trail's bucket as one
//! gzipped log file under the documented key layout
//! (`AWSLogs/<account>/CloudTrail/<region>/<yyyy>/<mm>/<dd>/`) whenever that trail's selectors
//! in force admit a record of its class, where `<region>` is the Region the CALL was served in —
//! the Region its credential scope names, whichever Region that is — and the record carries that
//! same Region as its `awsRegion`. The delivery is a property of SERVING the call, so it is made
//! for every call the account serves, however many of them are in flight at once.
//!
//! WHAT THESE ROWS ADD to `trail_delivery_in_the_region_a_trail_is_homed_in`, which tables the
//! same Regions for a pair of trails each delivering under its own `S3KeyPrefix`, and to
//! `trail_log_file_delivery` / `one_trail_delivering_both_event_categories`, which pin WHAT a
//! delivered record carries in the partition's leader Region: here the trail carries NO key
//! prefix, so every Region's files land in the documented area at the bucket's ROOT and are read
//! at exactly the prefix a consumer of such a trail polls
//! (`AWSLogs/<account>/CloudTrail/<region>/`); and the destination carries the NARROW grant
//! CloudTrail's own documentation states — `s3:PutObject` over
//! `arn:aws:s3:::<bucket>/AWSLogs/<account-id>/*` rather than over the whole bucket, which is
//! what the shared fixture `crate::emulator::cloudtrail_bucket_policy` grants — so a delivery
//! that landed outside the area that destination policy was judged over is a failure here, in
//! every Region. The other thing that is not a property of one record — how many calls are in
//! flight while each is delivered — is the sibling suite
//! [`crate::trail_delivery_in_each_signed_region`], which drives these same calls concurrently
//! through the harness this file publishes.
//!
//! Three services are mounted on one engine, because the behaviour spans them: CloudTrail holds
//! the trail and decides the delivery, Amazon Cognito Identity serves the management calls, and
//! the object store is where the log files land — created, policied, listed and read through
//! Amazon S3's own API, so a record counts only if the object store answers with the object
//! carrying it.

use std::io::Read;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::emulator::{cloudtrail_log_area_bucket_policy, AMBIENT_ACCESS_KEY_ID, TARGET_PREFIX};

/// Amazon Cognito Identity's `X-Amz-Target` prefix (that service's model declares the service
/// shape `AWSCognitoIdentityService`) and its `sigv4Name`.
const COGNITO_TARGET_PREFIX: &str = "AWSCognitoIdentityService";
const COGNITO_SIGNING_NAME: &str = "cognito-identity";

/// The `eventSource` CloudTrail stamps on an Amazon Cognito Identity record (that service's own
/// `endpointPrefix` in the `<prefix>.amazonaws.com` form).
pub(crate) const COGNITO_EVENT_SOURCE: &str = "cognito-identity.amazonaws.com";

/// The `eventCategory` of a control-plane call, and the member stating the same fact as a flag.
const MANAGEMENT_CATEGORY: &str = "Management";

/// The segments of a CloudTrail log-file key, and what such a file's name ends with
/// (`service_common::trail_log_files`).
const LOG_FILE_ROOT_SEGMENT: &str = "AWSLogs";
const LOG_FILE_SERVICE_SEGMENT: &str = "CloudTrail";
const LOG_FILE_SUFFIX: &str = ".json.gz";

/// The login provider the fixture pools declare, which is no part of the rule — a pool has to
/// trust something to be created with unauthenticated identities refused.
const LOGIN_PROVIDER: &str = "graph.facebook.com";

/// CloudTrail, Amazon Cognito Identity and the object store over one shared engine, with every
/// call signed for one Region.
///
/// `pub(crate)` because the sibling suite that drives these same calls CONCURRENTLY
/// ([`crate::trail_delivery_in_each_signed_region`]) drives them through this one harness rather
/// than through a second copy of it.
pub(crate) struct Emulator {
    router: MultiServiceRouter,
    callback: EmbeddedEmulator,
    region: String,
}

impl Emulator {
    pub(crate) fn new(region: &str) -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signing is not the subject here, so requests are unauthenticated; a credential scope
        // is still carried, because it is what names the Region and the caller.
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
        Self {
            router,
            callback,
            region: region.to_string(),
        }
    }

    /// One `X-Amz-Target` RPC call, signed for this emulator's Region.
    async fn rpc(&self, signing_name: &str, target: &str, body: &Value) -> (u16, Value) {
        let region = &self.region;
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("x-amz-target", target)
            .header("content-type", "application/x-amz-json-1.1")
            .header("host", format!("{signing_name}.{region}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential={AMBIENT_ACCESS_KEY_ID}/20260101/{region}/{signing_name}/aws4_request, \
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
    pub(crate) async fn cloudtrail(&self, case: &str, operation: &str, body: &Value) -> Value {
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
    pub(crate) async fn cognito(&self, case: &str, operation: &str, body: &Value) -> Value {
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

    /// The Amazon S3 client of this Region, over the same in-process callback the delivery uses.
    fn s3(&self) -> aws_sdk_s3::Client {
        service_common::s3_client::s3_client(&self.callback, &self.region)
    }

    /// The log bucket as a client prepares it: created in this Region, and carrying the policy
    /// CloudTrail's documentation states — the ACL check on the bucket, and the object write
    /// granted over the ACCOUNT's log-file area under the canned ACL the delivery names.
    pub(crate) async fn log_bucket(&self, case: &str, bucket: &str) {
        let mut create = self.s3().create_bucket().bucket(bucket);
        // "If you don't specify a Region, the bucket is created in the US East (N. Virginia)
        // Region" (`CreateBucket`), so only another Region's bucket states its constraint.
        if self.region != LEADER_REGION {
            create = create.create_bucket_configuration(
                aws_sdk_s3::types::CreateBucketConfiguration::builder()
                    .location_constraint(aws_sdk_s3::types::BucketLocationConstraint::from(
                        self.region.as_str(),
                    ))
                    .build(),
            );
        }
        create.send().await.unwrap_or_else(|error| {
            panic!("case {case:?}: creating {bucket} must succeed, got {error:?}")
        });
        self.s3()
            .put_bucket_policy()
            .bucket(bucket)
            .policy(cloudtrail_log_area_bucket_policy(bucket, None))
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: policying {bucket} must succeed, got {error:?}")
            });
    }

    /// The log-file keys the bucket holds under `prefix`, as Amazon S3 lists them.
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

    /// Every record the bucket holds under `prefix`, read the way a consumer of a trail reads
    /// them: list the area, fetch each object, inflate it and take its `Records`.
    pub(crate) async fn delivered(&self, bucket: &str, prefix: &str) -> (Vec<String>, Vec<Value>) {
        let keys = self.keys_under(bucket, prefix).await;
        let mut records = Vec::new();
        for key in &keys {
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
            // A log file IS a gzip stream, so a body that is not one fails here.
            flate2::read::GzDecoder::new(body.as_ref())
                .read_to_string(&mut document)
                .unwrap_or_else(|error| panic!("{key} must be a gzip stream, got {error}"));
            let parsed: Value = serde_json::from_str(&document)
                .unwrap_or_else(|error| panic!("{key} must gunzip to JSON, got {error}"));
            records.extend(
                parsed
                    .get("Records")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_else(|| panic!("{key} must hold a Records list, got {parsed}")),
            );
        }
        (keys, records)
    }

    /// A pool of this account that admits no unauthenticated identity, answering its id.
    pub(crate) async fn identity_pool(&self, case: &str, name: &str) -> String {
        let created = self
            .cognito(
                case,
                "CreateIdentityPool",
                &json!({
                    "IdentityPoolName": name,
                    "AllowUnauthenticatedIdentities": false,
                    "SupportedLoginProviders": {LOGIN_PROVIDER: "declared-app-id"},
                }),
            )
            .await;
        created["IdentityPoolId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: CreateIdentityPool answers an id"))
            .to_string()
    }

    /// One trail of this Region delivering at the bucket's root, started and reporting that it
    /// is logging — the trail a client creates when it points one at a bucket of its own.
    pub(crate) async fn logging_trail(&self, case: &str, trail: &str, bucket: &str) {
        self.cloudtrail(
            case,
            "CreateTrail",
            &json!({
                "Name": trail,
                "S3BucketName": bucket,
                "IsMultiRegionTrail": false,
                "IncludeGlobalServiceEvents": false,
            }),
        )
        .await;
        self.cloudtrail(case, "StartLogging", &json!({"Name": trail}))
            .await;
        let status = self
            .cloudtrail(case, "GetTrailStatus", &json!({"Name": trail}))
            .await;
        assert_eq!(
            status.get("IsLogging"),
            Some(&json!(true)),
            "case {case:?}: the trail must report itself logging, got {status}"
        );
    }

    /// Tag `pool_id` — one management WRITE of Amazon Cognito Identity, addressed by the pool's
    /// ARN in this Region.
    pub(crate) async fn tag_pool(&self, case: &str, pool_id: &str, value: &str) {
        self.cognito(
            case,
            "TagResource",
            &json!({
                "ResourceArn": pool_arn(&self.region, pool_id),
                "Tags": {"delivery": value},
            }),
        )
        .await;
    }
}

/// The partition's leader Region, stated once for the whole tree
/// (`service_common::management_events::PARTITION_LEADER_REGION`) — which is also the Region a
/// bucket created with no location constraint lands in.
pub(crate) const LEADER_REGION: &str = ::service_common::management_events::PARTITION_LEADER_REGION;

/// The account every trail, bucket, pool and record below belongs to.
pub(crate) fn account() -> String {
    engine::emulator_account_id().to_string()
}

/// The ARN of the identity pool `pool_id` in `region`, which is how a caller addresses it.
pub(crate) fn pool_arn(region: &str, pool_id: &str) -> String {
    format!(
        "arn:aws:cognito-identity:{region}:{}:identitypool/{pool_id}",
        account()
    )
}

/// The whole log-file area of a trail carrying NO key prefix, for the calls of `region`:
/// `AWSLogs/<account>/CloudTrail/<region>/`, which is the prefix a consumer of that trail reads.
pub(crate) fn delivery_prefix(region: &str) -> String {
    format!(
        "{LOG_FILE_ROOT_SEGMENT}/{}/{LOG_FILE_SERVICE_SEGMENT}/{region}/",
        account()
    )
}

/// The text a record holds at `member`, or `""` for one that holds none.
pub(crate) fn text(record: &Value, member: &str) -> String {
    record
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Assert `key` is a log-file key of the trail delivering under `prefix`: the DAY the records
/// belong to, then the documented file name — `<account>_CloudTrail_<region>_<YYYYMMDDTHHmm>Z_`
/// plus the unique field and the suffix.
///
/// `prefix` is what the listing selected on, so what this reads is everything BELOW it: the
/// day folder and the name, which is the half of the layout a listing cannot have established.
fn assert_delivered_key_layout(case: &str, prefix: &str, region: &str, key: &str) {
    let Some(rest) = key.strip_prefix(prefix) else {
        panic!("case {case:?}: expected a delivered object under {prefix:?}, got {key:?}");
    };
    let Some((day, name)) = rest.rsplit_once('/') else {
        panic!("case {case:?}: expected a day folder in {rest:?}");
    };
    let parts: Vec<&str> = day.split('/').collect();
    let dated = matches!(parts.as_slice(), [year, month, day]
        if year.len() == 4
            && month.len() == 2
            && day.len() == 2
            && [year, month, day]
                .iter()
                .all(|part| part.chars().all(|digit| digit.is_ascii_digit())));
    assert!(
        dated,
        "case {case:?}: expected the YYYY/MM/DD of the records, got {day:?} in {key:?}"
    );
    let expected = format!(
        "{}_{LOG_FILE_SERVICE_SEGMENT}_{region}_",
        account()
    );
    assert!(
        name.starts_with(&expected) && name.ends_with(LOG_FILE_SUFFIX),
        "case {case:?}: expected a file named {expected}<minute>Z_<unique>{LOG_FILE_SUFFIX}, \
         got {name:?}"
    );
}

/// RULE: the management call of another service is delivered into the logging trail of the Region
/// the call was SIGNED for, under that Region's own key area, and the record carries that Region.
///
/// The rows differ along the Region alone: the partition's leader Region and two Regions that are
/// not it, each with its own emulator, bucket, trail and pool — a single-Region trail that logs no
/// global-service events covers the calls of its own Region and of no other.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_management_call_is_delivered_in_the_region_it_is_signed_for() {
    for (index, region) in [LEADER_REGION, "us-west-2", "eu-central-1"]
        .into_iter()
        .enumerate()
    {
        let case = region;
        let emulator = Emulator::new(region);
        let bucket = format!("signed-region-trail-logs-{index}");
        let trail = format!("signed-region-trail-{index}");
        emulator.log_bucket(case, &bucket).await;
        emulator.logging_trail(case, &trail, &bucket).await;
        let pool_id = emulator
            .identity_pool(case, &format!("signed-region-pool-{index}"))
            .await;
        emulator
            .tag_pool(case, &pool_id, "management-marker")
            .await;

        let prefix = delivery_prefix(region);
        let (keys, records) = emulator.delivered(&bucket, &prefix).await;
        for key in &keys {
            assert_delivered_key_layout(case, &prefix, region, key);
        }
        let delivered: Vec<&Value> = records
            .iter()
            .filter(|record| {
                text(record, "eventName") == "TagResource"
                    && text(record, "eventSource") == COGNITO_EVENT_SOURCE
            })
            .collect();
        let names: Vec<(String, String, String)> = records
            .iter()
            .map(|record| {
                (
                    text(record, "eventSource"),
                    text(record, "eventName"),
                    text(record, "awsRegion"),
                )
            })
            .collect();
        assert_eq!(
            delivered.len(),
            1,
            "case {case:?}: expected the identity-pool tagging delivered exactly once, got the \
             records {names:?}"
        );
        let record = delivered[0];
        assert_eq!(
            (
                text(record, "awsRegion").as_str(),
                text(record, "eventCategory").as_str(),
                record.get("managementEvent"),
            ),
            (region, MANAGEMENT_CATEGORY, Some(&json!(true))),
            "case {case:?}: expected a management record of this Region, got {record}"
        );
    }
}

