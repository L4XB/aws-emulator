// SPDX-License-Identifier: CC0-1.0

//! The Amazon S3 bucket a stack's agent access configuration stores its artifacts in,
//! driven end to end with the service that owns that bucket mounted beside this one.
//!
//! RULE: `AgentAccessConfig.S3BucketArn` REFERENCES a bucket rather than describing one, so
//! every write that turns an artifact upload on — `CreateStack`, and the `UpdateStack` whose
//! merged configuration has one on — resolves that reference where Amazon S3 holds it before
//! anything is stored, and refuses, HTTP 400 `InvalidParameterValueException`, a bucket the
//! account does not hold or one whose policy does not allow the WorkSpaces Applications
//! service principal `s3:ListBucket` on it. A refused write stores nothing: the name stays
//! unknown to `DescribeStacks` after a create, and a stack keeps the configuration it
//! already carries after an update. A configuration that uploads nothing references no
//! bucket for anything to resolve.
//!
//! The rows differ along what the rule generalises over: WHAT the bucket's policy says —
//! nothing at all, the listing granted to this service (with the documented source-account
//! condition and without it), every Amazon S3 action granted by wildcard, the listing
//! granted to another service, the listing denied beside the documented grant, the listing
//! conditioned on another account, and only the object actions granted — and
//! whether the account holds the bucket at all. The pure reading of a document is pinned
//! beside the service's own code (`src/state/agent_artifact_bucket.rs`); what this suite adds
//! is that the document a real `PutBucketPolicy` stored is the one a write is judged against.
//!
//! A bucket is an Amazon S3 resource, so Amazon S3 is mounted beside this service on ONE
//! engine and every bucket and policy a row rests on was written through Amazon S3's own
//! front door: nothing reaches into either store.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::refusal_messages::{error_message, not_found_sentence};
use crate::stack_fleet_lifecycle::error_code;

/// The Region every request below is signed for, and the one the buckets are created in.
const REGION: &str = "us-west-2";

/// The resource word AWS's refusal sentences use for a stack.
const STACK_KIND: &str = "stack";

/// The wire status this service's `ResourceNotFoundException` leaves with — the status
/// AppStream serves that refusal over (`crate::state::modelled_error_status` in the service
/// crate). This suite asserts the ABSENCE of a stack, not the status of the refusal.
const NOT_FOUND_STATUS: u16 = 400;

/// The `__type` AppStream answers a member value it cannot act on with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The service principal a bucket's policy has to grant for the uploads to reach it.
const AGENT_SERVICE_PRINCIPAL: &str = "appstream.amazonaws.com";

/// The account this emulator presents, which is the account the uploads are made for and the
/// value the documented grant's condition names.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// AWS's sentence for an artifact bucket the service cannot reach. Written out here,
/// independently of the service, so the assertion pins the text a client reads: everything
/// but the quoted bucket name is fixed.
fn unreachable_bucket_sentence(bucket: &str) -> String {
    format!(
        "Your AWS account does not own the S3 bucket '{bucket}' or the WorkSpaces \
         Applications service does not have s3:ListBucket permission to access this bucket. \
         For more details, please refer \
         https://docs.aws.amazon.com/appstream2/latest/developerguide/store-s3-bucket.html"
    )
}

/// One emulator: a shared engine with this service and the owner of buckets mounted on it,
/// and no signature checking (these cases assert service behaviour, not SigV4).
///
/// Its own harness rather than the single-service one the sibling suites drive
/// (`crate::stack_fleet_lifecycle::Emulator`): what this suite exercises is the hop into the
/// service that owns the referenced bucket, which needs that service mounted.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_appstream_photonadminproxyservice::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            engine,
        ));
        Self { router }
    }

    /// An Amazon S3 client over the in-process callback, built by the same shared
    /// construction this service's own probe uses — so a bucket created here is created
    /// exactly where a write will look for it.
    fn s3(&self) -> ::aws_sdk_s3::Client {
        let callback = EmbeddedEmulator::from_router(self.router.clone());
        ::service_common::s3_client::s3_client(&callback, REGION)
    }

    /// Send one AppStream operation through the awsJson1_1 front door and return
    /// `(status, body)`.
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.1")
            .header(
                "x-amz-target",
                format!("PhotonAdminProxyService.{operation}"),
            )
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{REGION}/appstream/\
                     aws4_request, SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload = response.into_body();
        let parsed = if payload.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&payload).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Send an AppStream operation that must succeed, returning its body.
    async fn ok(&self, case: &str, operation: &str, body: Value) -> Value {
        let (status, payload) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} must succeed, got {status} {payload}"
        );
        payload
    }
}

/// The ARN of the bucket `bucket`, as `S3BucketArn`'s pattern spells one.
fn bucket_arn(bucket: &str) -> String {
    format!("arn:aws:s3:::{bucket}")
}

/// Create `bucket` through Amazon S3's own front door, in [`REGION`].
async fn create_bucket(s3: &::aws_sdk_s3::Client, bucket: &str) {
    s3.create_bucket()
        .bucket(bucket)
        .create_bucket_configuration(
            ::aws_sdk_s3::types::CreateBucketConfiguration::builder()
                .location_constraint(::aws_sdk_s3::types::BucketLocationConstraint::from(REGION))
                .build(),
        )
        .send()
        .await
        .unwrap_or_else(|error| panic!("Amazon S3 must create {bucket:?}: {error:?}"));
}

/// Put `statements` on `bucket` as its whole policy, through Amazon S3's own front door.
async fn put_bucket_policy(s3: &::aws_sdk_s3::Client, bucket: &str, statements: Vec<Value>) {
    let document = json!({ "Version": "2012-10-17", "Statement": statements });
    s3.put_bucket_policy()
        .bucket(bucket)
        .policy(document.to_string())
        .send()
        .await
        .unwrap_or_else(|error| panic!("Amazon S3 must store the policy of {bucket:?}: {error:?}"));
}

/// The grant AWS's own documentation of this bucket writes: `s3:ListBucket`, to the service
/// principal, on the bucket itself, for the account the artifacts are stored for.
fn documented_grant(bucket: &str) -> Value {
    json!({
        "Effect": "Allow",
        "Principal": { "Service": AGENT_SERVICE_PRINCIPAL },
        "Action": "s3:ListBucket",
        "Resource": bucket_arn(bucket),
        "Condition": { "StringEquals": { "aws:SourceAccount": ACCOUNT } },
    })
}

/// One row of the class: the agent access configuration a write carries, and what the
/// service must answer — `None` for a write it must accept, or the sentence it must refuse
/// with.
struct Row {
    case: String,
    agent_access_config: Value,
    refusal: Option<String>,
}

/// A complete agent access configuration uploading screenshots to `bucket`, as
/// `AgentAccessConfig` declares one: the settings, the screen resolution and the image format
/// are its required members (`smithy_query(query="shape", shape="AgentAccessConfig")`).
fn uploading_to(bucket: &str) -> Value {
    json!({
        "Settings": [{ "AgentAction": "COMPUTER_VISION", "Permission": "ENABLED" }],
        "ScreenResolution": "W_1280xH_720",
        "ScreenImageFormat": "JPEG",
        "ScreenshotsUploadEnabled": true,
        "S3BucketArn": bucket_arn(bucket),
    })
}

/// The rows, over buckets Amazon S3 created and policies `PutBucketPolicy` stored.
async fn rows(emulator: &Emulator) -> Vec<Row> {
    let s3 = emulator.s3();

    // (the bucket, the policy it carries) — each created through Amazon S3's own front door.
    let granted = "agent-artifacts-granted";
    let unconditional = "agent-artifacts-unconditional";
    let wildcarded = "agent-artifacts-wildcarded";
    let unpolicied = "agent-artifacts-unpolicied";
    let objects_only = "agent-artifacts-objects-only";
    let other_service = "agent-artifacts-other-service";
    let other_account = "agent-artifacts-other-account";
    let denied = "agent-artifacts-denied";
    for bucket in [
        granted,
        unconditional,
        wildcarded,
        unpolicied,
        objects_only,
        other_service,
        other_account,
        denied,
    ] {
        create_bucket(&s3, bucket).await;
    }
    put_bucket_policy(&s3, granted, vec![documented_grant(granted)]).await;
    put_bucket_policy(
        &s3,
        unconditional,
        vec![json!({
            "Effect": "Allow",
            "Principal": { "Service": AGENT_SERVICE_PRINCIPAL },
            "Action": ["s3:ListBucket", "s3:GetObject", "s3:PutObject"],
            "Resource": [bucket_arn(unconditional), format!("{}/*", bucket_arn(unconditional))],
        })],
    )
    .await;
    put_bucket_policy(
        &s3,
        wildcarded,
        vec![json!({
            "Effect": "Allow",
            "Principal": { "Service": AGENT_SERVICE_PRINCIPAL },
            "Action": "s3:*",
            "Resource": "*",
        })],
    )
    .await;
    put_bucket_policy(
        &s3,
        objects_only,
        vec![json!({
            "Effect": "Allow",
            "Principal": { "Service": AGENT_SERVICE_PRINCIPAL },
            "Action": ["s3:GetObject", "s3:PutObject"],
            "Resource": format!("{}/*", bucket_arn(objects_only)),
        })],
    )
    .await;
    put_bucket_policy(
        &s3,
        other_service,
        vec![json!({
            "Effect": "Allow",
            "Principal": { "Service": "config.amazonaws.com" },
            "Action": "s3:ListBucket",
            "Resource": bucket_arn(other_service),
        })],
    )
    .await;
    put_bucket_policy(
        &s3,
        other_account,
        vec![json!({
            "Effect": "Allow",
            "Principal": { "Service": AGENT_SERVICE_PRINCIPAL },
            "Action": "s3:ListBucket",
            "Resource": bucket_arn(other_account),
            "Condition": { "StringEquals": { "aws:SourceAccount": "123456789012" } },
        })],
    )
    .await;
    put_bucket_policy(
        &s3,
        denied,
        vec![
            documented_grant(denied),
            json!({
                "Effect": "Deny",
                "Principal": { "Service": AGENT_SERVICE_PRINCIPAL },
                "Action": "s3:ListBucket",
                "Resource": bucket_arn(denied),
            }),
        ],
    )
    .await;

    // A bucket nothing created, so the account holds none under that name.
    let never_created = "agent-artifacts-never-created";

    vec![
        Row {
            case: "the grant AWS documents".to_string(),
            agent_access_config: uploading_to(granted),
            refusal: None,
        },
        Row {
            case: "the listing granted with no condition".to_string(),
            agent_access_config: uploading_to(unconditional),
            refusal: None,
        },
        Row {
            case: "every Amazon S3 action granted by wildcard".to_string(),
            agent_access_config: uploading_to(wildcarded),
            refusal: None,
        },
        Row {
            case: "Replay Session uploading to the granted bucket".to_string(),
            agent_access_config: json!({
                "Settings": [{ "AgentAction": "COMPUTER_VISION", "Permission": "ENABLED" }],
                "ScreenResolution": "W_1280xH_720",
                "ScreenImageFormat": "PNG",
                "ReplaySessionEnabled": true,
                "S3BucketArn": bucket_arn(granted),
            }),
            refusal: None,
        },
        Row {
            case: "an ungranted bucket under a configuration that uploads nothing"
                .to_string(),
            agent_access_config: json!({
                "Settings": [{ "AgentAction": "COMPUTER_VISION", "Permission": "ENABLED" }],
                "ScreenResolution": "W_1280xH_720",
                "ScreenImageFormat": "JPEG",
                "ScreenshotsUploadEnabled": false,
                "S3BucketArn": bucket_arn(unpolicied),
            }),
            refusal: None,
        },
        Row {
            case: "no agent access configuration at all".to_string(),
            agent_access_config: Value::Null,
            refusal: None,
        },
        Row {
            case: "a bucket carrying no policy at all".to_string(),
            agent_access_config: uploading_to(unpolicied),
            refusal: Some(unreachable_bucket_sentence(unpolicied)),
        },
        Row {
            case: "a policy granting only the object actions".to_string(),
            agent_access_config: uploading_to(objects_only),
            refusal: Some(unreachable_bucket_sentence(objects_only)),
        },
        Row {
            case: "a policy granting the listing to another service".to_string(),
            agent_access_config: uploading_to(other_service),
            refusal: Some(unreachable_bucket_sentence(other_service)),
        },
        Row {
            case: "a policy granting the listing for another account".to_string(),
            agent_access_config: uploading_to(other_account),
            refusal: Some(unreachable_bucket_sentence(other_account)),
        },
        Row {
            case: "a policy denying the listing beside the documented grant".to_string(),
            agent_access_config: uploading_to(denied),
            refusal: Some(unreachable_bucket_sentence(denied)),
        },
        Row {
            case: "a bucket the account does not hold".to_string(),
            agent_access_config: uploading_to(never_created),
            refusal: Some(unreachable_bucket_sentence(never_created)),
        },
    ]
}

/// The `CreateStack`/`UpdateStack` request body for `name` carrying `config`, or carrying no
/// agent access configuration at all when the row states none.
fn request(name: &str, config: &Value) -> Value {
    let mut body = json!({ "Name": name });
    if !config.is_null() {
        body["AgentAccessConfig"] = config.clone();
    }
    body
}

/// The configuration a partial update leaves on the stack: the stored one with every member
/// the update carries replacing the stored member, as the update shape documents ("supports
/// partial updates, so you only need to specify the fields you want to change",
/// `smithy_query(query="shape", shape="AgentAccessConfigForUpdate")`). An update carrying no
/// configuration at all leaves the stored one.
fn merged(stored: &Value, update: &Value) -> Value {
    let mut merged = stored.clone();
    if let Some(members) = update.as_object() {
        for (member, value) in members {
            merged[member] = value.clone();
        }
    }
    merged
}

/// Assert `operation` refused `body` with HTTP 400 `InvalidParameterValueException` and
/// `sentence`.
async fn refused(emulator: &Emulator, case: &str, operation: &str, body: Value, sentence: &str) {
    let (status, payload) = emulator.call(operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: {operation} must refuse the bucket with HTTP 400, got {status} \
         {payload}"
    );
    assert_eq!(
        error_code(&payload),
        INVALID_PARAMETER_VALUE,
        "case {case:?}: {operation} must answer {INVALID_PARAMETER_VALUE}, got {payload}"
    );
    assert_eq!(
        error_message(&payload),
        sentence,
        "case {case:?}: {operation} must state AWS's sentence for that refusal, got {payload}"
    );
}

/// The `AgentAccessConfig` the stack `name` reports, read back through `DescribeStacks`.
async fn reported_config(emulator: &Emulator, case: &str, name: &str) -> Value {
    let described = emulator
        .ok(case, "DescribeStacks", json!({ "Names": [name] }))
        .await;
    described["Stacks"][0]
        .get("AgentAccessConfig")
        .cloned()
        .unwrap_or(Value::Null)
}

#[tokio::test]
async fn create_stack_stores_only_an_artifact_bucket_this_service_can_list() {
    let emulator = Emulator::new();
    for (index, row) in rows(&emulator).await.into_iter().enumerate() {
        let name = format!("created-{index}");
        let body = request(&name, &row.agent_access_config);

        match &row.refusal {
            None => {
                let created = emulator.ok(&row.case, "CreateStack", body).await;
                let reported = created["Stack"]
                    .get("AgentAccessConfig")
                    .cloned()
                    .unwrap_or(Value::Null);
                assert_eq!(
                    reported, row.agent_access_config,
                    "case {:?}: the create must report the configuration it accepted, got \
                     {created}",
                    row.case
                );
                assert_eq!(
                    reported_config(&emulator, &row.case, &name).await,
                    row.agent_access_config,
                    "case {:?}: the stored stack must report the configuration the create \
                     accepted",
                    row.case
                );
            }
            Some(sentence) => {
                refused(&emulator, &row.case, "CreateStack", body, sentence).await;

                // A refused create stores nothing: the name it asked for is addressable by
                // nobody.
                let (status, payload) = emulator
                    .call("DescribeStacks", json!({ "Names": [&name] }))
                    .await;
                assert_eq!(
                    status, NOT_FOUND_STATUS,
                    "case {:?}: a refused create must leave {name:?} unknown, got {status} \
                     {payload}",
                    row.case
                );
                assert_eq!(
                    error_message(&payload),
                    not_found_sentence(STACK_KIND, &name),
                    "case {:?}: the read of {name:?} must report it as missing, got {payload}",
                    row.case
                );
            }
        }
    }
}

#[tokio::test]
async fn update_stack_resolves_the_artifact_bucket_it_would_write_and_keeps_the_stored_one() {
    let emulator = Emulator::new();
    let rows = rows(&emulator).await;
    // The configuration a stack starts out carrying: the first row the service accepts with
    // an upload on, which is what a refused update must leave in place.
    let attached = rows
        .iter()
        .find(|row| row.refusal.is_none() && row.agent_access_config["ScreenshotsUploadEnabled"] == json!(true))
        .map(|row| row.agent_access_config.clone())
        .expect("one row uploads to a bucket this service can list");

    for (index, row) in rows.iter().enumerate() {
        let name = format!("updated-{index}");
        emulator
            .ok(
                &row.case,
                "CreateStack",
                json!({ "Name": &name, "AgentAccessConfig": attached }),
            )
            .await;
        let body = request(&name, &row.agent_access_config);

        match &row.refusal {
            None => {
                let updated = emulator.ok(&row.case, "UpdateStack", body).await;
                // What the stack must end up carrying, stated from the documented partial
                // update rather than read back out of the response.
                let expected = merged(&attached, &row.agent_access_config);
                assert_eq!(
                    updated["Stack"]["AgentAccessConfig"], expected,
                    "case {:?}: the update must report the stored configuration with its own \
                     members applied ({expected}), got {updated}",
                    row.case
                );
                assert_eq!(
                    reported_config(&emulator, &row.case, &name).await,
                    expected,
                    "case {:?}: the stored stack must report what the update wrote",
                    row.case
                );
            }
            Some(sentence) => {
                refused(&emulator, &row.case, "UpdateStack", body, sentence).await;
                assert_eq!(
                    reported_config(&emulator, &row.case, &name).await,
                    attached,
                    "case {:?}: a refused update must leave the configuration the stack \
                     already carries in place",
                    row.case
                );
            }
        }
    }
}

#[tokio::test]
async fn the_same_create_is_taken_once_the_bucket_policy_grants_the_listing() {
    let emulator = Emulator::new();
    let s3 = emulator.s3();
    let bucket = "agent-artifacts-granted-later";
    create_bucket(&s3, bucket).await;

    let name = "granted-later";
    let config = uploading_to(bucket);
    let body = json!({ "Name": name, "AgentAccessConfig": config });
    let case = "before the bucket policy grants the listing";
    refused(
        &emulator,
        case,
        "CreateStack",
        body.clone(),
        &unreachable_bucket_sentence(bucket),
    )
    .await;

    // The grant goes on through Amazon S3's own front door, and the byte-identical create is
    // then the call that first succeeds.
    put_bucket_policy(&s3, bucket, vec![documented_grant(bucket)]).await;
    let case = "once the bucket policy grants the listing";
    let created = emulator.ok(case, "CreateStack", body).await;
    assert_eq!(
        created["Stack"]["AgentAccessConfig"], config,
        "case {case:?}: the create must report the configuration it accepted, got {created}"
    );
    assert_eq!(
        reported_config(&emulator, case, name).await,
        config,
        "case {case:?}: the stored stack must report the bucket and the upload flag"
    );
}
