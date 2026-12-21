// SPDX-License-Identifier: CC0-1.0

//! The IAM roles a service association's configuration names are resolved against the
//! account's IAM records BEFORE the association is written.
//!
//! The RULE asserted here: an association defines how this service interacts with another
//! on the customer's behalf, and for an AWS account that interaction is made under a role
//! of the customer's — `assumableRoleArn` is the "Role ARN to be assumed by AIDevOps to
//! operate on behalf of customer" and `agentElevatedRoleArn` the role "to be assumed by
//! AIDevOps for elevated directed actions on behalf of the customer" — so a write that
//! establishes one resolves it first: a role this account's IAM holds whose stored trust
//! policy does not grant this service's principal every STS action that use of the role
//! performs, FOR the agent space the association belongs to, is refused with HTTP 400
//! `ValidationException` and nothing is persisted.
//!
//! The refusal is CLASSIFIED by what the document withheld, and each class carries its own
//! sentence: a trust that admits the bare assume but withholds the source-identity stamp
//! names the role, the missing action and the grant to write, while a document that
//! withholds the assume itself carries the generic sentence naming the VERIFICATION the
//! service attempted — a constant per verification, never a value derived from the request,
//! which is asserted here by the sentence carrying no identifier of the request that drew
//! it.
//!
//! The elevated role is assumed with the identity it acts for beside the assume itself, so
//! a trust that admits the bare `sts:AssumeRole` alone is not a role the elevated path can
//! be taken under; the operating role is only assumed, so that same trust is enough for it.
//! Both arms are asserted here, over rows that differ
//! along what the rule generalises over: which actions the document grants, the wildcards
//! IAM admits in their place, which principal it names, the effect, and which resource or
//! account a statement's `Condition` narrows the grant to (this agent space, another agent
//! space, this account, another account).
//!
//! A value IAM was not asked about, and a role this account's IAM holds nothing under,
//! ground no refusal — a service role is routinely provisioned out of band — so those rows
//! are SERVED.
//!
//! IAM is mounted beside DevOps Agent on ONE engine, the shape `core/router/src/lib.rs`
//! mounts services in, and every role is created through IAM's own operations, so a role
//! exists only because IAM answered for it and the resolution under test runs over the same
//! in-process callback as in production.
//!
//! What the READERS of a stored association report is asserted here too: a write that was
//! refused leaves the association carrying the configuration it already had, and
//! `GetAssociation` and `ListAssociations` report that same one.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

/// The Region this suite signs its requests in, in both the credential scope the router
/// resolves the service by and the IAM hop the resolution makes.
const REGION: &str = "us-east-1";

/// A SigV4 credential scope naming this service's signing name (`aidevops`), which is how
/// the router resolves which service claims a request. Signature verification is switched
/// off for these tests, so the signature is a placeholder.
const AUTHORIZATION: &str = concat!(
    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/aidevops/aws4_request, ",
    "SignedHeaders=host, Signature=0123456789abcdef"
);

/// The principal a role this service assumes has to trust, as
/// `SourceAwsConfiguration$assumableRoleArn`'s documentation names it.
const SERVICE_PRINCIPAL: &str = "aidevops.amazonaws.com";

/// A service principal that is NOT this service, for the role that exists and trusts
/// someone else.
const OTHER_PRINCIPAL: &str = "lambda.amazonaws.com";

/// An account that is not the one this emulator serves, for the trust narrowed to another
/// account's resources.
const OTHER_ACCOUNT: &str = "111122223333";

/// The status every refusal in this suite carries: `ValidationException`'s own
/// `@httpError`.
const REFUSAL_STATUS: u16 = 400;

/// The error SHAPE every refusal in this suite carries: both writes model
/// `ValidationException` ("The input fails to satisfy the constraints specified by the
/// service") beside the distinct `InvalidParameterException`, and a trust policy that does
/// not permit the assumption this service performs is the former.
const REFUSAL_CODE: &str = "ValidationException";

/// The session the ELEVATED-role verification is attempted under, which its generic refusal
/// names.
const ELEVATED_VERIFICATION_SESSION: &str = "monitorElevatedRoleVerificationSession";

/// The session the verification of a role the association is OPERATED under is attempted
/// under.
const OPERATING_VERIFICATION_SESSION: &str = "assumableRoleVerificationSession";

/// The `ValidationStatus` value a stored association reports, from the model's enum.
const STATUS_VALID: &str = "valid";

/// The account this emulator serves, which is the account the roles below belong to.
fn account_id() -> &'static str {
    ::emulator_server::emulator_account_id()
}

/// DevOps Agent and IAM on ONE engine, plus an IAM SDK client over the router's own
/// in-process callback: the very seam this service's role resolution reaches IAM through.
fn emulator() -> (MultiServiceRouter, ::aws_sdk_iam::Client) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_devopsagent_devopsagent::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    let callback = EmbeddedEmulator::from_router(router.clone());
    let iam = ::aws_sdk_iam::Client::from_conf(
        ::aws_sdk_iam::Config::builder()
            .behavior_version(::aws_sdk_iam::config::BehaviorVersion::latest())
            .region(::aws_sdk_iam::config::Region::new(REGION.to_string()))
            .endpoint_url(format!("https://iam.{REGION}.amazonaws.com"))
            .credentials_provider(callback.aws_credentials_provider())
            .http_client(callback.http_client())
            .retry_config(::aws_sdk_iam::config::retry::RetryConfig::disabled())
            .timeout_config(::aws_sdk_iam::config::timeout::TimeoutConfig::disabled())
            .identity_cache(::aws_sdk_iam::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                ::aws_sdk_iam::config::StalledStreamProtectionConfig::disabled(),
            )
            .build(),
    );
    (router, iam)
}

/// Send one request and return its status and parsed body (`Value::Null` for an empty
/// body).
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .as_ref()
        .map(|b| Bytes::from(serde_json::to_vec(b).expect("serialize request body")))
        .unwrap_or_default();
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("aidevops.{REGION}.amazonaws.com"))
        .header("authorization", AUTHORIZATION);
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("build request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            panic!(
                "response body is not JSON ({e}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// The wire error code (`__type`) of an error response.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The `message` of an error response.
fn error_message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Create an agent space and return its minted id.
async fn create_space(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(router, "POST", "/v1/agentspaces", Some(json!({"name": name}))).await;
    assert_eq!(
        status, 201,
        "setup: expected CreateAgentSpace({name:?}) to answer 201, got {status} {body}"
    );
    body["agentSpace"]["agentSpaceId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: no agentSpaceId in {body}"))
        .to_string()
}

/// The ARN of the agent space `agent_space_id`, in the form this service reports and
/// `AgentSpaceArn`'s own pattern states (`:aidevops:<region>:<account>:agentspace/<id>`).
fn space_arn(agent_space_id: &str) -> String {
    format!(
        "arn:aws:aidevops:{REGION}:{}:agentspace/{agent_space_id}",
        account_id()
    )
}

/// A trust policy carrying `statements`.
fn trust(statements: Value) -> String {
    json!({"Version": "2012-10-17", "Statement": statements}).to_string()
}

/// One trust statement: `effect` the `actions` for the service principal `principal`, under
/// `condition` (`Value::Null` for a statement with none).
fn statement(effect: &str, principal: &str, actions: Value, condition: Value) -> Value {
    let mut element = json!({
        "Effect": effect,
        "Principal": {"Service": principal},
        "Action": actions,
    });
    if !condition.is_null() {
        element["Condition"] = condition;
    }
    element
}

/// Create `role_name` with `trust_document` through IAM itself, and answer the ARN IAM
/// minted for it.
async fn create_role(iam: &::aws_sdk_iam::Client, role_name: &str, trust_document: &str) -> String {
    iam.create_role()
        .role_name(role_name)
        .assume_role_policy_document(trust_document)
        .send()
        .await
        .unwrap_or_else(|error| panic!("setup: IAM must create the role {role_name}: {error:?}"))
        .role()
        .map(|role| role.arn().to_string())
        .unwrap_or_else(|| panic!("setup: IAM must report an ARN for {role_name}"))
}

/// An `aws` (monitor account) configuration naming `assumable` to operate under and, when
/// given, `elevated` for elevated directed actions.
fn aws_configuration(assumable: &str, elevated: Option<&str>) -> Value {
    let mut configuration = json!({
        "assumableRoleArn": assumable,
        "accountId": account_id(),
        "accountType": "monitor",
    });
    if let Some(elevated) = elevated {
        configuration["agentElevatedRoleArn"] = json!(elevated);
    }
    json!({"aws": configuration})
}

/// Associate `service_id` with the agent space `agent_space_id` under `configuration`.
async fn associate(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    service_id: &str,
    configuration: Value,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!("/v1/agentspaces/{agent_space_id}/associations"),
        Some(json!({"serviceId": service_id, "configuration": configuration})),
    )
    .await
}

/// The association `association_id` of `agent_space_id`, as `GetAssociation` reports it.
async fn get_association(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    association_id: &str,
) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("/v1/agentspaces/{agent_space_id}/associations/{association_id}"),
        None,
    )
    .await
}

/// One page of the associations of `agent_space_id`, as `ListAssociations` reports it:
/// `query` carries the page bound, the resume token and the service-type filter the request
/// names, each of them a query parameter of the operation's own HTTP binding.
async fn list_associations(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    query: &str,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!("/v1/agentspaces/{agent_space_id}/associations/list{query}"),
        None,
    )
    .await
}

/// Replace the configuration of the association `association_id` of `agent_space_id`.
async fn update_association(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    association_id: &str,
    configuration: Value,
) -> (u16, Value) {
    call(
        router,
        "PATCH",
        &format!("/v1/agentspaces/{agent_space_id}/associations/{association_id}"),
        Some(json!({"configuration": configuration})),
    )
    .await
}

/// What a row expects of the write that names its role.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Verdict {
    /// The role is one this service can assume for this agent space: the write is served.
    Served,
    /// IAM answered that the role's trust withholds the ASSUME itself — an untrusted
    /// principal, an explicit deny, a condition narrowed elsewhere — so there is no one
    /// action to name: the refusal is the verification's generic sentence.
    Unassumable,
    /// IAM answered that the trust admits the bare assume but withholds the source-identity
    /// stamp the elevated session is opened with: the refusal that names the role, the
    /// missing action and the grant to write.
    WithoutSourceIdentity,
}

/// One role the rule is asserted over.
struct Row {
    case: &'static str,
    role_arn: String,
    verdict: Verdict,
}

/// The actions the elevated assume performs on the role it is made against.
fn elevated_actions() -> Value {
    json!(["sts:AssumeRole", "sts:SetSourceIdentity"])
}

/// The role table for the ELEVATED role: every row is a well-formed `RoleArn`, differing in
/// what IAM holds under it.
async fn elevated_rows(
    iam: &::aws_sdk_iam::Client,
    agent_space_id: &str,
    other_space_id: &str,
) -> Vec<Row> {
    let pinned_here = create_role(
        iam,
        "elevated-pinned-here",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            elevated_actions(),
            json!({"ArnEquals": {"aws:SourceArn": space_arn(agent_space_id)}}),
        )])),
    )
    .await;
    let unconditioned = create_role(
        iam,
        "elevated-unconditioned",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            elevated_actions(),
            Value::Null,
        )])),
    )
    .await;
    let this_account = create_role(
        iam,
        "elevated-this-account",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            elevated_actions(),
            json!({"StringEquals": {"aws:SourceAccount": account_id()}}),
        )])),
    )
    .await;
    let wildcard = create_role(
        iam,
        "elevated-wildcard",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            json!("sts:*"),
            Value::Null,
        )])),
    )
    .await;
    let assume_only = create_role(
        iam,
        "elevated-assume-only",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            json!("sts:AssumeRole"),
            Value::Null,
        )])),
    )
    .await;
    let without_session_tags = create_role(
        iam,
        "elevated-without-session-tags",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            json!(["sts:AssumeRole", "sts:TagSession"]),
            Value::Null,
        )])),
    )
    .await;
    let pinned_by_pattern = create_role(
        iam,
        "elevated-pinned-by-pattern",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            elevated_actions(),
            json!({
                "StringEquals": {"aws:SourceAccount": account_id()},
                "ArnLike": {"aws:SourceArn": space_arn("*")},
            }),
        )])),
    )
    .await;
    let pinned_elsewhere = create_role(
        iam,
        "elevated-pinned-elsewhere",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            elevated_actions(),
            json!({"ArnEquals": {"aws:SourceArn": space_arn(other_space_id)}}),
        )])),
    )
    .await;
    let other_account = create_role(
        iam,
        "elevated-other-account",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            elevated_actions(),
            json!({"StringEquals": {"aws:SourceAccount": OTHER_ACCOUNT}}),
        )])),
    )
    .await;
    let other_principal = create_role(
        iam,
        "elevated-other-principal",
        &trust(json!([statement(
            "Allow",
            OTHER_PRINCIPAL,
            elevated_actions(),
            Value::Null,
        )])),
    )
    .await;
    let denied = create_role(
        iam,
        "elevated-denied",
        &trust(json!([
            statement("Allow", SERVICE_PRINCIPAL, elevated_actions(), Value::Null),
            statement("Deny", SERVICE_PRINCIPAL, elevated_actions(), Value::Null),
        ])),
    )
    .await;
    let source_identity_denied = create_role(
        iam,
        "elevated-source-identity-denied",
        &trust(json!([
            statement("Allow", SERVICE_PRINCIPAL, elevated_actions(), Value::Null),
            statement(
                "Deny",
                SERVICE_PRINCIPAL,
                json!("sts:SetSourceIdentity"),
                Value::Null,
            ),
        ])),
    )
    .await;

    vec![
        Row {
            case: "an elevated trust pinned to this agent space",
            role_arn: pinned_here,
            verdict: Verdict::Served,
        },
        Row {
            case: "the same grant unconditioned",
            role_arn: unconditioned,
            verdict: Verdict::Served,
        },
        Row {
            case: "the same grant narrowed to this account",
            role_arn: this_account,
            verdict: Verdict::Served,
        },
        Row {
            case: "a grant narrowed to this account and to the spaces of this service",
            role_arn: pinned_by_pattern,
            verdict: Verdict::Served,
        },
        Row {
            case: "the session actions granted through a service wildcard",
            role_arn: wildcard,
            verdict: Verdict::Served,
        },
        Row {
            case: "a trust that admits the bare assume alone",
            role_arn: assume_only,
            verdict: Verdict::WithoutSourceIdentity,
        },
        Row {
            case: "a trust granting a session action other than the identity it acts for",
            role_arn: without_session_tags,
            verdict: Verdict::WithoutSourceIdentity,
        },
        Row {
            case: "a trust that grants the session actions and then denies the stamp",
            role_arn: source_identity_denied,
            verdict: Verdict::WithoutSourceIdentity,
        },
        Row {
            case: "a trust pinned to another agent space",
            role_arn: pinned_elsewhere,
            verdict: Verdict::Unassumable,
        },
        Row {
            case: "a trust narrowed to another account",
            role_arn: other_account,
            verdict: Verdict::Unassumable,
        },
        Row {
            case: "a trust naming another service principal",
            role_arn: other_principal,
            verdict: Verdict::Unassumable,
        },
        Row {
            case: "a trust that denies this service explicitly",
            role_arn: denied,
            verdict: Verdict::Unassumable,
        },
        Row {
            case: "a well-formed ARN naming a role this account does not hold",
            role_arn: format!("arn:aws:iam::{}:role/never-created", account_id()),
            verdict: Verdict::Served,
        },
    ]
}

/// The GENERIC sentence a refused write carries: fixed text around ONE slot, the session the
/// verification was attempted under, which is the constant naming that verification.
fn expected_message(verification_session: &str) -> String {
    format!(
        "Invalid STS role configuration for session {verification_session}. \
         Verify the role's trust policy."
    )
}

/// The sentence the ONE remediation-bearing class carries: a trust that allows the assume
/// and withholds the source-identity stamp names the role the request supplied, the missing
/// action, and the grant to write for this service's principal.
fn expected_source_identity_message(role_arn: &str) -> String {
    format!(
        "Elevated role trust policy validation failed for {role_arn}: the role allows \
         sts:AssumeRole but rejects the SourceIdentity-stamped assumption the agent-actions \
         credential flow performs \u{2014} the trust policy is missing sts:SetSourceIdentity. \
         Grant the {SERVICE_PRINCIPAL} service principal sts:AssumeRole, \
         sts:SetSourceIdentity, sts:TagSession (sts:TagSession is optional but recommended \
         for CloudTrail attribution)."
    )
}

/// The sentence a row expects of the refusal its role draws, for a role named as the
/// ELEVATED role of the configuration.
fn expected_elevated_refusal(row: &Row) -> String {
    match row.verdict {
        Verdict::Served => String::new(),
        Verdict::Unassumable => expected_message(ELEVATED_VERIFICATION_SESSION),
        Verdict::WithoutSourceIdentity => expected_source_identity_message(&row.role_arn),
    }
}

/// Assert the refusal `body` is the modelled one this suite's rule states, carrying
/// `wanted` — and that the sentence names NO identifier of the request that drew it, the
/// verification session being a constant of the service rather than a per-request value.
fn assert_refusal(case: &str, status: u16, body: &Value, wanted: &str, agent_space_id: &str) {
    assert_eq!(
        status, REFUSAL_STATUS,
        "case {case:?}: expected the refusal at {REFUSAL_STATUS}, got {status} {body}"
    );
    let code = error_code(body);
    assert_eq!(
        code, REFUSAL_CODE,
        "case {case:?}: expected {REFUSAL_CODE}, got {code} {body}"
    );
    let text = error_message(body);
    assert_eq!(
        text, wanted,
        "case {case:?}: expected the message {wanted:?}, got {text:?}"
    );
    assert!(
        !text.contains(agent_space_id),
        "case {case:?}: expected the refusal to name no identifier of the request, \
         got {text:?}"
    );
}

/// The associations `GetAssociation` can report for `agent_space_id`, by asking for the one
/// `association_id` names.
async fn association_is_absent(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    association_id: &str,
) -> bool {
    let (status, _) = get_association(router, agent_space_id, association_id).await;
    status == 404
}

/// RULE: `AssociateService` resolves the ELEVATED role its configuration names before it
/// persists anything — a trust policy that withholds any action of that assume, or narrows
/// it to another resource or account, is the modelled refusal with nothing written.
#[tokio::test]
async fn an_elevated_role_is_resolved_before_the_association_is_written() {
    let (router, iam) = emulator();
    let agent_space_id = create_space(&router, "elevated-role-space").await;
    let other_space_id = create_space(&router, "another-space").await;
    let operating = create_role(
        &iam,
        "operating-role",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            json!("sts:AssumeRole"),
            Value::Null,
        )])),
    )
    .await;
    let table = elevated_rows(&iam, &agent_space_id, &other_space_id).await;

    for (position, row) in table.iter().enumerate() {
        let case = row.case;
        let service_id = format!("aws-{position}");
        let (status, body) = associate(
            &router,
            &agent_space_id,
            &service_id,
            aws_configuration(&operating, Some(&row.role_arn)),
        )
        .await;

        match row.verdict {
            Verdict::Served => {
                assert_eq!(
                    status, 201,
                    "case {case:?}: expected the association to be written, got {status} {body}"
                );
                let association_id = body["association"]["associationId"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: no associationId in {body}"))
                    .to_string();
                let (status, stored) =
                    get_association(&router, &agent_space_id, &association_id).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the written association to read back, \
                     got {status} {stored}"
                );
                let reported = stored["association"]["configuration"]["aws"]
                    ["agentElevatedRoleArn"]
                    .as_str()
                    .unwrap_or_default();
                assert_eq!(
                    reported, row.role_arn,
                    "case {case:?}: expected the stored elevated role to be {:?}, got {reported:?}",
                    row.role_arn
                );
            }
            Verdict::Unassumable | Verdict::WithoutSourceIdentity => {
                assert_refusal(
                    case,
                    status,
                    &body,
                    &expected_elevated_refusal(row),
                    &agent_space_id,
                );
            }
        }
    }
}

/// RULE, on the other role a configuration names: the OPERATING role is only assumed, so a
/// trust that admits the bare assume is enough for it — while the same narrowing of that
/// grant to another account or principal refuses the write, with nothing persisted.
#[tokio::test]
async fn an_operating_role_only_has_to_admit_the_assume() {
    let (router, iam) = emulator();
    let agent_space_id = create_space(&router, "operating-role-space").await;

    let assume_only = create_role(
        &iam,
        "operating-assume-only",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            json!("sts:AssumeRole"),
            Value::Null,
        )])),
    )
    .await;
    let other_account = create_role(
        &iam,
        "operating-other-account",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            json!("sts:AssumeRole"),
            json!({"StringEquals": {"aws:SourceAccount": OTHER_ACCOUNT}}),
        )])),
    )
    .await;
    let other_principal = create_role(
        &iam,
        "operating-other-principal",
        &trust(json!([statement(
            "Allow",
            OTHER_PRINCIPAL,
            json!("sts:AssumeRole"),
            Value::Null,
        )])),
    )
    .await;
    let table = [
        Row {
            case: "a trust that admits the assume",
            role_arn: assume_only,
            verdict: Verdict::Served,
        },
        Row {
            case: "a trust narrowed to another account",
            role_arn: other_account,
            verdict: Verdict::Unassumable,
        },
        Row {
            case: "a trust naming another service principal",
            role_arn: other_principal,
            verdict: Verdict::Unassumable,
        },
    ];

    for (position, row) in table.iter().enumerate() {
        let case = row.case;
        let service_id = format!("aws-operating-{position}");
        let (status, body) = associate(
            &router,
            &agent_space_id,
            &service_id,
            aws_configuration(&row.role_arn, None),
        )
        .await;

        match row.verdict {
            Verdict::Served => {
                assert_eq!(
                    status, 201,
                    "case {case:?}: expected the association to be written, got {status} {body}"
                );
                let status_reported = body["association"]["status"].as_str().unwrap_or_default();
                assert_eq!(
                    status_reported, STATUS_VALID,
                    "case {case:?}: expected the association to be reported {STATUS_VALID:?}, \
                     got {status_reported:?} {body}"
                );
                assert!(
                    body["association"]["configuration"]["aws"]["agentElevatedRoleArnStatus"]
                        .is_null(),
                    "case {case:?}: a configuration naming no elevated role reports no \
                     elevated status, got {body}"
                );
            }
            Verdict::Unassumable | Verdict::WithoutSourceIdentity => {
                // The role here is the one the association is OPERATED under, so the
                // refusal names THAT verification's session.
                assert_refusal(
                    case,
                    status,
                    &body,
                    &expected_message(OPERATING_VERIFICATION_SESSION),
                    &agent_space_id,
                );
            }
        }
    }
}

/// RULE, on the OTHER write that establishes those members: `UpdateAssociation` holds a
/// replacement configuration to the same resolution — "present fields are fully replaced" —
/// and a refused update leaves the association carrying the configuration it already had.
#[tokio::test]
async fn an_update_holds_a_replacement_role_to_the_same_resolution() {
    let (router, iam) = emulator();
    let agent_space_id = create_space(&router, "update-role-space").await;
    let other_space_id = create_space(&router, "update-another-space").await;
    let operating = create_role(
        &iam,
        "update-operating-role",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            json!("sts:AssumeRole"),
            Value::Null,
        )])),
    )
    .await;
    let table = elevated_rows(&iam, &agent_space_id, &other_space_id).await;
    let original = table
        .iter()
        .find(|row| row.verdict == Verdict::Served)
        .map(|row| row.role_arn.clone())
        .expect("the table holds a role this service can assume");

    for (position, row) in table.iter().enumerate() {
        let case = row.case;
        let service_id = format!("aws-update-{position}");
        let (status, created) = associate(
            &router,
            &agent_space_id,
            &service_id,
            aws_configuration(&operating, Some(&original)),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: setup expected the association to be written, got {status} {created}"
        );
        let association_id = created["association"]["associationId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no associationId in {created}"))
            .to_string();

        let (status, body) = update_association(
            &router,
            &agent_space_id,
            &association_id,
            aws_configuration(&operating, Some(&row.role_arn)),
        )
        .await;

        let expected_role = match row.verdict {
            Verdict::Served => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the update to be served, got {status} {body}"
                );
                &row.role_arn
            }
            Verdict::Unassumable | Verdict::WithoutSourceIdentity => {
                assert_refusal(
                    case,
                    status,
                    &body,
                    &expected_elevated_refusal(row),
                    &agent_space_id,
                );
                &original
            }
        };

        let (status, stored) = get_association(&router, &agent_space_id, &association_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the association to still read back, got {status} {stored}"
        );
        let reported = stored["association"]["configuration"]["aws"]["agentElevatedRoleArn"]
            .as_str()
            .unwrap_or_default();
        assert_eq!(
            reported, expected_role,
            "case {case:?}: expected the stored elevated role to be {expected_role:?}, \
             got {reported:?}"
        );

        // The two readers of one association agree: what `GetAssociation` reports is what
        // the listing of the space reports for the same identifier.
        let (status, listed) = list_associations(&router, &agent_space_id, "?maxResults=100").await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the associations of the space to list, got {status} {listed}"
        );
        let in_listing = listed["associations"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no associations in {listed}"))
            .iter()
            .find(|association| association["associationId"] == json!(association_id))
            .unwrap_or_else(|| panic!("case {case:?}: {association_id} is not listed in {listed}"));
        assert_eq!(
            in_listing, &stored["association"],
            "case {case:?}: expected the listing to report what the read reports, got {listed}"
        );
    }
}

/// RULE: what a write persists is what a read reports — an association reads back through
/// `GetAssociation` under the identifier the write minted, a second association of the SAME
/// service overwrites the first rather than standing beside it, and the elevated role the
/// write resolved reads back as validated.
#[tokio::test]
async fn a_written_association_reads_back_and_a_repeat_overwrites_it() {
    let (router, iam) = emulator();
    let agent_space_id = create_space(&router, "round-trip-space").await;
    let operating = create_role(
        &iam,
        "round-trip-operating",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            json!("sts:AssumeRole"),
            Value::Null,
        )])),
    )
    .await;
    let elevated = create_role(
        &iam,
        "round-trip-elevated",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            elevated_actions(),
            json!({"ArnEquals": {"aws:SourceArn": space_arn(&agent_space_id)}}),
        )])),
    )
    .await;

    let (status, created) = associate(
        &router,
        &agent_space_id,
        "aws",
        aws_configuration(&operating, Some(&elevated)),
    )
    .await;
    assert_eq!(
        status, 201,
        "expected the association to be written, got {status} {created}"
    );
    let association_id = created["association"]["associationId"]
        .as_str()
        .unwrap_or_else(|| panic!("no associationId in {created}"))
        .to_string();
    let elevated_status = created["association"]["configuration"]["aws"]
        ["agentElevatedRoleArnStatus"]
        .as_str()
        .unwrap_or_default();
    assert_eq!(
        elevated_status, STATUS_VALID,
        "expected the elevated role this service resolved to be reported {STATUS_VALID:?}, \
         got {elevated_status:?} {created}"
    );

    let (status, stored) = get_association(&router, &agent_space_id, &association_id).await;
    assert_eq!(
        status, 200,
        "expected the written association to read back, got {status} {stored}"
    );
    assert_eq!(
        stored["association"], created["association"],
        "expected the read to report what the write persisted, got {stored}"
    );

    // A second association of the same service overwrites the first: the identifier and the
    // creation time stay, and the configuration is the one the second write carried.
    let (status, again) = associate(
        &router,
        &agent_space_id,
        "aws",
        aws_configuration(&operating, None),
    )
    .await;
    assert_eq!(
        status, 201,
        "expected the second association of the same service to be written, got {status} {again}"
    );
    assert_eq!(
        again["association"]["associationId"], created["association"]["associationId"],
        "expected the overwrite to keep the association's identifier, got {again}"
    );
    assert_eq!(
        again["association"]["createdAt"], created["association"]["createdAt"],
        "expected the overwrite to keep the association's creation time, got {again}"
    );
    assert!(
        again["association"]["configuration"]["aws"]["agentElevatedRoleArn"].is_null(),
        "expected the overwrite to replace the configuration, got {again}"
    );

    // Nothing else was minted beside it: the identifier the first write returned is the one
    // the space still holds, and an identifier it never minted names no association.
    assert!(
        association_is_absent(&router, &agent_space_id, "never-minted").await,
        "expected an identifier this service never minted to name no association"
    );
}

/// A `sourceAws` (source account) configuration naming `assumable` to operate under: the
/// other configuration a role resolution reads an `assumableRoleArn` out of, and a SECOND
/// service type for the listing below to be narrowed by.
fn source_aws_configuration(assumable: &str) -> Value {
    json!({"sourceAws": {
        "assumableRoleArn": assumable,
        "accountId": account_id(),
        "accountType": "source",
    }})
}

/// RULE: `ListAssociations` reports the associations the space HOLDS — every one of them in
/// a stable order, one page at a time under the bound the request names, resumed after the
/// token the previous page issued, and narrowed to the service types it names; a token this
/// service never issued names no position in that listing, and a space the caller cannot
/// reach discloses nothing.
///
/// The rows differ along what the listing generalises over: the page bound (one short of the
/// stored count, exactly it, past it, and the modelled default), and the filter (none, one
/// type, both types with the whitespace the member's pattern admits, and a type no stored
/// association carries).
#[tokio::test]
async fn the_associations_of_a_space_are_listed_paged_and_filtered() {
    let (router, iam) = emulator();
    let agent_space_id = create_space(&router, "listing-space").await;
    let operating = create_role(
        &iam,
        "listing-operating-role",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            json!("sts:AssumeRole"),
            Value::Null,
        )])),
    )
    .await;

    // Three associations of two service types, written through the operation that mints
    // them, so what is listed exists only because a write persisted it.
    let mut written: Vec<(String, &str)> = Vec::new();
    for (service_id, configuration, service_type) in [
        ("aws", aws_configuration(&operating, None), "aws"),
        ("aws-two", aws_configuration(&operating, None), "aws"),
        (
            "source",
            source_aws_configuration(&operating),
            "sourceAws",
        ),
    ] {
        let (status, body) = associate(&router, &agent_space_id, service_id, configuration).await;
        assert_eq!(
            status, 201,
            "setup: expected {service_id:?} to be associated, got {status} {body}"
        );
        written.push((
            body["association"]["associationId"]
                .as_str()
                .unwrap_or_else(|| panic!("setup: no associationId in {body}"))
                .to_string(),
            service_type,
        ));
    }
    // The order the listing reports is by `associationId`, which is the order a page token
    // resumes in.
    written.sort_by(|a, b| a.0.cmp(&b.0));

    struct Page {
        case: &'static str,
        query: &'static str,
        /// The service types the request narrows the listing to; empty narrows it to none.
        types: &'static [&'static str],
        /// How many of the matching associations the page holds.
        take: usize,
    }
    let table = [
        Page {
            case: "every association of the space",
            query: "",
            types: &[],
            take: 3,
        },
        Page {
            case: "a page bound one short of the stored count",
            query: "?maxResults=2",
            types: &[],
            take: 2,
        },
        Page {
            case: "a page bound equal to the stored count",
            query: "?maxResults=3",
            types: &[],
            take: 3,
        },
        Page {
            case: "a page bound past the stored count",
            query: "?maxResults=100",
            types: &[],
            take: 3,
        },
        Page {
            case: "narrowed to one service type",
            query: "?filterServiceTypes=sourceAws",
            types: &["sourceAws"],
            take: 1,
        },
        Page {
            case: "narrowed to both service types, comma and space",
            query: "?filterServiceTypes=aws,%20sourceAws",
            types: &["aws", "sourceAws"],
            take: 3,
        },
        Page {
            case: "narrowed to a service type no association carries",
            query: "?filterServiceTypes=github",
            types: &["github"],
            take: 0,
        },
    ];

    for page in &table {
        let case = page.case;
        // What the space holds that the request's filter keeps, in the order the listing
        // reports — the expectation is computed from what the writes above persisted.
        let matching: Vec<&String> = written
            .iter()
            .filter(|(_, service_type)| {
                page.types.is_empty() || page.types.contains(service_type)
            })
            .map(|(association_id, _)| association_id)
            .collect();
        let wanted: Vec<&String> = matching.iter().copied().take(page.take).collect();

        let (status, body) = list_associations(&router, &agent_space_id, page.query).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the listing to be served, got {status} {body}"
        );
        let listed = body["associations"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no associations in {body}"));
        let reported: Vec<&str> = listed
            .iter()
            .map(|association| association["associationId"].as_str().unwrap_or_default())
            .collect();
        let wanted_ids: Vec<&str> = wanted.iter().map(|id| id.as_str()).collect();
        assert_eq!(
            reported, wanted_ids,
            "case {case:?}: expected the page to hold {wanted_ids:?}, got {reported:?} {body}"
        );
        // A token is issued exactly when an association follows the page just served.
        let has_token = body["nextToken"].as_str().is_some();
        let more = matching.len() > page.take;
        assert_eq!(
            has_token, more,
            "case {case:?}: expected a nextToken: {more}, got {body}"
        );
    }

    // One association at a time: every page carries the next identifier in order, and the
    // page that empties the listing carries no token.
    let mut seen: Vec<String> = Vec::new();
    let mut query = "?maxResults=1".to_string();
    loop {
        let (status, body) = list_associations(&router, &agent_space_id, &query).await;
        assert_eq!(
            status, 200,
            "paging: expected the page to be served, got {status} {body}"
        );
        let listed = body["associations"]
            .as_array()
            .unwrap_or_else(|| panic!("paging: no associations in {body}"));
        assert_eq!(
            listed.len(),
            1,
            "paging: expected one association on a page bound to one, got {body}"
        );
        seen.push(
            listed[0]["associationId"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        );
        match body["nextToken"].as_str() {
            Some(token) => query = format!("?maxResults=1&nextToken={token}"),
            None => break,
        }
    }
    let wanted: Vec<String> = written.iter().map(|(id, _)| id.clone()).collect();
    assert_eq!(
        seen, wanted,
        "paging: expected the pages to walk every association once in order, \
         expected {wanted:?}, got {seen:?}"
    );

    // A token this service never issued names no position in the listing.
    let (status, body) = list_associations(&router, &agent_space_id, "?nextToken=forged").await;
    assert_eq!(
        status, REFUSAL_STATUS,
        "expected a forged token to be refused at {REFUSAL_STATUS}, got {status} {body}"
    );
    let code = error_code(&body);
    assert_eq!(
        code, REFUSAL_CODE,
        "expected a forged token to be refused with {REFUSAL_CODE}, got {code} {body}"
    );

    // A space the caller cannot reach discloses nothing of its contents.
    let (status, body) = list_associations(&router, "no-such-space", "").await;
    assert_eq!(
        status, 403,
        "expected a listing of a space that resolves to none to fail closed, got {status} {body}"
    );
}

/// Replace the trust document of `role_name` through IAM itself.
async fn set_trust(iam: &::aws_sdk_iam::Client, role_name: &str, trust_document: &str) {
    iam.update_assume_role_policy()
        .role_name(role_name)
        .policy_document(trust_document)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("setup: IAM must replace the trust policy of {role_name}: {error:?}")
        });
}

/// Ask this service to validate the AWS associations of `agent_space_id`.
async fn validate_aws_associations(
    router: &MultiServiceRouter,
    agent_space_id: &str,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!("/v1/agentspaces/{agent_space_id}/associations/validate"),
        None,
    )
    .await
}

/// RULE: `ValidateAwsAssociations` resolves the roles of the space's AWS associations AGAIN
/// against the account's IAM records and SETS each association's status from what it found —
/// `valid` while this service can still assume them, `invalid` once the stored trust document
/// withholds the assume — and answers 204 either way.
///
/// The rows differ along what the rule generalises over: the trust document in force at the
/// moment the validation runs (the one the association was written under, one narrowed to
/// another account, one naming another principal, one denying the assume outright, and the
/// permissive one again), so a validation is read off the document rather than off the write
/// that created the association.
#[tokio::test]
async fn validating_the_aws_associations_of_a_space_sets_each_status_from_the_trust_in_force() {
    let (router, iam) = emulator();
    let agent_space_id = create_space(&router, "validated-space").await;
    let role_name = "validated-operating-role";
    let permissive = trust(json!([statement(
        "Allow",
        SERVICE_PRINCIPAL,
        json!("sts:AssumeRole"),
        Value::Null,
    )]));
    let role_arn = create_role(&iam, role_name, &permissive).await;

    let (status, body) = associate(
        &router,
        &agent_space_id,
        "aws",
        aws_configuration(&role_arn, None),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: expected the association to be written, got {status} {body}"
    );
    let association_id = body["association"]["associationId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: no associationId in {body}"))
        .to_string();

    /// The status this service must report once the validation has run against `trust_document`.
    struct Row {
        case: &'static str,
        trust_document: String,
        wanted: &'static str,
    }
    let rows = [
        Row {
            case: "the document the association was written under",
            trust_document: permissive.clone(),
            wanted: STATUS_VALID,
        },
        Row {
            case: "a condition narrowed to another account",
            trust_document: trust(json!([statement(
                "Allow",
                SERVICE_PRINCIPAL,
                json!("sts:AssumeRole"),
                json!({"StringEquals": {"aws:SourceAccount": OTHER_ACCOUNT}}),
            )])),
            wanted: "invalid",
        },
        Row {
            case: "a grant to another service principal",
            trust_document: trust(json!([statement(
                "Allow",
                OTHER_PRINCIPAL,
                json!("sts:AssumeRole"),
                Value::Null,
            )])),
            wanted: "invalid",
        },
        Row {
            case: "an explicit deny of the assume",
            trust_document: trust(json!([
                statement(
                    "Allow",
                    SERVICE_PRINCIPAL,
                    json!("sts:AssumeRole"),
                    Value::Null,
                ),
                statement(
                    "Deny",
                    SERVICE_PRINCIPAL,
                    json!("sts:AssumeRole"),
                    Value::Null,
                ),
            ])),
            wanted: "invalid",
        },
        Row {
            case: "the permissive document restored",
            trust_document: permissive.clone(),
            wanted: STATUS_VALID,
        },
    ];

    for row in &rows {
        let case = row.case;
        set_trust(&iam, role_name, &row.trust_document).await;
        let (status, body) = validate_aws_associations(&router, &agent_space_id).await;
        assert_eq!(
            status, 204,
            "case {case:?}: expected ValidateAwsAssociations to answer 204, got {status} {body}"
        );
        for (reader, (status, body)) in [
            (
                "GetAssociation",
                get_association(&router, &agent_space_id, &association_id).await,
            ),
            (
                "ListAssociations",
                list_associations(&router, &agent_space_id, "").await,
            ),
        ] {
            assert_eq!(
                status, 200,
                "case {case:?}: expected {reader} to be served, got {status} {body}"
            );
            let reported = body["association"]["status"]
                .as_str()
                .or_else(|| body["associations"][0]["status"].as_str());
            assert_eq!(
                reported,
                Some(row.wanted),
                "case {case:?}: expected {reader} to report status {:?}, got {reported:?} {body}",
                row.wanted
            );
        }
    }

    // A space that resolves to none is this operation's own not-found rather than a silent
    // success.
    let (status, body) = validate_aws_associations(&router, "no-such-space").await;
    assert_eq!(
        status, 404,
        "expected a validation of a space that resolves to none to be refused, got {status} \
         {body}"
    );
}

/// RULE: `DisassociateService` removes the association the pair it is addressed by names, and
/// nothing else: the space keeps its other associations, a second call on the same pair is the
/// not-found of an association that is no longer there, and a space the caller cannot reach
/// discloses nothing.
#[tokio::test]
async fn disassociating_a_service_removes_that_association_and_leaves_the_others() {
    let (router, iam) = emulator();
    let agent_space_id = create_space(&router, "disassociated-space").await;
    let operating = create_role(
        &iam,
        "disassociated-operating-role",
        &trust(json!([statement(
            "Allow",
            SERVICE_PRINCIPAL,
            json!("sts:AssumeRole"),
            Value::Null,
        )])),
    )
    .await;

    let mut written: Vec<String> = Vec::new();
    for service_id in ["aws", "aws-two"] {
        let (status, body) = associate(
            &router,
            &agent_space_id,
            service_id,
            aws_configuration(&operating, None),
        )
        .await;
        assert_eq!(
            status, 201,
            "setup: expected {service_id:?} to be associated, got {status} {body}"
        );
        written.push(
            body["association"]["associationId"]
                .as_str()
                .unwrap_or_else(|| panic!("setup: no associationId in {body}"))
                .to_string(),
        );
    }
    let (removed, kept) = (&written[0], &written[1]);

    let uri = format!("/v1/agentspaces/{agent_space_id}/associations/{removed}");
    let (status, body) = call(&router, "DELETE", &uri, None).await;
    assert_eq!(
        status, 204,
        "case the first disassociate: expected 204, got {status} {body}"
    );

    let (status, body) = get_association(&router, &agent_space_id, removed).await;
    assert_eq!(
        status, 404,
        "case reading the removed association: expected 404, got {status} {body}"
    );
    let (status, body) = get_association(&router, &agent_space_id, kept).await;
    assert_eq!(
        status, 200,
        "case reading the association that was not named: expected it to be untouched, got \
         {status} {body}"
    );

    let (status, body) = call(&router, "DELETE", &uri, None).await;
    assert_eq!(
        status, 404,
        "case a second disassociate of the same pair: expected 404, got {status} {body}"
    );

    let absent_space = format!("/v1/agentspaces/no-such-space/associations/{kept}");
    let (status, body) = call(&router, "DELETE", &absent_space, None).await;
    assert_eq!(
        status, 403,
        "case a disassociate in a space that resolves to none: expected it to fail closed, got \
         {status} {body}"
    );
}
