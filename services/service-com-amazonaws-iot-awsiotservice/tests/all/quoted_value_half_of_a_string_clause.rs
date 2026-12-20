// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of the VALUE half a constraint clause of this service states for
//! a STRING member: the text the request submitted.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `iot` signing name — so what is asserted is what an AWS SDK client
//! would see, not an internal function's return value.
//!
//! The rule under test: a string member refused outside its `@pattern` or outside either end
//! of its `@length` is stated WITH the text the request submitted, single-quoted ahead of the
//! member path — `Value '<value>' at '<member>' failed to satisfy constraint: <requirement>` —
//! because the member path, the bound and the expression all come from the model and the
//! submitted text is the one part of the sentence a caller cannot reconstruct. It holds
//! whatever the member, whatever the operation, whichever of the two constraint classes was
//! broken, wherever in the request the value travelled and however long that value is. The
//! few members whose recorded refusals name the requirement ALONE are the exception, and the
//! last test drives them, so what is pinned here is the rule and not the envelope.
//!
//! The rows differ along what the rule generalises over rather than reproducing one recorded
//! request: thirteen operations across the jobs, registry, audit, mitigation-action,
//! topic-rule and commands planes; both constraint classes; both ends of a `@length` bound;
//! four bindings (a URI label, a GREEDY URI label, a query parameter and a body member); both
//! error shapes this service's two surfaces model for an invalid request; and value lengths
//! past each of the two ceilings in the way — the framework's own echo ceiling, above which
//! the validating walk stores the value into the clause elided, and the shared per-value
//! restoring ceiling, above which only a ceiling this service states from its own model can
//! quote the value in full.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request in this suite is signed for. No refusal here is regional, so no
/// assertion depends on it.
const REGION: &str = "ap-south-1";

/// The account id every emulated ARN carries (`emulator_server::EMULATOR_ACCOUNT_ID`): a
/// `targetArn` of THIS account names a device, which is what lets the commands plane's own
/// members be reached at all.
const ACCOUNT_ID: &str = "000000000000";

/// The device the commands-plane row addresses, held by the registry of the emulator that row
/// runs against.
const PROBE_DEVICE: &str = "clause-probe";

/// `InvalidRequestException` as AWS IoT names it in `x-amzn-errortype` on the classic
/// surface: the shape name, a `:`, and the service's API doc namespace.
const QUALIFIED_INVALID_REQUEST: &str =
    "InvalidRequestException:http://iot.amazonaws.com/doc/2015-10-02/";

/// `ValidationException` as the commands plane names it: declared in this service's own
/// namespace, so it travels bare.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// A SigV4 `Authorization` header whose credential scope names the `iot` signing name: the
/// scope is how the router picks the claiming service. The signature itself is never checked
/// here — the harness turns request authentication off, exactly as an unauthenticated
/// emulator runs.
fn signed_for_iot() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTIOT/20260101/{REGION}/iot/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    )
}

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    /// The `x-amzn-errortype` header, verbatim — including any namespace the shape name is
    /// qualified with.
    error_type: Option<String>,
    body: Value,
}

impl Reply {
    /// The `message` the body carries, or `""` when it carries none.
    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// The emulator under test: ONE shared engine with the IoT service mounted on it, reached the
/// way the production router reaches it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// An emulator whose registry holds [`PROBE_DEVICE`]. The commands plane decides whether a
    /// `targetArn` names a device of this account BEFORE it reads the request's own members,
    /// so the row about `executionId` has to name a device the account holds to reach that
    /// member at all; every other row is unaffected by it.
    async fn with_the_probe_device() -> Self {
        let emulator = Self::new();
        let created = emulator
            .call("POST", &format!("/things/{PROBE_DEVICE}"), None)
            .await;
        assert_eq!(
            created.status, 200,
            "setup: expected CreateThing to answer 200, got {} {:?}",
            created.status, created.body
        );
        emulator
    }

    async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let host = format!("iot.{REGION}.amazonaws.com");
        let payload = body.map_or_else(bytes::Bytes::new, |value| {
            bytes::Bytes::from(serde_json::to_vec(value).expect("a request body serializes"))
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", host)
            .header("authorization", signed_for_iot())
            .header("content-type", "application/json")
            .body(payload)
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply {
            status,
            error_type,
            body,
        }
    }
}

/// One request refused for a string member, and what the refusal must state for it.
struct RefusedRequest {
    /// What this row is, for the assertion messages.
    case: String,
    method: &'static str,
    path: String,
    /// A body for the rows that carry one.
    body: Option<Value>,
    /// The member the clause is about, as the wire spells it.
    member: &'static str,
    /// What the request sent for that member.
    rejected: String,
    /// The requirement half of the clause, after `failed to satisfy constraint: `.
    requirement: String,
    /// The error shape the operation's plane models for an invalid request.
    error_type: &'static str,
    /// Whether this row's member needs a device in the registry to be reached at all.
    needs_the_probe_device: bool,
}

/// The requirement half a clause states for a member past its `@length` maximum.
fn past_the_maximum(maximum: usize) -> String {
    format!("Member must have length less than or equal to {maximum}")
}

/// The requirement half a clause states for a member short of its `@length` minimum.
fn short_of_the_minimum(minimum: usize) -> String {
    format!("Member must have length greater than or equal to {minimum}")
}

/// The requirement half a clause states for a member outside its `@pattern`, whose expression
/// is the one this service publishes for the member's shape.
fn outside_the_pattern(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}

/// A run of `length` characters every `@pattern` in this suite admits, so a row's only broken
/// constraint is the one it is about: `a` satisfies `[a-zA-Z0-9_-]+`, `[a-zA-Z0-9:_-]+` and
/// `[a-zA-Z0-9_.,@/:#-]+` alike.
fn admissible_characters(length: usize) -> String {
    "a".repeat(length)
}

/// The ARN of a device of this account, as a `targetArn` names one.
fn target_arn(thing_name: &str) -> String {
    format!("arn:aws:iot:{REGION}:{ACCOUNT_ID}:thing/{thing_name}")
}

/// Every row of the table. Each bound and expression below is the one the model declares for
/// that member (`smithy_query(query="operation",operation="ListRelatedResourcesForAuditFinding,CancelJob,ConfirmTopicRuleDestination,CreateThing,DeleteJob,DescribeJobTemplate,DescribeManagedJobTemplate,GetCommandExecution,ListThings,CreateMitigationAction")`).
fn refused_requests() -> Vec<RefusedRequest> {
    // Every value is one character past the bound it breaks, so the row is about the bound
    // and not about how far past it the request went.
    let long_finding_id = admissible_characters(129);
    let long_reason_code = "A".repeat(129);
    let long_confirmation_token = admissible_characters(2049);
    let long_thing_name = admissible_characters(129);
    let long_thing_type_name = admissible_characters(129);
    let long_job_id = admissible_characters(65);
    let long_job_template_id = admissible_characters(65);
    let long_managed_template_name = admissible_characters(65);
    let long_execution_id = admissible_characters(65);
    let long_action_name = admissible_characters(129);
    let long_audit_description = admissible_characters(1001);
    let long_job_document = admissible_characters(32769);
    let short_role_arn = "arn:aws:iam::0:r".to_string();
    let action_params = json!({ "updateDeviceCertificateParams": { "action": "DEACTIVATE" } });

    vec![
        // A QUERY parameter past its maximum, and the same member outside its expression:
        // `findingId` is `length 1..128, pattern ^[a-zA-Z0-9_-]+$`.
        RefusedRequest {
            case: "ListRelatedResourcesForAuditFinding on a finding id past its maximum"
                .to_string(),
            method: "GET",
            path: format!("/audit/relatedResources?findingId={long_finding_id}"),
            body: None,
            member: "findingId",
            rejected: long_finding_id,
            requirement: past_the_maximum(128),
            error_type: QUALIFIED_INVALID_REQUEST,
            needs_the_probe_device: false,
        },
        RefusedRequest {
            case: "ListRelatedResourcesForAuditFinding on a finding id outside its expression"
                .to_string(),
            method: "GET",
            path: "/audit/relatedResources?findingId=finding.1".to_string(),
            body: None,
            member: "findingId",
            rejected: "finding.1".to_string(),
            requirement: outside_the_pattern("[a-zA-Z0-9_-]+"),
            error_type: QUALIFIED_INVALID_REQUEST,
            needs_the_probe_device: false,
        },
        // A BODY member past its maximum: `CancelJob$reasonCode` is
        // `length 0..128, pattern ^[\p{Upper}\p{Digit}_]+$`, which upper-case letters satisfy.
        RefusedRequest {
            case: "CancelJob on a reason code past its maximum".to_string(),
            method: "PUT",
            path: "/jobs/clause-probe-job/cancel".to_string(),
            body: Some(json!({ "reasonCode": long_reason_code.clone() })),
            member: "reasonCode",
            rejected: long_reason_code,
            requirement: past_the_maximum(128),
            error_type: QUALIFIED_INVALID_REQUEST,
            needs_the_probe_device: false,
        },
        // A GREEDY URI label past its maximum, and one LONGER than the framework's own echo
        // ceiling: `ConfirmTopicRuleDestination$confirmationToken` is `length 1..2048`, so the
        // clause has to quote 2049 characters the walk would otherwise have elided.
        RefusedRequest {
            case: "ConfirmTopicRuleDestination on a token past its maximum".to_string(),
            method: "GET",
            path: format!("/confirmdestination/{long_confirmation_token}"),
            body: None,
            member: "confirmationToken",
            rejected: long_confirmation_token,
            requirement: past_the_maximum(2048),
            error_type: QUALIFIED_INVALID_REQUEST,
            needs_the_probe_device: false,
        },
        // A URI LABEL and a BODY member of ONE operation, both `length 1..128`.
        RefusedRequest {
            case: "CreateThing on a thing name past its maximum".to_string(),
            method: "POST",
            path: format!("/things/{long_thing_name}"),
            body: Some(json!({})),
            member: "thingName",
            rejected: long_thing_name,
            requirement: past_the_maximum(128),
            error_type: QUALIFIED_INVALID_REQUEST,
            needs_the_probe_device: false,
        },
        RefusedRequest {
            case: "CreateThing on a thing type name past its maximum".to_string(),
            method: "POST",
            path: "/things/clause-probe-thing".to_string(),
            body: Some(json!({ "thingTypeName": long_thing_type_name.clone() })),
            member: "thingTypeName",
            rejected: long_thing_type_name,
            requirement: past_the_maximum(128),
            error_type: QUALIFIED_INVALID_REQUEST,
            needs_the_probe_device: false,
        },
        // The jobs plane, in both classes: `jobId` is `length 1..64, pattern ^[a-zA-Z0-9_-]+$`.
        RefusedRequest {
            case: "DeleteJob on a job id past its maximum".to_string(),
            method: "DELETE",
            path: format!("/jobs/{long_job_id}"),
            body: None,
            member: "jobId",
            rejected: long_job_id,
            requirement: past_the_maximum(64),
            error_type: QUALIFIED_INVALID_REQUEST,
            needs_the_probe_device: false,
        },
        RefusedRequest {
            case: "DeleteJob on a job id outside its expression".to_string(),
            method: "DELETE",
            path: "/jobs/job.1".to_string(),
            body: None,
            member: "jobId",
            rejected: "job.1".to_string(),
            requirement: outside_the_pattern("[a-zA-Z0-9_-]+"),
            error_type: QUALIFIED_INVALID_REQUEST,
            needs_the_probe_device: false,
        },
        RefusedRequest {
            case: "DescribeJobTemplate on a template id past its maximum".to_string(),
            method: "GET",
            path: format!("/job-templates/{long_job_template_id}"),
            body: None,
            member: "jobTemplateId",
            rejected: long_job_template_id,
            requirement: past_the_maximum(64),
            error_type: QUALIFIED_INVALID_REQUEST,
            needs_the_probe_device: false,
        },
        RefusedRequest {
            case: "DescribeManagedJobTemplate on a template name past its maximum".to_string(),
            method: "GET",
            path: format!("/managed-job-templates/{long_managed_template_name}"),
            body: None,
            member: "templateName",
            rejected: long_managed_template_name,
            requirement: past_the_maximum(64),
            error_type: QUALIFIED_INVALID_REQUEST,
            needs_the_probe_device: false,
        },
        // The OTHER surface: the commands plane models `ValidationException` for an invalid
        // request, and states the same clause under it.
        RefusedRequest {
            case: "GetCommandExecution on an execution id past its maximum".to_string(),
            method: "GET",
            path: format!(
                "/command-executions/{long_execution_id}?targetArn={}",
                target_arn(PROBE_DEVICE).replace(':', "%3A").replace('/', "%2F")
            ),
            body: None,
            member: "executionId",
            rejected: long_execution_id,
            requirement: past_the_maximum(64),
            error_type: VALIDATION_EXCEPTION,
            needs_the_probe_device: true,
        },
        // A query parameter outside its expression, with a character the expression refuses.
        RefusedRequest {
            case: "ListThings on an attribute name outside its expression".to_string(),
            method: "GET",
            path: "/things?attributeName=zone$site&attributeValue=north".to_string(),
            body: None,
            member: "attributeName",
            rejected: "zone$site".to_string(),
            requirement: outside_the_pattern("[a-zA-Z0-9_.,@/:#-]+"),
            error_type: QUALIFIED_INVALID_REQUEST,
            needs_the_probe_device: false,
        },
        // The mitigation-action plane: a URI label past its maximum, and — the other END of a
        // bound — a body member short of its minimum. `actionName` is `length 0..128` and
        // `roleArn` is `length 20..2048`.
        RefusedRequest {
            case: "CreateMitigationAction on an action name past its maximum".to_string(),
            method: "POST",
            path: format!("/mitigationactions/actions/{long_action_name}"),
            body: Some(json!({
                "roleArn": "arn:aws:iam::000000000000:role/clause-probe",
                "actionParams": action_params.clone(),
            })),
            member: "actionName",
            rejected: long_action_name,
            requirement: past_the_maximum(128),
            error_type: QUALIFIED_INVALID_REQUEST,
            needs_the_probe_device: false,
        },
        RefusedRequest {
            case: "CreateMitigationAction on a role short of its minimum".to_string(),
            method: "POST",
            path: "/mitigationactions/actions/clause-probe-action".to_string(),
            body: Some(json!({
                "roleArn": short_role_arn.clone(),
                "actionParams": action_params,
            })),
            member: "roleArn",
            rejected: short_role_arn,
            requirement: short_of_the_minimum(20),
            error_type: QUALIFIED_INVALID_REQUEST,
            needs_the_probe_device: false,
        },
        // Two more body members PAST the two ceilings in the way, so the rule is not held to
        // the lengths the framework happens to echo: `UpdateAuditSuppression$description` is
        // `length 0..1000` — above the framework's own 256-character echo ceiling — and
        // `CreateJob$document` is `length 0..32768`, above the shared per-value restoring
        // ceiling of 16 KiB, so only a ceiling this service states from its own model quotes
        // it in full.
        RefusedRequest {
            case: "UpdateAuditSuppression on a description past its maximum".to_string(),
            method: "PATCH",
            path: "/audit/suppressions/update".to_string(),
            body: Some(json!({
                "checkName": "LOGGING_DISABLED_CHECK",
                "resourceIdentifier": {},
                "description": long_audit_description.clone(),
            })),
            member: "description",
            rejected: long_audit_description,
            requirement: past_the_maximum(1000),
            error_type: QUALIFIED_INVALID_REQUEST,
            needs_the_probe_device: false,
        },
        RefusedRequest {
            case: "CreateJob on a job document past its maximum".to_string(),
            method: "PUT",
            path: "/jobs/clause-probe-job".to_string(),
            body: Some(json!({
                "targets": [target_arn(PROBE_DEVICE)],
                "document": long_job_document.clone(),
            })),
            member: "document",
            rejected: long_job_document,
            requirement: past_the_maximum(32768),
            error_type: QUALIFIED_INVALID_REQUEST,
            needs_the_probe_device: false,
        },
    ]
}

/// RULE: a string member refused outside its `@pattern` or outside either end of its `@length`
/// is stated with the text the request submitted, quoted ahead of the member path, on every
/// operation, in every binding and however long that text is.
#[tokio::test]
async fn a_string_clause_quotes_the_text_the_request_submitted() {
    for case in refused_requests() {
        // A fresh emulator per row: a constraint refusal is decided by the REQUEST, so it must
        // not depend on what another row left behind.
        let emulator = if case.needs_the_probe_device {
            Emulator::with_the_probe_device().await
        } else {
            Emulator::new()
        };
        let reply = emulator
            .call(case.method, &case.path, case.body.as_ref())
            .await;
        assert_eq!(
            reply.status, 400,
            "case {:?}: expected status 400, got {} {:?}",
            case.case, reply.status, reply.body
        );
        assert_eq!(
            reply.error_type.as_deref(),
            Some(case.error_type),
            "case {:?}: expected x-amzn-errortype {:?}, got {:?}",
            case.case,
            case.error_type,
            reply.error_type
        );
        let expected = format!(
            "1 validation error detected: Value '{}' at '{}' failed to satisfy constraint: {}",
            case.rejected, case.member, case.requirement
        );
        assert_eq!(
            reply.message(),
            expected,
            "case {:?}: expected message {expected:?}, got {:?}",
            case.case,
            reply.message()
        );
    }
}

/// The other side of the same decision: the few members whose recorded refusals name the
/// requirement ALONE keep their valueless clause, so the rows above are the rule rather than
/// the envelope.
#[tokio::test]
async fn the_members_stated_without_a_value_keep_their_valueless_clause() {
    // `TransferCertificate$targetAwsAccount` is `@httpQuery`, `length 12..12, pattern ^[0-9]+$`
    // and `SetDefaultPolicyVersion$policyVersionId` an `@httpLabel` of `pattern ^[0-9]+$`
    // (`smithy_query(query="operation",operation="TransferCertificate,SetDefaultPolicyVersion")`):
    // one past a length bound and one outside an expression, in two bindings.
    let well_formed_certificate_id = "0".repeat(64);
    let rows = [
        (
            "a transfer target account past its maximum",
            "PATCH",
            format!(
                "/transfer-certificate/{well_formed_certificate_id}?targetAwsAccount=1234567890123"
            ),
            "targetAwsAccount",
            "1234567890123",
            past_the_maximum(12),
        ),
        (
            "a policy version id outside its expression",
            "PATCH",
            "/policies/clause-probe-policy/version/v2".to_string(),
            "policyVersionId",
            "v2",
            outside_the_pattern("[0-9]+"),
        ),
    ];

    for (case, method, path, member, rejected, requirement) in rows {
        let emulator = Emulator::new();
        let reply = emulator.call(method, &path, None).await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected status 400, got {} {:?}",
            reply.status, reply.body
        );
        let expected = format!(
            "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
             {requirement}"
        );
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected message {expected:?}, got {:?}",
            reply.message()
        );
        assert!(
            !reply.message().contains(&format!("Value '{rejected}'")),
            "case {case:?}: expected the clause to state no value, got {:?}",
            reply.message()
        );
    }
}

/// The other side of the table: a request every member of which satisfies its own constraints
/// draws no constraint envelope at all, so each clause above is about the value the request
/// sent and not about the operation.
#[tokio::test]
async fn a_request_within_every_constraint_draws_no_constraint_clause() {
    let rows: Vec<(&str, &str, String, Option<Value>)> = vec![
        (
            "ListRelatedResourcesForAuditFinding with a finding id at its maximum",
            "GET",
            format!(
                "/audit/relatedResources?findingId={}",
                admissible_characters(128)
            ),
            None,
        ),
        (
            "CreateThing with a thing name at its maximum",
            "POST",
            format!("/things/{}", admissible_characters(128)),
            Some(json!({})),
        ),
        (
            "DeleteJob with a job id at its maximum",
            "DELETE",
            format!("/jobs/{}", admissible_characters(64)),
            None,
        ),
        (
            "ConfirmTopicRuleDestination with a token at its maximum",
            "GET",
            format!("/confirmdestination/{}", admissible_characters(2048)),
            None,
        ),
        (
            "ListThings with an attribute name the expression admits",
            "GET",
            "/things?attributeName=zone.site&attributeValue=north".to_string(),
            None,
        ),
    ];

    for (case, method, path, body) in rows {
        let emulator = Emulator::new();
        let reply = emulator.call(method, &path, body.as_ref()).await;
        assert!(
            !reply.message().contains(" validation error"),
            "case {case:?}: expected no constraint clause, got {} {:?}",
            reply.status,
            reply.body
        );
    }
}
