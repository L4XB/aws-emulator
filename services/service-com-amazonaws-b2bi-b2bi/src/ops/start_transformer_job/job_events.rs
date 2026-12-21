// SPDX-License-Identifier: CC0-1.0

//! What a transformer job ANNOUNCES, over the whole class of runs it can make.
//!
//! The rule asserted here: a run announces one completion per document it transformed, the
//! FAILURE and no completion at all when it could not transform its input, and one
//! announcement per X12 acknowledgment it generated — every one of them on the account's
//! default event bus under this service's own `source`, naming the job, the transformer, the
//! file the run read and the file the announcement is about.
//!
//! The rows differ along what the rule generalises over: HOW MANY documents one run
//! transforms (the file as one document; one per transaction set, for a transformer whose
//! `inputConversion.advancedOptions.x12.splitOptions.splitBy` is `TRANSACTION`), WHETHER the
//! run could transform its input at all, and WHICH acknowledgments the partnership trading
//! under a capability that names the transformer asks for (nothing configured, the functional
//! one alone, neither).
//!
//! EventBridge and Amazon SQS are mounted BESIDE this service on the SAME engine, the way the
//! assembled emulator runs them, so an announcement travels the real in-process callback,
//! through the real bus, to a real queue: nothing here reads this service's own store to
//! decide whether it was published. The one row that has to travel the ASSEMBLED router is
//! `core/router/tests/all/b2bi_transformer_job_events_reach_their_rules_queue.rs`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for.
const REGION: &str = "us-west-2";

/// The bucket every run reads its input file from and writes its output files to, and the
/// prefix those files are written under.
const BUCKET: &str = "b2bi-announced-jobs";
const OUTPUT_PREFIX: &str = "out/";

/// The `source` and the three `detail-type`s a run announces under, spelled out here rather
/// than taken from the implementation, so a wrong constant there cannot make this pass.
const EVENT_SOURCE: &str = "aws.b2bi";
const TRANSFORMATION_COMPLETED: &str = "Transformation Completed";
const TRANSFORMATION_FAILED: &str = "Transformation Failed";
const ACKNOWLEDGEMENT_COMPLETED: &str = "Acknowledgement Completed";

/// An X12 interchange holding ONE transaction set, and one holding three across two
/// functional groups.
const ONE_TRANSACTION: &str = "ISA*00*          *00*          *ZZ*SENDER         *ZZ*RECEIVER       \
                               *240101*1200*U*00401*000000001*0*P*>~\
                               GS*PO*SENDERAPP*RECEIVERAPP*20240101*1200*000000001*X*004010~\
                               ST*850*0001~BEG*00*SA*PO-1**20240101~SE*3*0001~\
                               GE*1*000000001~IEA*1*000000001~";
const THREE_TRANSACTIONS: &str = "ISA*00*          *00*          *ZZ*SENDER         *ZZ*RECEIVER       \
                                  *240101*1200*U*00401*000000002*0*P*>~\
                                  GS*PO*SENDERAPP*RECEIVERAPP*20240101*1200*000000002*X*004010~\
                                  ST*850*0001~BEG*00*SA*PO-1**20240101~SE*3*0001~\
                                  ST*850*0002~BEG*00*SA*PO-2**20240101~SE*3*0002~\
                                  GE*2*000000002~\
                                  GS*PO*SENDERAPP*RECEIVERAPP*20240101*1200*000000003*X*004010~\
                                  ST*850*0003~BEG*00*SA*PO-3**20240101~SE*3*0003~\
                                  GE*1*000000003~IEA*2*000000002~";

/// Content that is no interchange at all, which a run cannot transform.
const UNPARSEABLE: &str = "this file holds no interchange at all";

/// How long an announcement is waited for before a row fails, and how long between two
/// looks. Generous beside anything the emulator owes, and the wait is for the CONDITION.
const DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(20);

/// One row: the file the run reads, how its transformer is configured, what the partnership
/// asks to be acknowledged, and what the rule's queue must then hold.
struct Row {
    case: &'static str,
    /// Names this row's object, transformer, capability, partnership, queue and rule.
    name: &'static str,
    content: &'static str,
    /// Whether the transformer splits its input by transaction set.
    split: bool,
    /// The `functionalAcknowledgment` / `technicalAcknowledgment` the partnership asks for,
    /// or `None` for a transformer no partnership configures at all.
    acknowledgments: Option<(&'static str, &'static str)>,
    /// How many documents the run transforms, each announced as a completion.
    completions: usize,
    /// Whether the run announces a failure instead.
    failure: bool,
    /// The acknowledgment documents the run must generate, each announced on its own.
    acknowledged: &'static [&'static str],
}

/// The table.
const ROWS: &[Row] = &[
    Row {
        case: "a file transformed as one document, nothing configured",
        name: "whole-file",
        content: ONE_TRANSACTION,
        split: false,
        acknowledgments: None,
        completions: 1,
        failure: false,
        acknowledged: &["997", "TA1"],
    },
    Row {
        case: "a three-transaction file split by transaction set",
        name: "split-file",
        content: THREE_TRANSACTIONS,
        split: true,
        acknowledgments: None,
        completions: 3,
        failure: false,
        acknowledged: &["997", "TA1"],
    },
    Row {
        case: "an input file that holds no interchange",
        name: "unparseable",
        content: UNPARSEABLE,
        split: false,
        acknowledgments: None,
        completions: 0,
        failure: true,
        acknowledged: &[],
    },
    Row {
        case: "a partnership asking for the functional acknowledgment alone",
        name: "functional-only",
        content: ONE_TRANSACTION,
        split: false,
        acknowledgments: Some(("GENERATE_ALL_SEGMENTS", "DO_NOT_GENERATE")),
        completions: 1,
        failure: false,
        acknowledged: &["997"],
    },
    Row {
        case: "a partnership asking for neither acknowledgment",
        name: "unacknowledged",
        content: ONE_TRANSACTION,
        split: false,
        acknowledgments: Some(("DO_NOT_GENERATE", "DO_NOT_GENERATE")),
        completions: 1,
        failure: false,
        acknowledged: &[],
    },
];

/// This service, Amazon S3, EventBridge and Amazon SQS on ONE engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        ::service_com_amazonaws_s3_amazons3::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        ::service_com_amazonaws_eventbridge_awsevents::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(::service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        engine,
    ));
    router
}

/// One request to the service `signing_name` serves; answers its status and body bytes.
async fn send(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> (u16, Vec<u8>) {
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(path)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        );
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder
        .body(::bytes::Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    (response.status().as_u16(), response.body().to_vec())
}

/// One `X-Amz-Target` RPC operation that must succeed, as its parsed answer.
async fn rpc(
    router: &MultiServiceRouter,
    case: &str,
    signing_name: &str,
    json_version: &str,
    target: &str,
    body: Value,
) -> Value {
    let (status, answered) = send(
        router,
        signing_name,
        "POST",
        "/",
        &[
            (
                "content-type",
                &format!("application/x-amz-json-{json_version}"),
            ),
            ("x-amz-target", target),
        ],
        body.to_string().into_bytes(),
    )
    .await;
    let text = String::from_utf8_lossy(&answered).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: {target} must succeed, got {status} {text}"
    );
    ::serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// One b2bi, EventBridge or Amazon SQS operation that must succeed.
async fn b2bi(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    rpc(router, case, "b2bi", "1.0", &format!("B2BI.{operation}"), body).await
}
async fn events(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    rpc(
        router,
        case,
        "events",
        "1.1",
        &format!("AWSEvents.{operation}"),
        body,
    )
    .await
}
async fn sqs(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    rpc(
        router,
        case,
        "sqs",
        "1.0",
        &format!("AmazonSQS.{operation}"),
        body,
    )
    .await
}

/// The queue `name`, granting `events.amazonaws.com` the `sqs:SendMessage` a rule's target is
/// delivered by; answers its url and the ARN a target names it by.
async fn given_queue(router: &MultiServiceRouter, case: &str, name: &str) -> (String, String) {
    let created = sqs(router, case, "CreateQueue", json!({ "QueueName": name })).await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a QueueUrl, got {created}"))
        .to_string();
    let arn = format!(
        "arn:aws:sqs:{REGION}:{}:{name}",
        ::engine::emulator_account_id()
    );
    sqs(
        router,
        case,
        "SetQueueAttributes",
        json!({
            "QueueUrl": &url,
            "Attributes": { "Policy": json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": { "Service": "events.amazonaws.com" },
                    "Action": "sqs:SendMessage",
                    "Resource": &arn,
                }],
            }).to_string() },
        }),
    )
    .await;
    (url, arn)
}

/// Collect envelopes off the queue at `url` until `wanted` have arrived or [`DEADLINE`]
/// passes.
async fn collect(router: &MultiServiceRouter, case: &str, url: &str, wanted: usize) -> Vec<Value> {
    let started = Instant::now();
    let mut arrived: Vec<Value> = Vec::new();
    while arrived.len() < wanted && started.elapsed() < DEADLINE {
        let received = sqs(
            router,
            case,
            "ReceiveMessage",
            json!({ "QueueUrl": url, "MaxNumberOfMessages": 10 }),
        )
        .await;
        arrived.extend(
            received["Messages"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|message| {
                    ::serde_json::from_str::<Value>(message["Body"].as_str().unwrap_or_default())
                        .unwrap_or(Value::Null)
                }),
        );
        if arrived.len() < wanted {
            ::tokio::time::sleep(LOOK_AGAIN).await;
        }
    }
    arrived
}

/// The sorted `detail.outputFile.key`s of the delivered envelopes whose `detail-type` is
/// `detail_type`.
fn announced_keys(delivered: &[Value], detail_type: &str) -> Vec<String> {
    let mut keys: Vec<String> = delivered
        .iter()
        .filter(|envelope| envelope["detail-type"] == json!(detail_type))
        .map(|envelope| {
            envelope
                .pointer("/detail/outputFile/key")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    keys.sort();
    keys
}

/// Create this row's input object, transformer and — for a row that configures
/// acknowledgments — the capability and partnership under `profile_id` that configure them.
/// Answers the transformer's id and ARN.
async fn given_estate(router: &MultiServiceRouter, row: &Row, profile_id: &str) -> (String, String) {
    let case = row.case;
    let (status, body) = send(
        router,
        "s3",
        "PUT",
        &format!("/{BUCKET}/in/{}.edi", row.name),
        &[],
        row.content.as_bytes().to_vec(),
    )
    .await;
    assert_eq!(
        status,
        200,
        "case {case:?}: the input object must be stored, got {status} {}",
        String::from_utf8_lossy(&body)
    );

    let mut input_conversion = json!({
        "fromFormat": "X12",
        "formatOptions": { "x12": { "transactionSet": "X12_850", "version": "VERSION_4010" } }
    });
    if row.split {
        input_conversion["advancedOptions"] =
            json!({ "x12": { "splitOptions": { "splitBy": "TRANSACTION" } } });
    }
    let created = b2bi(
        router,
        case,
        "CreateTransformer",
        json!({ "name": row.name, "inputConversion": input_conversion }),
    )
    .await;
    let transformer_id = created["transformerId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a transformerId, got {created}"))
        .to_string();
    let transformer_arn = created["transformerArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a transformerArn, got {created}"))
        .to_string();
    b2bi(
        router,
        case,
        "UpdateTransformer",
        json!({ "transformerId": &transformer_id, "status": "active" }),
    )
    .await;

    if let Some((functional, technical)) = row.acknowledgments {
        let capability = b2bi(
            router,
            case,
            "CreateCapability",
            json!({
                "name": row.name,
                "type": "edi",
                "configuration": { "edi": {
                    "type": { "x12Details": { "transactionSet": "X12_850", "version": "VERSION_4010" } },
                    "inputLocation": { "bucketName": BUCKET, "key": "in/" },
                    "outputLocation": { "bucketName": BUCKET, "key": OUTPUT_PREFIX },
                    "transformerId": &transformer_id
                } }
            }),
        )
        .await;
        b2bi(
            router,
            case,
            "CreatePartnership",
            json!({
                "profileId": profile_id,
                "name": row.name,
                "email": format!("{}@example.com", row.name),
                "capabilities": [capability["capabilityId"].clone()],
                "capabilityOptions": { "inboundEdi": { "x12": { "acknowledgmentOptions": {
                    "functionalAcknowledgment": functional,
                    "technicalAcknowledgment": technical,
                } } } },
            }),
        )
        .await;
    }

    (transformer_id, transformer_arn)
}

/// Every outcome a run reaches is announced, and nothing else is.
#[tokio::test]
async fn a_run_announces_every_outcome_it_reaches_and_no_other() {
    let router = emulator();
    let (status, body) = send(
        &router,
        "s3",
        "PUT",
        &format!("/{BUCKET}"),
        &[],
        format!(
            "<CreateBucketConfiguration><LocationConstraint>{REGION}\
             </LocationConstraint></CreateBucketConfiguration>"
        )
        .into_bytes(),
    )
    .await;
    assert_eq!(
        status,
        200,
        "setup: the bucket must be created, got {status} {}",
        String::from_utf8_lossy(&body)
    );
    // One profile serves every row: the account's `ProfilesPerAccount` quota is what a real
    // account has, and a row varies its transformer and its partnership, not its profile.
    let profile = b2bi(
        &router,
        "setup",
        "CreateProfile",
        json!({
            "name": "announced-jobs",
            "phone": "555-555-0100",
            "businessName": "Announced Jobs Corp",
            "logging": "DISABLED"
        }),
    )
    .await;
    let profile_id = profile["profileId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: expected a profileId, got {profile}"))
        .to_string();

    for row in ROWS {
        let case = row.case;
        let (transformer_id, transformer_arn) = given_estate(&router, row, &profile_id).await;
        let (url, queue_arn) = given_queue(&router, case, &format!("{}-queue", row.name)).await;
        events(
            &router,
            case,
            "PutRule",
            json!({
                "Name": format!("{}-rule", row.name),
                "EventBusName": "default",
                "EventPattern": json!({ "source": [EVENT_SOURCE] }).to_string(),
                "State": "ENABLED",
            }),
        )
        .await;
        events(
            &router,
            case,
            "PutTargets",
            json!({
                "Rule": format!("{}-rule", row.name),
                "EventBusName": "default",
                "Targets": [{ "Id": "queue", "Arn": queue_arn }],
            }),
        )
        .await;

        let started = b2bi(
            &router,
            case,
            "StartTransformerJob",
            json!({
                "transformerId": &transformer_id,
                "inputFile": { "bucketName": BUCKET, "key": format!("in/{}.edi", row.name) },
                "outputLocation": { "bucketName": BUCKET, "key": OUTPUT_PREFIX },
            }),
        )
        .await;
        let job_id = started["transformerJobId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a transformerJobId, got {started}"))
            .to_string();

        let wanted = row.completions + usize::from(row.failure) + row.acknowledged.len();
        let delivered = collect(&router, case, &url, wanted).await;
        assert_eq!(
            delivered.len(),
            wanted,
            "case {case:?}: expected {wanted} announcement(s) of job {job_id}, got {delivered:?}"
        );

        for envelope in &delivered {
            for (pointer, expected) in [
                ("/source", json!(EVENT_SOURCE)),
                ("/resources", json!([transformer_arn])),
                ("/detail/jobId", json!(job_id)),
                ("/detail/transformerId", json!(transformer_id)),
                (
                    "/detail/inputFile",
                    json!({ "bucketName": BUCKET, "key": format!("in/{}.edi", row.name) }),
                ),
            ] {
                let actual = envelope.pointer(pointer).cloned().unwrap_or(Value::Null);
                assert_eq!(
                    actual, expected,
                    "case {case:?}: expected {pointer} to be {expected}, got {actual} in \
                     {envelope}"
                );
            }
        }

        // The completions name the very files `GetTransformerJob` reports, one per document
        // the run transformed.
        let reported = b2bi(
            &router,
            case,
            "GetTransformerJob",
            json!({ "transformerId": &transformer_id, "transformerJobId": &job_id }),
        )
        .await;
        let mut reported_keys: Vec<String> = reported["outputFiles"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|file| file["key"].as_str().unwrap_or_default().to_string())
            .collect();
        reported_keys.sort();
        assert_eq!(
            reported_keys.len(),
            row.completions,
            "case {case:?}: expected {} transformed document(s), got {reported}",
            row.completions
        );
        assert_eq!(
            announced_keys(&delivered, TRANSFORMATION_COMPLETED),
            reported_keys,
            "case {case:?}: the completions must name the files the run reports, got \
             {delivered:?}"
        );

        // A run that could not transform its input announces the failure and says why.
        let failures: Vec<&Value> = delivered
            .iter()
            .filter(|envelope| envelope["detail-type"] == json!(TRANSFORMATION_FAILED))
            .collect();
        assert_eq!(
            failures.len(),
            usize::from(row.failure),
            "case {case:?}: expected {} failure announcement(s), got {delivered:?}",
            usize::from(row.failure)
        );
        for failed in &failures {
            assert!(
                failed
                    .pointer("/detail/errorMessage")
                    .and_then(Value::as_str)
                    .is_some_and(|reason| !reason.is_empty())
                    && failed.pointer("/detail/outputFile").is_none(),
                "case {case:?}: a failure says why and wrote no file to name, got {failed}"
            );
        }

        // Each acknowledgment the partnership asked for is announced, and its file holds the
        // document the announcement names.
        let mut announced: Vec<String> = delivered
            .iter()
            .filter(|envelope| envelope["detail-type"] == json!(ACKNOWLEDGEMENT_COMPLETED))
            .map(|envelope| {
                envelope
                    .pointer("/detail/acknowledgmentType")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            })
            .collect();
        announced.sort();
        let mut expected: Vec<String> = row.acknowledged.iter().map(|at| at.to_string()).collect();
        expected.sort();
        assert_eq!(
            announced, expected,
            "case {case:?}: expected the acknowledgments {expected:?}, got {delivered:?}"
        );
        for key in announced_keys(&delivered, ACKNOWLEDGEMENT_COMPLETED) {
            let (code, held) = send(
                &router,
                "s3",
                "GET",
                &format!("/{BUCKET}/{key}"),
                &[],
                Vec::new(),
            )
            .await;
            let document = String::from_utf8_lossy(&held).to_string();
            let segment = if key.ends_with(".997") { "AK1" } else { "TA1" };
            assert!(
                code == 200 && document.starts_with("ISA") && document.contains(segment),
                "case {case:?}: the announced acknowledgment {key:?} must hold the EDI document \
                 it names, got {code} {document:?}"
            );
        }
    }
}
