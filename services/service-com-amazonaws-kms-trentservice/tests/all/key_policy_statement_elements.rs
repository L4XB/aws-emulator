// SPDX-License-Identifier: CC0-1.0

//! What a key policy STATEMENT has to declare, and which of its values KMS can resolve to a
//! principal — driven end-to-end over the wire (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: TrentService.<Operation>`) through the shared [`super::harness`].
//!
//! Two rules, each asserted over a TABLE and through every operation that attaches a key
//! policy, since one reading judges a document wherever a request carries one:
//!
//! * **R1 — a statement declares the `Resource` its grant is about.** "`Resource` — in a key
//!   policy, the value of the `Resource` element is `*`, which means 'this KMS key'"
//!   (`smithy_query(query="doc",shape="PutKeyPolicyRequest",member="Policy")`): a document
//!   whose statement declares neither `Resource` nor its negation is refused HTTP 400
//!   `MalformedPolicyDocumentException` whose message NAMES the element that is missing,
//!   `Missing required field Resource`, and nothing is written. A statement missing `Action`
//!   ALONE is still accepted, because "the `PutKeyPolicy` API request succeeds, even though
//!   the policy statement is ineffective" (same member).
//! * **R2 — a principal is a value KMS can resolve to somebody.** A value written as an ARN
//!   that is no identity ARN a policy can grant to — a group's, another IAM resource type's,
//!   one carrying a Region or a wildcard — is refused HTTP 400 `InvalidArnException` with
//!   `An ARN in the specified key policy is invalid.`, while an identity ARN of this account
//!   that IAM holds NOTHING under, an STS session of such a role included, is the
//!   principal-resolution refusal [`super::key_policy_principal_resolution`] spans.
//!
//! The rows span what the rules generalise over: WHICH statement of a document leaves the
//! element out (the only one, the first of several, the last), the FORM the element takes
//! (`Resource` and `NotResource`, one value and a list), the kind of ARN a principal names,
//! and which operation attaches the document.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::harness::{
    create_key, error_code, error_message, iam_role, ok, reported_policy,
    router_with_identity_services, text, REGION,
};

/// The sentence KMS refuses a document naming an ARN that is no identity with: entirely
/// fixed text, naming neither the value nor the statement that carried it.
const INVALID_POLICY_ARN: &str = "An ARN in the specified key policy is invalid.";

/// The fixed half of the sentence KMS refuses a statement that left a required element out
/// with; what follows it is the NAME of the element.
const MISSING_REQUIRED_FIELD: &str = "Missing required field ";

/// The sentence KMS refuses a document naming an identity this account does not hold with.
const INVALID_PRINCIPALS: &str = "Policy contains a statement with one or more invalid principals.";

/// A role this account really holds, created through IAM's own operations.
const HELD_ROLE: &str = "key-policy-elements-held";

/// A role name no call creates, so the account holds nothing under it.
const ABSENT_ROLE: &str = "key-policy-elements-absent";

/// An ARN in this account.
fn in_account(resource: &str) -> String {
    format!(
        "arn:aws:iam::{account}:{resource}",
        account = engine::emulator_account_id()
    )
}

/// The account-root statement every document below opens with, so the caller keeps the path
/// to a later policy write and each row is refused for the property it is about.
fn root_statement() -> Value {
    json!({
        "Sid": "Enable IAM User Permissions",
        "Effect": "Allow",
        "Principal": {"AWS": in_account("root")},
        "Action": "kms:*",
        "Resource": "*",
    })
}

/// A policy document of `statements`, beside the account-root statement.
fn document(statements: Vec<Value>) -> String {
    let mut all = vec![root_statement()];
    all.extend(statements);
    json!({"Version": "2012-10-17", "Statement": all}).to_string()
}

/// Attach `policy` through each operation that takes one and answer what each refused with,
/// as (operation, status, error code, message).
///
/// `CreateKey` mints the key the document would belong to and `PutKeyPolicy` replaces the
/// document of a key that already exists: one reading judges both, so a row asserts the same
/// answer from each.
async fn attached_by_each_operation(
    router: &MultiServiceRouter,
    case: &str,
    key_id: &str,
    policy: &str,
) -> Vec<(&'static str, u16, String, String)> {
    let mut answers = Vec::new();
    for (operation, request) in [
        (
            "CreateKey",
            json!({"Description": case, "Policy": policy}),
        ),
        (
            "PutKeyPolicy",
            json!({"KeyId": key_id, "PolicyName": "default", "Policy": policy}),
        ),
    ] {
        let (status, payload) =
            super::harness::call(router, REGION, operation, &request).await;
        answers.push((
            operation,
            status,
            error_code(&payload),
            error_message(&payload),
        ));
    }
    answers
}

/// R1: a statement that declares no resource is refused naming the element it left out, and
/// the key keeps the policy it had.
#[tokio::test]
async fn a_statement_declares_the_resource_its_grant_is_about() {
    let router = router_with_identity_services();
    let metadata = create_key(&router, &json!({"Description": "required elements"})).await;
    let key_id = text("setup", &metadata, "KeyId");
    let kept = text(
        "setup",
        &ok(&router, "GetKeyPolicy", &json!({"KeyId": &key_id})).await,
        "Policy",
    );

    // A grant naming no resource, under a principal this account holds.
    let no_resource = json!({
        "Sid": "NoResource",
        "Effect": "Allow",
        "Principal": {"AWS": in_account("root")},
        "Action": "kms:Decrypt",
    });

    // (case, the document, whether KMS attaches it). The refused rows differ in WHICH
    // statement leaves the element out; the accepted rows declare it in each form the
    // language writes it in, and the last of them leaves out `Action` alone, which AWS
    // documents as ineffective rather than malformed.
    let rows: Vec<(&str, String, bool)> = vec![
        ("the only statement beside the root's", document(vec![no_resource.clone()]), false),
        (
            "the last statement of several",
            document(vec![
                json!({"Effect": "Allow", "Principal": {"AWS": in_account("root")},
                       "Action": "kms:Encrypt", "Resource": "*"}),
                no_resource.clone(),
            ]),
            false,
        ),
        (
            "the first statement of several",
            document(vec![
                no_resource,
                json!({"Effect": "Allow", "Principal": {"AWS": in_account("root")},
                       "Action": "kms:Encrypt", "Resource": "*"}),
            ]),
            false,
        ),
        (
            "a resource written as the wildcard",
            document(vec![json!({"Effect": "Allow", "Principal": {"AWS": in_account("root")},
                                 "Action": "kms:Decrypt", "Resource": "*"})]),
            true,
        ),
        (
            "a resource written as a list",
            document(vec![json!({"Effect": "Allow", "Principal": {"AWS": in_account("root")},
                                 "Action": "kms:Decrypt", "Resource": ["*"]})]),
            true,
        ),
        (
            "the negation of the element",
            document(vec![json!({"Effect": "Deny", "Principal": {"AWS": in_account("root")},
                                 "Action": "kms:Decrypt", "NotResource": "*"})]),
            true,
        ),
        (
            "no Action, which AWS accepts as ineffective",
            document(vec![json!({"Effect": "Allow", "Principal": {"AWS": in_account("root")},
                                 "Resource": "*"})]),
            true,
        ),
    ];

    for (case, policy, attached) in rows {
        for (operation, status, code, message) in
            attached_by_each_operation(&router, case, &key_id, &policy).await
        {
            let case = format!("{case} through {operation}");
            if attached {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a statement declaring its resource is attached, got \
                     {status} {code} {message:?}"
                );
                continue;
            }
            assert_eq!(
                (
                    status,
                    code.as_str(),
                    message.as_str()
                ),
                (
                    400,
                    "MalformedPolicyDocumentException",
                    format!("{MISSING_REQUIRED_FIELD}Resource").as_str()
                ),
                "case {case:?}: expected the refusal to name the missing element, got \
                 {status} {code} {message:?}"
            );
        }
    }

    // Every refused write left the key the document it had; the accepted rows replaced it,
    // so the policy the key serves is the LAST one that was attached.
    let served = text(
        "after the rows",
        &ok(&router, "GetKeyPolicy", &json!({"KeyId": &key_id})).await,
        "Policy",
    );
    assert_ne!(
        served, kept,
        "case after the rows: the accepted documents must have replaced the default one"
    );
}

/// One row of the principal table: the case, the principal the statement under test names,
/// and the error class it earns — `None` for a principal KMS resolves, so the document is
/// attached.
type PrincipalRow = (&'static str, Value, Option<(&'static str, String)>);

/// R2: a value written as an ARN that is no identity a policy can grant to is refused as the
/// invalid ARN it is, while an identity ARN of this account that IAM holds nothing under is
/// refused as the absent principal it is — two classes, told apart by the ARN's own form.
#[tokio::test]
async fn a_principal_arn_is_one_kms_can_resolve_to_somebody() {
    let router = router_with_identity_services();
    let held_role = iam_role(&router, HELD_ROLE).await;
    let metadata = create_key(&router, &json!({"Description": "principal arns"})).await;
    let key_id = text("setup", &metadata, "KeyId");

    let rows: Vec<PrincipalRow> = vec![
        (
            "a role this account holds",
            json!({"AWS": held_role.clone()}),
            None,
        ),
        (
            "a session of a role this account holds",
            json!({"AWS": format!(
                "arn:aws:sts::{account}:assumed-role/{HELD_ROLE}/a-session",
                account = engine::emulator_account_id()
            )}),
            None,
        ),
        (
            "the account's own root",
            json!({"AWS": in_account("root")}),
            None,
        ),
        (
            // An IAM GROUP is no identity a resource-based policy grants to, so its ARN
            // names nobody — which is a fault of the ARN, not of the account's records.
            "an IAM group's ARN",
            json!({"AWS": in_account("group/admins")}),
            Some(("InvalidArnException", INVALID_POLICY_ARN.to_string())),
        ),
        (
            "an IAM resource type that is no identity",
            json!({"AWS": in_account("policy/AdministratorAccess")}),
            Some(("InvalidArnException", INVALID_POLICY_ARN.to_string())),
        ),
        (
            // An identity ARN carries no Region: IAM and STS write none.
            "an identity ARN carrying a Region",
            json!({"AWS": format!(
                "arn:aws:iam:{REGION}:{account}:role/{HELD_ROLE}",
                account = engine::emulator_account_id()
            )}),
            Some(("InvalidArnException", INVALID_POLICY_ARN.to_string())),
        ),
        (
            // The principal grammar has no partial wildcard, so a value matching identities
            // names none of them.
            "an ARN matching identities by a wildcard",
            json!({"AWS": in_account("role/*")}),
            Some(("InvalidArnException", INVALID_POLICY_ARN.to_string())),
        ),
        (
            "an ARN of another service's resource",
            json!({"AWS": format!(
                "arn:aws:s3:::bucket-{account}",
                account = engine::emulator_account_id()
            )}),
            Some(("InvalidArnException", INVALID_POLICY_ARN.to_string())),
        ),
        (
            // A well-formed identity ARN whose identity the account does not hold is the
            // OTHER class: what the document got wrong is who it names, not how.
            "a role this account does not hold",
            json!({"AWS": in_account(&format!("role/{ABSENT_ROLE}"))}),
            Some((
                "MalformedPolicyDocumentException",
                INVALID_PRINCIPALS.to_string(),
            )),
        ),
        (
            "a session of a role this account does not hold",
            json!({"AWS": format!(
                "arn:aws:sts::{account}:assumed-role/{ABSENT_ROLE}/a-session",
                account = engine::emulator_account_id()
            )}),
            Some((
                "MalformedPolicyDocumentException",
                INVALID_PRINCIPALS.to_string(),
            )),
        ),
    ];

    for (case, principal, refusal) in rows {
        // Under each element that names principals, so the reading is of the principal and
        // not of the element that carried it.
        for element in ["Principal", "NotPrincipal"] {
            let mut statement = json!({
                "Sid": "UnderTest",
                "Effect": "Allow",
                "Action": "kms:Decrypt",
                "Resource": "*",
            });
            statement[element] = principal.clone();
            let policy = document(vec![statement]);
            let case = format!("{case} under {element}");
            for (operation, status, code, message) in
                attached_by_each_operation(&router, &case, &key_id, &policy).await
            {
                let case = format!("{case} through {operation}");
                match &refusal {
                    None => assert_eq!(
                        status, 200,
                        "case {case:?}: a principal KMS resolves is attached, got {status} \
                         {code} {message:?}"
                    ),
                    Some((expected_code, expected_message)) => assert_eq!(
                        (status, code.as_str(), message.as_str()),
                        (400, *expected_code, expected_message.as_str()),
                        "case {case:?}: expected 400 {expected_code} \
                         {expected_message:?}, got {status} {code} {message:?}"
                    ),
                }
            }
        }
    }

    // The document the key serves is one of the accepted ones, in the layout KMS reports a
    // policy in: a refused write changed nothing.
    let served = text(
        "after the rows",
        &ok(&router, "GetKeyPolicy", &json!({"KeyId": &key_id})).await,
        "Policy",
    );
    assert_eq!(
        served,
        reported_policy(&served),
        "case after the rows: the served document is the one KMS reports, got {served}"
    );
}
