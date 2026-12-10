// SPDX-License-Identifier: CC0-1.0

//! What this service answers a request whose `conflictDetailLevel` is outside the
//! enum the model declares for it, over the wire.
//!
//! The rule under test: `InvalidConflictDetailLevelException` is the refusal for a
//! value outside `ConflictDetailLevelTypeEnum`, and its message ENUMERATES the values
//! the service accepts — one sentence group, identical for every operation that takes
//! the member, naming nothing of the request (not even the rejected value, since what
//! the caller needs is the set that would have been accepted). The values it names are
//! the enum's own, in the order the model declares them
//! (`smithy_query(query="shape",shape="ConflictDetailLevelTypeEnum")`: `FILE_LEVEL`,
//! `LINE_LEVEL`), which is why the sentence is asserted together with the complement:
//! every value it names is one the service does NOT refuse for that member.
//!
//! The tables vary what the rule generalises over: the operation that reads the member
//! (all ten that carry one, from the merge evaluations to the pull request merges) and
//! the WAY the value falls outside the enum — another word, a declared value in the
//! wrong case, a declared value with surrounding space, and one carrying no characters
//! at all — rather than the one recorded request.

use serde_json::{json, Value};

use crate::harness::{error_with_message, with_members};
use crate::repository_lifecycle::{emulator, ok, string_at};

/// The HTTP status this error models (`errorKind: client`, `httpError: 400`).
const CLIENT_ERROR_STATUS: u16 = 400;

/// The values `ConflictDetailLevelTypeEnum` declares, in the model's own order.
const DECLARED_LEVELS: [&str; 2] = ["FILE_LEVEL", "LINE_LEVEL"];

/// `InvalidConflictDetailLevelException`'s whole text: the member at fault, the values
/// the service accepts for it, and what the caller has to do. Built from
/// [`DECLARED_LEVELS`] so the expectation states the rule — the sentence enumerates the
/// enum — rather than a frozen string.
fn invalid_conflict_detail_level() -> String {
    format!(
        "The conflict detail level parameter is not valid. The supported values are: {}. \
         Provide a valid value for the conflict detail level parameter, and then try again.",
        DECLARED_LEVELS.join(", ")
    )
}

/// The values that are outside the enum, spanning the ways one can be: another word,
/// a declared value in the wrong case, one with surrounding space, and one carrying no
/// characters at all.
fn rejected_levels() -> Vec<(&'static str, &'static str)> {
    vec![
        ("another word entirely", "WORD_LEVEL"),
        ("a declared value in lower case", "file_level"),
        ("a declared value with surrounding space", " LINE_LEVEL "),
        ("no characters at all", ""),
    ]
}

/// Every operation that takes a `conflictDetailLevel`, with a request that is valid
/// but for that member: `repository` is a repository this account holds and
/// `pull_request_id` an open pull request on it, so nothing else is at fault.
fn readers(repository: &str, pull_request_id: &str) -> Vec<(&'static str, Value)> {
    let sides = json!({
        "repositoryName": repository,
        "sourceCommitSpecifier": "feature",
        "destinationCommitSpecifier": "main",
    });
    let merge = with_members(sides.clone(), json!({ "mergeOption": "THREE_WAY_MERGE" }));
    let pull_request = json!({
        "repositoryName": repository,
        "pullRequestId": pull_request_id,
    });
    vec![
        ("GetMergeOptions", sides.clone()),
        ("GetMergeCommit", sides.clone()),
        ("MergeBranchesBySquash", sides.clone()),
        ("MergeBranchesByThreeWay", sides),
        ("GetMergeConflicts", merge.clone()),
        ("BatchDescribeMergeConflicts", merge.clone()),
        ("CreateUnreferencedMergeCommit", merge.clone()),
        (
            "DescribeMergeConflicts",
            with_members(merge, json!({ "filePath": "README.md" })),
        ),
        ("MergePullRequestBySquash", pull_request.clone()),
        ("MergePullRequestByThreeWay", pull_request),
    ]
}

/// A repository with a `main` and a `feature` branch and one open pull request
/// between them, so every request below is valid but for the member under test.
async fn seeded(router: &smithy_server_runtime::MultiServiceRouter, repository: &str) -> String {
    ok(
        router,
        "CreateRepository",
        &json!({ "repositoryName": repository }),
    )
    .await;
    let first = ok(
        router,
        "PutFile",
        &json!({
            "repositoryName": repository,
            "branchName": "main",
            "filePath": "README.md",
            "fileContent": crate::repository_lifecycle::base64(b"# detail levels\n"),
        }),
    )
    .await;
    // The second branch starts at the first commit and then moves, so the two sides
    // of every merge below are real branches with a merge base.
    ok(
        router,
        "CreateBranch",
        &json!({
            "repositoryName": repository,
            "branchName": "feature",
            "commitId": string_at(&first, "/commitId"),
        }),
    )
    .await;
    ok(
        router,
        "PutFile",
        &json!({
            "repositoryName": repository,
            "branchName": "feature",
            "filePath": "README.md",
            "fileContent": crate::repository_lifecycle::base64(b"# detail levels, revised\n"),
            "parentCommitId": string_at(&first, "/commitId"),
        }),
    )
    .await;
    let opened = ok(
        router,
        "CreatePullRequest",
        &json!({
            "title": "the pull request the merges address",
            "targets": [{
                "repositoryName": repository,
                "sourceReference": "feature",
                "destinationReference": "main",
            }],
            "clientRequestToken": crate::wire::fresh_client_request_token(),
        }),
    )
    .await;
    string_at(&opened, "/pullRequest/pullRequestId")
}

#[tokio::test]
async fn a_conflict_detail_level_outside_the_enum_is_refused_naming_the_accepted_values() {
    let router = emulator();
    let repository = "conflict-detail-level";
    let pull_request_id = seeded(&router, repository).await;
    let expected = invalid_conflict_detail_level();

    for (operation, body) in readers(repository, &pull_request_id) {
        for (case, rejected) in rejected_levels() {
            let body = with_members(body.clone(), json!({ "conflictDetailLevel": rejected }));
            let (code, message) =
                error_with_message(&router, operation, &body, CLIENT_ERROR_STATUS).await;
            assert_eq!(
                code, "InvalidConflictDetailLevelException",
                "case ({operation}, {case}): expected InvalidConflictDetailLevelException, got \
                 {code:?} saying {message:?}"
            );
            assert_eq!(
                message, expected,
                "case ({operation}, {case}): expected {expected:?}, got {message:?}"
            );
            assert!(
                !message.contains(rejected) || rejected.is_empty(),
                "case ({operation}, {case}): the sentence names the accepted values rather than \
                 the rejected one, got {message:?}"
            );
        }
    }
}

/// The complement: every value the sentence enumerates is one the member ACCEPTS, so
/// the list is the enum rather than prose. Such a request fails for a later reason or
/// succeeds, but never for the detail level.
#[tokio::test]
async fn every_value_the_refusal_names_is_a_value_the_member_accepts() {
    let router = emulator();
    let repository = "accepted-detail-levels";
    let pull_request_id = seeded(&router, repository).await;

    for (operation, body) in readers(repository, &pull_request_id) {
        for level in DECLARED_LEVELS {
            let body = with_members(body.clone(), json!({ "conflictDetailLevel": level }));
            let (status, answered) =
                crate::repository_lifecycle::call(&router, operation, &body).await;
            if status == 200 {
                continue;
            }
            let code = string_at(&answered, "/__type");
            assert!(
                !code.contains("InvalidConflictDetailLevelException"),
                "case ({operation}, {level}): a value the enum declares must not be refused for \
                 the detail level, got {answered}"
            );
        }
    }
}
