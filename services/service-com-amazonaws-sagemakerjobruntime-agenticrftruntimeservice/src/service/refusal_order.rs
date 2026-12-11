// SPDX-License-Identifier: CC0-1.0

//! In which ORDER this service answers the refusals ONE request can owe at once.
//!
//! RULE: a request that breaks what the MODEL requires of its own values is refused about
//! those values — one `400 ValidationException` stating a clause per broken constraint —
//! before the service decides whether the resource the request ADDRESSES is one this
//! endpoint answers for, and that order is a property of the request alone: it is the same
//! whichever layer of the service read the request.
//!
//! Two of this service's refusals can both be owed by one call, which is what makes the
//! order observable: a sampling request carries its inference payload as the whole request
//! body, so a request without one breaks that member's `@required`
//! (`smithy_query(query="operation",operation="Sample,SampleWithResponseStream")`:
//! `Body`, `@httpPayload`, `@required`), while its `JobArn` can at the same time name a
//! job of another partition, of another Region or of a category no job is created under
//! ([`super::job_arn_scope`]). The modelled requirement is the one answered, because it is
//! about the request's own values and the scope rules are about what those values address.
//!
//! The same request can reach that decision by two paths, and the rule holds on both: the
//! layer in front of every operation reads the payload requirement off the request when
//! the transport has buffered the body ([`super::required_payload`]), and the shared
//! sampling pre-flight states the same requirement from the same position when it has not
//! (`crate::state::serve_sampling_turn`). This suite drives the first over the wire and
//! the second directly, and asserts both answer one sentence.
//!
//! Rows span what the rule generalises over: which of the three scope facts the ARN gets
//! wrong (the partition, the Region, the empty Region the member's pattern admits, and the
//! job category), which modelled requirement the request breaks (the absent `@required`
//! payload, and an identifier past its `@length` maximum), and which operation carries it.
//! The control rows hold the ARN fixed and send a request inside every modelled
//! constraint, where the scope sentence IS the answer.

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use ::engine::InMemoryEngine;
use ::smithy_server_runtime::MultiServiceRouter;

use crate::state;

/// This service's own endpoint host, built from the model's endpoint prefix
/// (`job-runtime.sagemaker`).
const HOST: &str = "job-runtime.sagemaker.us-east-1.amazonaws.com";

/// The headers the model binds `JobArn` and the sampling pair's `TrajectoryId` to
/// (`smithy_query(query="operation",operation="Sample")`).
const JOB_ARN_HEADER: &str = "x-amzn-sagemaker-job-arn";
const TRAJECTORY_ID_HEADER: &str = "x-amzn-sagemaker-trajectory-id";

/// Every operation of this model, with the URI it is bound to
/// (`smithy_query(query="digest")`): all four carry `JobArn`, so all four can address a
/// job this endpoint does not answer for.
const EVERY_OPERATION: [(&str, &str); 4] = [
    ("Sample", "/sample"),
    ("SampleWithResponseStream", "/sample-with-response-stream"),
    ("CompleteRollout", "/complete-rollout"),
    ("UpdateReward", "/update-reward"),
];

/// The two operations whose whole request body is one `@required` member's value, which is
/// the requirement a request can break by carrying no body at all.
const SAMPLING_OPERATIONS: [(&str, &str); 2] = [
    ("Sample", "/sample"),
    ("SampleWithResponseStream", "/sample-with-response-stream"),
];

/// The account and the Region this emulator serves, which is where the SageMaker control
/// plane mints a job ARN.
const ACCOUNT: &str = "000000000000";
const REGION: &str = "us-east-1";

/// This service's sigv4 signing name (`smithy_query(query="service_info")`: `sigv4Name`).
const SIGNING_NAME: &str = "sagemaker";

/// `TrajectoryId`'s modelled `@length` maximum on every operation that carries it
/// (`smithy_query(query="shape",shape="TrajectoryId")`, reported per operation by
/// `smithy_query(query="operation",operation="Sample,CompleteRollout,UpdateReward")`).
const TRAJECTORY_ID_MAX: usize = 256;

/// The sentence a sampling call carrying no inference payload is refused with: the
/// modelled `@required` violation of `Body`, in the shared constraint envelope and with no
/// value shown, the member being `@httpPayload` — the whole request body is its value, so
/// a request without one carries no member — and `@sensitive`. Written out here rather
/// than taken from the code under test.
const ABSENT_PAYLOAD_MESSAGE: &str =
    "1 validation error detected: Value at 'body' failed to satisfy constraint: \
     Member must not be null";

/// The envelope a refusal of exactly one broken constraint opens with.
const ONE_CLAUSE: &str = "1 validation error detected: ";

/// Every fragment one of the three scope sentences would bring into a `Message`: no
/// refusal about the request's own values may state any of them.
const SCOPE_FRAGMENTS: [&str; 2] = ["Input arn ", "Unrecognized job category "];

/// A job ARN assembled from the parts the member's
/// `^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:job/[a-zA-Z0-9_\-]+/[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$`
/// pattern lets vary, so a row can vary the partition, the Region and the job category
/// independently and still carry a value every modelled constraint admits.
fn job_arn(partition: &str, region: &str, category: &str, name: &str) -> String {
    format!("arn:{partition}:sagemaker:{region}:{ACCOUNT}:job/{category}/{name}")
}

/// The sentence a call whose `JobArn` is of a partition this emulator does not serve is
/// refused with, written out here rather than taken from the code under test.
fn unsupported_partition_sentence(arn: &str, partition: &str) -> String {
    format!("Input arn {arn} has unsupported partition {partition}")
}

/// The sentence a call whose `JobArn` is addressed to another Region is refused with.
fn mis_addressed_sentence(arn: &str) -> String {
    format!("Input arn {arn} does not match the current region {REGION}")
}

/// The sentence a call whose `JobArn` names a category no job is created under is refused
/// with.
fn unrecognized_category_sentence(arn: &str, category: &str) -> String {
    format!("Unrecognized job category '{category}' in ARN: {arn}")
}

/// The rows the scope rules generalise over: one ARN per fact they read, plus the empty
/// Region the member's pattern admits, each with the sentence it alone is refused with.
fn out_of_scope_arns() -> Vec<(&'static str, String, String)> {
    let another_partition = job_arn("aws-cn", REGION, "AgentRFT", "run-1");
    let another_region = job_arn("aws", "us-west-2", "AgentRFT", "run-2");
    let no_region = job_arn("aws", "", "AgentRFT", "run-3");
    let unknown_category = job_arn("aws", REGION, "Widget", "run-4");
    vec![
        (
            "another partition",
            another_partition.clone(),
            unsupported_partition_sentence(&another_partition, "aws-cn"),
        ),
        (
            "another Region of the served partition",
            another_region.clone(),
            mis_addressed_sentence(&another_region),
        ),
        (
            "the empty Region the pattern admits",
            no_region.clone(),
            mis_addressed_sentence(&no_region),
        ),
        (
            "a job category no job is created under",
            unknown_category.clone(),
            unrecognized_category_sentence(&unknown_category, "Widget"),
        ),
    ]
}

/// One HTTP answer, reduced to what this suite asserts on.
#[derive(Debug)]
struct Answer {
    status: u16,
    /// The bare error code behind `x-amzn-errortype`, which restJson1 names the error
    /// shape in.
    code: String,
    /// The `Message` member the model declares on every error shape of this service, and
    /// under no other name: the framework's own pre-dispatch envelope writes a lowercase
    /// `message`, so reading both would hide a refusal that never reached this service's
    /// modelled errors.
    message: String,
    body: Vec<u8>,
}

impl Answer {
    fn of(response: ::http::Response<::bytes::Bytes>) -> Self {
        let status = response.status().as_u16();
        let code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .split(':')
            .next()
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string();
        let body = response.into_body().to_vec();
        let message = serde_json::from_slice::<Value>(&body)
            .ok()
            .as_ref()
            .and_then(|document| document.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        Self {
            status,
            code,
            message,
            body,
        }
    }

    /// The body as text, for a failure message.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// A router carrying exactly this service over one shared engine, with the job `arn` names
/// recorded in the shared directory the SageMaker control plane writes: every call below
/// would resolve a job if the ARN's scope were not read, so no refusal of these rows can be
/// the unresolved one.
/// The engine is this suite's own, created here and shared by the mounted service and the
/// store the rows read back, exactly as the crate's integration harness mounts it: no
/// handler ever constructs one.
fn mounted_with_job(arn: &str) -> (Arc<InMemoryEngine>, MultiServiceRouter) {
    let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
    let resource = ::service_common::arn::resource_id_of_type(arn, "job")
        .expect("a job ARN naming a job resource");
    let (category, name) = resource
        .split_once('/')
        .expect("a job resource of the form <category>/<name>");
    engine
        .state::<::service_common::agentic_rft_jobs::JobDirectory>()
        .lock()
        .register(::service_common::agentic_rft_jobs::JobRecord {
            name: name.to_string(),
            category: category.to_string(),
            arn: arn.to_string(),
        });
    let mut router = MultiServiceRouter::new();
    router
        .set_request_authentication(false)
        .register_service(crate::EmulatedService::new(Arc::clone(&engine)));
    (engine, router)
}

/// Dispatch one request to `path`, addressed to [`REGION`] — the Region serving the call,
/// which is what an input ARN of this service has to agree with — and reduce the answer.
/// Request authentication is off on the router, so the signature itself is never checked.
async fn dispatch(
    router: &MultiServiceRouter,
    path: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> Answer {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/{SIGNING_NAME}/aws4_request, \
         SignedHeaders=host, Signature=\
         0000000000000000000000000000000000000000000000000000000000000000"
    );
    let mut request = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{HOST}{path}"))
        .header("authorization", authorization)
        .header("host", HOST);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let request = request
        .body(::bytes::Bytes::from(body))
        .expect("a well-formed test request");
    Answer::of(router.dispatch(request).await)
}

/// An OpenAI-compatible chat-completions request body, which is the payload a sampling
/// call carries when the row is not about its absence.
fn chat_payload() -> Vec<u8> {
    serde_json::to_vec(&json!({ "messages": [{ "role": "user", "content": "go" }] }))
        .expect("a serializable payload")
}

/// One call of the operation bound at `path`, carrying `arn` and `trajectory_id` and, for
/// the sampling pair, `payload` as the whole request body — empty meaning the request
/// carries no payload member at all. The rollout pair binds no payload member, so it
/// carries the body its own model declares.
async fn call(
    router: &MultiServiceRouter,
    path: &str,
    arn: &str,
    trajectory_id: &str,
    payload: &[u8],
) -> Answer {
    match path {
        "/complete-rollout" => {
            let body = json!({
                "TrajectoryId": trajectory_id,
                // The `failed` mark is the one that ESTABLISHES a trajectory for a pair
                // nothing sampled, so a request inside every constraint is not answered
                // absent for a reason of its own.
                "Status": "failed",
                "ClientToken": "tok-complete",
            });
            dispatch(
                router,
                path,
                &[
                    (JOB_ARN_HEADER, arn),
                    ("content-type", state::JSON_CONTENT_TYPE),
                ],
                serde_json::to_vec(&body).expect("a serializable body"),
            )
            .await
        }
        "/update-reward" => {
            let body = json!({
                "TrajectoryId": trajectory_id,
                "Rewards": [1.0],
                "ClientToken": "tok-reward",
            });
            dispatch(
                router,
                path,
                &[
                    (JOB_ARN_HEADER, arn),
                    ("content-type", state::JSON_CONTENT_TYPE),
                ],
                serde_json::to_vec(&body).expect("a serializable body"),
            )
            .await
        }
        _ => {
            dispatch(
                router,
                path,
                &[
                    (JOB_ARN_HEADER, arn),
                    (TRAJECTORY_ID_HEADER, trajectory_id),
                    ("content-type", state::JSON_CONTENT_TYPE),
                ],
                payload.to_vec(),
            )
            .await
        }
    }
}

/// Assert one answer is the 400 `ValidationException` this service models, and that it
/// states nothing about what the request addressed.
fn refused_about_its_own_values(case: &str, answer: &Answer) {
    assert_eq!(
        (answer.status, answer.code.as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected 400 ValidationException for a request outside a modelled \
         constraint, got {} {:?} / {}",
        answer.status,
        answer.code,
        answer.text()
    );
    for fragment in SCOPE_FRAGMENTS {
        assert!(
            !answer.message.contains(fragment),
            "case {case:?}: expected the refusal NOT to state {fragment:?}, got {:?}",
            answer.message
        );
    }
}

/// RULE: a request breaking a requirement the MODEL states about its own values is refused
/// about those values, whatever the `JobArn` it carries addresses — so a request that owes
/// both refusals at once is answered the modelled one, on every operation.
#[tokio::test]
async fn a_broken_modelled_requirement_is_answered_ahead_of_the_arn_scope() {
    let over_the_maximum = "t".repeat(TRAJECTORY_ID_MAX + 1);

    for (arn_case, arn, scope_sentence) in out_of_scope_arns() {
        // The absent `@required` payload, which only the sampling pair can break: its
        // whole request body is one member's value.
        for (operation, path) in SAMPLING_OPERATIONS {
            let case = format!("{arn_case}, no payload at all, on {operation}");
            let (_engine, router) = mounted_with_job(&arn);
            let answer = call(&router, path, &arn, "traj-1", b"").await;
            refused_about_its_own_values(&case, &answer);
            assert_eq!(
                answer.message, ABSENT_PAYLOAD_MESSAGE,
                "case {case:?}: expected the absent-payload sentence rather than the scope \
                 sentence {scope_sentence:?}, got {:?}",
                answer.message
            );
        }

        // An identifier past its modelled `@length` maximum, which every operation of this
        // service carries, with the payload the sampling pair requires present.
        for (operation, path) in EVERY_OPERATION {
            let case = format!("{arn_case}, a trajectory id past its maximum, on {operation}");
            let (_engine, router) = mounted_with_job(&arn);
            let answer = call(&router, path, &arn, &over_the_maximum, &chat_payload()).await;
            refused_about_its_own_values(&case, &answer);
            assert!(
                answer.message.starts_with(ONE_CLAUSE)
                    && answer.message.contains("at 'trajectoryId'"),
                "case {case:?}: expected one clause about the trajectory id rather than the \
                 scope sentence {scope_sentence:?}, got {:?}",
                answer.message
            );
        }
    }
}

/// RULE (the control): a request inside every modelled constraint owes no refusal about
/// its own values, so the scope of the `JobArn` it carries IS the answer — on every
/// operation, and with the sentence that names the fact about the ARN.
#[tokio::test]
async fn an_in_constraint_request_is_answered_the_scope_sentence() {
    for (arn_case, arn, scope_sentence) in out_of_scope_arns() {
        for (operation, path) in EVERY_OPERATION {
            let case = format!("{arn_case}, inside every constraint, on {operation}");
            let (_engine, router) = mounted_with_job(&arn);
            let answer = call(&router, path, &arn, "traj-1", &chat_payload()).await;
            assert_eq!(
                (answer.status, answer.code.as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected 400 ValidationException for an ARN this endpoint does \
                 not answer for, got {} {:?} / {}",
                answer.status,
                answer.code,
                answer.text()
            );
            assert_eq!(
                answer.message, scope_sentence,
                "case {case:?}: expected {scope_sentence:?}, got {:?}",
                answer.message
            );
        }
    }
}

/// RULE (the second path): the shared sampling pre-flight — the path a call reaches when
/// the layer in front of it could not read the request body — states the payload
/// requirement from the SAME position, ahead of the scope of the ARN, so the sentence a
/// caller is answered with does not depend on which of the two read the request; and it
/// still answers the scope sentence for a call that carries the payload.
#[test]
fn the_shared_sampling_path_answers_in_the_same_order() {
    for (arn_case, arn, scope_sentence) in out_of_scope_arns() {
        for (payload_case, payload, expected) in [
            (
                "no payload at all",
                Vec::new(),
                ABSENT_PAYLOAD_MESSAGE.to_string(),
            ),
            (
                "the payload its operation requires",
                chat_payload(),
                scope_sentence.clone(),
            ),
        ] {
            let case = format!("{arn_case}, {payload_case}");
            let (engine, _router) = mounted_with_job(&arn);
            let store = state::service_state(&*engine).expect("the service holds its own store");
            let headers = ::http::HeaderMap::new();
            let answer = state::serve_sampling_turn(
                &*engine,
                &store,
                REGION,
                &state::TurnRequest {
                    job_arn: &arn,
                    trajectory_id: "traj-1",
                    request_body: &payload,
                    headers: &headers,
                    streamed: false,
                    at: SystemTime::now(),
                },
                // No row here is refused by a rule that measures the response half, so
                // nothing has to be rendered to reach its refusal.
                |_| Ok((Vec::new(), state::JSON_CONTENT_TYPE.to_string())),
            );
            let refusal = match answer {
                Ok(served) => panic!(
                    "case {case:?}: expected the shared path to refuse the call, it served \
                     {served:?}"
                ),
                Err(refusal) => refusal,
            };
            assert!(
                !refusal.is_quota() && !refusal.is_internal(),
                "case {case:?}: expected a refusal of the request, got quota = {} / internal = {}",
                refusal.is_quota(),
                refusal.is_internal()
            );
            let message = refusal.into_message();
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
            // A refused call writes nothing, whichever of the two refusals answered it.
            let held = engine
                .state::<state::ComAmazonawsSagemakerjobruntimeAgenticrftruntimeserviceState>()
                .lock()
                .trajectories
                .len();
            assert_eq!(
                held, 0,
                "case {case:?}: expected a refused call to write nothing, got {held} \
                 trajectory/ies"
            );
        }
    }
}
