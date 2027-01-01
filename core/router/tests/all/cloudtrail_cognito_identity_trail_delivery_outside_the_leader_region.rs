// SPDX-License-Identifier: CC0-1.0

//! WHERE a logging trail's destination bucket lives, on the emulator a customer STARTS: the
//! binary on its own port, reached over TLS with SigV4-signed calls.
//!
//! RULE: a trail delivers its log files into the bucket its `S3BucketName` names, WHEREVER that
//! bucket lives — the destination is a bucket name and nothing else, a bucket name is global to
//! Amazon S3 while a bucket lives in one Region and is served at that Region's endpoint, so a
//! trail delivers into a bucket of another Region exactly as into one of its own. Which Region
//! the records belong to is a separate fact, carried by the key the files land under
//! (`AWSLogs/<account-id>/CloudTrail/<region>/`).
//!
//! The axis only this test crate reaches is request authentication ON: a request whose SigV4
//! credential scope names another Region than the addressed bucket's is refused for its
//! authorization header rather than served, and that judgement is taken only for a credential
//! whose secret the process can read — which is the STARTED binary's published key pair. So a
//! delivery addressed at the Region of the recorded call, rather than at the bucket, is refused
//! exactly here and nowhere an in-process suite can see it. The Region every call below is served
//! in is also NOT the partition's leader one, which is only where a partition's global services
//! record.
//!
//! The rows span what the rule generalises over: whether the destination bucket lives in the
//! Region the calls are served in or in another one.
//!
//! WHAT THIS SUITE DELIBERATELY DOES NOT HOLD, and why: this crate's one integration-test target
//! links every service crate of the workspace and has to stay inside the link budget the merge
//! gate measures, so the suite is the SHORTEST driving of the rule above. One MANAGEMENT call is
//! the whole instrument, because the rule lives in the one log-file writer both event categories
//! are delivered through (`service_common::trail_log_files::DeliveredLogFile::deliver`): WHICH
//! records a trail logs is a different rule, held by
//! [`crate::cloudtrail_identity_pool_trail_delivery_is_prompt`] on this same binary and, over a
//! wider table, by the CloudTrail crate's own
//! `tests/all/trail_delivery_of_identity_pool_calls.rs`, which is also where what a delivered
//! FILE carries is held, a gunzip reader living there. Here a delivered file is asserted by its
//! key layout and by which bucket it arrived in — on a single look taken straight after the call
//! answered, with no polling anywhere, because a trail's delivery is made while the call that
//! caused it is being served.

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::Started;
use crate::query_wire::elements;

/// The account every generated emulator presents (`engine::EMULATOR_ACCOUNT_ID`), which owns the
/// buckets, the pool and the trails, and names every delivered log file's prefix.
const ACCOUNT: &str = "000000000000";

/// The Region every call below is served in: NOT `us-east-1`, which is where a partition's global
/// services record.
const REGION: &str = "us-west-2";

/// The Region the SECOND log bucket lives in — another Region than the calls are served in, which
/// is the destination a trail may be pointed at just as well. It is also the Region a
/// `CreateBucket` that names no location constraint places a bucket in ("If you don't specify a
/// Region, the bucket is created in the US East (N. Virginia) Region").
const OTHER_REGION: &str = "us-east-1";

/// The two log buckets: one in the Region the calls are served in, one in another Region.
const BUCKET_IN_REGION: &str = "trail-destination-in-the-served-region";
const BUCKET_IN_ANOTHER_REGION: &str = "trail-destination-in-another-region";

/// The two trails, one per bucket.
const TRAIL_IN_REGION: &str = "trail-destination-in-region";
const TRAIL_IN_ANOTHER_REGION: &str = "trail-destination-another-region";

/// The `X-Amz-Target` prefix of each service called below, and the `awsJson1_1` content type both
/// speak.
const CLOUDTRAIL_TARGET_PREFIX: &str = "CloudTrail_20131101.";
const IDENTITY_TARGET_PREFIX: &str = "AWSCognitoIdentityService.";
const JSON_CONTENT_TYPE: &str = "application/x-amz-json-1.1";

/// The segments of a CloudTrail log-file key, and what such a file's name ends with.
const LOG_FILE_ROOT_SEGMENT: &str = "AWSLogs";
const LOG_FILE_SERVICE_SEGMENT: &str = "CloudTrail";
const LOG_FILE_SUFFIX: &str = ".json.gz";

/// The emulator this suite starts, with the calls it makes on it.
struct Account<'a> {
    started: &'a Started,
}

impl Account<'_> {
    /// One signed `awsJson1_1` call, made in [`REGION`], that has to be served.
    fn served(&self, signing_name: &str, target: &str, operation: &str, body: &Value) -> Value {
        let (status, text) = self.started.rpc_in_region(
            REGION,
            signing_name,
            &format!("{target}{operation}"),
            JSON_CONTENT_TYPE,
            body,
        );
        assert_eq!(
            status,
            200,
            "{signing_name} {operation} must answer 200, got {status} with {text}; the log:\n{}",
            self.started.log()
        );
        serde_json::from_str(&text).unwrap_or(Value::Null)
    }

    fn cloudtrail(&self, operation: &str, body: &Value) -> Value {
        self.served("cloudtrail", CLOUDTRAIL_TARGET_PREFIX, operation, body)
    }

    fn identity(&self, operation: &str, body: &Value) -> Value {
        self.served("cognito-identity", IDENTITY_TARGET_PREFIX, operation, body)
    }

    /// A log bucket living in `region`, carrying the policy CloudTrail's own documentation states
    /// for a destination: the ACL check on the bucket, and the object write scoped to the AREA a
    /// trail of this account delivers into.
    ///
    /// A bucket of the Region a create with no location constraint places one in states none; any
    /// other Region's bucket states its own, which is what a client of that Region sends.
    fn log_bucket(&self, bucket: &str, region: &str) {
        let configuration = match region == OTHER_REGION {
            true => Vec::new(),
            false => format!(
                "<CreateBucketConfiguration><LocationConstraint>{region}\
                 </LocationConstraint></CreateBucketConfiguration>"
            )
            .into_bytes(),
        };
        let (status, text) = self.started.call_in_region(
            region,
            "s3",
            "PUT",
            &format!("/{bucket}"),
            &[("content-type", "application/xml")],
            configuration,
        );
        assert_eq!(
            status, 200,
            "CreateBucket({bucket:?}) in {region} must succeed, got {status} with {text}"
        );
        let policy = json!({
            "Version": "2012-10-17",
            "Statement": [
                {
                    "Effect": "Allow",
                    "Principal": { "Service": "cloudtrail.amazonaws.com" },
                    "Action": "s3:GetBucketAcl",
                    "Resource": format!("arn:aws:s3:::{bucket}"),
                },
                {
                    "Effect": "Allow",
                    "Principal": { "Service": "cloudtrail.amazonaws.com" },
                    "Action": "s3:PutObject",
                    "Resource":
                        format!("arn:aws:s3:::{bucket}/{LOG_FILE_ROOT_SEGMENT}/{ACCOUNT}/*"),
                    "Condition": {
                        "StringEquals": { "s3:x-amz-acl": "bucket-owner-full-control" },
                    },
                },
            ],
        })
        .to_string();
        let (status, text) = self.started.call_in_region(
            region,
            "s3",
            "PUT",
            &format!("/{bucket}?policy"),
            &[("content-type", "application/json")],
            policy.into_bytes(),
        );
        assert!(
            (200..300).contains(&status),
            "PutBucketPolicy({bucket:?}) must succeed, got {status} with {text}"
        );
    }

    /// Every object key `bucket` holds under the delivery area of this Region's calls — ONE look,
    /// signed for the Region that bucket lives in, which is the Region whose endpoint serves it.
    fn delivered_keys(&self, bucket: &str, region: &str) -> Vec<String> {
        let prefix =
            format!("{LOG_FILE_ROOT_SEGMENT}/{ACCOUNT}/{LOG_FILE_SERVICE_SEGMENT}/{REGION}/");
        let (status, text) = self.started.call_in_region(
            region,
            "s3",
            "GET",
            &format!("/{bucket}?list-type=2&prefix={prefix}"),
            &[],
            Vec::new(),
        );
        assert_eq!(
            status, 200,
            "ListObjectsV2({bucket:?}, {prefix:?}) must succeed, got {status} with {text}"
        );
        let mut keys = elements(&text, "Key");
        keys.sort();
        keys
    }

    /// A trail delivering into `bucket`, started, and reporting itself logging.
    fn logging_trail(&self, name: &str, bucket: &str) {
        let created = self.cloudtrail(
            "CreateTrail",
            &json!({
                "Name": name,
                "S3BucketName": bucket,
                "IsMultiRegionTrail": false,
                "IncludeGlobalServiceEvents": false,
            }),
        );
        let trail_arn = created["TrailARN"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateTrail({name}) must report a TrailARN, got {created}"))
            .to_string();
        self.cloudtrail("StartLogging", &json!({ "Name": trail_arn }));
        let status = self.cloudtrail("GetTrailStatus", &json!({ "Name": trail_arn }));
        assert_eq!(
            status.get("IsLogging"),
            Some(&json!(true)),
            "the trail {name} must report itself logging, got {status}"
        );
    }
}

/// RULE: a trail delivers into the bucket its `S3BucketName` names wherever that bucket lives —
/// in the Region the calls are served in or in another one.
#[test]
fn a_trail_delivers_into_its_destination_bucket_wherever_that_bucket_lives() {
    let started = Started::start();
    let account = Account { started: &started };
    account.log_bucket(BUCKET_IN_REGION, REGION);
    account.log_bucket(BUCKET_IN_ANOTHER_REGION, OTHER_REGION);
    account.logging_trail(TRAIL_IN_REGION, BUCKET_IN_REGION);
    account.logging_trail(TRAIL_IN_ANOTHER_REGION, BUCKET_IN_ANOTHER_REGION);

    // One MANAGEMENT call of the account, under the selectors the creates gave both trails —
    // "trails created without specific event selectors will be configured to log all read and
    // write management events".
    let pool = account.identity(
        "CreateIdentityPool",
        &json!({
            "IdentityPoolName": "destination-region-identity-pool",
            "AllowUnauthenticatedIdentities": true,
        }),
    );
    let pool_id = pool["IdentityPoolId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateIdentityPool must report an IdentityPoolId, got {pool}"))
        .to_string();
    account.identity(
        "TagResource",
        &json!({
            "ResourceArn":
                format!("arn:aws:cognito-identity:{REGION}:{ACCOUNT}:identitypool/{pool_id}"),
            "Tags": { "delivery": "marker" },
        }),
    );

    // (case, the bucket, the Region it lives in)
    let rows = [
        (
            "a destination bucket of the Region the call was served in",
            BUCKET_IN_REGION,
            REGION,
        ),
        (
            "a destination bucket of ANOTHER Region",
            BUCKET_IN_ANOTHER_REGION,
            OTHER_REGION,
        ),
    ];
    for (case, bucket, region) in rows {
        let keys = account.delivered_keys(bucket, region);
        assert!(
            keys.iter().any(|key| key.ends_with(LOG_FILE_SUFFIX)),
            "case {case:?}: expected a {LOG_FILE_SUFFIX} log file under the trail's area of \
             {REGION} in {bucket} ({region}), got {keys:?}; the log:\n{}",
            started.log()
        );
    }
}
