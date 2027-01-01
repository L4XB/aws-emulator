// SPDX-License-Identifier: CC0-1.0

//! How a `modelPackageArn` that is not a model package ARN is answered.
//!
//! RULE: a `modelPackageArn` that IS the operation — the `@required` member of a
//! configuration whose whole purpose is to load that model package, with nothing else in it
//! and no documented fallback — must carry "a valid SageMaker model package ARN in the
//! format arn:aws:sagemaker:REGION:ACCOUNT:model-package/PACKAGE_NAME/VERSION", and "model
//! package group ARNs are not accepted"
//! (smithy_query(query="shape",shape="LoadStateConfig,LoadWeightsForSamplingConfig")), so
//! any value outside that format is refused with HTTP 400 `ValidationException` carrying ONE
//! fixed sentence — the member as the model names it plus the format it requires —
//! whichever part of the value is wrong, whichever member carried it and whichever submit
//! surface it arrived on; the sentence states no enclosing member path, no account of which
//! field failed, and no echo of the submitted value. The optional `modelPackageArn` that
//! merely SELECTS which checkpoint an operation with other work runs against ("when absent,
//! the operation runs against the session's latest checkpoint") is an identifier that is
//! RESOLVED instead: the submit is accepted whatever its shape, and a value that resolves
//! to no checkpoint of the session is the operation's own failure.
//!
//! The rows span what the rule generalises over rather than one recorded call: both members
//! the format refuses, on both submit operations, crossed with each class of invalid value
//! — a model package GROUP ARN, a string that is no ARN at all, an ARN of another resource
//! type, a foreign partition, another service's namespace, a missing region, an account id
//! that is not twelve digits, a missing or non-numeric version, an over-long resource path
//! and the empty string — plus a valid ARN at each of them as the control, and the very same
//! values at both selecting members.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_sagemakertrainingsessionruntime_legorouterservice::EmulatedService;

/// The Region every call here signs for.
const REGION: &str = "us-west-2";

/// The account id every generated emulator presents.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// How many polls a terminal status is waited for, and how long each one waits. Far above
/// the service's own execution span, so a loaded host still reaches the condition: the loop
/// waits for the STATUS, never for a fixed time.
const POLL_BUDGET: u32 = 400;
/// See [`POLL_BUDGET`].
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The session every row submits against: these refusals are about the BODY, so the
/// session the control plane created is resolved first and resolution never decides a row.
const SESSION: &str = "arn-refusal-rows";

/// The one sentence every invalid value is refused with, as the member's own prose states
/// the requirement.
const REFUSAL: &str = "modelPackageArn must be a valid SageMaker model package ARN (format: \
                       arn:aws:sagemaker:REGION:ACCOUNT:model-package/PACKAGE_NAME/VERSION). \
                       Model package group ARNs are not accepted.";

/// One emulator with one created session.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        // The one call that makes a training session exist, as the SageMaker control
        // plane's `CreateTrainingSession` performs it.
        engine
            .state::<service_common::training_sessions::TrainingSessionDirectory>()
            .lock()
            .register(service_common::training_sessions::TrainingSessionRecord {
                name: SESSION.to_string(),
                arn: engine::emulator_arn(
                    "sagemaker",
                    REGION,
                    &format!("training-session/{SESSION}"),
                ),
                // "The session must be in Running or Blocked state to accept requests."
                lifecycle: service_common::training_sessions::TrainingSessionLifecycle::settled(
                    "Running",
                ),
                base_model_arn: format!(
                    "arn:aws:sagemaker:{REGION}:aws:hub-content/SageMakerPublicHub/Model/\
                     meta-textgeneration-llama-3-8b/1.0.0"
                ),
            });
        Self { router }
    }
}

/// What the emulator answered.
struct Answer {
    status: u16,
    error_type: Option<String>,
    body: Vec<u8>,
}

impl Answer {
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn error_code(&self) -> String {
        let raw = self.error_type.clone().unwrap_or_else(|| {
            self.json()
                .get("__type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        });
        raw.rsplit('#')
            .next()
            .unwrap_or_default()
            .split(':')
            .next()
            .unwrap_or_default()
            .to_string()
    }

    fn message(&self) -> String {
        self.json()
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// Submit `body` to one of the two submit routes.
async fn submit(emulator: &Emulator, route: &str, body: &Value) -> Answer {
    call(
        emulator,
        "POST",
        &format!("/v1/training-sessions/{SESSION}/{route}"),
        &serde_json::to_vec(body).expect("the body serializes"),
    )
    .await
}

/// Drive one request against the emulator.
async fn call(emulator: &Emulator, method: &str, path: &str, body: &[u8]) -> Answer {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/sagemaker/aws4_request, \
         SignedHeaders=host, Signature=00"
    );
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://training-session-runtime.sagemaker.{REGION}.amazonaws.com{path}"
        ))
        .header("authorization", authorization)
        .header("content-type", "application/json")
        .body(bytes::Bytes::copy_from_slice(body))
        .expect("the test request builds");
    let response = emulator.router.dispatch(request).await;
    Answer {
        status: response.status().as_u16(),
        error_type: response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string),
        body: response.body().to_vec(),
    }
}

/// The `operationId` an accepted submit minted.
fn operation_id(answer: &Answer) -> String {
    answer
        .json()
        .get("operationId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Poll a sampling operation until it reaches a terminal status, and answer that poll.
async fn poll_to_terminal(emulator: &Emulator, id: &str, case: &str) -> Answer {
    for _ in 0..POLL_BUDGET {
        let answer = call(
            emulator,
            "GET",
            &format!("/v1/training-sessions/{SESSION}/sampling-operations/{id}"),
            &[],
        )
        .await;
        let status = answer
            .json()
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        // "Poll this operation until the status reaches a terminal state (Completed,
        // Failed, or Skipped)" — the wait is for the CONDITION, not for a duration.
        if matches!(status.as_str(), "Completed" | "Failed" | "Skipped") {
            return answer;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("case {case:?}: the operation reached no terminal status within the poll budget");
}

/// A prompt the rest of the body is accepted with, so a row is about the ARN member alone.
fn prompt() -> Value {
    json!({"chunks": [{"tokens": [1, 2], "type": "encoded_text"}]})
}

/// One member the format applies to: the submit route it arrives on and a body that carries
/// `arn` in it.
struct ArnMember {
    case: &'static str,
    route: &'static str,
    body: fn(&str) -> Value,
}

/// The members of this service whose `modelPackageArn` IS the operation: the `@required`
/// member of a configuration that does nothing but load that model package, one on each
/// submit operation.
fn subject_members() -> Vec<ArnMember> {
    vec![
        ArnMember {
            case: "loadWeightsForSampling.modelPackageArn",
            route: "sampling-operations",
            body: |arn| {
                json!({"operationConfig": {"loadWeightsForSampling": {"modelPackageArn": arn}}})
            },
        },
        ArnMember {
            case: "loadState.modelPackageArn",
            route: "operations",
            body: |arn| {
                json!({
                    "sequenceNumber": 1,
                    "operationConfig": {"loadState": {
                        "modelPackageArn": arn,
                        "loadOptimizer": false,
                    }},
                })
            },
        },
    ]
}

/// The members whose optional `modelPackageArn` merely SELECTS the checkpoint an operation
/// with other work runs against, both on the sampling submit.
fn selecting_members() -> Vec<ArnMember> {
    vec![
        ArnMember {
            case: "sample.modelPackageArn",
            route: "sampling-operations",
            body: |arn| {
                json!({"operationConfig": {"sample": {
                    "prompt": prompt(),
                    "numSamples": 1,
                    "samplingParams": {"maxTokens": 512, "temperature": 0.0},
                    "modelPackageArn": arn,
                }}})
            },
        },
        ArnMember {
            case: "computeLogprobs.modelPackageArn",
            route: "sampling-operations",
            body: |arn| {
                json!({"operationConfig": {"computeLogprobs": {
                    "prompt": prompt(),
                    "modelPackageArn": arn,
                }}})
            },
        },
    ]
}

/// Every class of value the format rules out, each paired with what is wrong about it.
fn invalid_arns() -> Vec<(&'static str, String)> {
    vec![
        (
            "a model package GROUP ARN",
            format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:model-package-group/a-group"),
        ),
        (
            "a string that is no ARN at all",
            "checkpoint-named-without-an-arn".to_string(),
        ),
        (
            "an ARN of another resource type",
            format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:training-session/a-session"),
        ),
        (
            "an ARN of a foreign partition",
            format!("arn:not-a-partition:sagemaker:{REGION}:{ACCOUNT}:model-package/p/1"),
        ),
        (
            "an ARN of another service namespace",
            format!("arn:aws:s3:{REGION}:{ACCOUNT}:model-package/p/1"),
        ),
        (
            "an ARN with no region",
            format!("arn:aws:sagemaker::{ACCOUNT}:model-package/p/1"),
        ),
        (
            "an ARN whose account id is not twelve digits",
            format!("arn:aws:sagemaker:{REGION}:12345:model-package/p/1"),
        ),
        (
            "an ARN with no version",
            format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:model-package/p"),
        ),
        (
            "an ARN whose version is not a number",
            format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:model-package/p/v1"),
        ),
        (
            "an ARN with a segment past the version",
            format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:model-package/p/1/extra"),
        ),
        ("the empty string", String::new()),
    ]
}

/// RULE: a `modelPackageArn` that is the operation's whole subject and is outside the
/// documented model package ARN format is refused with HTTP 400 `ValidationException` and
/// the one fixed sentence the member's prose states, whatever is wrong with the value and
/// whichever member carried it.
#[tokio::test]
async fn an_invalid_model_package_arn_is_refused_with_one_fixed_sentence() {
    let emulator = Emulator::new();

    for member in subject_members() {
        for (class, arn) in invalid_arns() {
            let case = format!("{} given {class}", member.case);
            let body = (member.body)(&arn);
            let answer = submit(&emulator, member.route, &body).await;
            assert_eq!(
                (answer.status, answer.error_code()),
                (400, "ValidationException".to_string()),
                "case {case:?}: expected HTTP 400 ValidationException, got {} {}",
                answer.status,
                answer.text()
            );
            assert_eq!(
                answer.message(),
                REFUSAL,
                "case {case:?}: expected the member's fixed refusal, got {:?}",
                answer.message()
            );
            assert!(
                !answer.message().contains(&arn) || arn.is_empty(),
                "case {case:?}: the refusal echoes no submitted value, got {:?}",
                answer.message()
            );
            assert!(
                answer.json().get("operationId").is_none(),
                "case {case:?}: a refused submit mints no operation id, got {}",
                answer.text()
            );
        }
    }
}

/// RULE (the control for the rows above): a value that IS a model package ARN passes the
/// format check at every one of those members, so the refusals are the format and not a
/// blanket refusal of the member.
#[tokio::test]
async fn a_valid_model_package_arn_passes_the_format_check() {
    let emulator = Emulator::new();
    let valid = format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:model-package/a-package/3");

    for member in subject_members() {
        let case = format!("{} given a model package ARN", member.case);
        let body = (member.body)(&valid);
        let answer = submit(&emulator, member.route, &body).await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: expected the submit to be accepted, got {} {}",
            answer.status,
            answer.text()
        );
        assert!(
            !operation_id(&answer).is_empty(),
            "case {case:?}: an accepted submit mints an operation id, got {}",
            answer.text()
        );
    }
}

/// RULE: the optional `modelPackageArn` that selects which checkpoint an operation runs
/// against is an identifier this surface RESOLVES — "when absent, the operation runs against
/// the session's latest checkpoint" — so every one of the values refused above is ACCEPTED
/// there, and a value that resolves to no checkpoint of the session is reported by the
/// operation itself, in its own terminal status, naming the identifier it was given.
#[tokio::test]
async fn a_selecting_model_package_arn_is_resolved_rather_than_judged() {
    let emulator = Emulator::new();

    for member in selecting_members() {
        for (class, arn) in invalid_arns() {
            let case = format!("{} given {class}", member.case);
            let body = (member.body)(&arn);
            let answer = submit(&emulator, member.route, &body).await;
            assert_eq!(
                answer.status,
                200,
                "case {case:?}: a selecting identifier is resolved rather than judged, so \
                 the submit is accepted, got {} {}",
                answer.status,
                answer.text()
            );
            let id = operation_id(&answer);
            assert!(
                !id.is_empty(),
                "case {case:?}: an accepted submit mints an operation id, got {}",
                answer.text()
            );
            let settled = poll_to_terminal(&emulator, &id, &case).await;
            let body = settled.json();
            assert_eq!(
                body.get("status").and_then(Value::as_str),
                Some("Failed"),
                "case {case:?}: an identifier that resolves to no checkpoint of the \
                 session fails the operation, got {body}"
            );
            let details = body
                .get("errorDetails")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            assert!(
                details.contains(&arn),
                "case {case:?}: the failure names the identifier it could not resolve, \
                 got {details:?}"
            );
        }
    }
}
