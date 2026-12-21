// SPDX-License-Identifier: CC0-1.0

//! What an `AssumeRole` refused because the role's TRUST POLICY does not name the caller says —
//! whatever the caller's own identity-based documents allow.
//!
//! RULE: the document a role's assume is decided on is that role's trust policy, so a caller it
//! does not grant the call to is refused with HTTP 403 `AccessDenied` and the one sentence naming
//! the principal that signed, the action it asked to perform and the role ARN it addressed —
//! and NOTHING after that sentence: no authorization id, no console address of the decision and
//! no other pointer at it. What the CALLER's own identity-based documents say about the action
//! changes none of that, because those documents are not what withheld the assume — which is what
//! this suite adds to the table of refusal classes beside it
//! (`assume_role_denial_authorization_details`): there the rows differ in what the trust policy
//! says, here in what the caller's own documents say while the trust policy is the same.
//!
//! The rows differ along what the rule generalises over: what the unnamed caller's own
//! identity-based document says about the assume — an `Allow` SPELLING `sts:AssumeRole` on the
//! very role ARN addressed, the same `Allow` scoped to every resource, one reaching the action
//! only through a wildcard over this service's namespace, and no document at all — each paired
//! with the POSITIVE CONTROL of the principal the trust policy DOES name holding a byte-identical
//! document, which is served.
//!
//! IAM is mounted beside this service on the one shared engine, as the router mounts them: every
//! role, its trust policy and every inline document are written through IAM's own operations, so
//! the decision reads what those calls stored.

use super::sts_sessions::{
    call, denial_sentence_alone, element, emulator_account, emulator_with_iam, iam_fixture, member,
    LONG_TERM_KEY,
};

/// The access key id the setup calls are made with: the account's own credential, which no
/// identity-based document bounds.
const ACCOUNT_KEY: &str = "AKIDEMULATORUNNAMED1";

/// The action every row asks to perform, and the session name it asks for it under.
const ASSUME: &str = "sts:AssumeRole";
const SESSION_NAME: &str = "unnamed-probe";

/// The session name the caller roles are themselves assumed under.
const CALLER_SESSION: &str = "caller-probe";

/// A trust policy admitting `principal` to perform the assume, with no clause on the grant.
fn trust_naming(principal: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Principal\":{{\"AWS\":\"{principal}\"}},\"Action\":\"{ASSUME}\"}}]}}"
    )
}

/// How a row writes the document in force on its callers: from the ARN of the role the assume
/// addresses, so a row can scope its grant to that very role or to every resource.
type GrantForRole = fn(&str) -> String;

/// An identity-based document allowing `action` on `resource`.
fn identity_grant(action: &str, resource: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Action\":\"{action}\",\"Resource\":\"{resource}\"}}]}}"
    )
}

/// Create a role trusting this account's root (so a session of it can be minted) and return its
/// ARN.
async fn caller_role(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    role_name: &str,
    root: &str,
) -> String {
    let created = iam_fixture(
        router,
        ACCOUNT_KEY,
        case,
        "CreateRole",
        &[
            ("RoleName", role_name.to_string()),
            ("AssumeRolePolicyDocument", trust_naming(root)),
        ],
    )
    .await;
    member(case, &created, "Arn")
}

/// Mint a session of `role_arn` and answer its access key id and the principal ARN it speaks for.
async fn session_of(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    role_arn: &str,
) -> (String, String) {
    let (status, body) = call(
        router,
        LONG_TERM_KEY,
        "AssumeRole",
        &[
            ("RoleArn", role_arn.to_string()),
            ("RoleSessionName", CALLER_SESSION.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: minting a session of {role_arn} must succeed, got {status}: {body}"
    );
    (
        member(case, &body, "AccessKeyId"),
        member(case, &body, "Arn"),
    )
}

/// RULE: see the module docs.
#[tokio::test]
async fn an_assume_the_trust_policy_does_not_name_the_caller_in_states_its_sentence_alone() {
    let (router, _engine) = emulator_with_iam();
    let setup = "the roles the rows are decided on";
    let account = emulator_account();
    let root = format!("arn:aws:iam::{account}:root");

    // (case, the document in force on the caller, written over the target role ARN) — the rows
    // differ in what the caller's OWN documents say about the assume it asks for.
    let rows: Vec<(&str, Option<GrantForRole>)> = vec![
        (
            "the caller's own policy spells the assume on the very role addressed",
            Some(|role_arn: &str| identity_grant(ASSUME, role_arn)),
        ),
        (
            "the caller's own policy spells the assume on every resource",
            Some(|_role_arn: &str| identity_grant(ASSUME, "*")),
        ),
        (
            "the caller's own policy reaches the assume through a namespace wildcard",
            Some(|_role_arn: &str| identity_grant("sts:*", "*")),
        ),
        ("the caller holds no identity-based document", None),
    ];

    for (index, (case, grant)) in rows.into_iter().enumerate() {
        // The two callers of this row: the one the target's trust policy NAMES and the one it
        // does not, each holding the byte-identical document the row writes.
        let named_role = caller_role(&router, setup, &format!("UnnamedNamed{index}"), &root).await;
        let other_role = caller_role(&router, setup, &format!("UnnamedOther{index}"), &root).await;

        // The target: a role whose trust policy admits the NAMED caller and nobody else.
        let created = iam_fixture(
            &router,
            ACCOUNT_KEY,
            setup,
            "CreateRole",
            &[
                ("RoleName", format!("UnnamedTarget{index}")),
                ("AssumeRolePolicyDocument", trust_naming(&named_role)),
            ],
        )
        .await;
        let target_arn = member(setup, &created, "Arn");

        if let Some(grant) = grant {
            let document = grant(&target_arn);
            for role_name in [
                format!("UnnamedNamed{index}"),
                format!("UnnamedOther{index}"),
            ] {
                iam_fixture(
                    &router,
                    ACCOUNT_KEY,
                    case,
                    "PutRolePolicy",
                    &[
                        ("RoleName", role_name),
                        ("PolicyName", "in-force".to_string()),
                        ("PolicyDocument", document.clone()),
                    ],
                )
                .await;
            }
        }

        // The POSITIVE CONTROL: the principal the trust policy names, with that same document,
        // assumes the target — so the row's refusal below is about the trust policy and not
        // about anything else the two callers differ in.
        let (named_key, _named_arn) = session_of(&router, case, &named_role).await;
        let (status, body) = call(
            &router,
            &named_key,
            "AssumeRole",
            &[
                ("RoleArn", target_arn.clone()),
                ("RoleSessionName", SESSION_NAME.to_string()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the principal the trust policy names must be served, got {status}: \
             {body}"
        );
        assert!(
            element(&body, "AccessKeyId").is_some_and(|key| !key.is_empty()),
            "case {case:?}: the served assume must mint a credential, got {body}"
        );

        // ... and the caller the trust policy does NOT name is refused with the sentence and
        // nothing after it.
        let (other_key, other_arn) = session_of(&router, case, &other_role).await;
        let (status, body) = call(
            &router,
            &other_key,
            "AssumeRole",
            &[
                ("RoleArn", target_arn.clone()),
                ("RoleSessionName", SESSION_NAME.to_string()),
            ],
        )
        .await;
        assert_eq!(
            status, 403,
            "case {case:?}: the caller the trust policy does not name must be refused, got \
             {status}: {body}"
        );
        assert_eq!(
            element(&body, "Code").as_deref(),
            Some("AccessDenied"),
            "case {case:?}: expected the AccessDenied code, got {body}"
        );
        assert!(
            element(&body, "AccessKeyId").is_none(),
            "case {case:?}: a refused assume must mint nothing, got {body}"
        );
        let message = member(case, &body, "Message");
        let sentence = format!(
            "User: {other_arn} is not authorized to perform: {ASSUME} on resource: {target_arn}"
        );
        assert_eq!(
            message,
            denial_sentence_alone(&sentence, &message),
            "case {case:?}: expected the refusal to be the sentence {sentence:?} and nothing \
             after it, got {message:?}"
        );
    }
}
