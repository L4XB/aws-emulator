// SPDX-License-Identifier: CC0-1.0

//! The WORKLOAD IDENTITY an AgentCore control-plane resource runs under, and what a base IAM
//! policy scoped to that identity's name prefix then permits.
//!
//! RULE: a create that reports a `workloadIdentityDetails` MINTS that workload identity in the
//! account's workload-identity directory, under the resource's own identifier — so the
//! directory's own reads (`GetWorkloadIdentity`, `ListWorkloadIdentities`) answer for it and the
//! AgentCore identity plane, which resolves a `workloadName` against that directory before it
//! mints anything, issues a workload access token for it to any principal whose identity-based
//! policies allow `bedrock-agentcore:GetWorkloadAccessToken` on the identity's ARN — including
//! a policy scoped to the resource-name prefix the identifier begins with — and to no other.
//!
//! Three crates have to agree for this rule to hold — the control plane mints the resource and
//! its identity, IAM and STS hold the principal and its documents, and the AgentCore data plane
//! takes the decision and mints the token — so the suite lives here rather than in one service's
//! own crate.
//!
//! The rows span what the rule generalises over: each create that reports a workload identity
//! (a payment manager, a gateway, an agent runtime), and — for the policy — a grant over the
//! resource-name prefix, over the directory's whole contents, over another resource's prefix,
//! an explicit deny beside a prefix grant, and no document at all.

use std::collections::BTreeMap;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The IAM and STS fixtures every suite of this crate that drives a role session shares.
use crate::sts_session_credential_refusals::{
    assume_role, create_role, iam, put_role_policy, session_arn, AMBIENT_KEY,
};

/// The Region every request here is signed for — the same one the shared IAM and STS helpers
/// sign for, so the ARNs this account mints and the ones the documents name are in one Region.
const REGION: &str = "us-east-1";

/// The account every ARN this emulator mints carries.
const ACCOUNT: &str = ::engine::EMULATOR_ACCOUNT_ID;

/// The ARN namespace both AgentCore planes are addressed in, which is also their IAM action
/// namespace (source: smithy_query query="service_info" on either AgentCore model:
/// `arnNamespace`).
const AGENTCORE: &str = "bedrock-agentcore";

/// The action a workload access token is obtained under.
const TOKEN_ACTION: &str = "bedrock-agentcore:GetWorkloadAccessToken";

/// The identity plane's mint for the workload itself (source: smithy_query query="operation"
/// operation="GetWorkloadAccessToken": `http`).
const TOKEN_ROUTE: &str = "/identities/GetWorkloadAccessToken";

/// The directory every workload identity of an account is published in (source: the ARN
/// `WorkloadIdentityArnType` renders: `…:workload-identity-directory/default/\
/// workload-identity/{name}`).
const DIRECTORY: &str = "workload-identity-directory/default";

/// The modelled success status of each create under test (source: smithy_query
/// query="operation" operation="CreatePaymentManager,CreateGateway,CreateAgentRuntime":
/// `http.code`).
const ACCEPTED: u16 = 202;

/// The refusal a call IAM does not permit carries (source: smithy_query query="operation"
/// operation="GetWorkloadAccessToken": `AccessDeniedException`, `@httpError` 403).
const ACCESS_DENIED: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 403;

/// Far more pages than the rows here create identities for, so the listing walk ends on the
/// listing's own last page rather than on this bound.
const LIST_PAGES: usize = 8;

/// The emulator as it is ASSEMBLED, on ONE engine: IAM and STS hold the principal and its
/// documents, the AgentCore control plane mints the resources, and the AgentCore data plane
/// answers the mint.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    // The signature is never checked, as in every other suite of this crate: the credential
    // scope is what routes a request and the access key id is what names its caller.
    let mut router = aws_emulator_router::build_router(engine);
    router.set_request_authentication(false);
    router
}

/// One answer from the emulator: its status and its JSON body.
#[derive(Debug)]
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    fn error_code(&self) -> String {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string()
    }

    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    fn text(&self, member: &str) -> String {
        self.body
            .get(member)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// One AgentCore call, signed as `access_key_id`; the ROUTE picks which of the two planes
/// answers it, because the planes share a signing name.
async fn agentcore(
    router: &MultiServiceRouter,
    access_key_id: &str,
    method: &str,
    route: &str,
    body: &Value,
) -> Answer {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{AGENTCORE}.{REGION}.amazonaws.com{route}"))
        .header("host", format!("{AGENTCORE}.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{AGENTCORE}/\
                 aws4_request, SignedHeaders=host, Signature=0000"
            ),
        )
        .header("content-type", "application/json")
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    Answer { status, body }
}

/// The ARN of a workload identity of this account, in the directory that holds it.
fn identity_arn(name: &str) -> String {
    format!("arn:aws:{AGENTCORE}:{REGION}:{ACCOUNT}:{DIRECTORY}/workload-identity/{name}")
}

/// The execution role every resource under test names, trusted by this service so the
/// runtime's own role gate accepts it.
const EXECUTION_ROLE: &str = "agentcore-identity-execution-role";

/// Create the execution role, trusting the service principal the control plane resolves a
/// runtime's role against (`awsService.cloudTrailEventSource`).
async fn create_execution_role(router: &MultiServiceRouter) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": "bedrock-agentcore.amazonaws.com"},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let (status, body) = iam(
        router,
        "CreateRole",
        &[
            ("RoleName", EXECUTION_ROLE),
            ("AssumeRolePolicyDocument", trust.as_str()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateRole({EXECUTION_ROLE:?}) must succeed, got {status}: {body}"
    );
    format!("arn:aws:iam::{ACCOUNT}:role/{EXECUTION_ROLE}")
}

/// One create that reports a workload identity: the family, the request that mints one, and
/// the member its answer carries the resource's own identifier in.
struct Create {
    case: &'static str,
    method: &'static str,
    route: &'static str,
    body: Value,
    identifier_member: &'static str,
}

/// Every create of this control plane whose answer declares `workloadIdentityDetails`
/// (source: smithy_query query="operation"
/// operation="CreatePaymentManager,CreateGateway,CreateAgentRuntime": output members).
fn creates(role_arn: &str) -> Vec<Create> {
    vec![
        Create {
            case: "a payment manager",
            method: "POST",
            route: "/payments/managers",
            body: json!({
                "name": "paymentmanager",
                "authorizerType": "AWS_IAM",
                "roleArn": role_arn,
            }),
            identifier_member: "paymentManagerId",
        },
        Create {
            case: "a gateway",
            method: "POST",
            route: "/gateways/",
            body: json!({
                "name": "identity-gateway",
                "authorizerType": "AWS_IAM",
                "roleArn": role_arn,
            }),
            identifier_member: "gatewayId",
        },
        Create {
            case: "an agent runtime",
            method: "PUT",
            route: "/runtimes/",
            body: json!({
                "agentRuntimeName": "identity_runtime",
                "agentRuntimeArtifact": {"containerConfiguration": {
                    "containerUri": "public.ecr.aws/agentcore/demo:v1"
                }},
                "networkConfiguration": {"networkMode": "PUBLIC"},
                "roleArn": role_arn,
            }),
            identifier_member: "agentRuntimeId",
        },
    ]
}

/// Every workload identity the control plane reports for this account as `name -> ARN`,
/// walked page by page as a client reading the whole listing does.
///
/// The walk ends on the listing's OWN last page — one carrying no `nextToken` — and
/// [`LIST_PAGES`] only stops a paginator that never terminates, which fails here rather than
/// quietly answering a subset the caller would compare against.
async fn listed_identities(router: &MultiServiceRouter) -> BTreeMap<String, String> {
    let mut held = BTreeMap::new();
    let mut token: Option<String> = None;
    for _ in 0..LIST_PAGES {
        let mut request = json!({"maxResults": 20});
        if let Some(token) = &token {
            request["nextToken"] = json!(token);
        }
        let answer = agentcore(
            router,
            AMBIENT_KEY,
            "POST",
            "/identities/ListWorkloadIdentities",
            &request,
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "the account's listing must answer 200, got {answer:?}"
        );
        for entry in answer.body["workloadIdentities"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            held.insert(
                entry["name"].as_str().unwrap_or_default().to_string(),
                entry["workloadIdentityArn"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            );
        }
        match answer.body["nextToken"].as_str() {
            Some(next) => token = Some(next.to_string()),
            None => return held,
        }
    }
    panic!("the page walk must end on a page carrying no nextToken, got {held:?}");
}

/// Every create that reports a workload identity has that identity in the account's
/// directory: the read of it answers the very ARN the create reported, the listing carries
/// it, and the identity plane mints a token for it.
#[tokio::test]
async fn a_create_that_reports_a_workload_identity_materialises_it() {
    let router = build_router();
    let role_arn = create_execution_role(&router).await;

    for create in creates(&role_arn) {
        let case = create.case;
        let created = agentcore(
            &router,
            AMBIENT_KEY,
            create.method,
            create.route,
            &create.body,
        )
        .await;
        assert_eq!(
            created.status, ACCEPTED,
            "case {case:?}: the create must answer {ACCEPTED}, got {created:?}"
        );
        let identifier = created.text(create.identifier_member);
        let reported = created.body["workloadIdentityDetails"]["workloadIdentityArn"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            reported,
            identity_arn(&identifier),
            "case {case:?}: the create must report the identity of the resource it minted, got \
             {reported:?}"
        );

        // The directory the ARN names HOLDS it: the read answers for the name the ARN ends
        // in, with the same ARN and nothing a create of the identity itself would have put
        // on it.
        let read = agentcore(
            &router,
            AMBIENT_KEY,
            "POST",
            "/identities/GetWorkloadIdentity",
            &json!({"name": identifier}),
        )
        .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the identity {identifier:?} the create reported must read back, got \
             {read:?}"
        );
        assert_eq!(
            read.text("workloadIdentityArn"),
            reported,
            "case {case:?}: the read must answer the ARN the create reported, got {read:?}"
        );
        assert_eq!(
            read.body["allowedResourceOauth2ReturnUrls"],
            json!([]),
            "case {case:?}: an identity minted for a resource holds no return URL of its own, \
             got {read:?}"
        );

        // And the identity plane, which resolves a `workloadName` against that directory,
        // mints a token for it.
        let minted = agentcore(
            &router,
            AMBIENT_KEY,
            "POST",
            TOKEN_ROUTE,
            &json!({"workloadName": identifier}),
        )
        .await;
        assert_eq!(
            minted.status, 200,
            "case {case:?}: a token for the identity {identifier:?} must be minted, got {minted:?}"
        );
        assert!(
            !minted.text("workloadAccessToken").is_empty(),
            "case {case:?}: the mint must report a token, got {minted:?}"
        );
    }

    // The listing reports exactly the identities the three creates minted, each under the
    // resource's own identifier.
    let listed = listed_identities(&router).await;
    assert_eq!(
        listed.len(),
        creates(&role_arn).len(),
        "the listing must report one identity per resource created, got {listed:?}"
    );
    for (name, arn) in &listed {
        assert_eq!(
            arn,
            &identity_arn(name),
            "the listing must report each identity under its own ARN, got {arn:?} for {name:?}"
        );
    }
}

/// What one principal's document states about the mint, and what IAM owes it.
struct Grant {
    case: &'static str,
    role_name: &'static str,
    /// `None` for a principal holding no document at all.
    statements: Option<Vec<Value>>,
    served: bool,
}

/// One statement of an identity-based document.
fn statement(effect: &str, actions: &[&str], resources: &[String]) -> Value {
    json!({"Effect": effect, "Action": actions, "Resource": resources})
}

/// The base policy a payment manager's workload is given: the token actions over the
/// directory and over every identity whose name begins with the manager's own name — the
/// scope AWS's own execution-role policy for an AgentCore resource is written in.
fn base_policy_statements(name_prefix: &str) -> Vec<Value> {
    vec![statement(
        "Allow",
        &[
            TOKEN_ACTION,
            "bedrock-agentcore:GetWorkloadAccessTokenForJWT",
            "bedrock-agentcore:GetWorkloadAccessTokenForUserId",
        ],
        &[
            format!("arn:aws:{AGENTCORE}:{REGION}:{ACCOUNT}:{DIRECTORY}"),
            identity_arn(&format!("{name_prefix}-*")),
        ],
    )]
}

/// A workload access token is minted for the manager's own identity to a principal the base
/// policy allows it for, and refused — with IAM's own sentence — to every principal whose
/// documents do not reach that identity.
#[tokio::test]
async fn the_base_policys_prefix_scope_decides_who_may_obtain_the_managers_token() {
    let router = build_router();
    let role_arn = create_execution_role(&router).await;

    // Two managers, so one base policy's prefix covers the first manager's identity and not
    // the second's: both identities exist, so the decision is about the GRANT and not about
    // what the account holds.
    let mut identifiers = Vec::new();
    for name in ["managerone", "managertwo"] {
        let created = agentcore(
            &router,
            AMBIENT_KEY,
            "POST",
            "/payments/managers",
            &json!({"name": name, "authorizerType": "AWS_IAM", "roleArn": role_arn}),
        )
        .await;
        assert_eq!(
            created.status, ACCEPTED,
            "setup: the manager {name:?} must be created, got {created:?}"
        );
        let identifier = created.text("paymentManagerId");
        assert!(
            identifier.starts_with(&format!("{name}-")),
            "setup: the manager's identifier must begin with its name, got {identifier:?}"
        );
        identifiers.push(identifier);
    }
    let (mine, other) = (identifiers[0].clone(), identifiers[1].clone());

    let rows = vec![
        Grant {
            case: "the base policy, scoped to the manager's own name prefix",
            role_name: "payments-base-policy",
            statements: Some(base_policy_statements("managerone")),
            served: true,
        },
        Grant {
            case: "a grant over every identity of the directory",
            role_name: "payments-whole-directory",
            statements: Some(vec![statement(
                "Allow",
                &[TOKEN_ACTION],
                &[identity_arn("*")],
            )]),
            served: true,
        },
        Grant {
            case: "a base policy scoped to the OTHER manager's name prefix",
            role_name: "payments-other-prefix",
            statements: Some(base_policy_statements("managertwo")),
            served: false,
        },
        Grant {
            case: "an explicit deny beside the prefix grant",
            role_name: "payments-denied",
            statements: Some({
                let mut statements = base_policy_statements("managerone");
                statements.push(statement(
                    "Deny",
                    &[TOKEN_ACTION],
                    &[identity_arn(&mine)],
                ));
                statements
            }),
            served: false,
        },
        Grant {
            case: "no document at all",
            role_name: "payments-no-document",
            statements: None,
            served: false,
        },
    ];

    for row in rows {
        let case = row.case;
        create_role(&router, case, row.role_name).await;
        if let Some(statements) = row.statements {
            let document =
                json!({"Version": "2012-10-17", "Statement": statements}).to_string();
            put_role_policy(&router, case, row.role_name, "base-policy", &document).await;
        }
        let key = assume_role(&router, case, row.role_name, None).await;

        let answer = agentcore(
            &router,
            &key,
            "POST",
            TOKEN_ROUTE,
            &json!({"workloadName": mine}),
        )
        .await;
        if row.served {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: a principal the policy allows must be minted a token, got \
                 {answer:?}"
            );
            assert!(
                !answer.text("workloadAccessToken").is_empty(),
                "case {case:?}: the mint must report a token, got {answer:?}"
            );
        } else {
            assert_eq!(
                (answer.status, answer.error_code().as_str()),
                (ACCESS_DENIED_STATUS, ACCESS_DENIED),
                "case {case:?}: a principal the policy does not allow must be refused \
                 {ACCESS_DENIED_STATUS} {ACCESS_DENIED}, got {answer:?}"
            );
            assert!(
                answer.message().contains(&session_arn(row.role_name))
                    && answer.message().contains(TOKEN_ACTION)
                    && answer.message().contains(&identity_arn(&mine)),
                "case {case:?}: IAM's refusal names the principal, the action and the resource, \
                 got {answer:?}"
            );
        }
    }

    // The same base policy reaches only the identity its prefix covers: the principal it
    // serves for the first manager is refused the second manager's token.
    create_role(&router, "the base policy across managers", "payments-prefix-only").await;
    let document = json!({
        "Version": "2012-10-17",
        "Statement": base_policy_statements("managerone"),
    })
    .to_string();
    put_role_policy(
        &router,
        "the base policy across managers",
        "payments-prefix-only",
        "base-policy",
        &document,
    )
    .await;
    let key = assume_role(
        &router,
        "the base policy across managers",
        "payments-prefix-only",
        None,
    )
    .await;
    let answer = agentcore(
        &router,
        &key,
        "POST",
        TOKEN_ROUTE,
        &json!({"workloadName": other}),
    )
    .await;
    assert_eq!(
        (answer.status, answer.error_code().as_str()),
        (ACCESS_DENIED_STATUS, ACCESS_DENIED),
        "case \"another manager's identity under the first manager's base policy\": expected \
         {ACCESS_DENIED_STATUS} {ACCESS_DENIED}, got {answer:?}"
    );
}
