// SPDX-License-Identifier: CC0-1.0

//! What the SCOPE a temporary credential was minted with leaves of the authorities in force
//! on a KMS key, over the awsJson1_1 wire.
//!
//! RULE: the session policies a mint passed CAP what a credential may do and grant nothing of
//! their own — "the resulting session's permissions are the intersection of the role's
//! identity-based policies and the session policies" (`AssumeRoleRequest$Policy`, the token
//! service's model) — so a use of a key the scope does not allow is refused
//! `AccessDeniedException` (HTTP 400) even where the key's own policy and the caller's
//! identity-based documents allow it, with the sentence naming the SESSION POLICY as the
//! document that withheld the grant; a `Deny` in the scope refuses outright; and a credential
//! no mint scoped is capped by nothing.
//!
//! The rows differ along what the rule generalises over: which credential the request
//! presents (a federated-user session the account's own credential minted, a session of a
//! role whose own policy allows every KMS action, and the account's own unscoped
//! credential), what its scope says about the call (an `Allow` of the action on the key, an
//! `Allow` of another action, an `Allow` on another key, an explicit `Deny`, no scope at
//! all), and which call is made (a use of a key, and an operation that names no key at all).
//!
//! The sessions are minted through the token service's OWN operations over the same engine
//! (`tests/all/grant_authorization.rs`'s harness), so the scope this service reads is the one
//! `sts:AssumeRole` / `sts:GetFederationToken` recorded.

use serde_json::{json, Value};

use super::grant_authorization::{
    account_root_statement, assert_denied, identity_allow, policy, Emulator, ACCOUNT_KEY,
};
use super::harness::{b64, text, REGION};

/// The payload a row seals before it asks for it back.
const PAYLOAD: &[u8] = b"sixteen bytes!!!";

/// The version every policy document below declares.
const POLICY_VERSION: &str = "2012-10-17";

/// A session policy with one statement: `effect` of `action` on `resource`.
pub(crate) fn scope(effect: &str, action: &str, resource: &str) -> String {
    json!({
        "Version": POLICY_VERSION,
        "Statement": [{"Effect": effect, "Action": action, "Resource": resource}],
    })
    .to_string()
}

/// The sentence AWS refuses a request no session policy allows with.
fn no_session_policy(principal: &str, action: &str, resource: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} \
         because no session policy allows the {action} action"
    )
}

/// The sentence AWS refuses a request a session policy explicitly denied with.
fn session_policy_deny(principal: &str, action: &str, resource: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} \
         with an explicit deny in a session policy"
    )
}

/// The ARN an account-level action is judged against: every KMS resource of this account in
/// `region`, which is what an action carrying no resource type is written against in a
/// policy.
pub(crate) fn service_wildcard(region: &str) -> String {
    format!(
        "arn:aws:kms:{region}:{account}:*",
        account = engine::emulator_account_id()
    )
}

/// Mint a FEDERATED-USER session with the account's own credential, scoped by `session_policy`
/// when one is given, and answer its access key id and the ARN the token service reports for
/// it.
///
/// "You must call the `GetFederationToken` operation using the long-term security credentials"
/// (`GetFederationToken`), so the mint is made with the account's own published credential —
/// the identity whose documents are in force for the session it vends, and the one no
/// identity-based policy bounds, which leaves the scope as the whole of what the credential
/// may do.
pub(crate) async fn federated_session(
    emulator: &Emulator,
    name: &str,
    session_policy: Option<&str>,
) -> (String, String) {
    let mut params = vec![("Name", name.to_string())];
    if let Some(document) = session_policy {
        params.push(("Policy", document.to_string()));
    }
    let (status, body) = emulator
        .query("sts", "2011-06-15", "GetFederationToken", &params)
        .await;
    assert_eq!(
        status, 200,
        "minting the federated session {name:?} must succeed, got {status} {body}"
    );
    (
        xml_element(&body, "AccessKeyId")
            .unwrap_or_else(|| panic!("GetFederationToken must answer an AccessKeyId, got {body}")),
        xml_element(&body, "Arn")
            .unwrap_or_else(|| panic!("GetFederationToken must answer the session Arn, got {body}")),
    )
}

/// Create a role allowing every KMS action, assume it with `session_policy` as the scope the
/// credential is minted with, and answer the session's access key id and ARN.
///
/// Shared with the sibling suite `tests/all/explicit_deny_refusal_sentence.rs`, which needs
/// the same scoped credential to assert how a refusal the scope decided is WORDED: one helper,
/// so both suites mint the scope the same way.
pub(crate) async fn role_session(
    emulator: &Emulator,
    role_name: &str,
    session_policy: &str,
) -> (String, String) {
    let account = engine::emulator_account_id();
    let trust = json!({
        "Version": POLICY_VERSION,
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": format!("arn:aws:iam::{account}:root")},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    for (action, params) in [
        (
            "CreateRole",
            vec![
                ("RoleName", role_name.to_string()),
                ("AssumeRolePolicyDocument", trust),
            ],
        ),
        (
            "PutRolePolicy",
            vec![
                ("RoleName", role_name.to_string()),
                ("PolicyName", "inline".to_string()),
                ("PolicyDocument", identity_allow(json!("kms:*"), "*")),
            ],
        ),
    ] {
        let (status, body) = emulator.query("iam", "2010-05-08", action, &params).await;
        assert_eq!(
            status, 200,
            "{action} for {role_name:?} must succeed, got {status} {body}"
        );
    }
    let (status, body) = emulator
        .query(
            "sts",
            "2011-06-15",
            "AssumeRole",
            &[
                ("RoleArn", format!("arn:aws:iam::{account}:role/{role_name}")),
                ("RoleSessionName", "probe".to_string()),
                ("Policy", session_policy.to_string()),
            ],
        )
        .await;
    assert_eq!(
        status, 200,
        "assuming {role_name:?} must succeed, got {status} {body}"
    );
    (
        xml_element(&body, "AccessKeyId")
            .unwrap_or_else(|| panic!("AssumeRole must answer an AccessKeyId, got {body}")),
        xml_element(&body, "Arn")
            .unwrap_or_else(|| panic!("AssumeRole must answer the session Arn, got {body}")),
    )
}

/// The text of the first `<name>…</name>` element of an awsQuery response. A copy, for the
/// reason `tests/all/grant_authorization.rs` records: an integration-test module cannot be
/// imported across crates.
fn xml_element(body: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = body.find(&open)? + open.len();
    let end = body[start..].find(&close)? + start;
    Some(body[start..end].to_string())
}

/// The ciphertext of [`PAYLOAD`] under `key_id`, sealed with the account's own credential,
/// for a row that asks for the plaintext back.
async fn sealed(emulator: &Emulator, key_id: &str) -> String {
    let answered = emulator
        .ok(
            ACCOUNT_KEY,
            "Encrypt",
            &json!({"KeyId": key_id, "Plaintext": b64(PAYLOAD)}),
        )
        .await;
    text("setup", &answered, "CiphertextBlob")
}

/// What one row expects of a call.
#[derive(Clone, Copy, Debug)]
enum Expect {
    /// The call is served: every authority in force allows it and the scope leaves it.
    Served,
    /// Refused because the scope states nothing about the call.
    NoSessionPolicy,
    /// Refused because the scope denies it outright.
    SessionPolicyDeny,
}

/// RULE: a credential's scope caps what the authorities in force on a key grant it, and the
/// refusal of a call outside that scope names the session policy as the document that
/// withheld the grant.
#[tokio::test]
async fn a_session_policy_caps_what_the_key_and_the_identity_grant() {
    let emulator = Emulator::new();
    // Two keys of this account, each carrying the default key policy — the one that
    // delegates to the account — so what decides a row is the identity's documents and the
    // scope, not a statement written for the test.
    let (subject_id, subject_arn) = emulator.key(Some(&policy(json!([account_root_statement()])))).await;
    let (other_id, other_arn) = emulator.key(Some(&policy(json!([account_root_statement()])))).await;
    // A ciphertext of each key, sealed with the account's own credential, for the rows that
    // ask for the plaintext back.
    let subject_ciphertext = sealed(&emulator, &subject_id).await;
    let other_ciphertext = sealed(&emulator, &other_id).await;

    // The credentials the rows present: a federated-user session the account's own
    // credential minted (scoped, and unscoped), a session of a role that allows every KMS
    // action (scoped), and the account's own credential itself.
    let decrypt_subject = scope("Allow", "kms:Decrypt", &subject_arn);
    let (federated_key, federated_arn) =
        federated_session(&emulator, "worker", Some(&decrypt_subject)).await;
    let (denied_key, denied_arn) = federated_session(
        &emulator,
        "denied",
        Some(&scope("Deny", "kms:Decrypt", &subject_arn)),
    )
    .await;
    let (wide_key, wide_arn) = federated_session(
        &emulator,
        "wide",
        Some(&scope("Allow", "kms:*", "*")),
    )
    .await;
    let (role_key, role_arn) = role_session(&emulator, "ScopedRole", &decrypt_subject).await;

    struct Row {
        case: String,
        access_key_id: String,
        principal: String,
        operation: &'static str,
        body: Value,
        action: &'static str,
        resource: String,
        expect: Expect,
    }

    let use_of = |case: &str,
                  key: &String,
                  principal: &String,
                  operation: &'static str,
                  body: Value,
                  resource: &String,
                  expect: Expect| Row {
        case: case.to_string(),
        access_key_id: key.clone(),
        principal: principal.clone(),
        operation,
        body,
        action: match operation {
            "Decrypt" => "kms:Decrypt",
            "Encrypt" => "kms:Encrypt",
            _ => "kms:GenerateDataKey",
        },
        resource: resource.clone(),
        expect,
    };

    let rows: Vec<Row> = vec![
        use_of(
            "the one use the scope allows",
            &federated_key,
            &federated_arn,
            "Decrypt",
            json!({"CiphertextBlob": subject_ciphertext}),
            &subject_arn,
            Expect::Served,
        ),
        use_of(
            "another action on the same key",
            &federated_key,
            &federated_arn,
            "Encrypt",
            json!({"KeyId": subject_id, "Plaintext": b64(PAYLOAD)}),
            &subject_arn,
            Expect::NoSessionPolicy,
        ),
        use_of(
            "the allowed action on another key",
            &federated_key,
            &federated_arn,
            "Decrypt",
            json!({"CiphertextBlob": other_ciphertext}),
            &other_arn,
            Expect::NoSessionPolicy,
        ),
        use_of(
            "a scope that denies the action outright",
            &denied_key,
            &denied_arn,
            "Decrypt",
            json!({"CiphertextBlob": subject_ciphertext}),
            &subject_arn,
            Expect::SessionPolicyDeny,
        ),
        use_of(
            "a scope that allows every action on every resource",
            &wide_key,
            &wide_arn,
            "Encrypt",
            json!({"KeyId": subject_id, "Plaintext": b64(PAYLOAD)}),
            &subject_arn,
            Expect::Served,
        ),
        use_of(
            "a role session the scope allows the use",
            &role_key,
            &role_arn,
            "Decrypt",
            json!({"CiphertextBlob": subject_ciphertext}),
            &subject_arn,
            Expect::Served,
        ),
        use_of(
            "a role session asking what its scope withholds",
            &role_key,
            &role_arn,
            "Encrypt",
            json!({"KeyId": subject_id, "Plaintext": b64(PAYLOAD)}),
            &subject_arn,
            Expect::NoSessionPolicy,
        ),
        // The credential NO mint scoped: capped by nothing, which is what tells the rows
        // above from a key nobody may use at all.
        use_of(
            "the account's own credential, which no scope bounds",
            &ACCOUNT_KEY.to_string(),
            &format!(
                "arn:aws:iam::{}:user/emulator",
                engine::emulator_account_id()
            ),
            "Encrypt",
            json!({"KeyId": subject_id, "Plaintext": b64(PAYLOAD)}),
            &subject_arn,
            Expect::Served,
        ),
    ];

    for row in rows {
        let (status, payload) = emulator
            .call(&row.access_key_id, row.operation, &row.body)
            .await;
        let case = &row.case;
        match row.expect {
            Expect::Served => assert_eq!(
                status, 200,
                "case {case:?}: expected the call to be served, got {status} with {payload}"
            ),
            Expect::NoSessionPolicy => assert_denied(
                case,
                status,
                &payload,
                &no_session_policy(&row.principal, row.action, &row.resource),
            ),
            Expect::SessionPolicyDeny => assert_denied(
                case,
                status,
                &payload,
                &session_policy_deny(&row.principal, row.action, &row.resource),
            ),
        }
    }
}

/// RULE: the same cap holds for an operation that names NO key, which is decided against the
/// service's own wildcard ARN: a scope that does not allow the action withholds it however
/// wide the identity's documents are.
#[tokio::test]
async fn a_session_policy_caps_an_operation_that_names_no_key() {
    let emulator = Emulator::new();
    let wildcard = service_wildcard(REGION);
    let (scoped_key, scoped_arn) = federated_session(
        &emulator,
        "lister",
        Some(&scope("Allow", "kms:ListKeys", &wildcard)),
    )
    .await;

    // (case, the operation, its IAM action, what the scope leaves of it)
    let rows: Vec<(&str, &str, &str, Expect)> = vec![
        ("the one action the scope allows", "ListKeys", "kms:ListKeys", Expect::Served),
        (
            "another account-level action",
            "ListAliases",
            "kms:ListAliases",
            Expect::NoSessionPolicy,
        ),
        (
            "an account-level action that creates a resource",
            "CreateKey",
            "kms:CreateKey",
            Expect::NoSessionPolicy,
        ),
    ];
    for (case, operation, action, expect) in rows {
        let body = match operation {
            "ListAliases" => json!({"Limit": 1}),
            "CreateKey" => json!({"Description": "scoped"}),
            _ => json!({}),
        };
        let (status, payload) = emulator.call(&scoped_key, operation, &body).await;
        match expect {
            Expect::Served => assert_eq!(
                status, 200,
                "case {case:?}: expected the call to be served, got {status} with {payload}"
            ),
            _ => assert_denied(
                case,
                status,
                &payload,
                &no_session_policy(&scoped_arn, action, &wildcard),
            ),
        }
    }

    // The account's own credential still performs each of them, so what the rows above
    // prove is the scope rather than an emulator that refuses them all.
    for (operation, body) in [
        ("ListKeys", json!({})),
        ("ListAliases", json!({"Limit": 1})),
        ("CreateKey", json!({"Description": "unscoped"})),
    ] {
        let (status, payload) = emulator.call(ACCOUNT_KEY, operation, &body).await;
        assert_eq!(
            status, 200,
            "case {operation:?} with the account's own credential: expected the call to be \
             served, got {status} with {payload}"
        );
    }
}
