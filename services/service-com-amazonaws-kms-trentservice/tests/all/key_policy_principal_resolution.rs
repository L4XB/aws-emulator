// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the PRINCIPAL RESOLUTION every operation that attaches a key policy
//! performs, driven over the wire through the shared [`super::harness`].
//!
//! The rule under test: "the principals in the key policy must exist and be visible to KMS"
//! (`smithy_query(query="doc",shape="PutKeyPolicyRequest",member="Policy")`, which
//! `CreateKeyRequest` and `ReplicateKeyRequest` repeat), so a document naming an IDENTITY OF
//! THIS ACCOUNT that the account does not hold — a user, a role, or a session of a role — is
//! refused `MalformedPolicyDocumentException` (HTTP 400) with the criterion's own fixed
//! sentence — the offending value is not echoed — and nothing is written: the key keeps the
//! policy it had. A refusal rests on what the account's records ANSWERED, so every other
//! principal the policy language writes resolves to nothing to refuse: the wildcard, an
//! account and its root, a service principal, the calling principal itself, a role under the
//! path AWS reserves for service-linked roles, and an identity of another account, whose IAM
//! this emulator is not the one to ask. A value written as an ARN that names no identity at
//! all is a different refusal, the one
//! [`super::key_policy_statement_elements`] spans.
//!
//! The rows span what the rule generalises over: the KIND of principal (a role, a session of
//! one, a user, the account root, a bare account id, a service, the wildcard, the caller
//! itself, another account's role, a service-linked role), whether the account holds the
//! identity it names, which ELEMENT names it (`Principal` and its complement
//! `NotPrincipal`), and which operation attaches the document.

use serde_json::{json, Value};

use super::harness::{
    call, create_key, error_code, error_message, iam_role, ok, reported_policy,
    router_with_identity_services, text, REGION,
};

/// The sentence KMS refuses a document naming an identity this account does not hold with:
/// entirely fixed text, naming neither the value nor the statement that carried it.
const INVALID_PRINCIPALS: &str = "Policy contains a statement with one or more invalid principals.";

/// The role this account really holds, created through IAM's own operations.
const HELD_ROLE: &str = "key-policy-principal-held";

/// A role name no call creates, so the account holds nothing under it.
const ABSENT_ROLE: &str = "key-policy-principal-absent";

/// A user name no call creates.
const ABSENT_USER: &str = "key-policy-principal-no-such-user";

/// An ARN in this account.
fn in_account(resource: &str) -> String {
    format!(
        "arn:aws:iam::{account}:{resource}",
        account = engine::emulator_account_id()
    )
}

/// A key policy document whose first statement keeps the policy path open for the caller —
/// the account-root statement the default policy carries — and whose second grants
/// `principal` a cryptographic action under `element`.
fn document(element: &str, principal: Value) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Sid": "Enable IAM User Permissions",
                "Effect": "Allow",
                "Principal": {"AWS": in_account("root")},
                "Action": "kms:*",
                "Resource": "*",
            },
            {
                "Sid": "UnderTest",
                "Effect": "Allow",
                element: principal,
                "Action": "kms:Decrypt",
                "Resource": "*",
            },
        ],
    })
    .to_string()
}

/// One row: the case, the principal the second statement names, and whether KMS resolves it.
fn rows() -> Vec<(&'static str, Value, bool)> {
    vec![
        (
            "a role this account holds",
            json!({"AWS": in_account(&format!("role/{HELD_ROLE}"))}),
            true,
        ),
        (
            "the account's root",
            json!({"AWS": in_account("root")}),
            true,
        ),
        (
            "the account by its id",
            json!({"AWS": engine::emulator_account_id()}),
            true,
        ),
        (
            "a service principal",
            json!({"Service": "logs.amazonaws.com"}),
            true,
        ),
        ("the wildcard principal", json!("*"), true),
        (
            "the calling principal itself",
            json!({"AWS": service_com_amazonaws_kms_trentservice::state::caller_identity_arn()}),
            true,
        ),
        (
            "a role of ANOTHER account, whose IAM is not this emulator's to ask",
            json!({"AWS": format!("arn:aws:iam::999999999999:role/{ABSENT_ROLE}")}),
            true,
        ),
        (
            // A session of a role this account holds resolves through the ROLE it is a
            // session of, which is the record the account holds.
            "a session of a role this account holds",
            json!({"AWS": format!(
                "arn:aws:sts::{account}:assumed-role/{HELD_ROLE}/a-session",
                account = engine::emulator_account_id()
            )}),
            true,
        ),
        (
            // A role under the path AWS reserves for service-linked roles belongs to the
            // service it serves — an Auto Scaling group's own role is there because the group
            // is — so the account's records are not what answers for it.
            "a service-linked role of another service",
            json!({"AWS": in_account(
                "role/aws-service-role/autoscaling.amazonaws.com/AWSServiceRoleForAutoScaling"
            )}),
            true,
        ),
        (
            "a role this account does not hold",
            json!({"AWS": in_account(&format!("role/{ABSENT_ROLE}"))}),
            false,
        ),
        (
            "a user this account does not hold",
            json!({"AWS": in_account(&format!("user/{ABSENT_USER}"))}),
            false,
        ),
        (
            // A session of a role the account does not hold names nobody either: the
            // session exists only as long as the role it is a session of.
            "a session of a role this account does not hold",
            json!({"AWS": format!(
                "arn:aws:sts::{account}:assumed-role/{ABSENT_ROLE}/a-session",
                account = engine::emulator_account_id()
            )}),
            false,
        ),
        (
            "an absent role beside one this account holds",
            json!({"AWS": [
                in_account(&format!("role/{HELD_ROLE}")),
                in_account(&format!("role/{ABSENT_ROLE}")),
            ]}),
            false,
        ),
    ]
}

/// `PutKeyPolicy` resolves every principal the document names and refuses one the account
/// does not hold, leaving the key exactly the policy it had.
#[tokio::test]
async fn put_key_policy_resolves_the_principals_a_document_names() {
    let router = router_with_identity_services();
    iam_role(&router, HELD_ROLE).await;
    let metadata = create_key(&router, &json!({"Description": "principals"})).await;
    let key_id = text("setup", &metadata, "KeyId");
    let before = stored_policy(&router, "setup", &key_id).await;

    for element in ["Principal", "NotPrincipal"] {
        for (case, principal, resolves) in rows() {
            let case = format!("{case} under {element}");
            let policy = document(element, principal);
            let (status, payload) = call(
                &router,
                REGION,
                "PutKeyPolicy",
                &json!({"KeyId": &key_id, "PolicyName": "default", "Policy": &policy}),
            )
            .await;
            if resolves {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a document KMS resolves is attached, got {payload}"
                );
                assert_eq!(
                    stored_policy(&router, &case, &key_id).await,
                    reported_policy(&policy),
                    "case {case:?}: the attached document must be the one served back"
                );
                // Put the opening document back, so every row starts from the same place.
                ok(
                    &router,
                    "PutKeyPolicy",
                    &json!({"KeyId": &key_id, "Policy": &before}),
                )
                .await;
                continue;
            }
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with {payload}"
            );
            assert_eq!(
                error_code(&payload),
                "MalformedPolicyDocumentException",
                "case {case:?}: expected MalformedPolicyDocumentException, got {payload}"
            );
            assert_eq!(
                error_message(&payload),
                INVALID_PRINCIPALS,
                "case {case:?}: expected the criterion's own sentence, got {payload}"
            );
            assert_eq!(
                stored_policy(&router, &case, &key_id).await,
                before,
                "case {case:?}: a refused write must leave the stored policy alone"
            );
        }
    }
}

/// `CreateKey` applies the same resolution to the `Policy` it is given — and mints no key
/// when it refuses — and a principal created SINCE a refusal resolves on the next call, so
/// the answer comes from IAM's records rather than from a list written here.
#[tokio::test]
async fn create_key_resolves_the_principals_a_document_names() {
    let router = router_with_identity_services();
    let policy = document(
        "Principal",
        json!({"AWS": in_account(&format!("role/{ABSENT_ROLE}"))}),
    );
    let keys_before = key_count(&router).await;

    let (status, payload) = call(
        &router,
        REGION,
        "CreateKey",
        &json!({"Description": "absent principal", "Policy": &policy}),
    )
    .await;
    assert_eq!(
        status, 400,
        "case absent at create: expected HTTP 400, got {status} with {payload}"
    );
    assert_eq!(
        error_code(&payload),
        "MalformedPolicyDocumentException",
        "case absent at create: expected MalformedPolicyDocumentException, got {payload}"
    );
    assert_eq!(
        error_message(&payload),
        INVALID_PRINCIPALS,
        "case absent at create: expected the criterion's own sentence, got {payload}"
    );
    assert_eq!(
        key_count(&router).await,
        keys_before,
        "case absent at create: a refused CreateKey must mint no key"
    );

    // The identical call, once the account holds the role the document names.
    iam_role(&router, ABSENT_ROLE).await;
    let metadata = create_key(
        &router,
        &json!({"Description": "held principal", "Policy": &policy}),
    )
    .await;
    let key_id = text("case held at create", &metadata, "KeyId");
    assert_eq!(
        stored_policy(&router, "case held at create", &key_id).await,
        reported_policy(&policy),
        "case held at create: the created key must serve the document it was given"
    );
}

/// The document `GetKeyPolicy` serves for `key_id`.
async fn stored_policy(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    key_id: &str,
) -> String {
    let answer = ok(router, "GetKeyPolicy", &json!({"KeyId": key_id})).await;
    text(case, &answer, "Policy")
}

/// How many keys this account holds.
async fn key_count(router: &smithy_server_runtime::MultiServiceRouter) -> usize {
    ok(router, "ListKeys", &json!({})).await["Keys"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}
