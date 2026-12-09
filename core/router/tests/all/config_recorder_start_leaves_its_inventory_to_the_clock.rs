// SPDX-License-Identifier: CC0-1.0

//! What `StartConfigurationRecorder` has to answer from, and who takes the inventory a
//! recorder owes once it is recording.
//!
//! The rule under test: **a control-plane call that reports no resource state answers from
//! the control-plane record alone — the account-wide discovery a configuration recorder owes
//! once it begins recording is the RECORDER's own work, performed by its clock after the
//! call, so the call reads none of the account's resources and what it costs does not grow
//! with how many the account holds.** The recorder's status is what reports that work
//! (`ConfigurationRecorderStatus$lastStatus`, "the status of the latest recording event
//! processed by the recorder"), which is why the inventory is recorded as the events the
//! recorder processes rather than inside the start. A start that swept the account instead
//! would charge the whole documented bring-up — create the role, create the delivery bucket
//! and its policy, put the recorder, put the delivery channel, start it — a cost no client
//! budgets for, growing with every resource the account holds, before the client's first
//! read can even be issued.
//!
//! Three crates have to agree for that to hold, which is why the suite lives here: Amazon
//! SQS owns the queues and is the API the recorder reads them through, IAM holds the role the
//! recorder runs as, Amazon S3 holds the delivery bucket and the policy in force on it, and
//! Config records and reports. Every service is mounted on ONE engine, exactly as
//! `core/router/src/lib.rs` mounts them.
//!
//! The rows differ along what the rule generalises over: HOW MANY resources of a recorded
//! type the account already holds when recording starts (none, one, and many), and how the
//! recording group names that type (`allSupported`, and an explicit resource-type list).
//!
//! The reads between the start and the inventory are `SelectResourceConfig` only, which
//! reports what the account has RECORDED and observes nothing itself — so an inventory it
//! reports is one the recorder's own clock took, not one a read took for its own answer.
//!
//! Nothing here asserts on elapsed time or sleeps for a span: the inventory the clock owes is
//! waited for by polling the CONDITION under a generous deadline, and the one assertion about
//! the instant of the start is on the FIRST read after it, which the span the clock owes
//! guarantees.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The credential-scope header builder and the awsQuery helpers this crate already owns: a
// suite that writes its own drifts from the others in what it signs and how it reads XML.
use super::cloudformation_provisions_s3vectors_resources::authorization;
use super::query_wire::{element, form_encode};

/// The Region every request below is signed for, and so the Region every resource belongs
/// to.
const REGION: &str = "us-east-1";

/// Config's `X-Amz-Target` prefix (its model's service shape, `StarlingDoveService`) and the
/// signing name its credential scope carries (`sigv4Name: config`).
const CONFIG_TARGET_PREFIX: &str = "StarlingDoveService";
/// See [`CONFIG_TARGET_PREFIX`].
const CONFIG_SIGNING_NAME: &str = "config";

/// Amazon SQS' `X-Amz-Target` prefix and signing name.
const SQS_TARGET_PREFIX: &str = "AmazonSQS";
/// See [`SQS_TARGET_PREFIX`].
const SQS_SIGNING_NAME: &str = "sqs";

/// IAM's awsQuery API version, from that crate's `OPERATIONS.md` wire-protocol section.
const IAM_VERSION: &str = "2010-05-08";

/// The service principal Config assumes the recorder's role as, which the role's trust policy
/// therefore has to admit and the delivery bucket's policy has to allow.
const CONFIG_PRINCIPAL: &str = "config.amazonaws.com";

/// The resource type Config records an Amazon SQS queue under, a
/// `com.amazonaws.configservice#ResourceType` value
/// (`smithy_query(query="shape", shape="ResourceType")`).
const QUEUE_TYPE: &str = "AWS::SQS::Queue";

/// The attribute Amazon SQS reports a queue's own ARN under
/// (`com.amazonaws.sqs#QueueAttributeName`), which is what the queue's configuration item
/// carries as its `arn`.
const QUEUE_ARN_ATTRIBUTE: &str = "QueueArn";

/// The `RecorderStatus` a recording event that has been PROCESSED settles at
/// (`smithy_query(query="shape", shape="RecorderStatus")`), which is what the recorder
/// reports once it has done the recording this suite waits for.
const RECORDER_STATUS_SUCCESS: &str = "Success";

/// The names each row provisions its account under: one recorder, one delivery bucket, one
/// role.
const RECORDER: &str = "sim2real-start-inventory-recorder";
/// See [`RECORDER`].
const DELIVERY_BUCKET: &str = "sim2real-start-inventory-delivery";
/// See [`RECORDER`].
const RECORDER_ROLE: &str = "sim2real-start-inventory-role";

/// How long a poll waits for the inventory the clock owes. A pass falls due a fraction of a
/// second after the call that makes it due and the recorded types come round a pass apart, so
/// this is many passes' worth of slack and not a span any assertion depends on: every wait
/// ends on its CONDITION, and the budget is there only so a wedged emulator fails instead of
/// hanging.
const RECORDED_DEADLINE: Duration = Duration::from_secs(120);

/// How long a poll waits between two reads: short enough that the wait is the condition's
/// own, long enough not to spin.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// This emulator's account, which is the account every resource below belongs to.
fn account() -> String {
    engine::emulator_account_id().to_string()
}

/// IAM, Amazon S3, Amazon SQS and Config over ONE shared engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signing is not the subject here, so signatures are not verified; the credential
        // scope is still carried, because it is what names the Region and routes the call.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_configservice_starlingdoveservice::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// One awsQuery call to IAM, every component percent-encoded so a policy document travels
    /// verbatim.
    async fn iam_ok(&self, case: &str, action: &str, members: &[(&str, &str)]) -> String {
        let mut body = format!("Action={action}&Version={IAM_VERSION}");
        for (name, value) in members {
            body.push('&');
            body.push_str(&form_encode(name));
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("iam.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-www-form-urlencoded")
            .header("authorization", authorization("iam", REGION))
            .body(Bytes::from(body))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = String::from_utf8_lossy(response.body()).to_string();
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from IAM {action}, got {status} with {body}"
        );
        body
    }

    /// One S3 call on the path-style address, which must be served.
    async fn s3_ok(&self, case: &str, path: &str, body: &str) {
        let request = http::Request::builder()
            .method("PUT")
            .uri(path)
            .header("host", format!("s3.{REGION}.amazonaws.com"))
            .header("content-type", "application/xml")
            .header("authorization", authorization("s3", REGION))
            .body(Bytes::from(body.to_string()))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let answered = String::from_utf8_lossy(response.body()).to_string();
        assert!(
            (200..300).contains(&status),
            "case {case:?}: expected S3 PUT {path} to be served, got {status} with {answered}"
        );
    }

    /// One `awsJson` RPC call, answering the HTTP status and the parsed body.
    async fn rpc(
        &self,
        signing_name: &str,
        target_prefix: &str,
        json_version: &str,
        operation: &str,
        body: &Value,
    ) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
            .header(
                "content-type",
                format!("application/x-amz-json-{json_version}"),
            )
            .header("x-amz-target", format!("{target_prefix}.{operation}"))
            .header("authorization", authorization(signing_name, REGION))
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request serializes"),
            ))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        (status, parsed)
    }

    /// One Config call (`awsJson1_1`) that must answer 200 — on its FIRST attempt, which is
    /// what every leg of the bring-up below is asserted to do.
    async fn config_ok(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, parsed) = self
            .rpc(
                CONFIG_SIGNING_NAME,
                CONFIG_TARGET_PREFIX,
                "1.1",
                operation,
                body,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from the first {operation} call, got {status} \
             with {parsed}"
        );
        parsed
    }

    /// An Amazon SQS call (`awsJson1_0`) that must answer 200.
    async fn sqs_ok(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, parsed) = self
            .rpc(SQS_SIGNING_NAME, SQS_TARGET_PREFIX, "1.0", operation, body)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {operation}, got {status} with {parsed}"
        );
        parsed
    }

    /// Create the queue called `name` through Amazon SQS itself, and answer its url and the
    /// ARN Amazon SQS minted for it.
    async fn queue(&self, case: &str, name: &str) -> (String, String) {
        let created = self
            .sqs_ok(case, "CreateQueue", &json!({ "QueueName": name }))
            .await;
        let url = created["QueueUrl"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a QueueUrl, got {created}"))
            .to_string();
        let read = self
            .sqs_ok(
                case,
                "GetQueueAttributes",
                &json!({ "QueueUrl": &url, "AttributeNames": ["All"] }),
            )
            .await;
        let arn = read["Attributes"][QUEUE_ARN_ATTRIBUTE]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a {QUEUE_ARN_ATTRIBUTE}, got {read}"))
            .to_string();
        (url, arn)
    }

    /// Provision the account the way AWS documents it and START the recorder, with the
    /// recording group `group`: the role Config assumes, the delivery bucket and the policy
    /// that admits the delivery, the recorder, its delivery channel, and the start.
    ///
    /// Every leg has to be served on its FIRST attempt.
    async fn given_recording(&self, case: &str, group: Value) {
        let created = self
            .iam_ok(
                case,
                "CreateRole",
                &[
                    ("RoleName", RECORDER_ROLE),
                    ("AssumeRolePolicyDocument", &trust_policy()),
                ],
            )
            .await;
        let role_arn = element(&created, "Arn");
        self.s3_ok(case, &format!("/{DELIVERY_BUCKET}"), "").await;
        self.s3_ok(
            case,
            &format!("/{DELIVERY_BUCKET}?policy"),
            &delivery_bucket_policy(),
        )
        .await;
        self.config_ok(
            case,
            "PutConfigurationRecorder",
            &json!({
                "ConfigurationRecorder": {
                    "name": RECORDER,
                    "roleARN": role_arn,
                    "recordingGroup": group,
                }
            }),
        )
        .await;
        self.config_ok(
            case,
            "PutDeliveryChannel",
            &json!({ "DeliveryChannel": { "s3BucketName": DELIVERY_BUCKET } }),
        )
        .await;
        self.config_ok(
            case,
            "StartConfigurationRecorder",
            &json!({ "ConfigurationRecorderName": RECORDER }),
        )
        .await;
    }

    /// The resource ids `SelectResourceConfig` reports for the recorded queues of this
    /// account.
    ///
    /// This read answers from what the account has RECORDED and observes nothing itself, so
    /// what it reports is the recorder's own work and never a resource this read discovered
    /// for its own answer.
    async fn recorded_queue_ids(&self, case: &str) -> Vec<String> {
        let answered = self
            .config_ok(
                case,
                "SelectResourceConfig",
                &json!({
                    "Expression": format!(
                        "SELECT resourceId WHERE resourceType = '{QUEUE_TYPE}'"
                    ),
                }),
            )
            .await;
        answered["Results"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|row| {
                // A row is the JSON document of the properties the query selected, which the
                // answer carries as a string.
                let parsed: Value = match row.as_str() {
                    Some(document) => serde_json::from_str(document).ok()?,
                    None => row.clone(),
                };
                Some(parsed["resourceId"].as_str()?.to_string())
            })
            .collect()
    }

    /// The recorded queue ids, waited for until every id of `expected` is among them.
    ///
    /// Polls the CONDITION rather than sleeping a span, and fails only when they are still
    /// missing at [`RECORDED_DEADLINE`], naming what the read last answered.
    async fn inventory_of(&self, case: &str, expected: &[String]) -> Vec<String> {
        let deadline = Instant::now() + RECORDED_DEADLINE;
        loop {
            let recorded = self.recorded_queue_ids(case).await;
            if expected.iter().all(|url| recorded.contains(url)) {
                return recorded;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the recorder's own clock to record a configuration \
                 item for each of the {} queues the account held ({expected:?}), last read \
                 {recorded:?}",
                expected.len()
            );
            tokio::time::sleep(LOOK_AGAIN).await;
        }
    }

    /// The configuration items `GetResourceConfigHistory` reports for one resource key.
    async fn history(&self, case: &str, resource_id: &str) -> Vec<Value> {
        let body = self
            .config_ok(
                case,
                "GetResourceConfigHistory",
                &json!({ "resourceType": QUEUE_TYPE, "resourceId": resource_id }),
            )
            .await;
        body["configurationItems"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    /// The recorder's status, waited for until it reports a recording event it has PROCESSED
    /// — which is the inventory, reported where the model says the recorder reports its
    /// recording.
    async fn processed_recorder_status(&self, case: &str) -> Value {
        let deadline = Instant::now() + RECORDED_DEADLINE;
        loop {
            let answered = self
                .config_ok(
                    case,
                    "DescribeConfigurationRecorderStatus",
                    &json!({ "ConfigurationRecorderNames": [RECORDER] }),
                )
                .await;
            let status = answered["ConfigurationRecordersStatus"][0].clone();
            if status["lastStatus"].as_str() == Some(RECORDER_STATUS_SUCCESS) {
                return status;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the recorder to report the recording event it \
                 processed, last read {status}"
            );
            tokio::time::sleep(LOOK_AGAIN).await;
        }
    }
}

/// The trust policy that lets Config assume the recorder's role: one `Allow` of
/// `sts:AssumeRole` to the Config service principal.
fn trust_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": CONFIG_PRINCIPAL },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// The bucket policy AWS documents for a Config delivery channel's bucket: one `Allow` for
/// the Config service principal per S3 call a delivery performs, each conditioned on the
/// account the delivery is made for.
fn delivery_bucket_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Sid": "AWSConfigBucketPermissionsCheck",
                "Effect": "Allow",
                "Principal": { "Service": CONFIG_PRINCIPAL },
                "Action": "s3:GetBucketAcl",
                "Resource": format!("arn:aws:s3:::{DELIVERY_BUCKET}"),
                "Condition": { "StringEquals": { "AWS:SourceAccount": account() } },
            },
            {
                "Sid": "AWSConfigBucketExistenceCheck",
                "Effect": "Allow",
                "Principal": { "Service": CONFIG_PRINCIPAL },
                "Action": "s3:ListBucket",
                "Resource": format!("arn:aws:s3:::{DELIVERY_BUCKET}"),
                "Condition": { "StringEquals": { "AWS:SourceAccount": account() } },
            },
            {
                "Sid": "AWSConfigBucketDelivery",
                "Effect": "Allow",
                "Principal": { "Service": CONFIG_PRINCIPAL },
                "Action": "s3:PutObject",
                "Resource": format!("arn:aws:s3:::{DELIVERY_BUCKET}/AWSLogs/{}/Config/*", account()),
                "Condition": {
                    "StringEquals": {
                        "s3:x-amz-acl": "bucket-owner-full-control",
                        "AWS:SourceAccount": account(),
                    },
                },
            },
        ],
    })
    .to_string()
}

/// One row: how many resources of a recorded type the account already holds when recording
/// starts, and how the recording group names that type.
struct Row {
    case: &'static str,
    /// How many queues the account holds BEFORE any of Config exists.
    held: usize,
    /// The recording group `PutConfigurationRecorder` is given.
    group: fn() -> Value,
}

/// The recording group that records every supported resource type, which is what the
/// documented bring-up asks for.
fn all_supported() -> Value {
    json!({ "allSupported": true, "includeGlobalResourceTypes": false })
}

/// A recording group that names the recorded type explicitly instead
/// (`RecordingGroup$resourceTypes`), which records the same queues.
fn only_queues() -> Value {
    json!({ "allSupported": false, "resourceTypes": [QUEUE_TYPE] })
}

/// The rows differ along the two dimensions the rule generalises over: the SIZE of the
/// inventory the start owes, and the form of the recording group that decides what is in it.
const ROWS: [Row; 4] = [
    Row {
        case: "an account holding no resource of a recorded type",
        held: 0,
        group: all_supported,
    },
    Row {
        case: "an account holding one queue",
        held: 1,
        group: all_supported,
    },
    Row {
        case: "an account holding many queues",
        held: 16,
        group: all_supported,
    },
    Row {
        case: "a recording group naming the queue type explicitly",
        held: 4,
        group: only_queues,
    },
];

#[tokio::test]
async fn the_start_answers_before_the_inventory_its_recorder_owes() {
    for row in &ROWS {
        let case = row.case;
        let emulator = Emulator::new();

        // Created BEFORE anything of Config exists, so nothing but the recorder's own
        // recording can account for an item of any of them.
        let mut held = Vec::new();
        for index in 0..row.held {
            let (url, arn) = emulator
                .queue(case, &format!("sim2real-start-inventory-{index}"))
                .await;
            held.push((url, arn));
        }
        let urls: Vec<String> = held.iter().map(|(url, _)| url.clone()).collect();

        emulator.given_recording(case, (row.group)()).await;

        // The FIRST read after the start, which the span the clock owes guarantees: the
        // account-wide inventory is not something the start took, so nothing of it is
        // recorded yet.
        let recorded = emulator.recorded_queue_ids(case).await;
        assert!(
            recorded.is_empty(),
            "case {case:?}: expected the start to answer before the inventory its recorder \
             owes — no queue recorded yet — got {recorded:?}"
        );

        // And the recorder's own clock then takes it, with no read observing anything for
        // its own answer in between.
        let inventory = emulator.inventory_of(case, &urls).await;
        assert_eq!(
            inventory.len(),
            row.held,
            "case {case:?}: expected the inventory to hold exactly the {} queues the account \
             held, got {inventory:?}",
            row.held
        );

        // The recording is the recorder's own, so the recorder reports the event it
        // processed — for an account holding nothing of a recorded type too, whose inventory
        // is empty.
        let status = emulator.processed_recorder_status(case).await;
        assert_eq!(
            (
                status["recording"].as_bool(),
                status["lastStatus"].as_str(),
                status["lastErrorCode"].as_str(),
            ),
            (Some(true), Some(RECORDER_STATUS_SUCCESS), None),
            "case {case:?}: expected the recorder to report that it is recording and the \
             event it processed, got {status}"
        );

        // Each recorded queue reads back through the modelled read as the resource Amazon SQS
        // minted: the inventory the clock took is the resource's own configuration, not a
        // bare id.
        for (url, arn) in &held {
            let items = emulator.history(case, url).await;
            assert_eq!(
                (
                    items.len(),
                    items.first().and_then(|item| item["resourceType"].as_str()),
                    items.first().and_then(|item| item["resourceId"].as_str()),
                    items.first().and_then(|item| item["arn"].as_str()),
                ),
                (1, Some(QUEUE_TYPE), Some(url.as_str()), Some(arn.as_str())),
                "case {case:?}: expected one configuration item recording the queue Amazon \
                 SQS minted for {url:?}, got {items:?}"
            );
        }
    }
}
