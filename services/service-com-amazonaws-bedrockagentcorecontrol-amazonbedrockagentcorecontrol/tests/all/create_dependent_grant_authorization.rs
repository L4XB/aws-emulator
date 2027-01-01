// SPDX-License-Identifier: CC0-1.0

//! The grants a CREATE of this control plane needs BESIDE its own action, driven end to end
//! over the wire path (a `restJson1` request through the multi-service router into the mounted
//! service), so what is asserted is what a client holding those credentials sees.
//!
//! THE RULE UNDER TEST: a create that performs a further action on a principal's behalf is
//! authorized against the documents in force on THAT principal before anything is written, and
//! a request one of those grants is withheld from is refused with nothing created. Three such
//! actions reach these operations:
//!
//! 1. **`iam:PassRole`** — handing this service a caller-supplied role it then runs as ("to
//!    pass a role to an AWS service, a user must have permissions to pass the role to the
//!    service"), decided on the ROLE's own ARN against the CALLER's documents, and refused HTTP
//!    403 `AccessDeniedException` naming the principal, the action and that role;
//! 2. **`lambda:GetFunction`** — the read of the function a code-based evaluator would invoke,
//!    which the create makes in the caller's name, decided on the FUNCTION's ARN against the
//!    caller's documents. A caller that may not read it has the VALUE refused rather than the
//!    call: the evaluator family answers its own `ValidationException` over the member that
//!    carries the function, the class it answers for a function it could not resolve;
//! 3. **`bedrock-agentcore:CreateWorkloadIdentity`** — the mint of the workload identity a
//!    PAYMENT MANAGER runs under, which that plane performs AS the role the request names,
//!    decided against the ROLE's own documents and refused HTTP 403 `AccessDeniedException`.
//!
//! The tables span what the rule generalises over: the OPERATION (six creates, across five
//! resource families and three role member names), the statement in force (none, the action on
//! every resource, the action scoped to exactly the resource named, the action scoped to
//! another resource, an allow beside an explicit deny), and the ACCOUNT the role belongs to —
//! `iam:PassRole` is granted by the account that HOLDS the role, so another account's role is
//! outside this account's documents altogether.
//!
//! The role, its inline policy and the assumed-role session live in the IAM and STS stores of
//! the SAME shared engine — the stores those services' own handlers write — so the documents
//! under test are the ones `iam:PutRolePolicy` stores, and the principal a refusal blames is
//! the one `sts:GetCallerIdentity` answers for the session the request signed with.

use serde_json::{json, Value};

use crate::collection_listing_authorization::{
    role_arn, Answer, Harness, ACCESS_DENIED, ACCESS_DENIED_STATUS, AMBIENT_KEY_ID, REGION, ROLE,
    SESSION, SESSION_KEY_ID,
};

/// The IAM action a principal performs by handing a service a role that service then acts
/// under: an action of IAM on the ROLE, not of this endpoint.
const PASS_ROLE: &str = "iam:PassRole";

/// The action a read of a Lambda function's configuration is performed under.
const LAMBDA_GET_FUNCTION: &str = "lambda:GetFunction";

/// The action the mint of a workload identity is performed under, in this endpoint's own
/// namespace.
const CREATE_WORKLOAD_IDENTITY: &str = "bedrock-agentcore:CreateWorkloadIdentity";

/// The role every row hands this service, and another of the same account a statement may name
/// instead.
const HANDED_ROLE: &str = "agentcore-handed-role";
const OTHER_ROLE: &str = "agentcore-other-role";

/// A role of ANOTHER account, which no document of this account can grant the pass of.
const FOREIGN_ROLE: &str = "arn:aws:iam::123456789012:role/agentcore-foreign-role";

/// The reason clause of a grant no readable statement allows — IAM's default deny.
fn no_policy_allows(action: &str) -> String {
    format!("because no identity-based policy allows the {action} action")
}

/// The reason clause of a grant an explicit `Deny` in the principal's own document covers.
const EXPLICIT_DENY: &str = "with an explicit deny in an identity-based policy";

/// The sentence a refused grant states: the principal, the action, the resource the action
/// names and the rule that withheld it.
fn not_authorized(principal: &str, action: &str, resource: &str, reason: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} \
         {reason}"
    )
}

/// The whole of this endpoint's own namespace, which every row grants: a row about the PASS
/// says nothing about the operation's own action, which the service's gate decides first.
fn own_namespace() -> String {
    r#"{"Effect":"Allow","Action":"bedrock-agentcore:*","Resource":"*"}"#.to_string()
}

/// A document granting this endpoint's namespace plus `statements`, as `iam:PutRolePolicy`
/// takes one.
fn document(statements: &[String]) -> String {
    let mut all = vec![own_namespace()];
    all.extend(statements.iter().cloned());
    policy_document(&all)
}

/// A document carrying exactly `statements` and nothing else: what a row about the ROLE's own
/// permissions puts in force, where the endpoint's namespace is not implied.
fn policy_document(statements: &[String]) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{}]}}"#,
        statements.join(",")
    )
}

/// One statement over `action` and `resource`, under `effect`.
fn statement(effect: &str, action: &str, resource: &str) -> String {
    format!(r#"{{"Effect":"{effect}","Action":"{action}","Resource":"{resource}"}}"#)
}

/// One create that hands this service a role: the route the model binds it to and the body it
/// carries, with the role member filled in by the row.
struct Create {
    case: &'static str,
    method: &'static str,
    uri: &'static str,
    /// The member the role arrives in, which differs per family.
    member: &'static str,
    /// The request body beside that member, named so each row creates its own resource.
    body: fn(&str) -> Value,
}

/// The creates this suite drives. Source for every route and member:
/// `smithy_query(query="operation",operation="CreateGateway,CreateBrowser,\
/// CreateCodeInterpreter,CreateMemory,CreateAgentRuntime,CreatePaymentManager")`.
const CREATES: &[Create] = &[
    Create {
        case: "CreateGateway",
        method: "POST",
        uri: "/gateways/",
        member: "roleArn",
        body: gateway_body,
    },
    Create {
        case: "CreateBrowser",
        method: "PUT",
        uri: "/browsers",
        member: "executionRoleArn",
        body: browser_body,
    },
    Create {
        case: "CreateCodeInterpreter",
        method: "PUT",
        uri: "/code-interpreters",
        member: "executionRoleArn",
        body: code_interpreter_body,
    },
    Create {
        case: "CreateMemory",
        method: "POST",
        uri: "/memories/create",
        member: "memoryExecutionRoleArn",
        body: memory_body,
    },
    Create {
        case: "CreateAgentRuntime",
        method: "PUT",
        uri: "/runtimes/",
        member: "roleArn",
        body: runtime_body,
    },
    Create {
        case: "CreatePaymentManager",
        method: "POST",
        uri: "/payments/managers",
        member: "roleArn",
        body: payment_manager_body,
    },
];

fn gateway_body(name: &str) -> Value {
    json!({"name": name, "authorizerType": "AWS_IAM", "protocolType": "MCP"})
}

fn browser_body(name: &str) -> Value {
    json!({"name": name, "networkConfiguration": {"networkMode": "PUBLIC"}})
}

fn code_interpreter_body(name: &str) -> Value {
    json!({"name": name, "networkConfiguration": {"networkMode": "SANDBOX"}})
}

fn memory_body(name: &str) -> Value {
    json!({"name": name, "eventExpiryDuration": 30})
}

fn runtime_body(name: &str) -> Value {
    json!({
        "agentRuntimeName": name,
        "agentRuntimeArtifact": {"containerConfiguration": {
            "containerUri": "public.ecr.aws/agentcore/probe:v1"
        }},
        "networkConfiguration": {"networkMode": "PUBLIC"},
    })
}

fn payment_manager_body(name: &str) -> Value {
    json!({"name": name, "authorizerType": "AWS_IAM"})
}

/// A name inside every family's own `@pattern`: the gateway's is the narrowest
/// (`^([0-9a-zA-Z][-]?){1,48}$`), and a lowercase alphanumeric run satisfies all of them.
fn probe_name(index: usize) -> String {
    format!("passprobe{index}")
}

/// Assert `answer` is the modelled access denial stating exactly `expected`.
fn assert_denied(answer: &Answer, case: &str, expected: &str) {
    assert_eq!(
        (answer.status, answer.code.as_str()),
        (ACCESS_DENIED_STATUS, ACCESS_DENIED),
        "case {case:?}: expected {ACCESS_DENIED_STATUS} {ACCESS_DENIED}, got {} {:?} with {:?}",
        answer.status,
        answer.code,
        answer.message
    );
    assert_eq!(
        answer.message, expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        answer.message
    );
}

/// RULE 1 (see the module docs): every create that hands this service a role decides the
/// caller's `iam:PassRole` on that role before it writes anything.
#[tokio::test]
async fn a_create_that_hands_over_a_role_decides_the_callers_pass_of_it() {
    let harness = Harness::new();
    let principal = harness.given_session(ROLE, SESSION, SESSION_KEY_ID);
    let handed = role_arn(HANDED_ROLE);
    let other = role_arn(OTHER_ROLE);

    // (case, the statements the caller holds beside this namespace, the role handed over, the
    // rule that withholds the pass — `None` when the create is served)
    let rows: Vec<(&str, Vec<String>, String, Option<String>)> = vec![
        (
            "a caller holding no iam:PassRole at all",
            Vec::new(),
            handed.clone(),
            Some(no_policy_allows(PASS_ROLE)),
        ),
        (
            "a caller allowed iam:PassRole on every resource",
            vec![statement("Allow", PASS_ROLE, "*")],
            handed.clone(),
            None,
        ),
        (
            "a caller allowed iam:PassRole on exactly the role it hands over",
            vec![statement("Allow", PASS_ROLE, &handed)],
            handed.clone(),
            None,
        ),
        (
            "a caller allowed iam:PassRole on another role only",
            vec![statement("Allow", PASS_ROLE, &other)],
            handed.clone(),
            Some(no_policy_allows(PASS_ROLE)),
        ),
        (
            "a caller allowed iam:PassRole everywhere and denied it on that role",
            vec![
                statement("Allow", PASS_ROLE, "*"),
                statement("Deny", PASS_ROLE, &handed),
            ],
            handed.clone(),
            Some(EXPLICIT_DENY.to_string()),
        ),
        (
            // `iam:PassRole` is granted by the account that HOLDS the role, so no document of
            // this account decides the pass of another account's role.
            "a caller holding no iam:PassRole, handing over another ACCOUNT's role",
            Vec::new(),
            FOREIGN_ROLE.to_string(),
            None,
        ),
    ];

    for (row, (case, statements, handed_role, withheld)) in rows.into_iter().enumerate() {
        harness.given_role_policy(ROLE, Some(&document(&statements)));
        for (index, create) in CREATES.iter().enumerate() {
            let case = format!("{}: {case}", create.case);
            let name = probe_name(row * CREATES.len() + index);
            let mut body = (create.body)(&name);
            body[create.member] = json!(handed_role);
            let answer = harness
                .send_as(SESSION_KEY_ID, REGION, create.method, create.uri, Some(&body))
                .await;
            match &withheld {
                Some(reason) => {
                    assert_denied(
                        &answer,
                        &case,
                        &not_authorized(&principal, PASS_ROLE, &handed_role, reason),
                    );
                    // Nothing was written: the account's own credential, which this decision
                    // does not bound, creates the very same name.
                    let served = harness
                        .send_as(AMBIENT_KEY_ID, REGION, create.method, create.uri, Some(&body))
                        .await;
                    assert_eq!(
                        served.status, 202,
                        "case {case:?}: the refused create left nothing behind, so the same \
                         name is free, got {} with {:?}",
                        served.status, served.body
                    );
                }
                None => assert_eq!(
                    answer.status, 202,
                    "case {case:?}: expected the create to be served, got {} {:?} with {:?}",
                    answer.status, answer.code, answer.message
                ),
            }
        }
    }
}

/// The function a code-based evaluator would invoke, inside `LambdaArn`'s own shape.
fn function_arn(name: &str) -> String {
    format!(
        "arn:aws:lambda:{REGION}:{}:function:{name}",
        ::engine::emulator_account_id()
    )
}

/// The body a code-based evaluator create carries: the function its configuration names is
/// what the create reads in the caller's name
/// (`smithy_query shape=EvaluatorConfig,CodeBasedEvaluatorConfig`).
fn evaluator_body(name: &str, lambda_arn: &str) -> Value {
    json!({
        "evaluatorName": name,
        "level": "TOOL_CALL",
        "evaluatorConfig": {"codeBased": {"lambdaConfig": {"lambdaArn": lambda_arn}}},
    })
}

/// The error code and status the evaluator family refuses a function it could not resolve in
/// (`ValidationException`, `httpError` 400).
const VALIDATION: &str = "ValidationException";
const VALIDATION_STATUS: u16 = 400;

/// What the evaluator family says about a function the CALLER may not read: the ARN is the
/// request's own value, quoted verbatim.
fn function_unreadable(lambda_arn: &str) -> String {
    format!("Access denied for Lambda function '{lambda_arn}'")
}

/// RULE 2 (see the module docs): `CreateEvaluator` decides the caller's `lambda:GetFunction`
/// on the function the evaluator would invoke before it resolves that function at all.
#[tokio::test]
async fn a_code_based_evaluator_decides_the_callers_read_of_the_function() {
    let harness = Harness::new();
    harness.given_session(ROLE, SESSION, SESSION_KEY_ID);
    let named = function_arn("evaluated-probe");
    let other = function_arn("another-probe");

    // (case, the statements the caller holds beside this namespace, whether the read is
    // authorized)
    let rows: Vec<(&str, Vec<String>, bool)> = vec![
        (
            "a caller holding no lambda grant at all",
            Vec::new(),
            false,
        ),
        (
            "a caller allowed lambda:GetFunction on every function",
            vec![statement("Allow", LAMBDA_GET_FUNCTION, "*")],
            true,
        ),
        (
            "a caller allowed lambda:GetFunction on exactly that function",
            vec![statement("Allow", LAMBDA_GET_FUNCTION, &named)],
            true,
        ),
        (
            "a caller allowed lambda:GetFunction on another function only",
            vec![statement("Allow", LAMBDA_GET_FUNCTION, &other)],
            false,
        ),
        (
            "a caller allowed the read everywhere and denied it on that function",
            vec![
                statement("Allow", LAMBDA_GET_FUNCTION, "*"),
                statement("Deny", LAMBDA_GET_FUNCTION, &named),
            ],
            false,
        ),
    ];

    for (index, (case, statements, authorized)) in rows.into_iter().enumerate() {
        harness.given_role_policy(ROLE, Some(&document(&statements)));
        let body = evaluator_body(&format!("lambdaProbe{index}"), &named);
        let answer = harness
            .send_as(
                SESSION_KEY_ID,
                REGION,
                "POST",
                "/evaluators/create",
                Some(&body),
            )
            .await;
        // A withheld read refuses the VALUE the request carried, over the member that names
        // the function, and establishes nothing about whether the function is there; an
        // authorized read goes on to resolve it, which this suite mounts no Lambda to answer,
        // so the create is served.
        if authorized {
            assert_eq!(
                answer.status, 202,
                "case {case:?}: expected the create to be served, got {} {:?} with {:?}",
                answer.status, answer.code, answer.message
            );
            continue;
        }
        let expected = function_unreadable(&named);
        assert_eq!(
            (answer.status, answer.code.as_str(), answer.message.as_str()),
            (VALIDATION_STATUS, VALIDATION, expected.as_str()),
            "case {case:?}: expected {VALIDATION_STATUS} {VALIDATION} stating {expected:?}, got \
             {} {:?} with {:?}",
            answer.status,
            answer.code,
            answer.message
        );
    }
}

/// The workload-identity ARNs of this account, which a statement scoped to the identities a
/// create mints names: the directory every resource's identity is minted in, as
/// `WorkloadIdentityArnType` renders it.
fn identity_arn_prefix() -> String {
    format!(
        "arn:aws:bedrock-agentcore:{REGION}:{}:workload-identity-directory/default/\
         workload-identity/",
        ::engine::emulator_account_id()
    )
}

/// RULE 3 (see the module docs): the create of a payment manager mints the workload identity
/// it runs under AS the role the request names, so the permissions in force on THAT role decide
/// whether it may be minted.
#[tokio::test]
async fn a_payment_manager_mints_its_workload_identity_only_where_the_role_may() {
    // The payments plane's own create, the one whose service role the mint is performed as.
    let create = &CREATES[5];
    let identities = format!("{}*", identity_arn_prefix());

    // (case, the statements in force on the handed role, whether the identity may be minted)
    let rows: Vec<(&str, Option<Vec<String>>, bool)> = vec![
        (
            "a role carrying no document at all, which shows nothing",
            None,
            true,
        ),
        (
            "a role whose document grants another namespace only",
            Some(vec![statement("Allow", "bedrock-agent:GetAgent", "*")]),
            false,
        ),
        (
            "a role allowed the mint on every resource",
            Some(vec![statement("Allow", CREATE_WORKLOAD_IDENTITY, "*")]),
            true,
        ),
        (
            // The decision is taken without an identity to match — the one the create would
            // mint does not exist yet — so a statement scoped to identities named another way
            // still grants the mint, and only a `Deny` over every resource refuses it.
            "a role allowed the mint on the identities a create mints",
            Some(vec![statement(
                "Allow",
                CREATE_WORKLOAD_IDENTITY,
                &identities,
            )]),
            true,
        ),
        (
            "a role allowed the mint and denied it over every resource",
            Some(vec![
                statement("Allow", CREATE_WORKLOAD_IDENTITY, "*"),
                statement("Deny", CREATE_WORKLOAD_IDENTITY, "*"),
            ]),
            false,
        ),
    ];

    for (row, (case, statements, minted)) in rows.into_iter().enumerate() {
        let harness = Harness::new();
        // The role is recorded as IAM holds it; the caller is the account's own credential,
        // which the pass decision does not bound, so what a row varies is the ROLE's document
        // alone.
        harness.given_session(HANDED_ROLE, SESSION, SESSION_KEY_ID);
        let handed = role_arn(HANDED_ROLE);
        harness.given_role_policy(
            HANDED_ROLE,
            statements
                .as_ref()
                .map(|held| policy_document(held))
                .as_deref(),
        );
        let case = format!("{}: {case}", create.case);
        let mut body = (create.body)(&probe_name(row));
        body[create.member] = json!(handed);
        let answer = harness
            .send_as(AMBIENT_KEY_ID, REGION, create.method, create.uri, Some(&body))
            .await;
        if minted {
            assert_eq!(
                answer.status, 202,
                "case {case:?}: expected the create to be served, got {} {:?} with {:?}",
                answer.status, answer.code, answer.message
            );
            continue;
        }
        assert_eq!(
            (answer.status, answer.code.as_str()),
            (ACCESS_DENIED_STATUS, ACCESS_DENIED),
            "case {case:?}: expected {ACCESS_DENIED_STATUS} {ACCESS_DENIED}, got {} {:?} \
             with {:?}",
            answer.status,
            answer.code,
            answer.message
        );
        // The sentence opens with the act the payments plane denied, then blames the ROLE for
        // the action it may not perform, and names the identity the create would have minted —
        // whose own id this caller never learns otherwise.
        let head = format!(
            "Access denied while creating workload identity. User: {handed} is not authorized \
             to perform: {CREATE_WORKLOAD_IDENTITY}"
        );
        assert!(
            answer.message.starts_with(&head)
                && answer.message.contains("for workload identity '"),
            "case {case:?}: expected a refusal opening {head:?} and naming the identity, got \
             {:?}",
            answer.message
        );
        // Nothing was written: the same create is served once the role may mint the identity.
        harness.given_role_policy(
            HANDED_ROLE,
            Some(&policy_document(&[statement(
                "Allow",
                CREATE_WORKLOAD_IDENTITY,
                "*",
            )])),
        );
        let served = harness
            .send_as(AMBIENT_KEY_ID, REGION, create.method, create.uri, Some(&body))
            .await;
        assert_eq!(
            served.status, 202,
            "case {case:?}: the refused create left nothing behind, so the same request is \
             served once the role may mint, got {} with {:?}",
            served.status, served.body
        );
    }
}
