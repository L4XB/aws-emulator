// SPDX-License-Identifier: CC0-1.0

//! The explicit-deny refusal a request's own CREDENTIAL SCOPE earns, over the awsJson1_1 wire.
//!
//! RULE: an `AccessDeniedException` this service raises because a document in force states an
//! explicit `Deny` ends on the clause naming the kind of document that denied it, with no
//! sentence-terminating stop after it — and that holds for the scope a temporary credential was
//! minted with exactly as it does for the key's own policy and the principal's own documents,
//! whether the refused call names a key or names none.
//!
//! The sibling suite `tests/all/explicit_deny_sentence.rs` drives that rule over the three
//! documents for a key-scoped call and over the identity's documents for a call that names no
//! key. What it does not reach is the authority an account-level call is capped by AFTER its
//! identity-based documents have allowed it: the session policies its mint passed. The rows here
//! are that gap — an assumed-role session a mint SCOPED, refused an operation that names no key
//! at all — so the fifth and last place this service words the sentence is covered too.
//!
//! The decision is the real one: the role, its documents and the scope are made with IAM's and
//! STS's OWN operations over the same engine, through the harness
//! `tests/all/grant_authorization.rs` holds.

use serde_json::json;

use super::grant_authorization::{assert_denied, Emulator};
use super::harness::{error_message, REGION};
use super::session_scope_authorization::{role_session, scope, service_wildcard};

/// The clause the refusal closes with when the SCOPE denied the call, which is the tree's one
/// spelling of it (`service_common::iam_authorization`'s `SESSION_POLICY_EXPLICIT_DENY`).
const SESSION_POLICY_DENY: &str = "with an explicit deny in a session policy";

/// RULE: an account-level call the credential's own scope explicitly denies is refused with the
/// sentence naming the session, the action and the Region's service wildcard, closed by the
/// session-policy clause and ending there.
///
/// The rows differ along the operation the scope withholds — each of which names no key of its
/// own, so each is judged against that wildcard rather than against a resource of the request.
#[tokio::test]
async fn an_account_level_deny_in_the_scope_closes_on_the_session_policy_clause() {
    let emulator = Emulator::new();
    let wildcard = service_wildcard(REGION);

    // (case, the account-level operation, its request)
    let rows = [
        (
            "the listing of the account's aliases",
            "ListAliases",
            json!({"Limit": 1}),
        ),
        ("the listing of the account's keys", "ListKeys", json!({})),
        (
            "the random-bytes generator",
            "GenerateRandom",
            json!({"NumberOfBytes": 16}),
        ),
    ];

    for (index, (case, operation, body)) in rows.iter().enumerate() {
        let action = format!("kms:{operation}");
        // An assumed-role session whose ROLE allows every KMS action, minted with a session
        // policy denying this one: the identity's documents allow the call, and the scope is
        // what withholds it.
        let (credential, session_arn) = role_session(
            &emulator,
            &format!("DeniedByItsScope{index}"),
            &scope("Deny", &action, "*"),
        )
        .await;
        let (status, payload) = emulator.call(&credential, operation, body).await;
        let expected = format!(
            "User: {session_arn} is not authorized to perform: {action} on resource: \
             {wildcard} {SESSION_POLICY_DENY}"
        );
        assert_denied(case, status, &payload, &expected);
        let message = error_message(&payload);
        assert!(
            !message.ends_with('.'),
            "case {case:?}: the refusal ends on the clause naming the document, with no \
             terminating stop, got {message:?}"
        );
    }
}
