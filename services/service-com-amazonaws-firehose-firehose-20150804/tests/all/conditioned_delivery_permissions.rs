// SPDX-License-Identifier: CC0-1.0

//! A delivery whose permissions are CONDITIONED is decided against the values the write itself
//! carries.
//!
//! The rule under test: a delivered object is written by Amazon Data Firehose under the role the
//! destination configuration names ("the Amazon Resource Name (ARN) of the Amazon Web Services
//! credentials" — `S3DestinationConfiguration$RoleARN`), so it is an ordinary request of that
//! principal, made over TLS. A statement of either document in force on it — the role's own
//! identity policies and the destination bucket's own policy — may condition what it states on
//! the request's own values, and such a clause is decided against what this write really carries:
//! `aws:SecureTransport`, "whether the request was sent using SSL", is TRUE for it. So a bucket
//! that refuses unencrypted access (`Deny` of `s3:*` whenever `aws:SecureTransport` is `false`,
//! the statement a bucket is given to require TLS) takes the delivery all the same, a grant the
//! role holds only over an encrypted transport is the grant it is, and only a clause that really
//! is about this write — one that holds for an encrypted request — withholds it. A clause over a
//! key the write states no value for keeps its fail-closed reading: it grants nothing and
//! refuses all the same.
//!
//! This is what a delivery stream deployed the ordinary way runs into: a destination bucket
//! created with TLS required carries exactly that conditioned `Deny`, and a delivery into it is
//! written in AWS.
//!
//! The rows differ along what the rule generalises over: WHICH document carries the conditioned
//! statement (the destination bucket's policy, the role's own identity policy, both at once),
//! the EFFECT it states, and WHICH WAY its clause is written (about an unencrypted request,
//! about an encrypted one, over a key the write carries no value for). Each row is driven by its
//! own test over its own emulator, so no row waits on another.
//!
//! The four services a row spans are the ones `core/router/src/lib.rs` mounts on one engine: the
//! delivery is Firehose's, the bucket, its policy and the delivered object are Amazon S3's, the
//! role and the decision about its own documents are IAM's, and what a withheld write reports is
//! read back through CloudWatch Logs' own `GetLogEvents` — the same four
//! [`super::delivery_honours_the_destination_bucket_policy`] drives, whose request path, IAM
//! caller and bucket helpers this suite reuses.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::delivery_honours_the_destination_bucket_policy::{
    create_bucket, iam, json_call, keys_under, put_bucket_policy, send, trust_policy,
};

/// The log group every row's destination reports a withheld write into.
const LOG_GROUP: &str = "/aws/kinesisfirehose/conditioned-permissions";

/// The prefix every row's objects are delivered under.
const PREFIX: &str = "data/";

/// The service principal a role Firehose delivers under has to trust.
const FIREHOSE_PRINCIPAL: &str = "firehose.amazonaws.com";

/// The object write a delivery makes, which every statement below is written about.
const WRITE_ACTION: &str = "s3:PutObject";

/// The condition key every row's clause is written over: "`aws:SecureTransport` — whether the
/// request was sent using SSL" (the AWS General Reference's global condition keys).
const TRANSPORT_KEY: &str = "aws:SecureTransport";

/// A key the delivery's write carries no value for, so a clause over it cannot be decided —
/// "`aws:SourceVpc` — the VPC the request came through", which a delivery made by the service
/// itself does not come through.
const UNDECIDABLE_KEY: &str = "aws:SourceVpc";

/// The `errorCode` Amazon S3 answers a write the permissions in force do not allow with, which is
/// what the destination's own logging then reports.
const ACCESS_DENIED: &str = "S3.AccessDenied";

/// The status a stream that can take a record reports.
const ACTIVE: &str = "ACTIVE";

/// How long a row waits for the object or the event it expects: far longer than the emulator's
/// own delivery span, so a loaded host never fails a row the clock would have served.
const DELIVERY_DEADLINE: Duration = Duration::from_secs(120);

/// How often the destination, the log stream and a stream's own status are looked at while
/// waiting.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// What a row's destination bucket states about the write: the statement's effect and the
/// `Condition` element it carries.
type BucketStatement = (&'static str, fn() -> Value);

/// One row: what the role's own policy states, what the destination bucket's policy states, and
/// whether the delivery is then written.
struct Row {
    case: &'static str,
    /// Names this row's bucket, stream, role and log stream, so rows cannot collide.
    name: &'static str,
    /// The `Condition` element the role's own grant of the write carries, or `None` for a grant
    /// stated outright.
    role_condition: Option<fn() -> Value>,
    /// The statement the destination bucket carries ([`BucketStatement`]), or `None` for a
    /// bucket carrying no policy at all.
    bucket_statement: Option<BucketStatement>,
    /// Whether the delivery reaches the destination bucket.
    delivers: bool,
}

/// A clause over [`TRANSPORT_KEY`] whose value is `value`, as a policy writes one.
fn transport(value: &str) -> Value {
    json!({ "Bool": { TRANSPORT_KEY: value } })
}

/// The clause a bucket requiring TLS carries, in AWS's own published idiom: the request arrived
/// UNENCRYPTED.
fn plaintext() -> Value {
    transport("false")
}

/// The clause that holds for a request that arrived over TLS.
fn encrypted() -> Value {
    transport("true")
}

/// A clause over a key the delivery's write states no value for ([`UNDECIDABLE_KEY`]).
fn undecidable() -> Value {
    json!({ "StringEquals": { UNDECIDABLE_KEY: "vpc-09f7c8b2a1d4e6f30" } })
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a destination bucket that refuses unencrypted access",
            name: "tls-required",
            role_condition: None,
            bucket_statement: Some(("Deny", plaintext)),
            delivers: true,
        },
        Row {
            case: "a destination bucket whose deny is about an encrypted request",
            name: "tls-denied",
            role_condition: None,
            bucket_statement: Some(("Deny", encrypted)),
            delivers: false,
        },
        Row {
            case: "a destination bucket granting the write only over an encrypted transport",
            name: "granted-over-tls",
            role_condition: None,
            bucket_statement: Some(("Allow", encrypted)),
            delivers: true,
        },
        Row {
            case: "a role whose own grant holds only over an encrypted transport",
            name: "role-granted-over-tls",
            role_condition: Some(encrypted),
            bucket_statement: None,
            delivers: true,
        },
        Row {
            case: "a role whose own grant holds only over an unencrypted transport",
            name: "role-granted-over-plaintext",
            role_condition: Some(plaintext),
            bucket_statement: None,
            delivers: false,
        },
        Row {
            case: "a bucket requiring TLS and a role granted only over it, as a deployment \
                   writes both",
            name: "both-conditioned",
            role_condition: Some(encrypted),
            bucket_statement: Some(("Deny", plaintext)),
            delivers: true,
        },
        Row {
            case: "a role grant conditioned on a key the write states no value for",
            name: "role-grant-undecidable",
            role_condition: Some(undecidable),
            bucket_statement: None,
            delivers: false,
        },
        Row {
            case: "a bucket deny conditioned on a key the write states no value for",
            name: "bucket-deny-undecidable",
            role_condition: None,
            bucket_statement: Some(("Deny", undecidable)),
            delivers: false,
        },
    ]
}

/// This row's bucket, named after it.
fn bucket_of(row: &Row) -> String {
    format!("firehose-conditioned-{}", row.name)
}

/// This row's delivery role, named after it.
fn role_of(row: &Row) -> String {
    format!("firehose-conditioned-{}", row.name)
}

#[tokio::test]
async fn a_bucket_requiring_tls_takes_the_delivery() {
    drive(&row("tls-required")).await;
}

#[tokio::test]
async fn a_bucket_denying_encrypted_writes_withholds_the_delivery() {
    drive(&row("tls-denied")).await;
}

#[tokio::test]
async fn a_bucket_granting_the_write_over_tls_takes_the_delivery() {
    drive(&row("granted-over-tls")).await;
}

#[tokio::test]
async fn a_role_granted_over_tls_delivers() {
    drive(&row("role-granted-over-tls")).await;
}

#[tokio::test]
async fn a_role_granted_only_over_plaintext_delivers_nothing() {
    drive(&row("role-granted-over-plaintext")).await;
}

#[tokio::test]
async fn a_conditioned_grant_and_a_conditioned_deny_together_deliver() {
    drive(&row("both-conditioned")).await;
}

#[tokio::test]
async fn a_grant_over_a_key_the_write_does_not_carry_grants_nothing() {
    drive(&row("role-grant-undecidable")).await;
}

#[tokio::test]
async fn a_deny_over_a_key_the_write_does_not_carry_still_refuses() {
    drive(&row("bucket-deny-undecidable")).await;
}

/// The row of the table named `name` — one row is one test above, so a row's own emulator,
/// bucket, role and stream are its own.
fn row(name: &str) -> Row {
    rows()
        .into_iter()
        .find(|row| row.name == name)
        .unwrap_or_else(|| panic!("the table holds a row named {name:?}"))
}

/// Firehose, Amazon S3, IAM and CloudWatch Logs on ONE engine, as `core/router/src/lib.rs`
/// mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_firehose_firehose_20150804::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// Drive ONE row end to end: the role and its grant, the destination bucket and its policy, the
/// stream, one put, and then what the destination holds and what its logging reports.
async fn drive(row: &Row) {
    let case = row.case;
    let router = emulator();
    let bucket = bucket_of(row);
    let role = role_of(row);
    let role_arn = given_role(&router, row, &role, &bucket).await;
    json_call(
        &router,
        case,
        "logs",
        "Logs_20140328.CreateLogGroup",
        json!({ "logGroupName": LOG_GROUP }),
    )
    .await;
    create_bucket(&router, case, &bucket).await;
    if let Some((effect, condition)) = row.bucket_statement {
        let document = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": effect,
                "Principal": { "AWS": role_arn },
                "Action": WRITE_ACTION,
                "Resource": format!("arn:aws:s3:::{bucket}/*"),
                "Condition": condition(),
            }],
        });
        put_bucket_policy(&router, case, &bucket, &document).await;
    }

    json_call(
        &router,
        case,
        "firehose",
        "Firehose_20150804.CreateDeliveryStream",
        json!({
            "DeliveryStreamName": row.name,
            "DeliveryStreamType": "DirectPut",
            "ExtendedS3DestinationConfiguration": {
                "RoleARN": role_arn,
                "BucketARN": format!("arn:aws:s3:::{bucket}"),
                "Prefix": PREFIX,
                // What a deployed destination compresses its objects with, and the shortest
                // buffering the hints admit, so one put is one delivery attempt.
                "CompressionFormat": "GZIP",
                "BufferingHints": { "SizeInMBs": 1, "IntervalInSeconds": 0 },
                "CloudWatchLoggingOptions": {
                    "Enabled": true,
                    "LogGroupName": LOG_GROUP,
                    "LogStreamName": row.name,
                },
            },
        }),
    )
    .await;
    // The stream is waited for by its own reported STATUS, never by the clock: a stream still
    // `CREATING` takes no record.
    active(&router, case, row.name).await;
    json_call(
        &router,
        case,
        "firehose",
        "Firehose_20150804.PutRecord",
        json!({
            "DeliveryStreamName": row.name,
            "Record": {
                "Data": aws_smithy_types::base64::encode(
                    format!("a record of {}", row.name).as_bytes(),
                ),
            },
        }),
    )
    .await;

    // What this row expects is waited for: the object a permitted write creates, or the event a
    // withheld one reports. Both are CONTENT, so nothing here is timed.
    if row.delivers {
        let keys = delivered(&router, case, &bucket).await;
        assert!(
            keys.iter().all(|key| key.starts_with(PREFIX)),
            "case {case:?}: every delivered object goes under {PREFIX:?}, got {keys:?}"
        );
        let events = log_events(&router, row.name).await;
        assert!(
            events.is_empty(),
            "case {case:?}: a delivery the permissions allow reports nothing, got {events:?}"
        );
    } else {
        let events = reported(&router, case, row.name).await;
        let document: Value = serde_json::from_str(
            events[0]["message"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a reported event carries a message")),
        )
        .unwrap_or_else(|error| panic!("case {case:?}: the event is a JSON document: {error}"));
        assert_eq!(
            document["errorCode"],
            json!(ACCESS_DENIED),
            "case {case:?}: expected errorCode {ACCESS_DENIED:?}, got {document}"
        );
        // Read once the report has arrived, so an empty destination here is a write that was
        // withheld rather than one still owed.
        let keys = keys_under(&router, case, &bucket, PREFIX).await;
        assert!(
            keys.is_empty(),
            "case {case:?}: a withheld delivery writes no object, got {keys:?}"
        );
    }
}

/// The role this row delivers under: trusting Firehose, and granting the object write this row's
/// own clause conditions, over this row's bucket alone.
async fn given_role(
    router: &MultiServiceRouter,
    row: &Row,
    name: &str,
    bucket: &str,
) -> String {
    let case = row.case;
    iam(
        router,
        case,
        "CreateRole",
        &[
            ("RoleName", name),
            ("AssumeRolePolicyDocument", &trust_policy(FIREHOSE_PRINCIPAL)),
        ],
    )
    .await;
    let mut statement = json!({
        "Effect": "Allow",
        "Action": WRITE_ACTION,
        "Resource": format!("arn:aws:s3:::{bucket}/*"),
    });
    if let Some(condition) = row.role_condition {
        statement["Condition"] = condition();
    }
    let document = json!({ "Version": "2012-10-17", "Statement": [statement] }).to_string();
    iam(
        router,
        case,
        "PutRolePolicy",
        &[
            ("RoleName", name),
            ("PolicyName", "deliver"),
            ("PolicyDocument", &document),
        ],
    )
    .await;
    format!("arn:aws:iam::{}:role/{name}", engine::emulator_account_id())
}

/// The events `LOG_GROUP`/`stream` holds, read through CloudWatch Logs' own `GetLogEvents`.
///
/// A stream the account does not hold holds no event, which is what a group nothing was ever
/// reported into looks like.
async fn log_events(router: &MultiServiceRouter, stream: &str) -> Vec<Value> {
    let (status, body) = send(
        router,
        "logs",
        "POST",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1"),
            ("x-amz-target", "Logs_20140328.GetLogEvents"),
        ],
        json!({
            "logGroupName": LOG_GROUP,
            "logStreamName": stream,
            "startFromHead": true,
        })
        .to_string()
        .into_bytes(),
    )
    .await;
    if status != 200 {
        return Vec::new();
    }
    let answered: Value =
        serde_json::from_slice(&body).expect("GetLogEvents answers a JSON document");
    answered["events"].as_array().cloned().unwrap_or_default()
}

/// Wait until the stream `name` reports `ACTIVE`, or fail naming the row once
/// [`DELIVERY_DEADLINE`] has passed.
async fn active(router: &MultiServiceRouter, case: &str, name: &str) {
    let deadline = Instant::now() + DELIVERY_DEADLINE;
    loop {
        let described = json_call(
            router,
            case,
            "firehose",
            "Firehose_20150804.DescribeDeliveryStream",
            json!({ "DeliveryStreamName": name }),
        )
        .await;
        let status = described["DeliveryStreamDescription"]["DeliveryStreamStatus"].clone();
        if status == json!(ACTIVE) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the stream {name:?} must reach {ACTIVE}, got {status}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The keys `bucket` holds under [`PREFIX`] once at least one is there, or a failure naming the
/// row once [`DELIVERY_DEADLINE`] has passed.
async fn delivered(router: &MultiServiceRouter, case: &str, bucket: &str) -> Vec<String> {
    let deadline = Instant::now() + DELIVERY_DEADLINE;
    loop {
        let keys = keys_under(router, case, bucket, PREFIX).await;
        if !keys.is_empty() {
            return keys;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a delivered object under {PREFIX:?} of {bucket:?}, got none"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The events this row's log stream holds once at least one is there, or a failure naming the
/// row once [`DELIVERY_DEADLINE`] has passed.
async fn reported(router: &MultiServiceRouter, case: &str, stream: &str) -> Vec<Value> {
    let deadline = Instant::now() + DELIVERY_DEADLINE;
    loop {
        let events = log_events(router, stream).await;
        if !events.is_empty() {
            return events;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a reported delivery error in {stream:?}, got none"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
