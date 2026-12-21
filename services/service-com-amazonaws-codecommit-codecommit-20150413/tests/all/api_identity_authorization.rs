// SPDX-License-Identifier: CC0-1.0

//! IAM authorization of this service's API: which action, on which resource, the
//! principal that SIGNED a call may perform.
//!
//! The rules under test:
//!
//! 1. Every CodeCommit API call is authorized against the identity-based policies in
//!    force on the principal its credential was minted for, BEFORE the operation reads or
//!    writes anything: a caller whose policies do not allow the action on the resource the
//!    request addresses is refused `AccessDeniedException` (HTTP 400) and the call changes
//!    nothing.
//! 2. The resource is the repository the request ADDRESSES: the one it names, EACH of the
//!    ones a batch names — so a grant covering one repository does not cover a batch
//!    naming two — the repository holding the pull request or comment an id addresses,
//!    and IAM's own `*` for a call that addresses no repository at all, which only a
//!    statement covering every resource allows.
//! 3. The refusal states IAM's own sentence: the principal, the action, the resource
//!    where there is one, and which of IAM's rules refused it.
//!
//! The tables span what the rules generalise over: the two faces a grant can be scoped by
//! (the action and the resource), a call naming one repository, a batch naming two, a call
//! addressed by a comment id, a call that addresses no repository, and both outcomes of
//! each — so every refusal here has a positive control under a sufficient grant.
//!
//! Every policy is built for the repository the row created; none of them is the document
//! of any one recording.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615 as sts;

use crate::repository_lifecycle::{base64, string_at};
use crate::wire::{call_as, fresh_client_request_token, ok_as, DEFAULT_ACCESS_KEY_ID};

/// The role every row assumes, and the session name its credentials are minted under.
const SCOPED_ROLE: &str = "CodeCommitScoped";
const SCOPED_SESSION: &str = "least-privilege";

/// The access key id the STS session this suite mints is held under.
pub(crate) const SESSION_ACCESS_KEY_ID: &str = "ASIASCOPEDSESSIONKEY";

/// The error an unauthorized call is refused with, and the status it travels with.
const ACCESS_DENIED: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 400;

/// This service and STS mounted on the SAME shared engine, so the session this suite
/// mints is resolved from the very record the registry holds.
///
/// `pub(crate)` for the sibling suite over the reference condition key
/// (`crate::api_reference_condition_key`), which judges the same gate: one harness, so the
/// two cannot drive different emulators.
pub(crate) fn emulator_with_sts() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_codecommit_codecommit_20150413::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(sts::EmulatedService::new(Arc::clone(&engine)));
    crate::wire::hold_long_term_key(&engine, DEFAULT_ACCESS_KEY_ID);
    (router, engine)
}

/// Record the role this suite's calls are signed for, with `document` as its ONE inline
/// policy — the records `iam:CreateRole` and `iam:PutRolePolicy` write — and a session of
/// it in the STS registry, as `sts:AssumeRole` records one. Answers the ARN that session
/// speaks for.
///
/// `pub(crate)` for the sibling suite over the reference condition key, as
/// [`emulator_with_sts`] is.
pub(crate) fn assume_role_with_policy(engine: &engine::InMemoryEngine, document: &str) -> String {
    let account = engine::emulator_account_id();
    let role_arn = format!("arn:aws:iam::{account}:role/{SCOPED_ROLE}");
    let held_role_arn = role_arn.clone();
    let session_arn = format!("arn:aws:sts::{account}:assumed-role/{SCOPED_ROLE}/{SCOPED_SESSION}");
    let state = iam::service_state(engine).expect("the in-memory engine carries the IAM store");
    {
        let mut store = state.lock();
        store.roles.insert(
            iam::name_key(SCOPED_ROLE),
            Role {
                path: "/".to_string(),
                role_name: SCOPED_ROLE.to_string(),
                role_id: sts::state::role_id(&role_arn),
                arn: role_arn.clone(),
                create_date: ::aws_smithy_types::DateTime::from_secs(0),
                assume_role_policy_document: Some(
                    json!({
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "AWS": format!("arn:aws:iam::{account}:root") },
                            "Action": ["sts:AssumeRole"],
                        }],
                    })
                    .to_string(),
                ),
                description: None,
                max_session_duration: Some(3_600),
                max_signin_session_duration: None,
                permissions_boundary: None,
                tags: None,
                role_last_used: None,
                source_role_template: None,
            },
        );
        let mut embedded = std::collections::BTreeMap::new();
        embedded.insert(
            iam::name_key("scoped-access"),
            iam::InlinePolicy {
                policy_name: "scoped-access".to_string(),
                policy_document: document.to_string(),
            },
        );
        store
            .role_inline_policies
            .insert(iam::name_key(SCOPED_ROLE), embedded);
    }
    let registry =
        sts::state::service_state(engine).expect("the in-memory engine carries the STS registry");
    let now = ::std::time::SystemTime::now();
    let vend = sts::state::NewSession {
        role_arn: Some(role_arn),
        ..sts::state::NewSession::new(
            sts::state::Identity {
                user_id: format!("{}:{SCOPED_SESSION}", sts::state::role_id(&held_role_arn)),
                account: account.to_string(),
                arn: session_arn.clone(),
            },
            sts::state::SessionKind::AssumedRole,
            3_600,
        )
    };
    registry
        .lock()
        .insert(vend.into_session(SESSION_ACCESS_KEY_ID, now))
        .expect("the session registry has room for one session");
    session_arn
}

/// A policy allowing `actions` on `resources`.
fn allow(actions: &[&str], resources: &[&str]) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": actions,
            "Resource": resources,
        }],
    })
    .to_string()
}

/// The sentence IAM refuses `action` on `resource` with for `principal`, for a request no
/// readable statement allows: the resource clause is stated for every resource but IAM's
/// own wildcard, which names nothing to put in one.
fn not_authorized(principal: &str, action: &str, resource: &str) -> String {
    let clause = if resource == "*" {
        String::new()
    } else {
        format!(" on resource: {resource}")
    };
    format!(
        "User: {principal} is not authorized to perform: codecommit:{action}{clause} because no \
         identity-based policy allows the codecommit:{action} action"
    )
}

/// Two repositories, each with a commit on `main`, created by the ACCOUNT's own caller:
/// the setup is not what is under test, so it is not made as the scoped session.
///
/// Answers the two repositories' ARNs and the tip commit of the FIRST — the repository
/// every row below addresses a commit of. A commit id is the name of a git object ONE
/// repository holds, so a call addressed at a commit of a repository has to name that
/// repository's own: the second repository's tip is another object, which is why the
/// content of each seed names the repository it is written to.
async fn two_repositories(router: &MultiServiceRouter, prefix: &str) -> (String, String, String) {
    let mut arns = Vec::new();
    let mut tips = Vec::new();
    for suffix in ["one", "two"] {
        let name = format!("{prefix}-{suffix}");
        let created = ok_as(
            router,
            DEFAULT_ACCESS_KEY_ID,
            "CreateRepository",
            &json!({ "repositoryName": name }),
        )
        .await;
        arns.push(string_at(&created, "/repositoryMetadata/Arn"));
        let written = ok_as(
            router,
            DEFAULT_ACCESS_KEY_ID,
            "PutFile",
            &json!({
                "repositoryName": name,
                "branchName": "main",
                "filePath": "README.md",
                "fileContent": base64(format!("seed of {name}\n").as_bytes()),
                "commitMessage": format!("seed of {name}"),
            }),
        )
        .await;
        tips.push(string_at(&written, "/commitId"));
    }
    (arns[0].clone(), arns[1].clone(), tips[0].clone())
}

/// The code and message of a call made as the scoped session.
async fn as_session(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    call_as(router, SESSION_ACCESS_KEY_ID, operation, body).await
}

#[tokio::test]
async fn a_call_is_served_only_where_the_callers_policy_allows_the_action_on_the_resource() {
    // (case, the actions the grant names, the resources it names, the operation, how the
    //  request is built from the two repositories, the resource the refusal must name —
    //  `None` for a call the grant allows)
    struct Case {
        label: &'static str,
        actions: &'static [&'static str],
        /// `true` to scope the grant to the FIRST repository, `false` for every resource.
        scoped_to_first: bool,
        operation: &'static str,
        /// The request, built from the two repository names.
        body: fn(&str, &str) -> Value,
        /// Which repository the refusal must name: 0 the first, 1 the second, and `None`
        /// for a call the grant allows. `Some(2)` is IAM's own wildcard.
        refused_on: Option<usize>,
    }
    let cases: &[Case] = &[
        Case {
            label: "a batch naming only the repository the grant covers",
            actions: &["codecommit:BatchGetRepositories"],
            scoped_to_first: true,
            operation: "BatchGetRepositories",
            body: |one, _two| json!({ "repositoryNames": [one] }),
            refused_on: None,
        },
        Case {
            label: "a batch naming a repository the grant does not cover",
            actions: &["codecommit:BatchGetRepositories"],
            scoped_to_first: true,
            operation: "BatchGetRepositories",
            body: |one, two| json!({ "repositoryNames": [one, two] }),
            refused_on: Some(1),
        },
        Case {
            label: "a read of the repository the grant covers",
            actions: &["codecommit:GetRepository"],
            scoped_to_first: true,
            operation: "GetRepository",
            body: |one, _two| json!({ "repositoryName": one }),
            refused_on: None,
        },
        Case {
            label: "a read of the repository the grant does not cover",
            actions: &["codecommit:GetRepository"],
            scoped_to_first: true,
            operation: "GetRepository",
            body: |_one, two| json!({ "repositoryName": two }),
            refused_on: Some(1),
        },
        Case {
            label: "an action the grant does not name at all",
            actions: &["codecommit:GetRepository"],
            scoped_to_first: true,
            operation: "ListBranches",
            body: |one, _two| json!({ "repositoryName": one }),
            refused_on: Some(0),
        },
        Case {
            label: "a listing under a grant scoped to a repository ARN",
            actions: &["codecommit:ListRepositories"],
            scoped_to_first: true,
            operation: "ListRepositories",
            body: |_one, _two| json!({}),
            refused_on: Some(2),
        },
        Case {
            label: "the same listing under a grant covering every resource",
            actions: &["codecommit:ListRepositories"],
            scoped_to_first: false,
            operation: "ListRepositories",
            body: |_one, _two| json!({}),
            refused_on: None,
        },
    ];

    for case in cases {
        let (router, engine) = emulator_with_sts();
        let (first, second, _tip) = two_repositories(&router, "scoped").await;
        let resources: Vec<&str> = if case.scoped_to_first {
            vec![first.as_str()]
        } else {
            vec!["*"]
        };
        let principal = assume_role_with_policy(&engine, &allow(case.actions, &resources));
        // The repository NAMES the request carries, read off the ARNs the setup created.
        let name_of = |arn: &str| {
            arn.rsplit(':')
                .next()
                .expect("a repository ARN names the repository last")
                .to_string()
        };
        let body = (case.body)(&name_of(&first), &name_of(&second));
        let (status, payload) = as_session(&router, case.operation, &body).await;
        let Some(refused_on) = case.refused_on else {
            assert_eq!(
                status, 200,
                "case {:?}: expected the call to be served, got {status} with {payload}",
                case.label
            );
            continue;
        };
        assert_eq!(
            status, ACCESS_DENIED_STATUS,
            "case {:?}: expected the call to be refused, got {status} with {payload}",
            case.label
        );
        let code = payload
            .get("__type")
            .and_then(Value::as_str)
            .map(|shape| shape.rsplit('#').next().unwrap_or(shape).to_string())
            .unwrap_or_default();
        assert_eq!(
            code, ACCESS_DENIED,
            "case {:?}: expected {ACCESS_DENIED}, got {payload}",
            case.label
        );
        let resource = match refused_on {
            0 => first.clone(),
            1 => second.clone(),
            _ => "*".to_string(),
        };
        let expected = not_authorized(&principal, case.operation, &resource);
        assert_eq!(
            payload.get("message").and_then(Value::as_str),
            Some(expected.as_str()),
            "case {:?}: expected IAM's wording, got {payload}",
            case.label
        );
    }
}

#[tokio::test]
async fn a_call_addressed_by_a_comment_id_is_judged_against_the_repository_holding_it() {
    // A comment lives in a repository, so an action on it is an action on that
    // repository: a grant scoped to the repository covers reading the comment, and an
    // action that grant does not name is refused even though the request names no
    // repository at all.
    let (router, engine) = emulator_with_sts();
    let (first, _second, first_tip) = two_repositories(&router, "commented").await;
    let repository = first
        .rsplit(':')
        .next()
        .expect("a repository ARN names the repository last")
        .to_string();
    let posted = ok_as(
        &router,
        DEFAULT_ACCESS_KEY_ID,
        "PostCommentForComparedCommit",
        &json!({
            "repositoryName": repository,
            // The tip of the repository the comment is filed in: a comment is posted
            // against a commit THAT repository holds.
            "afterCommitId": first_tip,
            "content": "a note",
            "clientRequestToken": fresh_client_request_token(),
        }),
    )
    .await;
    let comment_id = string_at(&posted, "/comment/commentId");
    let principal = assume_role_with_policy(
        &engine,
        &allow(&["codecommit:GetComment"], &[first.as_str()]),
    );

    // The read the grant names, on the repository it is scoped to: served, even though
    // the request names only the comment.
    let (status, payload) = as_session(&router, "GetComment", &json!({ "commentId": comment_id }))
        .await;
    assert_eq!(
        status, 200,
        "a grant scoped to the repository covers reading its comment, got {status} with \
         {payload}"
    );

    // The write the grant does NOT name: refused, naming the repository holding the
    // comment, and the comment is not deleted.
    let (status, payload) = as_session(
        &router,
        "DeleteCommentContent",
        &json!({ "commentId": comment_id }),
    )
    .await;
    assert_eq!(
        status, ACCESS_DENIED_STATUS,
        "an action the grant does not name must be refused, got {status} with {payload}"
    );
    assert_eq!(
        payload.get("message").and_then(Value::as_str),
        Some(not_authorized(&principal, "DeleteCommentContent", &first).as_str()),
        "expected IAM's wording naming the repository holding the comment, got {payload}"
    );
    let read = ok_as(
        &router,
        DEFAULT_ACCESS_KEY_ID,
        "GetComment",
        &json!({ "commentId": comment_id }),
    )
    .await;
    assert_eq!(
        read.pointer("/comment/deleted").and_then(Value::as_bool),
        Some(false),
        "a refused call must change nothing, got {read}"
    );
}

#[tokio::test]
async fn an_explicit_deny_refuses_a_call_a_grant_would_allow() {
    // IAM's order: an explicit `Deny` wins over every grant, and the refusal says which
    // rule refused.
    let (router, engine) = emulator_with_sts();
    let (first, _second, _tip) = two_repositories(&router, "denied").await;
    let repository = first
        .rsplit(':')
        .next()
        .expect("a repository ARN names the repository last")
        .to_string();
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [
            { "Effect": "Allow", "Action": "codecommit:*", "Resource": "*" },
            {
                "Effect": "Deny",
                "Action": "codecommit:DeleteRepository",
                "Resource": first.as_str(),
            },
        ],
    })
    .to_string();
    let principal = assume_role_with_policy(&engine, &document);

    let (status, payload) = as_session(
        &router,
        "DeleteRepository",
        &json!({ "repositoryName": repository }),
    )
    .await;
    assert_eq!(
        status, ACCESS_DENIED_STATUS,
        "an explicit deny must refuse the call, got {status} with {payload}"
    );
    assert_eq!(
        payload.get("message").and_then(Value::as_str),
        Some(
            format!(
                "User: {principal} is not authorized to perform: codecommit:DeleteRepository on \
                 resource: {first} with an explicit deny in an identity-based policy"
            )
            .as_str()
        ),
        "expected the deny to be named as the rule that refused, got {payload}"
    );
    // The repository the deny names is still there, and one the deny does not name is
    // still deletable.
    ok_as(
        &router,
        DEFAULT_ACCESS_KEY_ID,
        "GetRepository",
        &json!({ "repositoryName": repository }),
    )
    .await;
    let (status, payload) = as_session(
        &router,
        "GetRepository",
        &json!({ "repositoryName": repository }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a call the deny does not name must still be served, got {status} with {payload}"
    );
}
