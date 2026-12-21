// SPDX-License-Identifier: CC0-1.0

//! What the global condition key naming WHEN a temporary credential was issued answers, and
//! which calls a statement written over it therefore decides.
//!
//! RULE: a request signed with a temporary credential answers `aws:TokenIssueTime` with the
//! instant the SESSION it belongs to was issued — and a credential scoped down from a session
//! belongs to that same session, so it answers with the instant the session it narrows was
//! issued, whenever the layer itself was minted. A request signed with an identity's own
//! long-term key belongs to no session and carries no value for the key at all, which is a
//! fact the decision is taken from rather than an unknown: a positive comparison over the key
//! does not hold for such a request, while one asking whether the key is absent does.
//!
//! So an `Allow` of `iam:GetRole` narrowed by `DateLessThan` over the key grants to a session
//! issued before the cut-off and to every layer scoped from it, and grants nothing to a
//! session of the same role issued after it — which is what makes the documented idiom for
//! revoking the credentials issued before a point in time revoke those and only those. A `Deny`
//! narrowed by the same clause is the other half of that idiom and is decided from the same
//! value: it refuses the session issued before the cut-off and every layer scoped from it, and
//! refuses nothing a session issued after it asks, so re-authenticating restores the access a
//! revoke took away.
//!
//! The rows differ along what the rule generalises over: which side of the cut-off the
//! session was issued on, and how many scope-down layers stand between the session and the
//! credential the call is signed with (none, one, two — "a maximum of 3 scope down policy
//! layers are allowed per session", `GetScopedCredentials`). No row depends on how fast the
//! host runs: the cut-off is read off the clock BETWEEN the two mints, so which side of it
//! each session was issued on is settled before any policy is written.
//!
//! IAM is mounted beside this service on one shared engine, as the router mounts them: the
//! role and its documents are written through IAM's own operations, and the call the
//! statement decides is IAM's own `GetRole`, so the key is answered where a real request
//! would have it answered.

use std::time::Duration;

use super::sts_sessions::{
    call, element, emulator_account, emulator_with_iam, member, now_secs, query,
};

/// IAM's awsQuery API version and signing name, for the setup calls and for the call the
/// statement decides.
const IAM_API_VERSION: &str = "2010-05-08";
const IAM_SIGNING_NAME: &str = "iam";

/// The access key id the setup calls are made with: the account's own credential, which no
/// identity-based document bounds.
const ACCOUNT_KEY: &str = "AKIDEMULATORISSUETIME";

/// The longest a poll waits for the wall clock to leave the second a mint happened in — far
/// longer than the one second it takes, so a loaded host does not fail the test.
const CLOCK_POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long each poll pauses before looking at the clock again.
const CLOCK_POLL_INTERVAL: Duration = Duration::from_millis(20);

/// One IAM awsQuery call as the account.
async fn iam_call(
    router: &smithy_server_runtime::MultiServiceRouter,
    action: &str,
    params: &[(&str, String)],
) -> (u16, String) {
    query(
        router,
        ACCOUNT_KEY,
        IAM_SIGNING_NAME,
        IAM_API_VERSION,
        action,
        params,
    )
    .await
}

/// One `iam:GetRole` call on `role_name`, signed with `access_key_id` — the call every row's
/// statement decides.
async fn get_role(
    router: &smithy_server_runtime::MultiServiceRouter,
    access_key_id: &str,
    role_name: &str,
) -> (u16, String) {
    query(
        router,
        access_key_id,
        IAM_SIGNING_NAME,
        IAM_API_VERSION,
        "GetRole",
        &[("RoleName", role_name.to_string())],
    )
    .await
}

/// A trust policy admitting this account's own principals to assume the role.
fn trust() -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":"arn:aws:iam::{}:root"}},"Action":["sts:AssumeRole"]}}]}}"#,
        emulator_account()
    )
}

/// The first instant the clock reports STRICTLY AFTER `minted_in`, the second a mint already
/// made happened in or before.
///
/// A CONDITION is waited for — that the clock has left that second — rather than a duration:
/// the loop looks again until it holds, so the cut-off it answers is one every later mint is
/// issued at or after and the mint already made was issued before, on any host.
async fn after_the_second_of(minted_in: i64) -> i64 {
    let deadline = ::std::time::Instant::now() + CLOCK_POLL_DEADLINE;
    loop {
        let now = now_secs();
        if now > minted_in {
            return now;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "the clock must leave the second {minted_in} within {CLOCK_POLL_DEADLINE:?}"
        );
        ::tokio::time::sleep(CLOCK_POLL_INTERVAL).await;
    }
}

/// An ISO-8601 instant as a policy's `DateLessThan` names one.
fn stated(secs: i64) -> String {
    ::aws_smithy_types::DateTime::from_secs(secs)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .expect("an instant renders as ISO-8601")
}

/// The role document every row is decided by: the scope-down this suite mints layers with,
/// and `iam:GetRole` on the role itself narrowed to the sessions issued before `cutoff`.
fn conditioned_document(role_arn: &str, cutoff: i64) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"sts:GetScopedCredentials","Resource":"*"}},{{"Effect":"Allow","Action":"iam:GetRole","Resource":"{role_arn}","Condition":{{"DateLessThan":{{"aws:TokenIssueTime":"{}"}}}}}}]}}"#,
        stated(cutoff)
    )
}

/// The scope-down a layer is minted with: it narrows nothing, so what each row's call is
/// decided by is the role's own document and the issue time the layer answers with.
const OPEN_SCOPE: &str =
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"*","Resource":"*"}]}"#;

/// The role document the REVOKE rows are decided by: the scope-down this suite mints layers
/// with, an unconditioned grant of `iam:GetRole` on the role itself, and a `Deny` of that same
/// call narrowed to the sessions issued before `cutoff` — the documented shape of a policy that
/// revokes the credentials issued before a point in time.
fn revoking_document(role_arn: &str, cutoff: i64) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"sts:GetScopedCredentials","Resource":"*"}},{{"Effect":"Allow","Action":"iam:GetRole","Resource":"{role_arn}"}},{{"Effect":"Deny","Action":"iam:GetRole","Resource":"{role_arn}","Condition":{{"DateLessThan":{{"aws:TokenIssueTime":"{}"}}}}}}]}}"#,
        stated(cutoff)
    )
}

/// Mint `layers` scope-down layers from the credential `access_key_id`, answering the access
/// key id of the last one.
async fn scoped_down(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    access_key_id: &str,
    layers: usize,
) -> String {
    let mut key = access_key_id.to_string();
    for layer in 1..=layers {
        let (status, body) = call(
            router,
            &key,
            "GetScopedCredentials",
            &[("Policy", OPEN_SCOPE.to_string())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: scope-down layer {layer} must be minted, got {status}: {body}"
        );
        key = member(case, &body, "AccessKeyId");
        assert_ne!(
            key, access_key_id,
            "case {case:?}: layer {layer} must be a credential of its own, got {key:?}"
        );
    }
    key
}

/// One row: which session the call is signed with, how many layers stand between that session
/// and the credential, and whether the conditioned grant reaches it.
struct Row {
    case: &'static str,
    /// Whether the session was issued BEFORE the cut-off, as against after it.
    early: bool,
    layers: usize,
    served: bool,
}

/// RULE: see the module docs.
#[tokio::test]
async fn a_token_issue_time_grant_reaches_the_session_issued_before_its_cutoff() {
    let (router, _engine) = emulator_with_iam();
    let case = "a role whose document grants GetRole only to its earlier sessions";
    let role_name = "IssueTimeProbe";

    let (status, body) = iam_call(
        &router,
        "CreateRole",
        &[
            ("RoleName", role_name.to_string()),
            ("AssumeRolePolicyDocument", trust()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole must succeed, got {status}: {body}"
    );
    let role_arn = member(case, &body, "Arn");

    // The EARLY session, then the cut-off read off the clock once it has left the second that
    // mint happened in, then a session of the same role issued at or after it. Which side of
    // the cut-off each session was issued on is therefore settled by the order of these
    // calls, not by how long anything took.
    let minted_in = now_secs();
    let early_key = assumed(&router, case, &role_arn, "early").await;
    let cutoff = after_the_second_of(minted_in.max(now_secs())).await;
    let late_key = assumed(&router, case, &role_arn, "late").await;

    let (status, body) = iam_call(
        &router,
        "PutRolePolicy",
        &[
            ("RoleName", role_name.to_string()),
            ("PolicyName", "issue-time".to_string()),
            ("PolicyDocument", conditioned_document(&role_arn, cutoff)),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRolePolicy must succeed, got {status}: {body}"
    );

    let rows = [
        Row {
            case: "the early session itself",
            early: true,
            layers: 0,
            served: true,
        },
        Row {
            case: "one layer scoped down from the early session, after the cut-off",
            early: true,
            layers: 1,
            served: true,
        },
        Row {
            case: "two layers scoped down from the early session, after the cut-off",
            early: true,
            layers: 2,
            served: true,
        },
        Row {
            case: "a session of the same role issued at or after the cut-off",
            early: false,
            layers: 0,
            served: false,
        },
        Row {
            case: "a layer scoped down from that later session",
            early: false,
            layers: 1,
            served: false,
        },
    ];

    for Row {
        case,
        early,
        layers,
        served,
    } in rows
    {
        let session_key = if early { &early_key } else { &late_key };
        let signing_key = scoped_down(&router, case, session_key, layers).await;
        let (status, body) = get_role(&router, &signing_key, role_name).await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: the conditioned grant must reach this credential, got {status}: \
                 {body}"
            );
            assert_eq!(
                element(&body, "Arn").as_deref(),
                Some(role_arn.as_str()),
                "case {case:?}: expected the role {role_arn:?} to be reported, got {body}"
            );
        } else {
            assert_eq!(
                status, 403,
                "case {case:?}: a session issued at or after the cut-off must be refused, got \
                 {status}: {body}"
            );
            assert_eq!(
                element(&body, "Code").as_deref(),
                Some("AccessDenied"),
                "case {case:?}: expected the AccessDenied code, got {body}"
            );
            let message = member(case, &body, "Message");
            assert!(
                message.contains("is not authorized to perform: iam:GetRole")
                    && message.contains("because no identity-based policy allows the iam:GetRole \
                                         action"),
                "case {case:?}: expected the refusal to say no identity-based policy allows the \
                 call, got {message:?}"
            );
        }
    }
}

/// A session of `role_arn` named `session_name`, answering the access key id it was minted
/// under.
async fn assumed(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    role_arn: &str,
    session_name: &str,
) -> String {
    let (status, body) = call(
        router,
        ACCOUNT_KEY,
        "AssumeRole",
        &[
            ("RoleArn", role_arn.to_string()),
            ("RoleSessionName", session_name.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: assuming the role as {session_name:?} must succeed, got {status}: {body}"
    );
    member(case, &body, "AccessKeyId")
}

/// RULE: a request signed with an IAM user's own LONG-TERM access key carries no value for the
/// key at all, and that absence is what the decision is taken from: a positive comparison over
/// it does not hold, while a clause asking whether the key is absent does.
#[tokio::test]
async fn a_long_term_key_carries_no_issue_time_and_the_absence_decides() {
    let (router, _engine) = emulator_with_iam();
    let case = "an IAM user's own long-term key";
    let user_name = "issue-time-operator";
    let role_name = "IssueTimeRead";

    let (status, body) = iam_call(
        &router,
        "CreateRole",
        &[
            ("RoleName", role_name.to_string()),
            ("AssumeRolePolicyDocument", trust()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole must succeed, got {status}: {body}"
    );
    let role_arn = member(case, &body, "Arn");

    let (status, body) = iam_call(&router, "CreateUser", &[("UserName", user_name.to_string())])
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateUser must succeed, got {status}: {body}"
    );
    let (status, body) = iam_call(
        &router,
        "CreateAccessKey",
        &[("UserName", user_name.to_string())],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateAccessKey must succeed, got {status}: {body}"
    );
    let user_key = member(case, &body, "AccessKeyId");

    // (case, the clause the user's grant of `iam:GetRole` is narrowed by, whether the call is
    // served) — the two readings of an absent key, and the comparison that holds for a value
    // no request of this caller carries.
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "a positive comparison over the key",
            format!(
                r#","Condition":{{"DateLessThan":{{"aws:TokenIssueTime":"{}"}}}}"#,
                stated(now_secs() + 3_600)
            ),
            false,
        ),
        (
            "a clause asking whether the key is absent",
            r#","Condition":{"Null":{"aws:TokenIssueTime":"true"}}"#.to_string(),
            true,
        ),
        (
            "no clause at all",
            String::new(),
            true,
        ),
    ];

    for (case, condition, served) in rows {
        let document = format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"iam:GetRole","Resource":"{role_arn}"{condition}}}]}}"#
        );
        let (status, body) = iam_call(
            &router,
            "PutUserPolicy",
            &[
                ("UserName", user_name.to_string()),
                ("PolicyName", "issue-time".to_string()),
                ("PolicyDocument", document),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: PutUserPolicy must succeed, got {status}: {body}"
        );

        let (status, body) = get_role(&router, &user_key, role_name).await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: the grant must reach the long-term key, got {status}: {body}"
            );
            assert_eq!(
                element(&body, "Arn").as_deref(),
                Some(role_arn.as_str()),
                "case {case:?}: expected the role {role_arn:?} to be reported, got {body}"
            );
        } else {
            assert_eq!(
                status, 403,
                "case {case:?}: a comparison over a key the request carries no value for must \
                 not grant, got {status}: {body}"
            );
            assert_eq!(
                element(&body, "Code").as_deref(),
                Some("AccessDenied"),
                "case {case:?}: expected the AccessDenied code, got {body}"
            );
        }
    }
}

/// RULE: a `Deny` narrowed by `DateLessThan` over the key is decided from the issue instant of
/// the session the calling credential belongs to — so it refuses the session issued before the
/// cut-off and every layer scoped down from it, and refuses nothing a session of the same role
/// issued at or after the cut-off asks: re-authenticating restores the access such a revoke
/// took away.
///
/// The rows differ along what the rule generalises over: which side of the cut-off the session
/// was issued on, and how many scope-down layers stand between it and the credential the call
/// is signed with. No row depends on how fast the host runs — the cut-off is read off the clock
/// BETWEEN the two mints, so which side of it each session was issued on is settled before the
/// revoking document is written.
#[tokio::test]
async fn a_token_issue_time_deny_refuses_the_sessions_issued_before_its_cutoff_and_no_others() {
    let (router, _engine) = emulator_with_iam();
    let case = "a role whose document revokes the credentials issued before a cut-off";
    let role_name = "IssueTimeRevoked";

    let (status, body) = iam_call(
        &router,
        "CreateRole",
        &[
            ("RoleName", role_name.to_string()),
            ("AssumeRolePolicyDocument", trust()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole must succeed, got {status}: {body}"
    );
    let role_arn = member(case, &body, "Arn");

    // The session the revoke is meant to take away, then the cut-off read off the clock once
    // the second that mint happened in has passed, then a FRESH session of the same role issued
    // at or after it.
    let minted_in = now_secs();
    let early_key = assumed(&router, case, &role_arn, "revoked").await;
    let cutoff = after_the_second_of(minted_in.max(now_secs())).await;
    let fresh_key = assumed(&router, case, &role_arn, "re-authenticated").await;

    let (status, body) = iam_call(
        &router,
        "PutRolePolicy",
        &[
            ("RoleName", role_name.to_string()),
            ("PolicyName", "revoke-older-sessions".to_string()),
            ("PolicyDocument", revoking_document(&role_arn, cutoff)),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRolePolicy must succeed, got {status}: {body}"
    );

    let rows = [
        Row {
            case: "the revoked session itself",
            early: true,
            layers: 0,
            served: false,
        },
        Row {
            case: "two layers scoped down from the revoked session, after the cut-off",
            early: true,
            layers: 2,
            served: false,
        },
        Row {
            case: "a fresh session of the same role, issued at or after the cut-off",
            early: false,
            layers: 0,
            served: true,
        },
        Row {
            case: "a layer scoped down from that fresh session",
            early: false,
            layers: 1,
            served: true,
        },
    ];

    for Row {
        case,
        early,
        layers,
        served,
    } in rows
    {
        let session_key = if early { &early_key } else { &fresh_key };
        let signing_key = scoped_down(&router, case, session_key, layers).await;
        let (status, body) = get_role(&router, &signing_key, role_name).await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: a session issued at or after the cut-off must be served, got \
                 {status}: {body}"
            );
            assert_eq!(
                element(&body, "Arn").as_deref(),
                Some(role_arn.as_str()),
                "case {case:?}: expected the role {role_arn:?} to be reported, got {body}"
            );
        } else {
            assert_eq!(
                status, 403,
                "case {case:?}: the revoke must refuse this credential, got {status}: {body}"
            );
            assert_eq!(
                element(&body, "Code").as_deref(),
                Some("AccessDenied"),
                "case {case:?}: expected the AccessDenied code, got {body}"
            );
            let message = member(case, &body, "Message");
            assert!(
                message.contains("is not authorized to perform: iam:GetRole")
                    && message.contains("with an explicit deny in an identity-based policy"),
                "case {case:?}: expected the refusal to name the explicit deny that decided it, \
                 got {message:?}"
            );
        }
    }
}
