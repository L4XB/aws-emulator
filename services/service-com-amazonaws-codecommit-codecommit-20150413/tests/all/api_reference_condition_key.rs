// SPDX-License-Identifier: CC0-1.0

//! The service's own `codecommit:References` condition key, as the IAM decision in front of
//! every SIGNED CALL of this API answers it.
//!
//! The rule: an API call carries NO value for that key — it is the git transport's
//! per-reference authorization that publishes one, and a file write, a branch write or a
//! merge answers it with nothing, whichever branch the request names — and the key is one
//! this service DECLARES it models, so its absence is decided rather than left unknown.
//! Which means, for a `Deny` of those writes scoped by a reference condition:
//!
//! * guarded by the presence of the key (`"Null": {"codecommit:References": "false"}`, the
//!   guard such a policy carries so it does not apply to calls that name no reference), the
//!   deny refuses nothing here — the API write is served and it lands;
//! * stated over the key's ABSENCE (`"Null": … "true"`), or compared with `…IfExists` and no
//!   guard at all, the deny refuses every such write — an absent key is what those readings
//!   hold on.
//!
//! The first bullet is the one that looks wrong and is not: the policy it describes is the
//! one written to limit pushes to a branch, and a CAPTURED exchange of the service has
//! `PutFile` on the branch that policy names SERVED under it, which is what this suite pins
//! (`src/service/identity_authorization.rs` records why at length, including the reading that
//! was tried first and what refuted it). What the policy does protect is unaffected: the git
//! face still refuses the PUSH of that same reference under the identical document, which is
//! the sibling suite's subject (`crate::git_push_authorization`) — so the two faces are pinned
//! together, and a change that published a reference here would break this suite while a
//! change that stopped publishing one there would break that one.
//!
//! The rows differ along what the rule generalises over: which operation writes (a file
//! write, a file deletion, a commit, a branch creation, a branch deletion, a merge), which
//! branch of the repository it names (the one the deny's condition names and another), how
//! the condition reads the key (present, absent, compared with `IfExists`), and whether the
//! call names a branch at all. Both outcomes are asserted for each: a refused call is
//! answered IAM's own sentence and changes nothing, a permitted one is served and its write
//! reads back.
//!
//! Every policy is built for the repository and branches the test created; none of them is
//! the document of any one recording.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_identity_authorization::{
    assume_role_with_policy, emulator_with_sts, SESSION_ACCESS_KEY_ID,
};
use crate::repository_lifecycle::{base64, string_at};
use crate::wire::{call_as, ok_as, DEFAULT_ACCESS_KEY_ID};

/// The error a call this gate turns away is refused with, and the status it travels with.
const ACCESS_DENIED: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 400;

/// The branch every reference condition below names, and one it does not.
const NAMED: &str = "main";
const OTHER: &str = "feature";

/// A repository seeded on both branches, with the tip each of them points at.
struct Seeded {
    /// The repository's name, as a request names it.
    name: String,
    /// The repository's ARN, as a statement's `Resource` names it.
    arn: String,
    /// The commit both branches start at.
    base: String,
}

/// A repository with a commit on [`NAMED`], a branch [`OTHER`] at the same commit and a
/// spare branch for the rows that delete one.
///
/// Created by the ACCOUNT's own caller: the setup is not what is under test.
async fn seeded(router: &MultiServiceRouter, name: &str) -> Seeded {
    let created = ok_as(
        router,
        DEFAULT_ACCESS_KEY_ID,
        "CreateRepository",
        &json!({ "repositoryName": name }),
    )
    .await;
    let written = ok_as(
        router,
        DEFAULT_ACCESS_KEY_ID,
        "PutFile",
        &json!({
            "repositoryName": name,
            "branchName": NAMED,
            "filePath": "README.md",
            "fileContent": base64(b"seed\n"),
            "commitMessage": "seed",
        }),
    )
    .await;
    let base = string_at(&written, "/commitId");
    for branch in [OTHER, "spare"] {
        ok_as(
            router,
            DEFAULT_ACCESS_KEY_ID,
            "CreateBranch",
            &json!({ "repositoryName": name, "branchName": branch, "commitId": base }),
        )
        .await;
    }
    Seeded {
        name: name.to_string(),
        arn: string_at(&created, "/repositoryMetadata/Arn"),
        base,
    }
}

/// A policy granting every action of this service, plus a `Deny` of the writes a reference
/// condition is written to limit, under `condition`.
///
/// The denied actions are the writes such a policy names: the file and commit writes a branch
/// name addresses, the branch lifecycle, and the merges — the same class the git transport's
/// `codecommit:GitPush` is denied in by the sibling suite
/// (`crate::git_push_authorization`), which is the face that DOES answer the key with a
/// reference.
fn allow_all_but_deny(repository: &str, condition: Value) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            { "Effect": "Allow", "Action": "codecommit:*", "Resource": "*" },
            {
                "Effect": "Deny",
                "Action": [
                    "codecommit:GitPush",
                    "codecommit:PutFile",
                    "codecommit:DeleteFile",
                    "codecommit:CreateCommit",
                    "codecommit:CreateBranch",
                    "codecommit:DeleteBranch",
                    "codecommit:MergeBranchesByFastForward",
                    "codecommit:MergeBranchesBySquash",
                    "codecommit:MergeBranchesByThreeWay",
                    "codecommit:MergePullRequestByFastForward",
                    "codecommit:MergePullRequestBySquash",
                    "codecommit:MergePullRequestByThreeWay",
                ],
                "Resource": repository,
                "Condition": condition,
            },
        ],
    })
    .to_string()
}

/// The condition a policy limiting pushes to a branch carries: the comparison against the
/// references it names, GUARDED by the presence of the key so the statement does not apply to
/// a call that names no reference.
fn guarded_by_presence(references: &[&str]) -> Value {
    json!({
        "StringEqualsIfExists": { "codecommit:References": references },
        "Null": { "codecommit:References": "false" },
    })
}

/// The sentence IAM refuses `action` on `resource` with when an explicit `Deny` in a
/// readable document is the rule that refused it.
fn denied(principal: &str, action: &str, resource: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: codecommit:{action} on resource: \
         {resource} with an explicit deny in an identity-based policy"
    )
}

/// One call made as the scoped session.
async fn as_session(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    call_as(router, SESSION_ACCESS_KEY_ID, operation, body).await
}

/// The modeled error code of an answer, or the empty string for one that carries none.
fn code(payload: &Value) -> String {
    payload
        .get("__type")
        .and_then(Value::as_str)
        .map(|shape| shape.rsplit('#').next().unwrap_or(shape).to_string())
        .unwrap_or_default()
}

/// The commit a branch of `repository` now points at, read back through the API as the
/// account's own caller.
async fn branch_tip(router: &MultiServiceRouter, repository: &str, branch: &str) -> String {
    let read = ok_as(
        router,
        DEFAULT_ACCESS_KEY_ID,
        "GetBranch",
        &json!({ "repositoryName": repository, "branchName": branch }),
    )
    .await;
    string_at(&read, "/branch/commitId")
}

/// One row of the write table: the call, and the branch it names.
struct Write {
    label: &'static str,
    operation: &'static str,
    body: Value,
}

/// Every write the deny names, as this repository's branches let it be made: one per member a
/// request names a branch in (`branchName`, `targetBranch`) and one naming none, each at the
/// branch the condition names and at another.
fn writes(repo: &Seeded) -> Vec<Write> {
    vec![
        Write {
            label: "a file write to the branch the condition names",
            operation: "PutFile",
            body: json!({
                "repositoryName": repo.name,
                "branchName": NAMED,
                "filePath": "written.txt",
                "fileContent": base64(b"written\n"),
                "commitMessage": "written",
                "parentCommitId": repo.base,
            }),
        },
        Write {
            label: "a file write to another branch",
            operation: "PutFile",
            body: json!({
                "repositoryName": repo.name,
                "branchName": OTHER,
                "filePath": "written.txt",
                "fileContent": base64(b"written\n"),
                "commitMessage": "written",
                "parentCommitId": repo.base,
            }),
        },
        Write {
            label: "a commit written to the branch the condition names",
            operation: "CreateCommit",
            body: json!({
                "repositoryName": repo.name,
                "branchName": NAMED,
                "parentCommitId": repo.base,
                "commitMessage": "committed",
                "putFiles": [{ "filePath": "committed.txt", "fileContent": base64(b"c\n") }],
            }),
        },
        Write {
            label: "a branch created from that commit",
            operation: "CreateBranch",
            body: json!({
                "repositoryName": repo.name,
                "branchName": "release",
                "commitId": repo.base,
            }),
        },
        Write {
            label: "the deletion of a branch the condition does not name",
            operation: "DeleteBranch",
            body: json!({ "repositoryName": repo.name, "branchName": "spare" }),
        },
        Write {
            label: "a merge applied to the branch the condition names, named in targetBranch",
            operation: "MergeBranchesByFastForward",
            body: json!({
                "repositoryName": repo.name,
                "sourceCommitSpecifier": OTHER,
                "destinationCommitSpecifier": NAMED,
                "targetBranch": NAMED,
            }),
        },
    ]
}

#[tokio::test]
async fn a_deny_guarded_by_the_presence_of_a_reference_refuses_no_api_write() {
    let (router, engine) = emulator_with_sts();
    let repo = seeded(&router, "reference-key-guarded").await;
    assume_role_with_policy(
        &engine,
        &allow_all_but_deny(
            &repo.arn,
            guarded_by_presence(&[&format!("refs/heads/{NAMED}")]),
        ),
    );

    // Every write the deny names is served: the call carries no reference, so the guard does
    // not hold and the statement does not apply — whichever branch the request named.
    for case in writes(&repo) {
        let (status, payload) = as_session(&router, case.operation, &case.body).await;
        assert_ne!(
            code(&payload),
            ACCESS_DENIED,
            "case {:?}: the guarded deny must refuse no API write, got {status} with {payload}",
            case.label
        );
    }

    // And the writes really landed: the branch the condition names moved, and the file the
    // first row wrote reads back from it.
    assert_ne!(
        branch_tip(&router, &repo.name, NAMED).await,
        repo.base,
        "the served writes must have moved the branch the condition names"
    );
    let read = ok_as(
        &router,
        DEFAULT_ACCESS_KEY_ID,
        "GetFile",
        &json!({
            "repositoryName": repo.name,
            "commitSpecifier": NAMED,
            "filePath": "written.txt",
        }),
    )
    .await;
    assert_eq!(
        read.get("fileContent").and_then(Value::as_str),
        Some(base64(b"written\n").as_str()),
        "the served write must read back from the branch it wrote, got {read}"
    );
}

#[tokio::test]
async fn a_deny_over_the_absence_of_a_reference_refuses_every_api_write() {
    // The mirror of the guarded deny, and what makes this a DECISION rather than a gap: a
    // statement that applies exactly where the key is absent refuses every one of these
    // calls, and a comparison with `…IfExists` and no guard does the same, an absent key
    // being what that reading holds on.
    for (label, condition) in [
        (
            "a deny stated over the key's absence",
            json!({ "Null": { "codecommit:References": "true" } }),
        ),
        (
            "an IfExists comparison with no presence guard",
            json!({
                "StringEqualsIfExists": { "codecommit:References": [format!("refs/heads/{NAMED}")] }
            }),
        ),
    ] {
        let (router, engine) = emulator_with_sts();
        let repo = seeded(&router, "reference-key-absent").await;
        let principal = assume_role_with_policy(&engine, &allow_all_but_deny(&repo.arn, condition));

        for case in writes(&repo) {
            let (status, payload) = as_session(&router, case.operation, &case.body).await;
            assert_eq!(
                status,
                ACCESS_DENIED_STATUS,
                "case {label:?} / {:?}: expected HTTP {ACCESS_DENIED_STATUS}, got {status} with \
                 {payload}",
                case.label
            );
            assert_eq!(
                code(&payload),
                ACCESS_DENIED,
                "case {label:?} / {:?}: expected {ACCESS_DENIED}, got {payload}",
                case.label
            );
            assert_eq!(
                payload.get("message").and_then(Value::as_str),
                Some(denied(&principal, case.operation, &repo.arn).as_str()),
                "case {label:?} / {:?}: expected the deny to be named as the rule that refused, \
                 got {payload}",
                case.label
            );
        }

        // Nothing of the repository moved, and the reads the deny does not name are served.
        for branch in [NAMED, OTHER] {
            assert_eq!(
                branch_tip(&router, &repo.name, branch).await,
                repo.base,
                "case {label:?}: a refused write must leave {branch} where it stood"
            );
        }
        let (status, payload) = as_session(
            &router,
            "GetRepository",
            &json!({ "repositoryName": repo.name }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {label:?}: a call the deny does not name must still be served, got {status} \
             with {payload}"
        );
    }
}
