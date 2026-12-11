// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the EFS file-system-policy slice: `PutFileSystemPolicy` and
//! `DescribeFileSystemPolicy`.
//!
//! The rules these assert, over a SET of documents rather than on one recorded call:
//!
//! * a `FileSystemPolicy` is a document a file system CARRIES — a file system none was
//!   ever stored on answers the read with 404 `PolicyNotFound` and no sentence;
//! * the WRITE echoes the document the request submitted, byte for byte, while what is
//!   STORED — and so what the read reports — is that document re-serialized in the one
//!   canonical layout an attached policy is reported in, with every value inside a
//!   statement's `Condition` written as the string the policy language defines a condition
//!   value as;
//! * a document that is not an IAM resource-based policy is refused 400
//!   `InvalidPolicyException` with AWS's fixed sentence for that class, and so is one whose
//!   explicit `Deny` would leave the calling principal unable to make a future
//!   `PutFileSystemPolicy` request on this file system — the POLICY LOCKOUT SAFETY CHECK —
//!   unless the request sets `BypassPolicyLockoutSafetyCheck`;
//! * that check asks the question of THIS request, so a `Deny` whose condition
//!   demonstrably does not hold for a `PutFileSystemPolicy` call locks nobody out and is
//!   stored without a bypass;
//! * a value outside a modelled constraint is refused before the handler runs, with the
//!   value the request carried quoted in the clause;
//! * a delete returns the file system to the default policy, which is where one that never
//!   carried an explicit policy already is, so it is idempotent;
//! * every refusal stores nothing.
//!
//! The tables vary what the rules generalise over: which element of the policy grammar a
//! document breaks, how the `Deny` reaches the caller (every principal, the account root,
//! the bare account id, an action wildcard, a `NotAction`, an omitted `Resource`), which
//! statements leave the path open (another action, another resource, another account, an
//! `Allow`), and the form of the `FileSystemId`.

use serde_json::{json, Value};
use service_com_amazonaws_efs_magnolioapiservice_v20150201::state;

use crate::harness::{policy_document as policy, settle, Emulator, Reply};

/// The sentence the policy-lockout safety check refuses a request with, as AWS words it:
/// fixed text that names the member bypassing the check and interpolates nothing from the
/// request.
const LOCKOUT_MESSAGE: &str =
    "This policy would prevent future FileSystemPolicy updates. Retry the request with the \
     BypassPolicyLockoutSafetyCheck parameter to apply this policy.";

/// The IAM action a file system's own policy can withhold — the one that replaces that
/// policy.
const POLICY_MANAGEMENT_ACTION: &str = "elasticfilesystem:PutFileSystemPolicy";

/// The sentence a document that is not a readable IAM resource-based policy is refused
/// with, as AWS words it: fixed text for the whole class, quoting neither the document, nor
/// a parse position, nor the member name — which is why one sentence covers every clause of
/// the grammar a document can break (the model declares ONE error for a malformed document
/// and for "a parameter value that is not valid or a missing required parameter", and the
/// recorded sentence names no defect, element or position).
const INVALID_POLICY_MESSAGE: &str = "Invalid policy JSON structure.";

/// `com.amazonaws.efs#Policy`'s modelled `@length` maximum
/// (`smithy_query(query="shape",shape="Policy")`: `@length` 1..20000), which
/// `PutFileSystemPolicy`'s own documentation states twice — "EFS file system policies have
/// a 20,000 character limit".
const POLICY_MAX_LENGTH: usize = 20_000;

/// The account segment of an ARN: `arn:<partition>:<service>:<region>:<account>:<rest>`.
fn account_of(arn: &str) -> String {
    arn.split(':').nth(4).unwrap_or_default().to_string()
}

/// The whole `PolicyNotFound` refusal: the modelled status and error shape, its
/// `ErrorCode` member (optional in the model, and filled: Amazon EFS answers the policy
/// reads' not-found with the class in the body too), and NO sentence — present in the
/// error document as JSON `null`.
fn assert_policy_not_found(case: &str, reply: &Reply) {
    assert_eq!(
        reply.status, 404,
        "case {case:?}: expected HTTP 404, got {} {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error_type.as_deref(),
        Some("PolicyNotFound"),
        "case {case:?}: expected the modelled PolicyNotFound, got {:?}",
        reply.error_type
    );
    assert_eq!(
        reply.string("ErrorCode"),
        "PolicyNotFound",
        "case {case:?}: unexpected ErrorCode, got {:?}",
        reply.get("ErrorCode")
    );
    assert!(
        reply.get("Message").is_null(),
        "case {case:?}: the refusal carries no sentence, got {:?}",
        reply.get("Message")
    );
}

/// The whole `InvalidPolicyException` refusal: "Returned if the FileSystemPolicy is
/// malformed or contains an error ... Returned in the case of a policy lockout safety
/// check error."
///
/// Its body carries the sentence alone: this class's `ErrorCode` member is optional in
/// the model and EFS leaves it out, the class travelling in `x-amzn-errortype` instead.
fn assert_invalid_policy(case: &str, reply: &Reply, expected_message: &str) {
    assert_eq!(
        reply.status, 400,
        "case {case:?}: expected HTTP 400, got {} {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error_type.as_deref(),
        Some("InvalidPolicyException"),
        "case {case:?}: expected the modelled InvalidPolicyException, got {:?}",
        reply.error_type
    );
    assert_eq!(
        reply.body.as_object().and_then(|body| body.get("ErrorCode")),
        None,
        "case {case:?}: this class's optional ErrorCode member must be absent, got {:?}",
        reply.body
    );
    let message = reply.string("Message");
    assert_eq!(
        message, expected_message,
        "case {case:?}: unexpected Message, got {message:?}"
    );
}

/// One row of the lockout table: the case, and the document BUILDER it applies — a
/// builder rather than a document, because each row is applied to its own file system and
/// names that file system's ARN.
type LockoutRow = (&'static str, fn(&str) -> Value);

/// The documents whose `Deny` reaches the calling principal for
/// [`POLICY_MANAGEMENT_ACTION`] on the file system each is built against, so the lockout
/// safety check refuses each of them. Every row denies through a DIFFERENT spelling of the
/// same rule.
fn lockout_documents() -> Vec<LockoutRow> {
    vec![
        (
            "denies the action to every principal on this file system",
            |arn| {
                policy(json!({
                    "Effect": "Deny",
                    "Principal": "*",
                    "Action": POLICY_MANAGEMENT_ACTION,
                    "Resource": arn,
                }))
            },
        ),
        (
            "denies every action of this service on every resource",
            |_| {
                policy(json!({
                    "Effect": "Deny",
                    "Principal": { "AWS": "*" },
                    "Action": "elasticfilesystem:*",
                    "Resource": "*",
                }))
            },
        ),
        ("denies the action through a wildcard", |arn| {
            policy(json!({
                "Effect": "Deny",
                "Principal": "*",
                "Action": "elasticfilesystem:Put*",
                "Resource": arn,
            }))
        }),
        (
            "denies the caller's account root among several actions",
            |arn| {
                policy(json!({
                    "Effect": "Deny",
                    "Principal": { "AWS": format!("arn:aws:iam::{}:root", account_of(arn)) },
                    "Action": ["elasticfilesystem:ClientMount", POLICY_MANAGEMENT_ACTION],
                    "Resource": arn,
                }))
            },
        ),
        (
            "denies the caller's account named by its bare id",
            |arn| {
                policy(json!({
                    "Effect": "Deny",
                    "Principal": { "AWS": account_of(arn) },
                    "Action": "*",
                    "Resource": arn,
                }))
            },
        ),
        ("denies everything except one client action", |arn| {
            policy(json!({
                "Effect": "Deny",
                "Principal": "*",
                "NotAction": "elasticfilesystem:ClientMount",
                "Resource": arn,
            }))
        }),
        (
            "denies the action with no Resource element, which covers the file system the \
             policy is attached to",
            |_| {
                policy(json!({
                    "Effect": "Deny",
                    "Principal": "*",
                    "Action": POLICY_MANAGEMENT_ACTION,
                }))
            },
        ),
        (
            "denies the action beside an Allow of it, which an explicit Deny overrides",
            |arn| {
                json!({
                    "Version": "2012-10-17",
                    "Statement": [
                        {
                            "Effect": "Allow",
                            "Principal": "*",
                            "Action": POLICY_MANAGEMENT_ACTION,
                            "Resource": arn,
                        },
                        {
                            "Effect": "Deny",
                            "Principal": "*",
                            "Action": POLICY_MANAGEMENT_ACTION,
                            "Resource": arn,
                        },
                    ],
                })
            },
        ),
    ]
}

/// The documents that leave the calling principal a path to a future
/// [`POLICY_MANAGEMENT_ACTION`] on the file system `arn`, so the lockout safety check
/// accepts each of them without a bypass.
fn accepted_documents(arn: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "allows mounting to every principal and denies nothing",
            policy(json!({
                "Effect": "Allow",
                "Principal": "*",
                "Action": ["elasticfilesystem:ClientMount", "elasticfilesystem:ClientWrite"],
                "Resource": arn,
            })),
        ),
        (
            "denies another action of this service",
            policy(json!({
                "Effect": "Deny",
                "Principal": "*",
                "Action": "elasticfilesystem:ClientWrite",
                "Resource": arn,
            })),
        ),
        (
            "denies the action to a principal in another account",
            policy(json!({
                "Effect": "Deny",
                "Principal": { "AWS": "arn:aws:iam::210987654321:root" },
                "Action": POLICY_MANAGEMENT_ACTION,
                "Resource": arn,
            })),
        ),
        (
            "denies the action on another file system",
            policy(json!({
                "Effect": "Deny",
                "Principal": "*",
                "Action": POLICY_MANAGEMENT_ACTION,
                "Resource": format!(
                    "arn:aws:elasticfilesystem:us-east-1:{}:file-system/fs-0123456789abcdef",
                    account_of(arn)
                ),
            })),
        ),
        (
            "allows the action, which keeps the path open",
            policy(json!({
                "Effect": "Allow",
                "Principal": "*",
                "Action": POLICY_MANAGEMENT_ACTION,
                "Resource": arn,
            })),
        ),
        (
            "says nothing about the action at all",
            policy(json!({
                "Effect": "Allow",
                "Principal": { "AWS": format!("arn:aws:iam::{}:root", account_of(arn)) },
                "Action": "elasticfilesystem:ClientRootAccess",
                "Resource": "*",
            })),
        ),
    ]
}

#[tokio::test]
async fn a_stored_policy_round_trips_and_its_rendering_is_a_fixed_point() {
    let efs = Emulator::new();
    let created = efs
        .create_file_system(json!({ "CreationToken": "policy-round-trip" }))
        .await;
    assert_eq!(
        created.status, 201,
        "CreateFileSystem: expected 201, got {} {:?}",
        created.status, created.body
    );
    let file_system_id = created.string("FileSystemId");
    let file_system_arn = created.string("FileSystemArn");
    settle().await;

    // Before any set, the file system carries no policy at all.
    assert_policy_not_found(
        "the read before any set",
        &efs.describe_file_system_policy(&file_system_id).await,
    );

    for (case, document) in accepted_documents(&file_system_arn) {
        let submitted = document.to_string();
        let put = efs
            .put_file_system_policy(&file_system_id, json!({ "Policy": submitted.clone() }))
            .await;
        assert_eq!(
            put.status, 200,
            "case {case:?}: PutFileSystemPolicy expected 200, got {} {:?}",
            put.status, put.body
        );
        assert_eq!(
            put.string("FileSystemId"),
            file_system_id,
            "case {case:?}: the acceptance names the file system it applies to, got {:?}",
            put.get("FileSystemId")
        );
        // The WRITE echoes the submitted document, byte for byte.
        assert_eq!(
            put.string("Policy"),
            submitted,
            "case {case:?}: the write echoes the submitted document, got {:?}",
            put.get("Policy")
        );

        // ROUND TRIP: an independent read observes the STORED document — the submitted one
        // re-serialized in the canonical layout.
        let described = efs.describe_file_system_policy(&file_system_id).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: DescribeFileSystemPolicy expected 200, got {} {:?}",
            described.status, described.body
        );
        let reported = described.string("Policy");
        // Whatever the layout, it is the same POLICY: the read's document parses equal to
        // the submitted one. WHICH layout the read reports is pinned, text for text, by
        // `the_read_reports_the_stored_document_in_aws_layout`.
        let parsed: Value = serde_json::from_str(&reported)
            .unwrap_or_else(|error| panic!("case {case:?}: reported Policy is JSON: {error}"));
        assert_eq!(
            parsed, document,
            "case {case:?}: the read's document parses equal to the submitted one, got \
             {reported:?}"
        );
        assert_eq!(
            described.string("FileSystemId"),
            file_system_id,
            "case {case:?}: the read names the file system, got {:?}",
            described.get("FileSystemId")
        );

        // The stored rendering is a fixed point: a client that puts back what it read sees
        // no drift, so a store/read loop terminates.
        let again = efs
            .put_file_system_policy(&file_system_id, json!({ "Policy": reported.clone() }))
            .await;
        assert_eq!(
            again.string("Policy"),
            reported,
            "case {case:?}: re-storing the reported document echoes it unchanged, got {:?}",
            again.get("Policy")
        );
        assert_eq!(
            efs.describe_file_system_policy(&file_system_id)
                .await
                .string("Policy"),
            reported,
            "case {case:?}: re-storing the reported document stores it unchanged"
        );
    }
}

#[tokio::test]
async fn deleting_the_policy_returns_the_file_system_to_the_default_and_is_idempotent() {
    // (case, the policy stored before the delete, or `None` for a file system that never
    // carried one). "The default FileSystemPolicy goes into effect once the existing
    // policy is deleted", which is the state a file system with no explicit policy is
    // already in — so the delete lands in the same state from either side.
    let efs = Emulator::new();
    let created = efs
        .create_file_system(json!({ "CreationToken": "policy-delete" }))
        .await;
    let file_system_id = created.string("FileSystemId");
    let file_system_arn = created.string("FileSystemArn");
    settle().await;

    let mut stored: Vec<(&str, Option<Value>)> = vec![("no policy was ever stored", None)];
    stored.extend(
        accepted_documents(&file_system_arn)
            .into_iter()
            .map(|(case, document)| (case, Some(document))),
    );

    for (case, document) in stored {
        if let Some(document) = &document {
            let put = efs
                .put_file_system_policy(
                    &file_system_id,
                    json!({ "Policy": document.to_string() }),
                )
                .await;
            assert_eq!(
                put.status, 200,
                "case {case:?}: PutFileSystemPolicy expected 200, got {} {:?}",
                put.status, put.body
            );
        }

        // Deleting twice is deleting once: the operation models no not-found error for
        // the policy, so both calls are accepted and both leave the same state.
        for attempt in 1..=2 {
            let row = format!("{case} (delete {attempt})");
            let deleted = efs.delete_file_system_policy(&file_system_id).await;
            assert_eq!(
                deleted.status, 200,
                "case {row:?}: DeleteFileSystemPolicy expected 200, got {} {:?}",
                deleted.status, deleted.body
            );
            assert_eq!(
                deleted.body_len, 0,
                "case {row:?}: the modelled output is empty, got a {}-byte body",
                deleted.body_len
            );
            assert_policy_not_found(
                &row,
                &efs.describe_file_system_policy(&file_system_id).await,
            );
        }
    }

    // An id no file system in this account holds, and a file system that is not yet
    // available, are refused the same way the other policy entry points refuse them.
    let missing = "fs-00000000deadbeef";
    let refused = efs.delete_file_system_policy(missing).await;
    assert_eq!(
        refused.status, 404,
        "case the delete on an unknown file system: expected HTTP 404, got {} {:?}",
        refused.status, refused.body
    );
    assert_eq!(
        refused.string("Message"),
        state::file_system_not_found_message(missing),
        "case the delete on an unknown file system: unexpected Message, got {:?}",
        refused.get("Message")
    );

    let creating = efs
        .create_file_system(json!({ "CreationToken": "policy-delete-while-creating" }))
        .await;
    let creating_id = creating.string("FileSystemId");
    let refused = efs.delete_file_system_policy(&creating_id).await;
    assert_eq!(
        refused.status, 409,
        "case the delete on a creating file system: expected HTTP 409, got {} {:?}",
        refused.status, refused.body
    );
    assert_eq!(
        refused.error_type.as_deref(),
        Some("IncorrectFileSystemLifeCycleState"),
        "case the delete on a creating file system: expected the modelled \
         IncorrectFileSystemLifeCycleState, got {:?}",
        refused.error_type
    );
    settle().await;
}

#[tokio::test]
async fn the_lockout_safety_check_refuses_a_deny_of_future_policy_updates() {
    let efs = Emulator::new();

    // One file system per row: a row's document must be decided by the request alone, so
    // it is never judged against a policy another row stored.
    for (index, (case, build)) in lockout_documents().into_iter().enumerate() {
        let created = efs
            .create_file_system(json!({ "CreationToken": format!("policy-lockout-{index}") }))
            .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: CreateFileSystem expected 201, got {} {:?}",
            created.status, created.body
        );
        let file_system_id = created.string("FileSystemId");
        let file_system_arn = created.string("FileSystemArn");
        settle().await;

        // The row's document, built against THIS file system's own ARN.
        let document = build(&file_system_arn);
        let submitted = document.to_string();

        let refused = efs
            .put_file_system_policy(&file_system_id, json!({ "Policy": submitted.clone() }))
            .await;
        assert_invalid_policy(case, &refused, LOCKOUT_MESSAGE);
        // Effect-free: the refusal left no policy behind.
        assert_policy_not_found(case, &efs.describe_file_system_policy(&file_system_id).await);

        // "Set BypassPolicyLockoutSafetyCheck to True only when you intend to prevent the
        // IAM principal that is making the request from making subsequent
        // PutFileSystemPolicy requests on this file system": the SAME document is
        // accepted when the request asks for the check to be bypassed.
        let bypassed = efs
            .put_file_system_policy(
                &file_system_id,
                json!({ "Policy": submitted.clone(), "BypassPolicyLockoutSafetyCheck": true }),
            )
            .await;
        assert_eq!(
            bypassed.status, 200,
            "case {case:?}: the bypassing request expected 200, got {} {:?}",
            bypassed.status, bypassed.body
        );
        assert_eq!(
            bypassed.string("Policy"),
            submitted,
            "case {case:?}: the bypassing write echoes the submitted document, got {:?}",
            bypassed.get("Policy")
        );
        let described = efs.describe_file_system_policy(&file_system_id).await;
        let reported = described.string("Policy");
        let parsed: Value = serde_json::from_str(&reported)
            .unwrap_or_else(|error| panic!("case {case:?}: reported Policy is JSON: {error}"));
        assert_eq!(
            parsed, document,
            "case {case:?}: the read observes the bypassed document, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_document_that_is_not_a_resource_policy_is_refused_and_stores_nothing() {
    // (case, the `Policy` the request carries). Each row breaks one clause of the IAM
    // JSON policy grammar: the document is an object; a `Version` it declares is one the
    // language defines; `Statement` is required and holds at least one statement object;
    // and a RESOURCE-based statement carries an `Effect` of Allow or Deny, at least one
    // action and at least one principal.
    let malformed: Vec<(&str, String)> = vec![
        ("not JSON at all", "this is not a policy".to_string()),
        ("a JSON scalar", "5".to_string()),
        ("a JSON array", "[]".to_string()),
        ("an object with no Statement", json!({ "Version": "2012-10-17" }).to_string()),
        (
            "an empty Statement list",
            json!({ "Version": "2012-10-17", "Statement": [] }).to_string(),
        ),
        (
            "a statement that is not an object",
            json!({ "Version": "2012-10-17", "Statement": ["Allow"] }).to_string(),
        ),
        (
            "a policy version that does not exist",
            json!({
                "Version": "2020-01-01",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": "*",
                    "Action": "elasticfilesystem:ClientMount",
                }],
            })
            .to_string(),
        ),
        (
            "a statement with no Effect",
            policy(json!({
                "Principal": "*",
                "Action": "elasticfilesystem:ClientMount",
            }))
            .to_string(),
        ),
        (
            "a statement whose effect does not exist",
            policy(json!({
                "Effect": "Permit",
                "Principal": "*",
                "Action": "elasticfilesystem:ClientMount",
            }))
            .to_string(),
        ),
        (
            "a statement that names no action",
            policy(json!({ "Effect": "Allow", "Principal": "*" })).to_string(),
        ),
        (
            "a statement that names no principal",
            policy(json!({
                "Effect": "Allow",
                "Action": "elasticfilesystem:ClientMount",
            }))
            .to_string(),
        ),
    ];

    let efs = Emulator::new();
    let file_system_id = efs.available_file_system("policy-grammar").await;

    for (case, document) in malformed {
        // The grammar is judged before the lockout safety check, so a bypass does not
        // make a document that is not a policy storable.
        for bypass in [false, true] {
            let row = format!("{case} (bypass {bypass})");
            let refused = efs
                .put_file_system_policy(
                    &file_system_id,
                    json!({ "Policy": document, "BypassPolicyLockoutSafetyCheck": bypass }),
                )
                .await;
            // AWS words this class with ONE fixed sentence, whichever clause of the policy
            // grammar the document broke: it quotes nothing of the document.
            assert_invalid_policy(&row, &refused, INVALID_POLICY_MESSAGE);
            assert_policy_not_found(
                &row,
                &efs.describe_file_system_policy(&file_system_id).await,
            );
        }
    }
}

#[tokio::test]
async fn the_file_system_policy_operations_refuse_what_they_cannot_serve() {
    let efs = Emulator::new();

    // An id no file system in this account holds: both entry points refuse with the one
    // request-derived sentence.
    let missing = "fs-00000000deadbeef";
    let open_policy = policy(json!({
        "Effect": "Allow",
        "Principal": "*",
        "Action": POLICY_MANAGEMENT_ACTION,
        "Resource": "*",
    }))
    .to_string();
    for (case, reply) in [
        (
            "the read of an unknown file system",
            efs.describe_file_system_policy(missing).await,
        ),
        (
            "a set on an unknown file system",
            efs.put_file_system_policy(missing, json!({ "Policy": open_policy.clone() }))
                .await,
        ),
    ] {
        assert_eq!(
            reply.status, 404,
            "case {case:?}: expected HTTP 404, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_type.as_deref(),
            Some("FileSystemNotFound"),
            "case {case:?}: expected the modelled FileSystemNotFound, got {:?}",
            reply.error_type
        );
        assert_eq!(
            reply.string("Message"),
            state::file_system_not_found_message(missing),
            "case {case:?}: unexpected Message, got {:?}",
            reply.get("Message")
        );
    }

    // `IncorrectFileSystemLifeCycleState`: "Returned if the file system's lifecycle state
    // is not available" — a file system still `creating` takes no policy, and the refusal
    // stores nothing.
    let creating = efs
        .create_file_system(json!({ "CreationToken": "policy-while-creating" }))
        .await;
    let creating_id = creating.string("FileSystemId");
    let refused = efs
        .put_file_system_policy(&creating_id, json!({ "Policy": open_policy }))
        .await;
    assert_eq!(
        refused.status, 409,
        "case the set on a creating file system: expected HTTP 409, got {} {:?}",
        refused.status, refused.body
    );
    assert_eq!(
        refused.error_type.as_deref(),
        Some("IncorrectFileSystemLifeCycleState"),
        "case the set on a creating file system: expected the modelled \
         IncorrectFileSystemLifeCycleState, got {:?}",
        refused.error_type
    );
    settle().await;
    assert_policy_not_found(
        "the read after a set refused for the lifecycle state",
        &efs.describe_file_system_policy(&creating_id).await,
    );
}

/// RULE: `DescribeFileSystemPolicy` reports the STORED document — the submitted one
/// re-serialized in the one layout an attached policy is reported in: each member of an
/// object on its own line indented two spaces per enclosing object, a space on BOTH sides
/// of the key/value colon, an array laid out inline so a statement list reads `[ {` … `} ]`,
/// a one-value list of the elements the policy language documents as "a string or an array
/// of strings" written as that string alone, and every value inside a statement's
/// `Condition` written as a string, which is what the language defines a condition value as.
///
/// The rows differ along what that rule generalises over: the whitespace the document was
/// submitted with, the JSON type of a condition's value, the arity of a value list, the
/// nesting of an object, and the number of statements. The last row is the rendering itself,
/// re-submitted: the layout is a FIXED POINT, so a client that stores what it read sees no
/// drift.
#[tokio::test]
async fn the_read_reports_the_stored_document_in_aws_layout() {
    // (case, the document as the request submits it, the text the read reports)
    let rows: [(&str, String, String); 5] = [
        (
            "a compact document with a nested principal and a string condition value",
            r#"{"Version":"2012-10-17","Statement":[{"Sid":"AllowMount","Effect":"Allow","Principal":{"AWS":"*"},"Action":"elasticfilesystem:ClientMount","Resource":"*","Condition":{"StringEquals":{"aws:PrincipalTag/team":"red"}}}]}"#
                .to_string(),
            AWS_LAYOUT.to_string(),
        ),
        (
            "the reported rendering submitted back, which changes nothing",
            AWS_LAYOUT.to_string(),
            AWS_LAYOUT.to_string(),
        ),
        (
            "a condition value written as the JSON boolean the language gives a string form",
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":"*","Action":"elasticfilesystem:ClientMount","Condition":{"Bool":{"aws:SecureTransport":true}}}]}"#
                .to_string(),
            [
                "{",
                "  \"Version\" : \"2012-10-17\",",
                "  \"Statement\" : [ {",
                "    \"Effect\" : \"Allow\",",
                "    \"Principal\" : \"*\",",
                "    \"Action\" : \"elasticfilesystem:ClientMount\",",
                "    \"Condition\" : {",
                "      \"Bool\" : {",
                "        \"aws:SecureTransport\" : \"true\"",
                "      }",
                "    }",
                "  } ]",
                "}",
            ]
            .join("\n"),
        ),
        (
            "a one-value list collapsed, a many-value list inline, and a numeric condition \
             value",
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":["arn:aws:iam::210987654321:root"]},"Action":["elasticfilesystem:ClientMount","elasticfilesystem:ClientWrite"],"Condition":{"NumericLessThan":{"aws:MultiFactorAuthAge":3600}}}]}"#
                .to_string(),
            [
                "{",
                "  \"Version\" : \"2012-10-17\",",
                "  \"Statement\" : [ {",
                "    \"Effect\" : \"Allow\",",
                "    \"Principal\" : {",
                "      \"AWS\" : \"arn:aws:iam::210987654321:root\"",
                "    },",
                "    \"Action\" : [ \"elasticfilesystem:ClientMount\", \
                 \"elasticfilesystem:ClientWrite\" ],",
                "    \"Condition\" : {",
                "      \"NumericLessThan\" : {",
                "        \"aws:MultiFactorAuthAge\" : \"3600\"",
                "      }",
                "    }",
                "  } ]",
                "}",
            ]
            .join("\n"),
        ),
        (
            "two statements, so the list keeps its brackets around both",
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":"*","Action":"elasticfilesystem:ClientMount"},{"Effect":"Deny","Principal":"*","Action":"elasticfilesystem:ClientWrite"}]}"#
                .to_string(),
            [
                "{",
                "  \"Version\" : \"2012-10-17\",",
                "  \"Statement\" : [ {",
                "    \"Effect\" : \"Allow\",",
                "    \"Principal\" : \"*\",",
                "    \"Action\" : \"elasticfilesystem:ClientMount\"",
                "  }, {",
                "    \"Effect\" : \"Deny\",",
                "    \"Principal\" : \"*\",",
                "    \"Action\" : \"elasticfilesystem:ClientWrite\"",
                "  } ]",
                "}",
            ]
            .join("\n"),
        ),
    ];

    let efs = Emulator::new();
    let file_system_id = efs.available_file_system("policy-rendering").await;

    for (case, submitted, expected) in rows {
        let put = efs
            .put_file_system_policy(&file_system_id, json!({ "Policy": submitted.clone() }))
            .await;
        assert_eq!(
            put.status, 200,
            "case {case:?}: PutFileSystemPolicy expected 200, got {} {:?}",
            put.status, put.body
        );
        // The WRITE echoes the submitted document, byte for byte, whatever layout it was
        // written in.
        assert_eq!(
            put.string("Policy"),
            submitted,
            "case {case:?}: expected the write to echo the submitted document, got {:?}",
            put.get("Policy")
        );

        let described = efs.describe_file_system_policy(&file_system_id).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: DescribeFileSystemPolicy expected 200, got {} {:?}",
            described.status, described.body
        );
        let reported = described.string("Policy");
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the stored rendering {expected:?}, got {reported:?}"
        );
    }
}

/// The layout the read reports a policy in, for the first row of
/// [`the_read_reports_the_stored_document_in_aws_layout`] — written out as the recorded
/// response of an attached EFS file-system policy shows it, and re-submitted by the row
/// after it to pin the rendering as a fixed point.
const AWS_LAYOUT: &str = "{\n  \"Version\" : \"2012-10-17\",\n  \"Statement\" : [ {\n    \
                          \"Sid\" : \"AllowMount\",\n    \"Effect\" : \"Allow\",\n    \
                          \"Principal\" : {\n      \"AWS\" : \"*\"\n    },\n    \"Action\" : \
                          \"elasticfilesystem:ClientMount\",\n    \"Resource\" : \"*\",\n    \
                          \"Condition\" : {\n      \"StringEquals\" : {\n        \
                          \"aws:PrincipalTag/team\" : \"red\"\n      }\n    }\n  } ]\n}";

/// RULE: the lockout safety check asks whether the candidate document would prevent the
/// principal MAKING THIS REQUEST from a future `PutFileSystemPolicy` call on this file
/// system, so the document is evaluated in the condition context that request itself
/// carries — `aws:SecureTransport` is true for it, the API being reached over TLS. A `Deny`
/// whose condition demonstrably does not hold for such a request applies to it not at all
/// and locks nobody out; one whose condition holds, and one over a key this request cannot
/// answer, still refuses, because a refusal is never weakened on a value that could not be
/// established.
///
/// The rows differ along what the rule generalises over: whether the clause holds for this
/// request, how the condition's value is spelled (the JSON string the policy language
/// defines, the JSON boolean naming the same value, a list of them, another letter case),
/// which operator reads the key (`Bool`, its `IfExists` spelling, `Null` over its presence)
/// and whether the key is one this request answers at all.
#[tokio::test]
async fn the_lockout_check_decides_a_condition_this_request_answers() {
    // (case, the `Condition` the denying statement carries, whether the document is stored)
    let rows: [(&str, Value, bool); 9] = [
        (
            "a deny of everything that did not arrive over TLS, the value as a string",
            json!({ "Bool": { "aws:SecureTransport": "false" } }),
            true,
        ),
        (
            "the same deny with the value as the JSON boolean naming it",
            json!({ "Bool": { "aws:SecureTransport": false } }),
            true,
        ),
        (
            "the same deny with the value as a one-element list",
            json!({ "Bool": { "aws:SecureTransport": ["false"] } }),
            true,
        ),
        (
            "a deny that holds exactly for a request over TLS, so it locks the caller out",
            json!({ "Bool": { "aws:SecureTransport": "true" } }),
            false,
        ),
        (
            "the same deny with the value in another letter case, which the operator \
             compares case-insensitively",
            json!({ "Bool": { "aws:SecureTransport": "TRUE" } }),
            false,
        ),
        (
            "a deny conditioned on the key being ABSENT, which this request carries a value \
             for",
            json!({ "Null": { "aws:SecureTransport": "true" } }),
            true,
        ),
        (
            "a deny conditioned on the key being PRESENT, which it is",
            json!({ "Null": { "aws:SecureTransport": "false" } }),
            false,
        ),
        (
            "a deny whose IfExists spelling reads the value this request carries",
            json!({ "BoolIfExists": { "aws:SecureTransport": "false" } }),
            true,
        ),
        (
            "a deny over a key this request cannot answer, which it is never weakened by",
            json!({ "StringEquals": { "aws:PrincipalTag/team": "red" } }),
            false,
        ),
    ];

    let efs = Emulator::new();
    let created = efs
        .create_file_system(json!({ "CreationToken": "policy-lockout-conditions" }))
        .await;
    assert_eq!(
        created.status, 201,
        "CreateFileSystem: expected 201, got {} {:?}",
        created.status, created.body
    );
    let file_system_id = created.string("FileSystemId");
    // The ARN the statements name is the one the create reported, so no row writes an ARN
    // of its own.
    let file_system_arn = created.string("FileSystemArn");
    let account = account_of(&file_system_arn);
    efs.wait_until_available(&file_system_id).await;

    for (case, condition, stored) in rows {
        // Each row is decided by the request alone, so the file system carries no policy
        // when the row is submitted.
        let deleted = efs.delete_file_system_policy(&file_system_id).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: DeleteFileSystemPolicy expected 200, got {} {:?}",
            deleted.status, deleted.body
        );

        let document = policy(json!({
            "Sid": "DenyUnderACondition",
            "Effect": "Deny",
            "Principal": { "AWS": format!("arn:aws:iam::{account}:root") },
            "Action": "*",
            "Resource": file_system_arn,
            "Condition": condition,
        }));
        let submitted = document.to_string();
        let put = efs
            .put_file_system_policy(&file_system_id, json!({ "Policy": submitted.clone() }))
            .await;

        if stored {
            assert_eq!(
                put.status, 200,
                "case {case:?}: expected the document to be stored without a bypass, got {} \
                 {:?}",
                put.status, put.body
            );
            assert_eq!(
                put.string("Policy"),
                submitted,
                "case {case:?}: the write echoes the submitted document, got {:?}",
                put.get("Policy")
            );
            let described = efs.describe_file_system_policy(&file_system_id).await;
            assert_eq!(
                described.status, 200,
                "case {case:?}: the read of the stored document expected 200, got {} {:?}",
                described.status, described.body
            );
        } else {
            assert_invalid_policy(case, &put, LOCKOUT_MESSAGE);
            // Effect-free: the refusal left no policy behind.
            assert_policy_not_found(
                case,
                &efs.describe_file_system_policy(&file_system_id).await,
            );
        }
    }
}

/// RULE: a `Policy` longer than the modelled maximum is refused at the request-validation
/// layer — before the operation reads anything — with HTTP 400 and AWS's
/// constraint-violation sentence: the count of violations, the value THE REQUEST CARRIED
/// quoted whole however long it is, the member path the model names it at and the clause
/// the broken `@length` maximum states. A document AT the maximum breaks nothing and is
/// stored.
///
/// The rows differ along what the rule generalises over: the submitted length, at the
/// published bound, one character past it, and far past it — each far past the length at
/// which a refusal that quoted a bounded rendering of the value would elide it.
#[tokio::test]
async fn an_over_long_policy_is_refused_quoting_the_whole_submitted_document() {
    let efs = Emulator::new();
    let file_system_id = efs.available_file_system("policy-length").await;

    // (case, the submitted length)
    for (case, length) in [
        ("at the modelled maximum", POLICY_MAX_LENGTH),
        ("one character past it", POLICY_MAX_LENGTH + 1),
        ("far past it", POLICY_MAX_LENGTH + 10_000),
    ] {
        let submitted = padded_policy(length);
        assert_eq!(
            submitted.len(),
            length,
            "case {case:?}: the case's own document must be {length} characters"
        );
        let reply = efs
            .put_file_system_policy(&file_system_id, json!({ "Policy": submitted.clone() }))
            .await;

        if length <= POLICY_MAX_LENGTH {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected 200, got {} {:?}",
                reply.status, reply.body
            );
            assert_eq!(
                reply.string("Policy"),
                submitted,
                "case {case:?}: the write echoes the submitted document"
            );
            continue;
        }

        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected HTTP 400, got {} {:?}",
            reply.status, reply.body
        );
        let expected = format!(
            "1 validation error detected: Value '{submitted}' at 'policy' failed to satisfy \
             constraint: Member must have length less than or equal to {POLICY_MAX_LENGTH}"
        );
        let stated = reply.string("message");
        assert_eq!(
            stated.len(),
            expected.len(),
            "case {case:?}: expected a {} character sentence quoting the whole document, got \
             {} characters",
            expected.len(),
            stated.len()
        );
        assert_eq!(
            stated, expected,
            "case {case:?}: unexpected validation sentence"
        );
    }
}

/// A valid resource-based policy document of exactly `length` characters: one `Allow`
/// statement whose `Sid` is padded out to the length the case asked for.
fn padded_policy(length: usize) -> String {
    let document = |pad: &str| {
        format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Sid":"{pad}","Effect":"Allow","Principal":"*","Action":"elasticfilesystem:ClientMount","Resource":"*"}}]}}"#
        )
    };
    let empty = document("");
    let pad = "A".repeat(length.saturating_sub(empty.len()));
    document(&pad)
}
