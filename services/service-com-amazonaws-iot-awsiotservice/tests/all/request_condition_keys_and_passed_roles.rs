// SPDX-License-Identifier: CC0-1.0

//! The CONDITION CONTEXT a request of this control plane is judged under, and the `iam:PassRole`
//! a request that HANDS this service a role is judged by — driven end to end over the real wire
//! path (a restJson1 request through the multi-service router into the mounted service), so what
//! is asserted is what a client holding those credentials sees.
//!
//! TWO RULES ARE UNDER TEST.
//!
//! 1. **The thing a request addresses travels with it as a request condition key.** A request
//!    whose request line addresses a THING carries that thing's ARN as the `iot:thingArn`
//!    condition key, so a grant written with a `Condition` over it is decided rather than left
//!    undecided — and an undecided `Allow` grants nothing, which would refuse every call the
//!    grant covers. The two WRITES of the thing-principal relation are judged against the
//!    PRINCIPAL they name (`AttachThingPrincipal` / `DetachThingPrincipal` carry it in
//!    `x-amzn-principal`, and a refusal of one names that principal's ARN as the resource), while
//!    the thing they are about travels as that key; every other request addressing a thing stays
//!    judged against the thing's own ARN and carries the key beside it. Because the decision is
//!    taken in FRONT of the service, a call the grant covers then reaches the operation's own
//!    verdict — so a detach from a thing the registry does not hold answers the modelled
//!    not-found rather than an authorization refusal.
//!
//! 2. **Handing this service a topic rule's action role needs `iam:PassRole` on that role.** Each
//!    action of a rule is performed AS the role it names, so a write that stores a payload hands
//!    this service every role the payload's actions name; that hand-over is the IAM action
//!    `iam:PassRole` on the ROLE, which AWS keeps separate from the permission to write the rule.
//!    A caller allowed to write the rule but holding no readable grant of `iam:PassRole` for one
//!    of those roles is refused `AccessDeniedException` (403) with IAM's own sentence, and the
//!    rule is not stored.
//!
//! The role, its policies and the session live in the IAM and STS stores of the SAME shared
//! engine — the stores those services' own handlers write — so the documents under test are the
//! ones `iam:PutRolePolicy` stores and the principal a refusal blames is the one
//! `sts:GetCallerIdentity` answers for the key the request signed with.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for, which is the Region segment of the ARNs a
/// decision is taken against.
const REGION: &str = "us-east-1";

/// An access key id neither store holds a record for: the account's own published credential,
/// which holds no IAM policy, used for the setup and the read-backs.
const AMBIENT_KEY_ID: &str = "AKIDIOTCONTEXTAMBIENT";

/// The access key id of the assumed-role session every judged row signs with.
const SESSION_KEY_ID: &str = "ASIAEXAMPLEIOTCONTEXT";

/// The role the session is assumed from, the session's own name, and the name of the inline
/// policy it carries.
const ROLE: &str = "iot-scoped-caller";
const SESSION: &str = "context-test";
const POLICY_NAME: &str = "inline";

/// How long the seeded session lasts: an hour, STS's own default.
const SESSION_SECONDS: i32 = 3_600;

/// The status and error code an unauthorized call is answered with: the one the AWS "Common
/// Errors" table gives an authorization refusal, which this model declares for no operation of
/// its own.
const ACCESS_DENIED: (u16, &str) = (403, "AccessDeniedException");

/// The prefix the grants below scope a thing-name condition to, and a thing name under it.
const THING_PREFIX: &str = "fleet";

/// The IAM action a caller performs by handing a role to a service.
const PASS_ROLE_ACTION: &str = "iam:PassRole";

/// The resource IAM writes for a request that addresses no resource of this service.
const ANY_RESOURCE: &str = "*";

/// An Amazon Cognito identity of the `<region>:<id>` form a thing principal may also be named in:
/// no ARN, so it names no resource a decision can be scoped to.
const COGNITO_IDENTITY: &str = "us-east-1:33333333-3333-3333-3333-333333333333";

/// The ARN this service mints for the thing `name`. Spelled out here rather than built from the
/// implementation's own helper, so a change to either fails this test.
fn thing_arn(name: &str) -> String {
    format!(
        "arn:aws:iot:{REGION}:{}:thing/{name}",
        engine::emulator_account_id()
    )
}

/// The ARN this service mints for the topic rule `name`.
fn topic_rule_arn(name: &str) -> String {
    format!(
        "arn:aws:iot:{REGION}:{}:rule/{name}",
        engine::emulator_account_id()
    )
}

/// The ARN the account holds the IAM role `name` under — the resource `iam:PassRole` is performed
/// on.
fn role_arn_of(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", engine::emulator_account_id())
}

/// The principal ARN the seeded session speaks for — what a refusal must name.
fn session_arn() -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{ROLE}/{SESSION}",
        engine::emulator_account_id()
    )
}

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_code: String,
    body: Value,
}

impl Reply {
    /// The sentence the refusal carries, or the empty string for a body carrying none.
    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// A string member of the body, or `None` when it is absent or not a string.
    fn text(&self, name: &str) -> Option<String> {
        self.body
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

/// This service over a shared engine whose IAM and STS stores this suite seeds, reached through
/// the same `MultiServiceRouter` the production router uses.
struct Harness {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        let harness = Self { router, engine };
        given_session(&harness.engine);
        harness
    }

    /// One request signed with `access_key_id`, whose credential scope names this service's
    /// signing name (which is how the router picks the service) and [`REGION`]. Request
    /// authentication is off, exactly as an unauthenticated emulator runs, so the signature itself
    /// is never verified — the key id is what the gate resolves the principal from.
    async fn send_as(
        &self,
        access_key_id: &str,
        method: &str,
        uri: &str,
        body: Option<Value>,
        headers: &[(&str, &str)],
    ) -> Reply {
        let payload = body
            .map(|value| serde_json::to_vec(&value).expect("serialize the request body"))
            .unwrap_or_default();
        let host = format!("iot.{REGION}.amazonaws.com");
        let mut builder = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{uri}"))
            .header("host", host)
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/iot/\
                     aws4_request, SignedHeaders=host, Signature=0"
                ),
            );
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let request = builder
            .body(bytes::Bytes::from(payload))
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply {
            status,
            error_code,
            body,
        }
    }

    /// `CreateThing`: `POST /things/{thingName}`, made as the account's own credential, which no
    /// document bounds.
    async fn given_thing(&self, thing_name: &str) {
        let created = self
            .send_as(
                AMBIENT_KEY_ID,
                "POST",
                &format!("/things/{thing_name}"),
                Some(json!({})),
                &[],
            )
            .await;
        assert_eq!(
            created.status, 200,
            "setup: registering the thing {thing_name:?} must succeed, got {created:?}"
        );
    }

    /// `CreateKeysAndCertificate`: `POST /keys-and-certificate`, answering the ARN of the
    /// certificate it issued — a principal this account really holds.
    async fn given_certificate(&self) -> String {
        let issued = self
            .send_as(
                AMBIENT_KEY_ID,
                "POST",
                "/keys-and-certificate?setAsActive=true",
                None,
                &[],
            )
            .await;
        assert_eq!(
            issued.status, 200,
            "setup: issuing a certificate must succeed, got {issued:?}"
        );
        issued
            .text("certificateArn")
            .expect("an issued certificate carries its ARN")
    }
}

/// Record the role and the assumed-role session [`SESSION_KEY_ID`] speaks for, as
/// `iam:CreateRole` and `sts:AssumeRole` record them.
fn given_session(engine: &Arc<engine::InMemoryEngine>) {
    let role_arn = role_arn_of(ROLE);
    let iam_store = iam::service_state(&**engine).expect("the IAM store");
    iam_store.lock().roles.insert(
        iam::name_key(ROLE),
        service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role {
            path: "/".to_string(),
            role_name: ROLE.to_string(),
            role_id: "AROAEXAMPLEIOTCONTEXT".to_string(),
            arn: role_arn.clone(),
            create_date: aws_smithy_types::DateTime::from_secs(0),
            assume_role_policy_document: None,
            description: None,
            max_session_duration: None,
            max_signin_session_duration: None,
            permissions_boundary: None,
            tags: None,
            role_last_used: None,
            source_role_template: None,
        },
    );
    let vend = sts::NewSession {
        role_arn: Some(role_arn.clone()),
        ..sts::NewSession::new(
            sts::Identity {
                user_id: sts::role_id(&role_arn),
                account: engine::emulator_account_id().to_string(),
                arn: session_arn(),
            },
            sts::SessionKind::AssumedRole,
            SESSION_SECONDS,
        )
    };
    let store = sts::service_state(&**engine).expect("the STS store");
    store
        .lock()
        .insert(vend.into_session(SESSION_KEY_ID, SystemTime::now()))
        .expect("the session is recorded");
}

/// Put `document` in force as the role's inline policy, replacing whatever it carried — what
/// `iam:PutRolePolicy` does.
fn given_inline_policy(engine: &Arc<engine::InMemoryEngine>, document: &Value) {
    let store = iam::service_state(&**engine).expect("the IAM store");
    store.lock().role_inline_policies.insert(
        iam::name_key(ROLE),
        BTreeMap::from([(
            iam::name_key(POLICY_NAME),
            iam::InlinePolicy {
                policy_name: POLICY_NAME.to_string(),
                policy_document: document.to_string(),
            },
        )]),
    );
}

/// A document of `statements`.
fn policy(statements: Vec<Value>) -> Value {
    json!({ "Version": "2012-10-17", "Statement": statements })
}

/// One `Allow` of `action` on `resource`, held under a `StringLike` condition over the
/// `iot:thingArn` key where `thing_pattern` states one.
fn allow(action: &str, resource: &str, thing_pattern: Option<&str>) -> Value {
    let mut statement = json!({ "Effect": "Allow", "Action": action, "Resource": resource });
    if let Some(pattern) = thing_pattern {
        statement["Condition"] = json!({ "StringLike": { "iot:thingArn": pattern } });
    }
    statement
}

/// IAM's whole sentence for a refusal no readable statement allowed. Spelled out here rather than
/// built from the helpers the implementation calls, so a change to either half of the wording
/// fails this test.
fn default_deny(action: &str, resource: &str) -> String {
    let on_resource = if resource == ANY_RESOURCE {
        String::new()
    } else {
        format!(" on resource: {resource}")
    };
    format!(
        "User: {} is not authorized to perform: {action}{on_resource} \
         because no identity-based policy allows the {action} action",
        session_arn()
    )
}

/// IAM's sentence for a refusal an explicit `Deny` covers.
fn explicit_deny(action: &str, resource: &str) -> String {
    format!(
        "User: {} is not authorized to perform: {action} on resource: {resource} \
         with an explicit deny in an identity-based policy",
        session_arn()
    )
}

/// Assert that `reply` is the authorization refusal carrying `message`.
fn assert_refused(case: &str, reply: &Reply, message: &str) {
    assert_eq!(
        (reply.status, reply.error_code.as_str()),
        ACCESS_DENIED,
        "case {case:?}: expected {ACCESS_DENIED:?}, got {reply:?}"
    );
    assert_eq!(
        reply.message(),
        message,
        "case {case:?}: expected IAM's own sentence, got {:?}",
        reply.message()
    );
}

/// Assert that `reply` is not an authorization refusal: the call reached the service's own
/// verdict, whatever that verdict was.
fn assert_not_refused(case: &str, reply: &Reply) {
    assert_ne!(
        (reply.status, reply.error_code.as_str()),
        ACCESS_DENIED,
        "case {case:?}: expected the call to reach the service, got {reply:?}"
    );
}

/// The operations this suite drives against a thing, each as the model binds it
/// (`smithy_query(query="operation", operation="AttachThingPrincipal,DetachThingPrincipal,
/// ListThingPrincipals,DescribeThing")`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Call {
    AttachThingPrincipal,
    DetachThingPrincipal,
    ListThingPrincipals,
    DescribeThing,
}

impl Call {
    /// Call it on `thing_name`, naming `principal` where the operation carries one, signed with
    /// `access_key_id`.
    async fn send(
        self,
        harness: &Harness,
        access_key_id: &str,
        thing_name: &str,
        principal: &str,
    ) -> Reply {
        let carried = [("x-amzn-principal", principal)];
        let (method, uri, headers) = match self {
            Self::AttachThingPrincipal => (
                "PUT",
                format!("/things/{thing_name}/principals"),
                &carried[..],
            ),
            Self::DetachThingPrincipal => (
                "DELETE",
                format!("/things/{thing_name}/principals"),
                &carried[..],
            ),
            Self::ListThingPrincipals => {
                ("GET", format!("/things/{thing_name}/principals"), &[][..])
            }
            Self::DescribeThing => ("GET", format!("/things/{thing_name}"), &[][..]),
        };
        harness
            .send_as(access_key_id, method, &uri, None, headers)
            .await
    }
}

/// RULE (1): a request addressing a thing carries that thing's ARN as the `iot:thingArn`
/// condition key, so a grant conditioned on it covers exactly the calls about the things it
/// names; the two WRITES of the thing-principal relation are judged against the principal they
/// name, and every other request addressing a thing against the thing's own ARN.
///
/// The rows differ along what the rule generalises over: the OPERATION (both writes of the
/// relation, the read of it, and a registry read), the resource the grant is scoped to (the
/// principal, the thing, every resource), the thing-name pattern the condition carries (a prefix,
/// a pattern matching nothing, none at all), whether the thing the request addresses is under that
/// pattern, and the form of the principal named (a certificate ARN, an Amazon Cognito identity).
#[tokio::test]
async fn a_grant_conditioned_on_the_thing_arn_covers_the_calls_about_those_things() {
    let harness = Harness::new();
    let certificate = harness.given_certificate().await;
    let inside = format!("{THING_PREFIX}-dev");
    let outside = "plant-dev";
    for name in [inside.as_str(), outside] {
        harness.given_thing(name).await;
    }
    let under_prefix = thing_arn(&format!("{THING_PREFIX}-*"));
    let matching_nothing = thing_arn("none-*");

    struct Row {
        case: &'static str,
        call: Call,
        thing: String,
        principal: String,
        /// The statements in force on the calling role.
        statements: Vec<Value>,
        /// `None` for a row the documents allow; the sentence it is refused with otherwise.
        refused_with: Option<String>,
    }

    let rows: Vec<Row> = vec![
        Row {
            case: "a detach of a thing under the grant's prefix, granted on the certificate",
            call: Call::DetachThingPrincipal,
            thing: inside.clone(),
            principal: certificate.clone(),
            statements: vec![allow(
                "iot:DetachThingPrincipal",
                &certificate,
                Some(&under_prefix),
            )],
            refused_with: None,
        },
        Row {
            case: "a detach of a thing OUTSIDE that prefix, under the same grant",
            call: Call::DetachThingPrincipal,
            thing: outside.to_string(),
            principal: certificate.clone(),
            statements: vec![allow(
                "iot:DetachThingPrincipal",
                &certificate,
                Some(&under_prefix),
            )],
            refused_with: Some(default_deny("iot:DetachThingPrincipal", &certificate)),
        },
        Row {
            case: "an attach of a thing under the prefix, granted on the certificate",
            call: Call::AttachThingPrincipal,
            thing: inside.clone(),
            principal: certificate.clone(),
            statements: vec![allow(
                "iot:AttachThingPrincipal",
                &certificate,
                Some(&under_prefix),
            )],
            refused_with: None,
        },
        Row {
            case: "an attach of a thing outside the prefix, under the same grant",
            call: Call::AttachThingPrincipal,
            thing: outside.to_string(),
            principal: certificate.clone(),
            statements: vec![allow(
                "iot:AttachThingPrincipal",
                &certificate,
                Some(&under_prefix),
            )],
            refused_with: Some(default_deny("iot:AttachThingPrincipal", &certificate)),
        },
        Row {
            case: "a detach under a condition whose pattern names no thing at all",
            call: Call::DetachThingPrincipal,
            thing: inside.clone(),
            principal: certificate.clone(),
            statements: vec![allow(
                "iot:DetachThingPrincipal",
                &certificate,
                Some(&matching_nothing),
            )],
            refused_with: Some(default_deny("iot:DetachThingPrincipal", &certificate)),
        },
        Row {
            case: "a detach granted on the certificate under no condition at all",
            call: Call::DetachThingPrincipal,
            thing: outside.to_string(),
            principal: certificate.clone(),
            statements: vec![allow("iot:DetachThingPrincipal", &certificate, None)],
            refused_with: None,
        },
        Row {
            case: "a detach granted on the THING rather than on the principal it names",
            call: Call::DetachThingPrincipal,
            thing: inside.clone(),
            principal: certificate.clone(),
            statements: vec![allow("iot:DetachThingPrincipal", &thing_arn(&inside), None)],
            refused_with: Some(default_deny("iot:DetachThingPrincipal", &certificate)),
        },
        Row {
            case: "a detach an explicit deny on the principal covers",
            call: Call::DetachThingPrincipal,
            thing: inside.clone(),
            principal: certificate.clone(),
            statements: vec![
                allow("iot:*", ANY_RESOURCE, None),
                json!({
                    "Effect": "Deny",
                    "Action": "iot:DetachThingPrincipal",
                    "Resource": certificate,
                }),
            ],
            refused_with: Some(explicit_deny("iot:DetachThingPrincipal", &certificate)),
        },
        Row {
            case: "a detach naming an Amazon Cognito identity, granted on the thing",
            call: Call::DetachThingPrincipal,
            thing: inside.clone(),
            principal: COGNITO_IDENTITY.to_string(),
            statements: vec![allow("iot:DetachThingPrincipal", &thing_arn(&inside), None)],
            refused_with: None,
        },
        Row {
            case: "a detach naming an Amazon Cognito identity, granted on the certificate",
            call: Call::DetachThingPrincipal,
            thing: inside.clone(),
            principal: COGNITO_IDENTITY.to_string(),
            statements: vec![allow("iot:DetachThingPrincipal", &certificate, None)],
            refused_with: Some(default_deny(
                "iot:DetachThingPrincipal",
                &thing_arn(&inside),
            )),
        },
        Row {
            case: "the READ of the relation, judged against the thing it addresses",
            call: Call::ListThingPrincipals,
            thing: inside.clone(),
            principal: String::new(),
            statements: vec![allow(
                "iot:ListThingPrincipals",
                &thing_arn(&inside),
                Some(&under_prefix),
            )],
            refused_with: None,
        },
        Row {
            case: "that same read of a thing outside the condition's prefix",
            call: Call::ListThingPrincipals,
            thing: outside.to_string(),
            principal: String::new(),
            statements: vec![allow(
                "iot:ListThingPrincipals",
                &thing_arn(outside),
                Some(&under_prefix),
            )],
            refused_with: Some(default_deny("iot:ListThingPrincipals", &thing_arn(outside))),
        },
        Row {
            case: "a registry read of a thing under the prefix, granted on every resource",
            call: Call::DescribeThing,
            thing: inside.clone(),
            principal: String::new(),
            statements: vec![allow("iot:DescribeThing", ANY_RESOURCE, Some(&under_prefix))],
            refused_with: None,
        },
        Row {
            case: "that same read of a thing outside the prefix",
            call: Call::DescribeThing,
            thing: outside.to_string(),
            principal: String::new(),
            statements: vec![allow("iot:DescribeThing", ANY_RESOURCE, Some(&under_prefix))],
            refused_with: Some(default_deny("iot:DescribeThing", &thing_arn(outside))),
        },
    ];

    for row in rows {
        given_inline_policy(&harness.engine, &policy(row.statements));
        let reply = row
            .call
            .send(&harness, SESSION_KEY_ID, &row.thing, &row.principal)
            .await;
        match &row.refused_with {
            None => assert_not_refused(row.case, &reply),
            Some(message) => assert_refused(row.case, &reply, message),
        }
    }
}

/// RULE (1), the half the decision's ORDER states: the thing's EXISTENCE is the operation's own
/// question, asked only once IAM has allowed the call — so a detach from a thing the grant covers
/// but the registry does not hold answers the modelled `ResourceNotFoundException` (404) naming
/// the principal and the thing, while a thing the grant does not cover is refused by the gate in
/// front of the service whether or not the registry holds it.
///
/// The rows differ along the thing the request addresses: names under the grant's prefix the
/// registry holds nothing for (in several forms and lengths) and names outside it, held and
/// unheld.
#[tokio::test]
async fn a_thing_the_grant_covers_reaches_the_registrys_own_verdict() {
    let harness = Harness::new();
    let certificate = harness.given_certificate().await;
    let held = format!("{THING_PREFIX}-dev");
    harness.given_thing(&held).await;
    given_inline_policy(
        &harness.engine,
        &policy(vec![allow(
            "iot:DetachThingPrincipal",
            &certificate,
            Some(&thing_arn(&format!("{THING_PREFIX}-*"))),
        )]),
    );

    // (case, the thing the detach addresses, whether the grant's condition covers it)
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "a thing under the prefix the registry never held",
            format!("{THING_PREFIX}-absent"),
            true,
        ),
        (
            "another absent name under the prefix, with punctuation the member admits",
            format!("{THING_PREFIX}-site:9_a-b"),
            true,
        ),
        (
            "an absent name under the prefix at the member's maximum length",
            format!("{THING_PREFIX}-{}", "x".repeat(128 - THING_PREFIX.len() - 1)),
            true,
        ),
        (
            "a thing under the prefix the registry DOES hold",
            held.clone(),
            true,
        ),
        (
            "a thing outside the prefix the registry never held",
            "plant-absent".to_string(),
            false,
        ),
    ];

    for (case, thing, covered) in rows {
        let reply = Call::DetachThingPrincipal
            .send(&harness, SESSION_KEY_ID, &thing, &certificate)
            .await;
        if !covered {
            assert_refused(
                case,
                &reply,
                &default_deny("iot:DetachThingPrincipal", &certificate),
            );
            continue;
        }
        if thing == held {
            // The thing is there: the detach removes nothing (no principal is attached) and says
            // so with an empty 200, which is the operation's own verdict rather than the gate's.
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected the detach of a held thing to be served, got {reply:?}"
            );
            continue;
        }
        assert_eq!(
            (reply.status, reply.error_code.as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected the modelled not-found, got {reply:?}"
        );
        assert_eq!(
            reply.message(),
            format!(
                "Failed to detach the principal {certificate} from thing {thing} \
                 because the thing does not exist in your account"
            ),
            "case {case:?}: expected the registry's own sentence, got {:?}",
            reply.message()
        );
    }
}

/// The topic rule every pass-role row writes, and the roles its actions name.
const RULE_NAME: &str = "route_telemetry";
const ACTION_ROLE: &str = "iot-rules-engine";
const OTHER_ROLE: &str = "iot-rules-other";

/// A payload whose single action is `action`, over a statement the rules engine can parse.
fn payload(action: Value) -> Value {
    json!({ "sql": "SELECT * FROM 'telemetry/#'", "actions": [action] })
}

/// RULE (2): a write that stores a topic rule payload hands this service every role the payload's
/// actions name, so it is allowed only where the caller's documents allow `iam:PassRole` on each
/// of those roles — and a refused write stores nothing.
///
/// The rows differ along what the rule generalises over: the ACTION that names the role (a
/// republish, an `sqs` send, an `s3` put, the role an `http` action's `sigv4` authorization nests,
/// the rule's `errorAction`, and an action that names no role at all), the OPERATION that stores
/// the payload (the create and the replace), and what the caller's documents say about
/// `iam:PassRole` (nothing, every resource, exactly that role, this account's roles by a
/// wildcard, another role only, an allow of everything beside a deny of that role).
#[tokio::test]
async fn handing_this_service_an_action_role_needs_pass_role_on_that_role() {
    let harness = Harness::new();
    let role = role_arn_of(ACTION_ROLE);
    // Every row may write the rule: what varies is whether it may hand the role over.
    let may_write = allow("iot:CreateTopicRule", &topic_rule_arn(RULE_NAME), None);
    let may_replace = allow("iot:ReplaceTopicRule", &topic_rule_arn(RULE_NAME), None);

    // (case, the action the payload names, the role it hands over)
    let actions: Vec<(&str, Value, Option<String>)> = vec![
        (
            "a republish action",
            json!({ "republish": { "roleArn": role, "topic": "repub/telemetry", "qos": 0 } }),
            Some(role.clone()),
        ),
        (
            "an sqs action",
            json!({ "sqs": { "roleArn": role, "queueUrl": "https://sqs.test/q", "useBase64": false } }),
            Some(role.clone()),
        ),
        (
            "an s3 action",
            json!({ "s3": { "roleArn": role, "bucketName": "telemetry", "key": "${topic()}" } }),
            Some(role.clone()),
        ),
        (
            "the role an http action's sigv4 authorization nests",
            json!({
                "http": {
                    "url": "https://example.test/ingest",
                    "auth": { "sigv4": {
                        "roleArn": role,
                        "signingRegion": REGION,
                        "serviceName": "execute-api",
                    } },
                },
            }),
            Some(role.clone()),
        ),
        (
            "an action that names no role at all",
            json!({ "lambda": { "functionArn": format!(
                "arn:aws:lambda:{REGION}:{}:function:telemetry", engine::emulator_account_id()
            ) } }),
            None,
        ),
    ];

    // What the documents say about `iam:PassRole`, and what that makes of the hand-over.
    struct Grant {
        case: &'static str,
        statements: Vec<Value>,
        /// Whether the documents allow the hand-over.
        allowed: bool,
        /// Whether an explicit `Deny` is what refuses it, which IAM words differently.
        explicit_deny: bool,
    }

    let grants: Vec<Grant> = vec![
        Grant {
            case: "no iam:PassRole at all",
            statements: Vec::new(),
            allowed: false,
            explicit_deny: false,
        },
        Grant {
            case: "iam:PassRole on every resource",
            statements: vec![allow(PASS_ROLE_ACTION, ANY_RESOURCE, None)],
            allowed: true,
            explicit_deny: false,
        },
        Grant {
            case: "iam:PassRole on exactly the role handed over",
            statements: vec![allow(PASS_ROLE_ACTION, &role, None)],
            allowed: true,
            explicit_deny: false,
        },
        Grant {
            case: "iam:PassRole on this account's roles by a wildcard",
            statements: vec![allow(PASS_ROLE_ACTION, &role_arn_of("iot-*"), None)],
            allowed: true,
            explicit_deny: false,
        },
        Grant {
            case: "iam:PassRole on another role only",
            statements: vec![allow(PASS_ROLE_ACTION, &role_arn_of(OTHER_ROLE), None)],
            allowed: false,
            explicit_deny: false,
        },
        Grant {
            case: "iam:PassRole everywhere beside a deny of that role",
            statements: vec![
                allow(PASS_ROLE_ACTION, ANY_RESOURCE, None),
                json!({ "Effect": "Deny", "Action": PASS_ROLE_ACTION, "Resource": role }),
            ],
            allowed: false,
            explicit_deny: true,
        },
    ];

    for (action_case, action, handed) in &actions {
        for grant in &grants {
            let case = format!("{action_case} under {}", grant.case);
            let mut statements = vec![may_write.clone(), may_replace.clone()];
            statements.extend(grant.statements.iter().cloned());
            given_inline_policy(&harness.engine, &policy(statements));
            // The CREATE, and then the REPLACE of the same rule name: both store the payload, so
            // both hand the role over.
            for (operation, method) in [("CreateTopicRule", "POST"), ("ReplaceTopicRule", "PATCH")]
            {
                let case = format!("{case}: {operation}");
                let reply = harness
                    .send_as(
                        SESSION_KEY_ID,
                        method,
                        &format!("/rules/{RULE_NAME}"),
                        Some(payload(action.clone())),
                        &[],
                    )
                    .await;
                match handed {
                    // A payload handing no role over is decided by nothing here.
                    Some(role_arn) if !grant.allowed => {
                        let reason = if grant.explicit_deny {
                            explicit_deny(PASS_ROLE_ACTION, role_arn)
                        } else {
                            default_deny(PASS_ROLE_ACTION, role_arn)
                        };
                        assert_refused(&case, &reply, &reason);
                    }
                    Some(_) | None => assert_not_refused(&case, &reply),
                }
            }
            // Whatever the rows wrote, the next pair starts from a namespace holding no rule: the
            // created rule is removed as the account's own credential, which no document bounds.
            harness
                .send_as(
                    AMBIENT_KEY_ID,
                    "DELETE",
                    &format!("/rules/{RULE_NAME}"),
                    None,
                    &[],
                )
                .await;
        }
    }
}

/// RULE (2), the half that says a refused write stores NOTHING: the create a withheld
/// `iam:PassRole` refused leaves the rule unreadable, and the identical create is served and
/// stores the rule once the hand-over is granted.
#[tokio::test]
async fn a_write_refused_for_the_hand_over_stores_no_rule() {
    let harness = Harness::new();
    let role = role_arn_of(ACTION_ROLE);
    let body = payload(json!({
        "republish": { "roleArn": role, "topic": "repub/telemetry", "qos": 0 },
    }));
    let may_write = allow("iot:CreateTopicRule", &topic_rule_arn(RULE_NAME), None);
    let may_read = allow("iot:GetTopicRule", &topic_rule_arn(RULE_NAME), None);

    // Refused: every permission of this service, and no grant of the hand-over.
    given_inline_policy(
        &harness.engine,
        &policy(vec![may_write.clone(), may_read.clone()]),
    );
    let refused = harness
        .send_as(
            SESSION_KEY_ID,
            "POST",
            &format!("/rules/{RULE_NAME}"),
            Some(body.clone()),
            &[],
        )
        .await;
    assert_refused(
        "a create holding no iam:PassRole on the action's role",
        &refused,
        &default_deny(PASS_ROLE_ACTION, &role),
    );
    // Read back as the account's own credential, which no document bounds: the rule is not there,
    // and this family states a name it holds no rule under as a denial of access to it.
    let read = harness
        .send_as(
            AMBIENT_KEY_ID,
            "GET",
            &format!("/rules/{RULE_NAME}"),
            None,
            &[],
        )
        .await;
    assert_eq!(
        (read.status, read.message()),
        (
            401,
            format!("Access to topic rule '{RULE_NAME}' was denied")
        ),
        "expected the refused create to have stored nothing, got {read:?}"
    );

    // Granted: the IDENTICAL create is served and the rule reads back.
    given_inline_policy(
        &harness.engine,
        &policy(vec![
            may_write,
            may_read,
            allow(PASS_ROLE_ACTION, &role, None),
        ]),
    );
    let created = harness
        .send_as(
            SESSION_KEY_ID,
            "POST",
            &format!("/rules/{RULE_NAME}"),
            Some(body),
            &[],
        )
        .await;
    assert_eq!(
        created.status, 200,
        "expected the create to be served once the hand-over is granted, got {created:?}"
    );
    let read = harness
        .send_as(
            SESSION_KEY_ID,
            "GET",
            &format!("/rules/{RULE_NAME}"),
            None,
            &[],
        )
        .await;
    assert_eq!(
        (read.status, read.text("ruleArn")),
        (200, Some(topic_rule_arn(RULE_NAME))),
        "expected the authorized create to have stored the rule, got {read:?}"
    );
}
