// SPDX-License-Identifier: CC0-1.0

//! What the SESSION POLICIES one mint passed make of a later call on a rule, end to end over
//! the real `MultiServiceRouter` with IAM and the token service mounted beside EventBridge on
//! ONE engine — the arrangement a down-scoped delegated session reaches this service in.
//!
//! * [`a_session_policy_caps_what_the_roles_documents_grant`] — the permissions of a role
//!   session are the intersection of the role's own identity-based policies and the session
//!   policies its mint passed, so a call on a rule that no session policy allows is refused
//!   with `AccessDeniedException` and the rule is left exactly as it was. The rows span the
//!   presence of a scope, the FORM the mint passed it in (inline, by managed-policy ARN), the
//!   breadth of its grant (by action name, a wildcard over this service, a wildcard over
//!   everything, another service only) and an explicit `Deny` inside it; the columns are the
//!   operations that address one rule.
//! * [`a_session_policy_grants_nothing_of_its_own`] — the other half of the intersection: a
//!   scope as wide as it likes cannot reach past what the role's own documents allow, so the
//!   refusal then names the identity half rather than the scope.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery form encoder and the XML element reader this suite needs for its IAM and token
// service calls are the ones `tests/all/target_dispatch.rs` owns for this test binary, so a
// request is built and read exactly one way across the crate.
use crate::target_dispatch::{form_encode, xml_text};

/// The Region every call below is signed for.
const REGION: &str = "eu-west-2";

/// The access key id the account's own administrative calls present: the account holds no
/// record of it, so it resolves to the account's own published credential.
const ACCOUNT_KEY: &str = "AKIDTESTTESTTEST";

/// The bus the rule under test lives on, and the rule itself.
const BUS: &str = "orders-bus";
const RULE: &str = "on-orders";

/// The role the session is minted of, and the name of its inline policy.
const ROLE_NAME: &str = "delegated-role";
const POLICY_NAME: &str = "rule-control";

/// The pattern the rule under test carries.
const PATTERN: &str = r#"{"source":["com.demo.orders"]}"#;

/// The `State` a rule carries while it matches published events, as this service reports it.
const ENABLED: &str = "ENABLED";

/// The operations one row asks for, in the order it asks them: the read of a rule and the
/// pause/resume pair, each the action `events:<OperationName>` on the SAME rule.
const OPERATIONS: [&str; 3] = ["DescribeRule", "EnableRule", "DisableRule"];

/// EventBridge, IAM and the token service over ONE shared engine, as
/// `core/router/src/lib.rs` mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite signs nothing: the `Authorization` header carries only the credential scope,
    // which is where a service reads the Region and the caller's access key id.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_eventbridge_awsevents::EmulatedService::new(Arc::clone(&engine)),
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
    router
}

/// The emulator's account id, which every ARN below carries.
fn account() -> String {
    engine::emulator_account_id().to_string()
}

/// The ARN of the rule `name` on [`BUS`], the form this service mints.
fn rule_arn(name: &str) -> String {
    format!("arn:aws:events:{REGION}:{}:rule/{BUS}/{name}", account())
}

/// The ARN of the IAM role the session is minted of.
fn role_arn() -> String {
    format!("arn:aws:iam::{}:role/{ROLE_NAME}", account())
}

/// One EventBridge `awsJson1_1` call presenting `access_key_id`, as its status and parsed
/// body. The access key id is what selects the principal the request speaks for.
async fn events_as(
    router: &MultiServiceRouter,
    access_key_id: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("events.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSEvents.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/events/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&payload).to_string()))
    };
    (status, parsed)
}

/// One EventBridge call the account's own credential makes, which must be served.
async fn events(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, answered) = events_as(router, ACCOUNT_KEY, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} by the account's own credential answered {status} {answered}"
    );
    answered
}

/// One awsQuery call against the service whose signing name is `signing_name`, as its status
/// and raw body.
async fn query(
    router: &MultiServiceRouter,
    signing_name: &str,
    version: &str,
    action: &str,
    parameters: &[(String, String)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in parameters {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{signing_name}.amazonaws.com/"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY}/20260101/{REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("a well-formed awsQuery request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// Create the role the sessions below are minted of, trusted by the account.
async fn create_role(router: &MultiServiceRouter) {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{}:root", account()) },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let (status, body) = query(
        router,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName".to_string(), ROLE_NAME.to_string()),
            ("AssumeRolePolicyDocument".to_string(), trust),
        ],
    )
    .await;
    assert_eq!(status, 200, "CreateRole answered {status} {body}");
}

/// Make `policy` the role's whole inline policy from now on.
async fn put_role_policy(router: &MultiServiceRouter, case: &str, policy: &Value) {
    let (status, body) = query(
        router,
        "iam",
        "2010-05-08",
        "PutRolePolicy",
        &[
            ("RoleName".to_string(), ROLE_NAME.to_string()),
            ("PolicyName".to_string(), POLICY_NAME.to_string()),
            ("PolicyDocument".to_string(), policy.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRolePolicy answered {status} {body}"
    );
}

/// Create a managed policy named `name` holding `document` and answer its ARN. It is created
/// only and attached to nothing: a managed SESSION policy is named by ARN at mint time, which
/// is a different thing from attaching it to the role.
async fn create_policy(router: &MultiServiceRouter, name: &str, document: &Value) -> String {
    let (status, body) = query(
        router,
        "iam",
        "2010-05-08",
        "CreatePolicy",
        &[
            ("PolicyName".to_string(), name.to_string()),
            ("PolicyDocument".to_string(), document.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {name:?}: CreatePolicy answered {status} {body}"
    );
    xml_text(&body, "Arn").unwrap_or_else(|| panic!("case {name:?}: CreatePolicy answered no Arn: {body}"))
}

/// Assume the role under `session_name`, passing `inline` as the inline session policy and
/// `managed` as the managed session policy ARNs, and answer `(the access key id of the session,
/// the principal ARN the token service reports for it)` — the identity a refusal names.
async fn assume_role(
    router: &MultiServiceRouter,
    case: &str,
    session_name: &str,
    inline: Option<&Value>,
    managed: &[String],
) -> (String, String) {
    let mut parameters = vec![
        ("RoleArn".to_string(), role_arn()),
        ("RoleSessionName".to_string(), session_name.to_string()),
    ];
    if let Some(policy) = inline {
        parameters.push(("Policy".to_string(), policy.to_string()));
    }
    for (index, arn) in managed.iter().enumerate() {
        parameters.push((
            format!("PolicyArns.member.{}.arn", index + 1),
            arn.clone(),
        ));
    }
    let (status, body) = query(router, "sts", "2011-06-15", "AssumeRole", &parameters).await;
    assert_eq!(
        status, 200,
        "case {case:?}: AssumeRole answered {status} {body}"
    );
    let key = xml_text(&body, "AccessKeyId")
        .unwrap_or_else(|| panic!("case {case:?}: AssumeRole answered no AccessKeyId: {body}"));
    // The principal the session speaks for, read from the answer rather than spelled here: it
    // is what `sts:GetCallerIdentity` reports and what a refusal blames.
    let principal = xml_text(&body, "Arn")
        .unwrap_or_else(|| panic!("case {case:?}: AssumeRole answered no Arn: {body}"));
    (key, principal)
}

/// An identity-based document holding `statements`.
fn document(statements: Vec<Value>) -> Value {
    json!({ "Version": "2012-10-17", "Statement": statements })
}

/// One statement: `effect` on the actions `actions` over every resource — the form a session
/// policy is written in, where the resource is pinned by the identity's own documents.
fn statement(effect: &str, actions: &[&str]) -> Value {
    json!({ "Effect": effect, "Action": actions, "Resource": "*" })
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

/// The `message` a failure body carries.
fn message(body: &Value) -> &str {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// What the documents in force make of one call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The call is served: the identity's own documents allow it and the scope does too.
    Served,
    /// The identity's documents allow it and no session policy does.
    NoSessionGrant,
    /// A session policy denies it outright.
    SessionDeny,
    /// No identity-based document of the principal allows it, whatever the scope says.
    NoIdentityGrant,
}

impl Outcome {
    /// The sentence this outcome carries for `principal` asking for `action` on `resource`,
    /// composed here rather than imported from the implementation.
    fn message(self, principal: &str, action: &str, resource: &str) -> String {
        let reason = match self {
            Self::Served => return String::new(),
            Self::NoSessionGrant => format!("because no session policy allows the {action} action"),
            Self::SessionDeny => "with an explicit deny in a session policy".to_string(),
            Self::NoIdentityGrant => {
                format!("because no identity-based policy allows the {action} action")
            }
        };
        format!(
            "User: {principal} is not authorized to perform: {action} on resource: {resource} \
             {reason}"
        )
    }
}

/// Assert `answered` is the refusal `outcome` states for `action` on `resource`.
fn assert_refused(
    case: &str,
    status: u16,
    answered: &Value,
    outcome: Outcome,
    principal: &str,
    action: &str,
    resource: &str,
) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected the call to be refused, got {status} {answered}"
    );
    let code = error_code(answered);
    assert_eq!(
        code, "AccessDeniedException",
        "case {case:?}: expected the code AccessDeniedException, got {code:?} in {answered}"
    );
    let expected = outcome.message(principal, action, resource);
    let reported = message(answered);
    assert_eq!(
        reported, expected,
        "case {case:?}: expected {expected:?}, got {reported:?}"
    );
}

/// The request each of [`OPERATIONS`] carries for the rule under test.
fn request_of(operation: &str) -> Value {
    assert!(
        OPERATIONS.contains(&operation),
        "case {operation:?}: the suite asks only for the operations it lists"
    );
    json!({ "Name": RULE, "EventBusName": BUS })
}

/// What the rule's `State` reads as right now, through the account's own credential.
async fn rule_state(router: &MultiServiceRouter, case: &str) -> String {
    let reported = events(router, case, "DescribeRule", &request_of("DescribeRule")).await;
    reported
        .get("State")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: DescribeRule reported no State: {reported}"))
        .to_string()
}

/// One row: the scope ONE mint passed, and what each of [`OPERATIONS`] then meets.
struct Row {
    /// What this row varies.
    case: &'static str,
    /// The statements of the scope, as `(effect, actions)` pairs over every resource, or
    /// `None` for a mint that passes no session policy at all.
    statements: Option<&'static [(&'static str, &'static [&'static str])]>,
    /// Whether the mint names the scope as a MANAGED session policy, by ARN, rather than
    /// passing the document inline.
    managed: bool,
    /// The outcome each of [`OPERATIONS`] meets, in that order.
    outcomes: [Outcome; 3],
}

/// RULE: the permissions of an assumed-role session are the INTERSECTION of the role's own
/// identity-based policies and the session policies its mint passed, so an action no session
/// policy allows is refused with `AccessDeniedException` naming the session, the action and the
/// rule — and the rule is left exactly as it was. An explicit `Deny` in the scope refuses
/// whatever any grant says.
///
/// The rows span the presence of a scope, the form it was passed in and the breadth of its
/// grant; the columns are the operations that address one rule.
#[tokio::test]
async fn a_session_policy_caps_what_the_roles_documents_grant() {
    let router = emulator();
    events(&router, "setup", "CreateEventBus", &json!({ "Name": BUS })).await;
    events(
        &router,
        "setup",
        "PutRule",
        &json!({ "Name": RULE, "EventBusName": BUS, "EventPattern": PATTERN }),
    )
    .await;
    create_role(&router).await;
    // The role's own documents allow every operation the rows ask for, on this rule and on
    // nothing else: whatever a row then meets is the scope's doing.
    put_role_policy(
        &router,
        "setup",
        &document(vec![json!({
            "Effect": "Allow",
            "Action": ["events:DescribeRule", "events:EnableRule", "events:DisableRule"],
            "Resource": rule_arn(RULE),
        })]),
    )
    .await;

    let rows: Vec<Row> = vec![
        Row {
            case: "no session policy at all",
            statements: None,
            managed: false,
            outcomes: [Outcome::Served, Outcome::Served, Outcome::Served],
        },
        Row {
            case: "an inline session policy allowing the read and the resume only",
            statements: Some(&[("Allow", &["events:DescribeRule", "events:EnableRule"])]),
            managed: false,
            outcomes: [
                Outcome::Served,
                Outcome::Served,
                Outcome::NoSessionGrant,
            ],
        },
        Row {
            case: "a MANAGED session policy allowing the read and the resume only",
            statements: Some(&[("Allow", &["events:DescribeRule", "events:EnableRule"])]),
            managed: true,
            outcomes: [
                Outcome::Served,
                Outcome::Served,
                Outcome::NoSessionGrant,
            ],
        },
        Row {
            case: "an inline session policy allowing every action of this service",
            statements: Some(&[("Allow", &["events:*"])]),
            managed: false,
            outcomes: [Outcome::Served, Outcome::Served, Outcome::Served],
        },
        Row {
            case: "an inline session policy allowing every action at all",
            statements: Some(&[("Allow", &["*"])]),
            managed: false,
            outcomes: [Outcome::Served, Outcome::Served, Outcome::Served],
        },
        Row {
            case: "an inline session policy allowing another service only",
            statements: Some(&[("Allow", &["logs:PutLogEvents"])]),
            managed: false,
            outcomes: [
                Outcome::NoSessionGrant,
                Outcome::NoSessionGrant,
                Outcome::NoSessionGrant,
            ],
        },
        Row {
            case: "an inline session policy allowing everything but denying the pause",
            statements: Some(&[("Allow", &["events:*"]), ("Deny", &["events:DisableRule"])]),
            managed: false,
            outcomes: [
                Outcome::Served,
                Outcome::Served,
                Outcome::SessionDeny,
            ],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let scope = row.statements.map(|statements| {
            document(
                statements
                    .iter()
                    .map(|(effect, actions)| statement(effect, actions))
                    .collect(),
            )
        });
        let (inline, managed) = match (&scope, row.managed) {
            (Some(scope), true) => (
                None,
                vec![create_policy(&router, &format!("scope-{index}"), scope).await],
            ),
            (scope, _) => (scope.as_ref(), Vec::new()),
        };
        let session_name = format!("probe-{index}");
        let (session_key, principal) =
            assume_role(&router, row.case, &session_name, inline, &managed).await;
        // Every row starts from a rule that matches published events, so the pause a row is
        // refused can be read off the rule's own state afterwards.
        events(&router, row.case, "EnableRule", &request_of("EnableRule")).await;

        for (operation, outcome) in OPERATIONS.iter().zip(row.outcomes) {
            let case = format!("{}: {operation}", row.case);
            let action = format!("events:{operation}");
            let (status, answered) =
                events_as(&router, &session_key, operation, &request_of(operation)).await;
            if outcome == Outcome::Served {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the call to be served, got {status} {answered}"
                );
                continue;
            }
            assert_refused(
                &case,
                status,
                &answered,
                outcome,
                &principal,
                &action,
                &rule_arn(RULE),
            );
            // A refused write changes nothing: the rule still matches published events, so
            // the refusal is a refusal rather than a differently worded success.
            if *operation == "DisableRule" {
                let state = rule_state(&router, &case).await;
                assert_eq!(
                    state, ENABLED,
                    "case {case:?}: expected the refused pause to leave the rule {ENABLED}, \
                     got {state:?}"
                );
            }
        }
    }
}

/// RULE (the other half of the intersection): a session policy GRANTS nothing of its own, so a
/// scope as wide as it likes cannot reach past what the role's own documents allow — the
/// refusal then names the identity half rather than the scope.
#[tokio::test]
async fn a_session_policy_grants_nothing_of_its_own() {
    let router = emulator();
    events(&router, "setup", "CreateEventBus", &json!({ "Name": BUS })).await;
    events(
        &router,
        "setup",
        "PutRule",
        &json!({ "Name": RULE, "EventBusName": BUS, "EventPattern": PATTERN }),
    )
    .await;
    create_role(&router).await;
    // The role's own documents say nothing about this service at all.
    put_role_policy(
        &router,
        "setup",
        &document(vec![statement("Allow", &["logs:PutLogEvents"])]),
    )
    .await;
    let scope = document(vec![statement("Allow", &["*"])]);
    let (session_key, principal) =
        assume_role(&router, "a scope allowing everything", "wide", Some(&scope), &[]).await;

    for operation in OPERATIONS {
        let case = format!("a scope allowing everything: {operation}");
        let action = format!("events:{operation}");
        let (status, answered) =
            events_as(&router, &session_key, operation, &request_of(operation)).await;
        assert_refused(
            &case,
            status,
            &answered,
            Outcome::NoIdentityGrant,
            &principal,
            &action,
            &rule_arn(RULE),
        );
    }
    let state = rule_state(&router, "a scope allowing everything").await;
    assert_eq!(
        state, ENABLED,
        "case {:?}: expected the refused pause to leave the rule {ENABLED}, got {state:?}",
        "a scope allowing everything"
    );
}
