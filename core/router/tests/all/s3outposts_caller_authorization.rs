// SPDX-License-Identifier: CC0-1.0

//! Who may call S3 on Outposts, asked of the assembled emulator.
//!
//! RULE: AWS decides a request at the IAM layer, ahead of the service, so a call of this
//! service is served only where the documents in force on the principal its SigV4 credential
//! names allow `s3-outposts:<OperationName>` on the resource the request addresses — the
//! caller's identity-based policies, the permissions boundary that caps them and the session
//! policies its mint scoped it with, each read with the conditions they state; every other
//! call is refused `AccessDeniedException` at HTTP 403 and performs nothing.
//!
//! Three crates have to agree for that to hold — IAM holds the role, its documents and its
//! ceiling, STS mints the session credential, attaches its tags and names the principal a
//! refusal blames, and the service takes the decision before its handler reads or writes
//! anything — so the suite lives here rather than in one of them.
//!
//! What the rows span:
//!
//! * the DOCUMENT that decided: an identity-based policy, a permissions boundary, a session
//!   policy — each by an explicit `Deny` and by withholding a grant;
//! * the CONDITION a grant states: a clause over the calling principal's own tags, with the
//!   session carrying the value it requires, another value, and no value at all;
//! * the RESOURCE a grant names: every resource, and one Outpost's endpoints crossed with a
//!   call addressing that Outpost and one addressing another;
//! * the OPERATION: every one this service publishes (`smithy_query(query="digest")`: five),
//!   so an operation left outside the decision is caught whether it reads or writes.
//!
//! The two refusal WORDINGS are part of the rule: an explicit deny names the principal, the
//! action, the resource the request addressed and the document that carried the deny, and
//! every implicit deny names the principal alone.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{form_encode, opt_element};

/// The Region every request of this suite is signed for, and the home Region of the Outposts
/// the fixture provisions.
const REGION: &str = "us-east-1";

/// The account this emulator serves, which every ARN and every session ARN carries.
const ACCOUNT: &str = ::engine::EMULATOR_ACCOUNT_ID;

/// This service's SigV4 signing name, which routes a request to it, and its IAM action
/// namespace (`smithy_query(query="service_info")`: `sigv4Name` / `arnNamespace`).
const S3_OUTPOSTS: &str = "s3-outposts";

/// The status and wire code AWS refuses a call IAM does not permit with
/// (`AccessDeniedException`, "Access was denied for this action", among this service's common
/// errors).
const ACCESS_DENIED_STATUS: u16 = 403;

/// See [`ACCESS_DENIED_STATUS`].
const ACCESS_DENIED: &str = "AccessDeniedException";

/// An Outpost of the calling account, of `OutpostId`'s `op-[a-f0-9]{17}` branch.
const OWNED_OUTPOST: &str = "op-0a1b2c3d4e5f60718";

/// An Outpost another account has shared with the caller — the kind `ListSharedEndpoints`
/// reports endpoints for.
const SHARED_OUTPOST: &str = "op-2c3d4e5f607182930";

/// The account that shares [`SHARED_OUTPOST`]: a synthetic, non-routable placeholder in the
/// same all-zero family as the account this emulator serves.
const SHARING_ACCOUNT: &str = "000000000001";

/// A well-formed `EndpointId` (`^[a-zA-Z0-9]{19}$`) this emulator never issued, for the rows
/// that show an authorized call reaches the handler.
const NEVER_ISSUED_ENDPOINT: &str = "A1B2C3D4E5F6G7H8I9J";

/// The S3 capacity the fixture's Outposts carry, in bytes.
const CAPACITY: i64 = 48 * 1024 * 1024 * 1024 * 1024;

/// The tag key the conditioned rows gate a grant on, and the value that satisfies it.
const TEAM_TAG: &str = "team";

/// See [`TEAM_TAG`].
const TEAM_VALUE: &str = "payments";

/// The emulator as it is ASSEMBLED, on one engine, holding one Outpost of the caller's own and
/// one another account shared with it.
///
/// An Outpost is hardware nothing in this API provisions, so the inventory is stood up through
/// that service's own provisioning seam — the same seam `S3_OUTPOSTS_PROVISIONED_OUTPOSTS`
/// reaches in a running emulator — and every answer below is still computed by a handler from
/// those records.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    {
        let state = service_com_amazonaws_s3outposts_s3outposts::state::service_state(&*engine)
            .expect("the engine bears S3 on Outposts' state");
        let mut store = state.lock();
        for (outpost_id, owner) in [(OWNED_OUTPOST, ACCOUNT), (SHARED_OUTPOST, SHARING_ACCOUNT)] {
            store.provision_outpost(
                service_com_amazonaws_s3outposts_s3outposts::state::OutpostRecord::provisioned(
                    outpost_id, owner, CAPACITY, REGION,
                )
                .expect("the fixture's Outposts are provisionable"),
            );
        }
    }
    let mut router = aws_emulator_router::build_router(engine);
    // The signature itself is not what this suite is about, as in every other suite of this
    // crate: the credential scope routes the request and the access key id names the caller.
    router.set_request_authentication(false);
    router
}

/// A SigV4 `Authorization` header presenting `access_key_id`, scoped to `signing_name`.
fn authorization(access_key_id: &str, signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// One `awsQuery` call of `service`, made as the account's own credential: the status and the
/// XML body.
async fn query(
    router: &MultiServiceRouter,
    service: &str,
    version: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{service}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// One call of this service's `restJson1` wire, signed as `access_key_id`.
async fn call_as(
    router: &MultiServiceRouter,
    access_key_id: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("{S3_OUTPOSTS}.{REGION}.amazonaws.com"))
        .header("authorization", authorization(access_key_id, S3_OUTPOSTS));
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let answered = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    (status, answered)
}

/// The trust policy a role of this suite carries: this account's own principals may assume it
/// AND tag the session they mint — "an administrator must grant you the permissions necessary
/// to pass session tags" (`AssumeRole`).
fn trust_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": format!("arn:aws:iam::{ACCOUNT}:root")},
            "Action": ["sts:AssumeRole", "sts:TagSession"],
        }],
    })
    .to_string()
}

/// A policy document holding `statements`.
fn document(statements: Value) -> String {
    json!({"Version": "2012-10-17", "Statement": statements}).to_string()
}

/// One `Allow` of `actions` over `resource`, optionally under `condition`.
fn allow(actions: Value, resource: &str, condition: Option<Value>) -> Value {
    let mut statement = json!({"Effect": "Allow", "Action": actions, "Resource": resource});
    if let Some(condition) = condition {
        statement["Condition"] = condition;
    }
    statement
}

/// One `Deny` of `actions` over every resource.
fn deny(actions: Value) -> Value {
    json!({"Effect": "Deny", "Action": actions, "Resource": "*"})
}

/// A clause comparing the calling principal's tag [`TEAM_TAG`] to `value`:
/// `aws:PrincipalTag/<key>` holds "the tag attached to the principal making the request" (AWS
/// General Reference, *Global condition context keys*).
fn team_tag_is(value: &str) -> Value {
    json!({"StringEquals": {format!("aws:PrincipalTag/{TEAM_TAG}"): value}})
}

/// The endpoint ARN family of this account in this Region, as `EndpointArn`'s own pattern
/// writes one: what a call of this service is authorized against, with `*` in each position the
/// request does not name.
fn addressed(outpost_id: &str, endpoint_id: &str) -> String {
    format!("arn:aws:{S3_OUTPOSTS}:{REGION}:{ACCOUNT}:outpost/{outpost_id}/endpoint/{endpoint_id}")
}

/// The credential a row calls with: the access key id it signs with, and the principal
/// `sts:GetCallerIdentity` reports for it, which a refusal must name.
struct Session {
    access_key_id: String,
    principal: String,
}

/// What a row stands a session up with: the role's own documents, the ceiling attached to it,
/// the scope its mint passed, and the tags the mint attached.
#[derive(Default)]
struct Setup {
    identity: Option<Value>,
    boundary: Option<Value>,
    session_policy: Option<Value>,
    session_tags: &'static [(&'static str, &'static str)],
}

/// Create the role `role_name` with the documents `setup` describes and assume it, answering
/// the session to call with.
async fn session_of(
    router: &MultiServiceRouter,
    case: &str,
    role_name: &str,
    setup: &Setup,
) -> Session {
    let (status, created) = query(
        router,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", role_name),
            ("AssumeRolePolicyDocument", &trust_policy()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole({role_name:?}) must succeed, got {status} with {created}"
    );
    if let Some(identity) = &setup.identity {
        let (status, put) = query(
            router,
            "iam",
            "2010-05-08",
            "PutRolePolicy",
            &[
                ("RoleName", role_name),
                ("PolicyName", "what-the-role-may-do"),
                ("PolicyDocument", &document(identity.clone())),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: PutRolePolicy must succeed, got {status} with {put}"
        );
    }
    if let Some(boundary) = &setup.boundary {
        // A permissions boundary is attached as a MANAGED policy ("the ARN of the managed
        // policy that is used to set the permissions boundary",
        // `AttachedPermissionsBoundary$PermissionsBoundaryArn`).
        let (status, policy) = query(
            router,
            "iam",
            "2010-05-08",
            "CreatePolicy",
            &[
                ("PolicyName", &format!("{role_name}-ceiling")),
                ("PolicyDocument", &document(boundary.clone())),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreatePolicy must succeed, got {status} with {policy}"
        );
        let boundary_arn = opt_element(&policy, "Arn")
            .unwrap_or_else(|| panic!("case {case:?}: CreatePolicy answered no ARN: {policy}"));
        let (status, attached) = query(
            router,
            "iam",
            "2010-05-08",
            "PutRolePermissionsBoundary",
            &[
                ("RoleName", role_name),
                ("PermissionsBoundary", &boundary_arn),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: PutRolePermissionsBoundary must succeed, got {status} with {attached}"
        );
    }
    let mut members: Vec<(String, String)> = vec![
        (
            "RoleArn".to_string(),
            format!("arn:aws:iam::{ACCOUNT}:role/{role_name}"),
        ),
        ("RoleSessionName".to_string(), format!("{role_name}-session")),
    ];
    if let Some(session_policy) = &setup.session_policy {
        members.push(("Policy".to_string(), document(session_policy.clone())));
    }
    for (position, (key, value)) in setup.session_tags.iter().enumerate() {
        let member = position + 1;
        members.push((format!("Tags.member.{member}.Key"), (*key).to_string()));
        members.push((format!("Tags.member.{member}.Value"), (*value).to_string()));
    }
    let borrowed: Vec<(&str, &str)> = members
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    let (status, assumed) = query(router, "sts", "2011-06-15", "AssumeRole", &borrowed).await;
    assert_eq!(
        status, 200,
        "case {case:?}: AssumeRole must succeed, got {status} with {assumed}"
    );
    Session {
        access_key_id: opt_element(&assumed, "AccessKeyId")
            .unwrap_or_else(|| panic!("case {case:?}: AssumeRole answered no key: {assumed}")),
        principal: opt_element(&assumed, "Arn")
            .unwrap_or_else(|| panic!("case {case:?}: AssumeRole answered no ARN: {assumed}")),
    }
}

/// What a row expects of one call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expect {
    /// The documents in force allow it, so the service answers it.
    Served,
    /// HTTP 403 `AccessDeniedException` naming the principal, the action, the resource the
    /// request addressed and the document whose explicit `Deny` refused the call — the clause
    /// carried here.
    ExplicitDeny(&'static str),
    /// HTTP 403 `AccessDeniedException` naming the principal alone: no grant in force covers
    /// the call.
    NotPermitted,
}

/// One call a row drives: the operation it names, the request that addresses it, the resource
/// that request addresses, and what the documents in force must make of it.
struct Probe {
    operation: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    resource: String,
    expected: Expect,
}

/// Drive one call signed by `session` and assert what the probe requires of it, refusal
/// wording included.
async fn assert_call(router: &MultiServiceRouter, case: &str, session: &Session, probe: Probe) {
    let Probe {
        operation,
        method,
        uri,
        body,
        resource,
        expected,
    } = probe;
    let (status, answered) = call_as(router, &session.access_key_id, method, &uri, body).await;
    let code = answered["__type"].as_str().unwrap_or_default();
    let message = answered["Message"]
        .as_str()
        .or_else(|| answered["message"].as_str())
        .unwrap_or_default();
    if expected == Expect::Served {
        assert!(
            status != ACCESS_DENIED_STATUS && code != ACCESS_DENIED,
            "case {case:?} / {operation}: expected the call to be authorized, got {status} \
             {answered:?}"
        );
        return;
    }
    assert_eq!(
        (status, code),
        (ACCESS_DENIED_STATUS, ACCESS_DENIED),
        "case {case:?} / {operation}: expected {ACCESS_DENIED_STATUS} {ACCESS_DENIED}, got \
         {status} {answered:?}"
    );
    let action = format!("{S3_OUTPOSTS}:{operation}");    let wanted = match expected {
        Expect::Served => unreachable!("answered above"),
        Expect::ExplicitDeny(clause) => format!(
            "User: {} is not authorized to perform: {action} on resource: {resource} {clause}",
            session.principal
        ),
        Expect::NotPermitted => format!(
            "User: {} is not authorized to perform this operation",
            session.principal
        ),
    };
    assert_eq!(
        message, wanted,
        "case {case:?} / {operation}: expected {wanted:?}, got {message:?}"
    );
}

/// One row: the documents in force on the session, and what each of the two account-wide
/// listings then answers.
struct Row {
    case: &'static str,
    role: &'static str,
    setup: Setup,
    list_endpoints: Expect,
    list_outposts: Expect,
}

/// RULE: a call of S3 on Outposts is served only where the documents in force on the calling
/// credential — its identity-based policies, the permissions boundary that caps them and the
/// session policies its mint scoped it with, each read with the conditions they state — allow
/// the action on the resource the request addresses; an explicit `Deny` among them refuses it
/// whatever the others allow, and every other call is refused with HTTP 403
/// `AccessDeniedException`.
#[tokio::test]
async fn every_document_in_force_decides_an_s3_outposts_call() {
    let both = json!(["s3-outposts:ListEndpoints", "s3-outposts:ListOutpostsWithS3"]);
    let rows = vec![
        Row {
            case: "an explicit deny beside the allow",
            role: "s3outposts-explicit-deny",
            setup: Setup {
                identity: Some(json!([
                    allow(both.clone(), "*", None),
                    deny(json!("s3-outposts:ListEndpoints")),
                ])),
                ..Setup::default()
            },
            list_endpoints: Expect::ExplicitDeny("with an explicit deny in an identity-based policy"),
            list_outposts: Expect::Served,
        },
        Row {
            case: "a permissions boundary allowing only the inventory call",
            role: "s3outposts-bounded",
            setup: Setup {
                identity: Some(json!([allow(both.clone(), "*", None)])),
                boundary: Some(json!([allow(
                    json!("s3-outposts:ListOutpostsWithS3"),
                    "*",
                    None
                )])),
                ..Setup::default()
            },
            list_endpoints: Expect::NotPermitted,
            list_outposts: Expect::Served,
        },
        Row {
            case: "a session policy allowing only the inventory call",
            role: "s3outposts-scoped-session",
            setup: Setup {
                identity: Some(json!([allow(both.clone(), "*", None)])),
                session_policy: Some(json!([allow(
                    json!("s3-outposts:ListOutpostsWithS3"),
                    "*",
                    None
                )])),
                ..Setup::default()
            },
            list_endpoints: Expect::NotPermitted,
            list_outposts: Expect::Served,
        },
        Row {
            case: "a grant conditioned on a session tag the session carries",
            role: "s3outposts-tag-matched",
            setup: Setup {
                identity: Some(json!([allow(
                    json!("s3-outposts:ListOutpostsWithS3"),
                    "*",
                    Some(team_tag_is(TEAM_VALUE))
                )])),
                session_tags: &[(TEAM_TAG, TEAM_VALUE)],
                ..Setup::default()
            },
            list_endpoints: Expect::NotPermitted,
            list_outposts: Expect::Served,
        },
        Row {
            case: "that same grant with another value for the tag",
            role: "s3outposts-tag-mismatched",
            setup: Setup {
                identity: Some(json!([allow(
                    json!("s3-outposts:ListOutpostsWithS3"),
                    "*",
                    Some(team_tag_is(TEAM_VALUE))
                )])),
                session_tags: &[(TEAM_TAG, "logistics")],
                ..Setup::default()
            },
            list_endpoints: Expect::NotPermitted,
            list_outposts: Expect::NotPermitted,
        },
        Row {
            case: "that same grant with the tag absent altogether",
            role: "s3outposts-tag-absent",
            setup: Setup {
                identity: Some(json!([allow(
                    json!("s3-outposts:ListOutpostsWithS3"),
                    "*",
                    Some(team_tag_is(TEAM_VALUE))
                )])),
                ..Setup::default()
            },
            list_endpoints: Expect::NotPermitted,
            list_outposts: Expect::NotPermitted,
        },
        Row {
            case: "no document naming this service's actions at all",
            role: "s3outposts-unentitled",
            setup: Setup {
                identity: Some(json!([allow(json!("s3:GetObject"), "*", None)])),
                ..Setup::default()
            },
            list_endpoints: Expect::NotPermitted,
            list_outposts: Expect::NotPermitted,
        },
        Row {
            case: "a grant of every action of this service",
            role: "s3outposts-entitled",
            setup: Setup {
                identity: Some(json!([allow(json!("s3-outposts:*"), "*", None)])),
                ..Setup::default()
            },
            list_endpoints: Expect::Served,
            list_outposts: Expect::Served,
        },
        Row {
            case: "an explicit deny in the session policy",
            role: "s3outposts-session-deny",
            setup: Setup {
                identity: Some(json!([allow(json!("s3-outposts:*"), "*", None)])),
                session_policy: Some(json!([
                    allow(json!("s3-outposts:*"), "*", None),
                    deny(json!("s3-outposts:ListEndpoints")),
                ])),
                ..Setup::default()
            },
            list_endpoints: Expect::ExplicitDeny("with an explicit deny in a session policy"),
            list_outposts: Expect::Served,
        },
        Row {
            case: "an explicit deny in the permissions boundary",
            role: "s3outposts-boundary-deny",
            setup: Setup {
                identity: Some(json!([allow(json!("s3-outposts:*"), "*", None)])),
                boundary: Some(json!([
                    allow(json!("s3-outposts:*"), "*", None),
                    deny(json!("s3-outposts:ListEndpoints")),
                ])),
                ..Setup::default()
            },
            list_endpoints: Expect::ExplicitDeny("with an explicit deny in a permissions boundary"),
            list_outposts: Expect::Served,
        },
    ];

    let router = emulator();
    for row in &rows {
        let session = session_of(&router, row.case, row.role, &row.setup).await;
        assert_call(
            &router,
            row.case,
            &session,
            Probe {
                operation: "ListEndpoints",
                method: "GET",
                uri: "/S3Outposts/ListEndpoints?maxResults=100".to_string(),
                body: None,
                // A listing of the account's own endpoints is scoped by the account rather
                // than by one Outpost, so it addresses every endpoint of every Outpost.
                resource: addressed("*", "*"),
                expected: row.list_endpoints,
            },
        )
        .await;
        assert_call(
            &router,
            row.case,
            &session,
            Probe {
                operation: "ListOutpostsWithS3",
                method: "GET",
                uri: "/S3Outposts/ListOutpostsWithS3?maxResults=100".to_string(),
                body: None,
                // The inventory call reports the account's Outposts rather than a resource of
                // this service, and its published action carries no resource type, so it is
                // judged against IAM's own resource wildcard.
                resource: "*".to_string(),
                expected: row.list_outposts,
            },
        )
        .await;
    }
}

/// RULE (the same one, over the rest of the surface): every operation of this service is
/// authorized against the resource the REQUEST addresses, so a grant written over one Outpost's
/// endpoints serves the calls that address that Outpost and refuses the calls that address
/// another — and a call the grant covers reaches the handler, whose own answer about what the
/// request named is what the caller then meets.
#[tokio::test]
async fn each_s3_outposts_operation_is_authorized_against_what_it_addresses() {
    let router = emulator();
    let case = "a grant over one Outpost's endpoints";
    let session = session_of(
        &router,
        case,
        "s3outposts-one-outpost",
        &Setup {
            identity: Some(json!([allow(
                json!([
                    "s3-outposts:CreateEndpoint",
                    "s3-outposts:DeleteEndpoint",
                    "s3-outposts:ListSharedEndpoints",
                ]),
                &addressed(SHARED_OUTPOST, "*"),
                None,
            )])),
            ..Setup::default()
        },
    )
    .await;

    let create = |outpost_id: &str| {
        json!({
            "OutpostId": outpost_id,
            "SubnetId": "subnet-0a1b2c3d4e5f60718",
            "SecurityGroupId": "sg-0a1b2c3d4e5f60718",
        })
    };
    let shared_listing =
        format!("/S3Outposts/ListSharedEndpoints?outpostId={SHARED_OUTPOST}&maxResults=100");
    let shared_delete = format!(
        "/S3Outposts/DeleteEndpoint?outpostId={SHARED_OUTPOST}&endpointId={NEVER_ISSUED_ENDPOINT}"
    );

    for probe in [
        Probe {
            operation: "ListSharedEndpoints",
            method: "GET",
            uri: shared_listing.clone(),
            body: None,
            resource: addressed(SHARED_OUTPOST, "*"),
            expected: Expect::Served,
        },
        Probe {
            operation: "ListSharedEndpoints",
            method: "GET",
            uri: format!(
                "/S3Outposts/ListSharedEndpoints?outpostId={OWNED_OUTPOST}&maxResults=100"
            ),
            body: None,
            resource: addressed(OWNED_OUTPOST, "*"),
            expected: Expect::NotPermitted,
        },
        Probe {
            operation: "CreateEndpoint",
            method: "POST",
            uri: "/S3Outposts/CreateEndpoint".to_string(),
            body: Some(create(SHARED_OUTPOST)),
            resource: addressed(SHARED_OUTPOST, "*"),
            expected: Expect::Served,
        },
        Probe {
            operation: "CreateEndpoint",
            method: "POST",
            uri: "/S3Outposts/CreateEndpoint".to_string(),
            body: Some(create(OWNED_OUTPOST)),
            resource: addressed(OWNED_OUTPOST, "*"),
            expected: Expect::NotPermitted,
        },
        Probe {
            operation: "DeleteEndpoint",
            method: "DELETE",
            uri: shared_delete.clone(),
            body: None,
            resource: addressed(SHARED_OUTPOST, NEVER_ISSUED_ENDPOINT),
            expected: Expect::Served,
        },
        Probe {
            operation: "DeleteEndpoint",
            method: "DELETE",
            uri: format!(
                "/S3Outposts/DeleteEndpoint?outpostId={OWNED_OUTPOST}&\
                 endpointId={NEVER_ISSUED_ENDPOINT}"
            ),
            body: None,
            resource: addressed(OWNED_OUTPOST, NEVER_ISSUED_ENDPOINT),
            expected: Expect::NotPermitted,
        },
        Probe {
            operation: "ListEndpoints",
            method: "GET",
            uri: "/S3Outposts/ListEndpoints?maxResults=100".to_string(),
            body: None,
            resource: addressed("*", "*"),
            expected: Expect::NotPermitted,
        },
        Probe {
            operation: "ListOutpostsWithS3",
            method: "GET",
            uri: "/S3Outposts/ListOutpostsWithS3?maxResults=100".to_string(),
            body: None,
            resource: "*".to_string(),
            expected: Expect::NotPermitted,
        },
    ] {
        assert_call(&router, case, &session, probe).await;
    }

    // The endpoint the authorized create minted is reported by the Outpost-scoped listing the
    // same grant covers — so an authorized call did the work, not just pass the gate.
    let (status, listed) = call_as(&router, &session.access_key_id, "GET", &shared_listing, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the authorized listing must be served, got {status} {listed:?}"
    );
    let reported = listed["Endpoints"].as_array().map_or(0, Vec::len);
    assert_eq!(
        reported, 1,
        "case {case:?}: expected the created endpoint to be reported once, got {listed:?}"
    );

    // And the authorized delete of an endpoint that was never issued is answered by the
    // handler's own modelled 404, which is what shows the gate let the call through.
    let (status, deleted) =
        call_as(&router, &session.access_key_id, "DELETE", &shared_delete, None).await;
    assert_eq!(
        (status, deleted["__type"].as_str().unwrap_or_default()),
        (404, "ResourceNotFoundException"),
        "case {case:?}: an authorized call reaches the handler, got {status} {deleted:?}"
    );
}
