// SPDX-License-Identifier: CC0-1.0

//! What a job worker's RESULT is judged by, end to end over the wire this service speaks
//! (`awsJson1_1`, `POST /` with `X-Amz-Target: CodePipeline_20150709.<Operation>`), with
//! IAM and the token service mounted beside it on ONE engine, the way `core/router`
//! assembles them.
//!
//! * [`the_job_result_family_is_authorized_with_no_resource_level_permission`] — the
//!   job-result operations support no resource-level permission, so a call is decided on
//!   no resource of its own: an identity policy allowing the action only on a pipeline's
//!   ARN does not allow it, the refusal names the principal and the action and nothing
//!   else, and the refused report leaves the job exactly as it was. The twin call under a
//!   grant over every resource is served and settles the job.
//! * [`tagging_is_authorized_on_the_resource_the_request_names`] — a tagging call DOES
//!   take a resource, so it is decided on the ARN the request addressed and the refusal
//!   names that ARN; an allow scoped to another pipeline does not reach it, and the
//!   refused call writes no tag.
//! * [`a_late_result_for_a_job_whose_action_was_abandoned_is_accepted_and_moves_nothing`]
//!   — a worker reporting for a job whose action an abandoning stop has already settled is
//!   not told its job never existed: the report is accepted with an empty body and moves
//!   nothing.
//! * [`a_result_may_not_carry_both_a_continuation_token_and_output_variables`] — the two
//!   together are refused with the sentence the service states for that condition, which
//!   carries no variable part, and either one alone is accepted.
//!
//! The identity is created and assumed through IAM's and the token service's OWN wire
//! paths (`CreateRole`, `PutRolePolicy`, `AssumeRole`), so the documents the decision
//! reads are the ones a client would have written.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_codepipeline_codepipeline_20150709::state::ComAmazonawsCodepipelineCodepipeline20150709State;
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix OPERATIONS.md records for this service.
const TARGET_PREFIX: &str = "CodePipeline_20150709";

/// The Region every call of this suite is signed for, and so the Region of the ARN a
/// decision is taken about.
const REGION: &str = "us-west-2";

/// The access key id the account's own administrative calls present: neither IAM nor the
/// token service holds a record of it, so it resolves to the account's own published
/// credential, which no identity-based policy constrains.
const ACCOUNT_KEY: &str = "AKIDEXAMPLE";

/// The pipeline every row addresses, and the SIBLING pipeline a scoped statement names
/// instead — the two pipelines of one account a least-privilege policy tells apart.
const PIPELINE: &str = "orders-release";
const SIBLING: &str = "payments-release";

/// The role a declaration names, the role the caller's policies hang on, the session it is
/// assumed under, and the name of its inline policy.
const EXECUTION_ROLE: &str = "cp-execution-role";
const CALLER_ROLE: &str = "job-worker";
const SESSION_NAME: &str = "probe";
const POLICY_NAME: &str = "scoped";

/// The custom action type the pipeline's first action is, and whose jobs a worker polls
/// for.
const CATEGORY: &str = "Source";
const PROVIDER: &str = "MySource";

/// The stage and action the job belongs to, and the stage behind it that must not run
/// while the first action has not succeeded.
const FIRST_STAGE: &str = "Source";
const FIRST_ACTION: &str = "Src";
const SECOND_STAGE: &str = "Deploy";
const SECOND_ACTION: &str = "Ship";

/// The wire error codes this suite reads back.
const ACCESS_DENIED: &str = "AccessDeniedException";
const VALIDATION: &str = "ValidationException";

/// The sentence a result carrying both a continuation token and output variables is
/// refused with, written out here so a reword of the handler's wording fails this suite.
/// It carries no variable part.
const BOTH_REFUSED: &str = "A job can not contain both a continuation token and output variables.";

/// How long a wait for a clock-owed step looks again for: each step of an execution becomes
/// due `state::execution::ACTION_STEP` (300 ms) after the one before it, so this is a
/// generous ceiling at which a test reports what it last saw rather than a schedule
/// anything is timed against.
const WAIT: Duration = Duration::from_secs(30);
const LOOK: Duration = Duration::from_millis(50);

/// This service, IAM and the token service over ONE shared engine.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Nothing is signed: the `Authorization` header carries only the credential scope,
        // which is where a service reads the Region and the caller's access key id.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_codepipeline_codepipeline_20150709::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router, engine }
    }

    /// This service's store, the way a handler reaches it.
    fn store(&self) -> engine::ServiceState<ComAmazonawsCodepipelineCodepipeline20150709State> {
        self.engine
            .state::<ComAmazonawsCodepipelineCodepipeline20150709State>()
    }

    /// The `JobStatus` the store holds for `job_id`, or `None` when it holds no such job.
    fn job_status(&self, job_id: &str) -> Option<String> {
        self.store().lock().job(job_id).map(|job| job.status.clone())
    }

    /// One call of this service, presented as signed by `access_key_id`.
    async fn cp_as(&self, access_key_id: &str, operation: &str, body: &Value) -> (u16, Value) {
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("codepipeline.{REGION}.amazonaws.com"))
            .header("authorization", authorization(access_key_id, "codepipeline"))
            .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
            .header("content-type", "application/x-amz-json-1.1")
            .body(bytes::Bytes::from(body.to_string()))
            .expect("the harness builds a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload = response.into_body();
        let parsed = if payload.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&payload).unwrap_or_else(|error| {
                panic!("{operation}: response body is not JSON ({error}): {payload:?}")
            })
        };
        (status, parsed)
    }

    /// One call the account's own credential makes, which must be served.
    async fn ok(&self, operation: &str, body: &Value) -> Value {
        let (status, answer) = self.cp_as(ACCOUNT_KEY, operation, body).await;
        assert_eq!(
            status, 200,
            "{operation} by the account's own credential: expected HTTP 200, got {status} \
             with {answer}"
        );
        answer
    }

    /// One awsQuery call against the service whose signing name is `signing_name`.
    async fn query(
        &self,
        signing_name: &str,
        version: &str,
        action: &str,
        parameters: &[(&str, String)],
    ) -> (u16, String) {
        let mut body = format!("Action={action}&Version={version}");
        for (name, value) in parameters {
            body.push('&');
            body.push_str(name);
            body.push('=');
            // The one form encoder this test binary owns, rather than a second copy.
            body.push_str(&crate::pipeline_lifecycle::form_encode(value));
        }
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("{signing_name}.amazonaws.com"))
            .header("authorization", authorization(ACCOUNT_KEY, signing_name))
            .header("content-type", "application/x-www-form-urlencoded")
            .body(bytes::Bytes::from(body))
            .expect("the harness builds a well-formed awsQuery request");
        let response = self.router.dispatch(request).await;
        (
            response.status().as_u16(),
            String::from_utf8_lossy(response.body()).to_string(),
        )
    }

    /// Create the role a declaration names and the role the caller's policies hang on, and
    /// assume the latter — answering `(access key id, the principal ARN the session speaks
    /// for)`.
    async fn with_assumed_caller(&self) -> (String, String) {
        for (name, principal) in [
            (
                EXECUTION_ROLE,
                json!({"Service": "codepipeline.amazonaws.com"}),
            ),
            (
                CALLER_ROLE,
                json!({"AWS": format!("arn:aws:iam::{}:root", account())}),
            ),
        ] {
            let (status, body) = self
                .query(
                    "iam",
                    "2010-05-08",
                    "CreateRole",
                    &[
                        ("RoleName", name.to_string()),
                        ("AssumeRolePolicyDocument", trust_policy(principal)),
                    ],
                )
                .await;
            assert_eq!(status, 200, "CreateRole {name} answered {status} {body}");
        }
        let (status, body) = self
            .query(
                "sts",
                "2011-06-15",
                "AssumeRole",
                &[
                    ("RoleArn", role_arn(CALLER_ROLE)),
                    ("RoleSessionName", SESSION_NAME.to_string()),
                ],
            )
            .await;
        assert_eq!(status, 200, "AssumeRole answered {status} {body}");
        (
            xml_element(&body, "AccessKeyId"),
            xml_element(&body, "Arn"),
        )
    }

    /// Make `statements` the caller role's whole inline policy from now on.
    async fn put_caller_policy(&self, case: &str, statements: Vec<Value>) {
        let document = json!({"Version": "2012-10-17", "Statement": statements});
        let (status, body) = self
            .query(
                "iam",
                "2010-05-08",
                "PutRolePolicy",
                &[
                    ("RoleName", CALLER_ROLE.to_string()),
                    ("PolicyName", POLICY_NAME.to_string()),
                    ("PolicyDocument", document.to_string()),
                ],
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: PutRolePolicy answered {status} {body}"
        );
    }

    /// Register the custom action type whose jobs this suite's worker polls for, and
    /// create `name` as a pipeline whose first action is of that type.
    async fn with_pipeline(&self, name: &str) {
        self.ok(
            "CreateCustomActionType",
            &json!({
                "category": CATEGORY,
                "provider": PROVIDER,
                "version": "1",
                "inputArtifactDetails": {"minimumCount": 0, "maximumCount": 5},
                "outputArtifactDetails": {"minimumCount": 0, "maximumCount": 5},
            }),
        )
        .await;
        self.ok("CreatePipeline", &json!({"pipeline": declaration(name)}))
            .await;
    }

    /// Poll for the job the first action queued and acknowledge it, so it is the job this
    /// worker holds — answering its id.
    async fn claimed_job(&self, case: &str) -> String {
        let deadline = Instant::now() + WAIT;
        let job = loop {
            let answered = self
                .ok(
                    "PollForJobs",
                    &json!({"actionTypeId": action_type_id(), "maxBatchSize": 1}),
                )
                .await;
            if let Some(job) = answered["jobs"].as_array().and_then(|jobs| jobs.first()) {
                break job.clone();
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: no job was queued within {WAIT:?}, last {answered}"
            );
            tokio::time::sleep(LOOK).await;
        };
        let id = job["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the job reports an id, got {job}"))
            .to_string();
        let nonce = job["nonce"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the job reports a nonce, got {job}"))
            .to_string();
        self.ok("AcknowledgeJob", &json!({"jobId": id, "nonce": nonce}))
            .await;
        assert_eq!(
            self.job_status(&id).as_deref(),
            Some("InProgress"),
            "case {case:?}: the acknowledged job is the one this worker holds"
        );
        id
    }

    /// The `ActionExecutionStatus` `GetPipelineState` reports for one action, or `None`
    /// while the execution has not reached it.
    async fn action_status(&self, pipeline: &str, stage: &str, action: &str) -> Option<String> {
        let state = self.ok("GetPipelineState", &json!({"name": pipeline})).await;
        state["stageStates"]
            .as_array()?
            .iter()
            .find(|reported| reported["stageName"] == json!(stage))?["actionStates"]
            .as_array()?
            .iter()
            .find(|reported| reported["actionName"] == json!(action))?["latestExecution"]["status"]
            .as_str()
            .map(str::to_string)
    }

    /// The status of the pipeline's one execution, waited for until it is `expected`.
    async fn wait_for_execution_status(&self, case: &str, pipeline: &str, expected: &str) {
        let deadline = Instant::now() + WAIT;
        loop {
            let listed = self
                .ok("ListPipelineExecutions", &json!({"pipelineName": pipeline}))
                .await;
            let status = listed["pipelineExecutionSummaries"][0]["status"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            if status == expected {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the execution never reached {expected:?}, last {status:?}"
            );
            tokio::time::sleep(LOOK).await;
        }
    }
}

/// The emulator's account id, which every ARN below carries.
fn account() -> String {
    ::engine::emulator_account_id().to_string()
}

/// The ARN of the pipeline `name`, the form this service mints and reports as
/// `PipelineMetadata$pipelineArn`.
fn pipeline_arn(name: &str) -> String {
    format!("arn:aws:codepipeline:{REGION}:{}:{name}", account())
}

/// The ARN of the IAM role `name`.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", account())
}

/// A SigV4 credential scope naming `access_key_id` and `signing_name`, in [`REGION`].
fn authorization(access_key_id: &str, signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host;x-amz-date, Signature=00"
    )
}

/// A trust policy admitting `principal`, all `CreateRole` asks of one.
fn trust_policy(principal: Value) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": principal,
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// The text of the single `<tag>` element an awsQuery response carries.
fn xml_element(body: &str, tag: &str) -> String {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = body
        .find(&open)
        .unwrap_or_else(|| panic!("<{tag}> is absent from {body}"));
    let rest = &body[start + open.len()..];
    let end = rest
        .find(&close)
        .unwrap_or_else(|| panic!("<{tag}> is never closed in {body}"));
    rest[..end].to_string()
}

/// One identity-based statement: `effect` on `action` over `resource`.
fn statement(effect: &str, action: &str, resource: &str) -> Value {
    json!({"Effect": effect, "Action": action, "Resource": resource})
}

/// The `ActionTypeId` of the custom action the pipeline's first action is.
fn action_type_id() -> Value {
    json!({
        "category": CATEGORY,
        "owner": "Custom",
        "provider": PROVIDER,
        "version": "1",
    })
}

/// The declaration of the pipeline `name`: a `Custom`-owned first action, whose job a
/// worker polls for, and a second stage that runs only once the first has succeeded.
fn declaration(name: &str) -> Value {
    json!({
        "name": name,
        "roleArn": role_arn(EXECUTION_ROLE),
        "artifactStore": {"type": "S3", "location": "my-bucket"},
        "stages": [
            {
                "name": FIRST_STAGE,
                "actions": [{
                    "name": FIRST_ACTION,
                    "actionTypeId": action_type_id(),
                    "outputArtifacts": [{"name": "SourceOut"}],
                }],
            },
            {
                "name": SECOND_STAGE,
                "actions": [{
                    "name": SECOND_ACTION,
                    "actionTypeId": {
                        "category": "Deploy", "owner": "Custom",
                        "provider": "MyDeployer", "version": "1",
                    },
                    "inputArtifacts": [{"name": "SourceOut"}],
                }],
            },
        ],
    })
}

/// The wire error code of a failure body (`__type` on awsJson), without its namespace.
fn error_code(body: &Value) -> &str {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
}

/// The message a failure body carries.
fn message(body: &Value) -> &str {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// The statements one row puts in force, given the IAM action the call it judges performs.
type StatementsOf = fn(&str) -> Vec<Value>;

/// The request body one job-result operation reports with, given the id of the job it
/// reports for.
type BodyOf = fn(&str) -> Value;

/// Whether `answered` is the EMPTY body a `Unit` output serialises to: the operation
/// reports nothing, so the answer carries no member at all.
fn is_empty_body(answered: &Value) -> bool {
    answered.is_null() || answered.as_object().is_some_and(serde_json::Map::is_empty)
}

/// What the policies in force make of one call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The call is served.
    Served,
    /// Nothing readable in force allowed it.
    NoGrant,
    /// An explicit deny in the caller's identity-based policy refused it.
    ExplicitDeny,
}

impl Outcome {
    /// The reason clause this outcome carries for `action`, composed here rather than
    /// imported from the implementation.
    fn reason(self, action: &str) -> String {
        match self {
            Self::Served => String::new(),
            Self::NoGrant => format!("because no identity-based policy allows the {action} action"),
            Self::ExplicitDeny => "with an explicit deny in an identity-based policy".to_string(),
        }
    }
}

/// Assert `answered` is the refusal `outcome` states for `action` addressing NO resource of
/// its own — the sentence closes after the action, because there is nothing to name.
fn assert_refused_without_resource(
    case: &str,
    status: u16,
    answered: &Value,
    outcome: Outcome,
    principal: &str,
    action: &str,
) {
    assert_eq!(
        (status, error_code(answered)),
        (400, ACCESS_DENIED),
        "case {case:?}: expected {ACCESS_DENIED} (HTTP 400), got {status} with {answered}"
    );
    let expected = format!(
        "User: {principal} is not authorized to perform: {action} {}",
        outcome.reason(action)
    );
    assert_eq!(
        message(answered),
        expected,
        "case {case:?}: expected {expected:?}, got {answered}"
    );
}

/// RULE: `PutJobSuccessResult` and `PutJobFailureResult` support no resource-level
/// permission, so each is decided on no resource of its own: an identity policy allowing
/// the action anywhere short of every resource does not allow the call, the refusal names
/// the principal and the action and nothing further, and nothing of the job moves.
///
/// The rows differ along what the rule generalises over: whether the principal holds a
/// grant for this service at all, how widely the resource of that grant is spelled (one
/// pipeline's ARN, every pipeline of the account, every resource), whether the action is
/// the call's own or a wildcard, and an explicit deny beside a full grant.
#[tokio::test]
async fn the_job_result_family_is_authorized_with_no_resource_level_permission() {
    // (case, the statements in force — given the call's own action — and the outcome)
    let rows: Vec<(&str, StatementsOf, Outcome)> = vec![
        (
            "a role granting only another service",
            |_| vec![statement("Allow", "logs:PutLogEvents", "*")],
            Outcome::NoGrant,
        ),
        (
            "a grant for this call on a pipeline's ARN",
            |action| vec![statement("Allow", action, &pipeline_arn(PIPELINE))],
            Outcome::NoGrant,
        ),
        (
            "a grant for this call on every pipeline of the account",
            |action| {
                vec![statement(
                    "Allow",
                    action,
                    &format!("arn:aws:codepipeline:{REGION}:{}:*", account()),
                )]
            },
            Outcome::NoGrant,
        ),
        (
            "a grant for every action of this service on a pipeline's ARN",
            |_| vec![statement("Allow", "codepipeline:*", &pipeline_arn(PIPELINE))],
            Outcome::NoGrant,
        ),
        (
            "an explicit deny beside a grant over every resource",
            |action| {
                vec![
                    statement("Allow", "codepipeline:*", "*"),
                    statement("Deny", action, "*"),
                ]
            },
            Outcome::ExplicitDeny,
        ),
        (
            "a grant for this call over every resource",
            |action| vec![statement("Allow", action, "*")],
            Outcome::Served,
        ),
    ];

    // (the operation, the body it reports with, the `JobStatus` a served report leaves)
    let operations: Vec<(&str, BodyOf, &str)> = vec![
        (
            "PutJobSuccessResult",
            |job_id| json!({"jobId": job_id}),
            "Succeeded",
        ),
        (
            "PutJobFailureResult",
            |job_id| {
                json!({
                    "jobId": job_id,
                    "failureDetails": {"type": "JobFailed", "message": "the work failed"},
                })
            },
            "Failed",
        ),
    ];

    for (operation, body_of, settled) in operations {
        let action = format!("codepipeline:{operation}");
        let emulator = Emulator::new();
        let (session_key, principal) = emulator.with_assumed_caller().await;
        emulator.with_pipeline(PIPELINE).await;
        let job_id = emulator.claimed_job(operation).await;

        for (row, statements, outcome) in &rows {
            let case = format!("{operation}: {row}");
            emulator.put_caller_policy(&case, statements(&action)).await;
            let (status, answered) = emulator
                .cp_as(&session_key, operation, &body_of(&job_id))
                .await;
            if *outcome == Outcome::Served {
                assert!(
                    status == 200 && is_empty_body(&answered),
                    "case {case:?}: expected the report to be served with an empty body, got \
                     {status} with {answered}"
                );
                assert_eq!(
                    emulator.job_status(&job_id).as_deref(),
                    Some(settled),
                    "case {case:?}: the served report settles the job"
                );
                continue;
            }
            assert_refused_without_resource(
                &case,
                status,
                &answered,
                *outcome,
                &principal,
                &action,
            );
            // The refused report moved nothing: the job is still the one this worker
            // holds, so the worker whose grant is scoped settles no job at all.
            assert_eq!(
                emulator.job_status(&job_id).as_deref(),
                Some("InProgress"),
                "case {case:?}: a refused report leaves the job as it was"
            );
            assert_eq!(
                emulator
                    .action_status(PIPELINE, FIRST_STAGE, FIRST_ACTION)
                    .await
                    .as_deref(),
                Some("InProgress"),
                "case {case:?}: a refused report leaves the action running"
            );
        }
    }
}

/// RULE: a tagging call DOES address a resource, so it is decided on the ARN the request
/// names and the refusal names that ARN; a grant scoped to another pipeline does not reach
/// it, and the refused call writes no tag.
///
/// The rows differ along the operation (the three that address a resource by ARN) and
/// along which ARN the grant names.
#[tokio::test]
async fn tagging_is_authorized_on_the_resource_the_request_names() {
    let emulator = Emulator::new();
    let (session_key, principal) = emulator.with_assumed_caller().await;
    emulator.with_pipeline(PIPELINE).await;
    emulator
        .ok("CreatePipeline", &json!({"pipeline": declaration(SIBLING)}))
        .await;
    let addressed = pipeline_arn(PIPELINE);

    // (the operation, the body it addresses the pipeline with)
    let operations: Vec<(&str, Value)> = vec![
        (
            "TagResource",
            json!({"resourceArn": addressed, "tags": [{"key": "team", "value": "orders"}]}),
        ),
        (
            "UntagResource",
            json!({"resourceArn": addressed, "tagKeys": ["team"]}),
        ),
        (
            "ListTagsForResource",
            json!({"resourceArn": addressed}),
        ),
    ];

    for (operation, body) in operations {
        let action = format!("codepipeline:{operation}");
        // (case, the ARN the grant names, the outcome)
        let rows: Vec<(&str, String, Outcome)> = vec![
            (
                "a grant scoped to ANOTHER pipeline",
                pipeline_arn(SIBLING),
                Outcome::NoGrant,
            ),
            (
                "a grant on the pipeline the call names",
                addressed.clone(),
                Outcome::Served,
            ),
        ];
        for (row, granted, outcome) in rows {
            let case = format!("{operation}: {row}");
            emulator
                .put_caller_policy(&case, vec![statement("Allow", &action, &granted)])
                .await;
            let before = emulator
                .ok("ListTagsForResource", &json!({"resourceArn": addressed}))
                .await["tags"]
                .clone();
            let (status, answered) = emulator.cp_as(&session_key, operation, &body).await;
            if outcome == Outcome::Served {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the call to be served, got {answered}"
                );
                continue;
            }
            assert_eq!(
                (status, error_code(&answered)),
                (400, ACCESS_DENIED),
                "case {case:?}: expected {ACCESS_DENIED} (HTTP 400), got {status} with \
                 {answered}"
            );
            let expected = format!(
                "User: {principal} is not authorized to perform: {action} on resource: \
                 {addressed} {}",
                outcome.reason(&action)
            );
            assert_eq!(
                message(&answered),
                expected,
                "case {case:?}: expected {expected:?}, got {answered}"
            );
            // The refused call changed nothing: the pipeline carries exactly the tags it
            // carried before it.
            let after = emulator
                .ok("ListTagsForResource", &json!({"resourceArn": addressed}))
                .await["tags"]
                .clone();
            assert_eq!(
                after, before,
                "case {case:?}: a refused tagging call changes no tag, got {after}"
            );
        }
    }
}

/// RULE: a worker that reports for a job whose ACTION has already been settled without it
/// — an abandoning stop gave the action up — is not told its job never existed: the report
/// is accepted with an empty body and moves nothing. The action stays `Abandoned`, the
/// execution stays `Stopped`, and no later stage runs.
///
/// The rows differ along which result the worker reports, because a worker that was never
/// told its action was given up may report either.
#[tokio::test]
async fn a_late_result_for_a_job_whose_action_was_abandoned_is_accepted_and_moves_nothing() {
    // (the operation, the body it reports with)
    let rows: Vec<(&str, BodyOf)> = vec![
        ("PutJobSuccessResult", |job_id| json!({"jobId": job_id})),
        ("PutJobFailureResult", |job_id| {
            json!({
                "jobId": job_id,
                "failureDetails": {"type": "JobFailed", "message": "reported too late"},
            })
        }),
    ];

    for (operation, body_of) in rows {
        let case = format!("a late {operation} for an abandoned action");
        let emulator = Emulator::new();
        // The roles a declaration names have to exist for one to be accepted.
        let _ = emulator.with_assumed_caller().await;
        emulator.with_pipeline(PIPELINE).await;
        let job_id = emulator.claimed_job(&case).await;
        let execution = emulator
            .ok("ListPipelineExecutions", &json!({"pipelineName": PIPELINE}))
            .await["pipelineExecutionSummaries"][0]["pipelineExecutionId"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        emulator
            .ok(
                "StopPipelineExecution",
                &json!({
                    "pipelineName": PIPELINE,
                    "pipelineExecutionId": execution,
                    "abandon": true,
                    "reason": "no longer needed",
                }),
            )
            .await;
        emulator
            .wait_for_execution_status(&case, PIPELINE, "Stopped")
            .await;
        assert_eq!(
            emulator
                .action_status(PIPELINE, FIRST_STAGE, FIRST_ACTION)
                .await
                .as_deref(),
            Some("Abandoned"),
            "case {case:?}: the stop abandoned the action the worker holds the job for"
        );

        // The late report: accepted, with the empty body the operation's `Unit` output is.
        let (status, answered) = emulator
            .cp_as(ACCOUNT_KEY, operation, &body_of(&job_id))
            .await;
        assert!(
            status == 200 && is_empty_body(&answered),
            "case {case:?}: expected the late report to be accepted with an empty body, got \
             {status} with {answered}"
        );

        // And it moved nothing: the action is still abandoned, the execution still
        // stopped, and the stage behind it never ran.
        assert_eq!(
            emulator
                .action_status(PIPELINE, FIRST_STAGE, FIRST_ACTION)
                .await
                .as_deref(),
            Some("Abandoned"),
            "case {case:?}: the abandoned action stays abandoned"
        );
        assert_eq!(
            emulator
                .action_status(PIPELINE, SECOND_STAGE, SECOND_ACTION)
                .await,
            None,
            "case {case:?}: no later stage runs for a report after an abandon"
        );
        emulator
            .wait_for_execution_status(&case, PIPELINE, "Stopped")
            .await;
    }
}

/// RULE: `outputVariables` "can be included only when there is no continuation token on
/// the request", and the two together are refused `ValidationException` (HTTP 400) with
/// the sentence the service states for that condition — fixed text, with no part taken
/// from the request — while either one alone is accepted.
#[tokio::test]
async fn a_result_may_not_carry_both_a_continuation_token_and_output_variables() {
    let emulator = Emulator::new();
    // The roles a declaration names have to exist for one to be accepted.
    let _ = emulator.with_assumed_caller().await;
    emulator.with_pipeline(PIPELINE).await;
    let job_id = emulator.claimed_job("both at once").await;

    // The rows differ along what the request carries: both, one, or the other.
    let (status, answered) = emulator
        .cp_as(
            ACCOUNT_KEY,
            "PutJobSuccessResult",
            &json!({
                "jobId": job_id,
                "continuationToken": "still-running",
                "outputVariables": {"Published": "no"},
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&answered), message(&answered)),
        (400, VALIDATION, BOTH_REFUSED),
        "a report carrying both is refused with the service's own sentence, got {answered}"
    );
    assert_eq!(
        emulator.job_status(&job_id).as_deref(),
        Some("InProgress"),
        "the refused report leaves the job as it was"
    );

    // A continuation token ALONE is accepted, and the action keeps running: the job goes
    // back to waiting for the worker's next report.
    let (status, answered) = emulator
        .cp_as(
            ACCOUNT_KEY,
            "PutJobSuccessResult",
            &json!({"jobId": job_id, "continuationToken": "still-running"}),
        )
        .await;
    assert!(
        status == 200 && is_empty_body(&answered),
        "a continuation token alone is accepted, got {status} with {answered}"
    );
    assert_eq!(
        emulator.job_status(&job_id).as_deref(),
        Some("Queued"),
        "the continued job waits for the worker's next report"
    );

    // And output variables ALONE are accepted, settling the action: the job the worker is
    // handed again is the one carrying the token it published.
    let continued = emulator.claimed_job("output variables alone").await;
    let (status, answered) = emulator
        .cp_as(
            ACCOUNT_KEY,
            "PutJobSuccessResult",
            &json!({"jobId": continued, "outputVariables": {"Published": "yes"}}),
        )
        .await;
    assert!(
        status == 200 && is_empty_body(&answered),
        "output variables alone are accepted, got {status} with {answered}"
    );
    assert_eq!(
        emulator.job_status(&continued).as_deref(),
        Some("Succeeded"),
        "the report with no token settles the job"
    );
}
