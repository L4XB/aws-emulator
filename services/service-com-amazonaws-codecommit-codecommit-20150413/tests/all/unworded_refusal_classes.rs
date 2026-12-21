// SPDX-License-Identifier: CC0-1.0

//! The refusal classes CodeCommit answers with the error TYPE ALONE, over the wire,
//! driven as awsJson1_1 requests through the router that serves the real emulator.
//!
//! The rule under test: for a few refusal classes the service sends no message
//! content at all — the body names the code and carries no `message` member, even
//! though the shape models one — and that is part of the response shape rather than
//! of the operation that raised it, so EVERY operation raising such a class answers
//! it the same way. The classes pinned here are the concurrent-update refusal of a
//! pull request merge (`TipOfSourceReferenceIsDifferentException`), the refusal of a
//! call naming a repository the pull request it addresses does not target
//! (`RepositoryNotAssociatedWithPullRequestException`) and the refusal of an
//! `pullRequestEventType` filter outside the modelled enum
//! (`InvalidPullRequestEventTypeException`).
//!
//! Each table spans the class rather than one recorded request: every operation that
//! raises it, and — for the event-type filter, whose accepted values are
//! `PullRequestEventType`'s members
//! (`smithy_query(query="shape",shape="PullRequestEventType")`) — several ways a value
//! can fall outside that enum: a name no member spells, a member's name in the wrong
//! case, a member's name with a suffix, and a value carrying no characters.
//!
//! The contrast rows are what keep the rule from reading as "this emulator drops
//! messages": a NEIGHBOURING refusal of the same operation, raised from the same
//! request shape, still carries the words the service answers ITS class with.
//!
//! Every class here is a client error at HTTP 400
//! (`smithy_query(query="operation",operation="MergePullRequestByFastForward")` and
//! its siblings report `errorKind` client, `httpError` 400 for each), and a refused
//! call writes nothing: the pull request is still open and its references are where
//! they were.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::error_with_message;
use crate::repository_lifecycle::{emulator, ok, string_at};
use crate::unreferenced_merge_commits::{commit, Change};
use crate::wire::fresh_client_request_token;

/// The HTTP status every refusal asserted here models.
const CLIENT_ERROR_STATUS: u16 = 400;

/// The two branches the pull request below is between, and the repository the pull
/// request does NOT target.
const DESTINATION: &str = "main";
const SOURCE: &str = "feature";
const REPOSITORY: &str = "unworded-refusals";
const OTHER_REPOSITORY: &str = "unworded-refusals-elsewhere";

/// The message a refusal of one of these classes carries: NONE, which
/// [`error_with_message`] reads off a body with no `message` member as the empty
/// string.
const NO_MESSAGE: &str = "";

/// A repository with a pull request from [`SOURCE`] into [`DESTINATION`], beside a
/// second live repository the pull request does not target.
struct Fixture {
    router: MultiServiceRouter,
    pull_request_id: String,
    /// The commit both branches start at, which is no longer the source tip.
    base: String,
    /// The commit the source branch holds now.
    source_tip: String,
}

async fn fixture() -> Fixture {
    let router = emulator();
    for name in [REPOSITORY, OTHER_REPOSITORY] {
        ok(&router, "CreateRepository", &json!({ "repositoryName": name })).await;
    }
    // The second repository holds a commit of its own, so a row naming it names a
    // repository the service really serves rather than one it holds nothing for.
    commit(
        &router,
        OTHER_REPOSITORY,
        DESTINATION,
        None,
        &[Change::Put("elsewhere.txt", "elsewhere\n")],
        "the other repository's own commit",
    )
    .await;

    let base = commit(
        &router,
        REPOSITORY,
        DESTINATION,
        None,
        &[Change::Put("base.txt", "base\n")],
        "the base commit",
    )
    .await;
    ok(
        &router,
        "CreateBranch",
        &json!({
            "repositoryName": REPOSITORY,
            "branchName": SOURCE,
            "commitId": base.clone(),
        }),
    )
    .await;
    let source_tip = commit(
        &router,
        REPOSITORY,
        SOURCE,
        Some(&base),
        &[Change::Put("feature.txt", "feature\n")],
        "a commit on the source branch",
    )
    .await;

    let created = ok(
        &router,
        "CreatePullRequest",
        &json!({
            "title": "a pull request whose refusals carry no message",
            "targets": [{
                "repositoryName": REPOSITORY,
                "sourceReference": SOURCE,
                "destinationReference": DESTINATION,
            }],
            "clientRequestToken": fresh_client_request_token(),
        }),
    )
    .await;
    let pull_request_id = string_at(&created, "/pullRequest/pullRequestId");

    Fixture {
        router,
        pull_request_id,
        base,
        source_tip,
    }
}

/// The status and the reference tips of the fixture's pull request, so a refusal can
/// be shown to have written nothing.
async fn unchanged(fixture: &Fixture, case: &str) {
    let read = ok(
        &fixture.router,
        "GetPullRequest",
        &json!({ "pullRequestId": fixture.pull_request_id }),
    )
    .await;
    assert_eq!(
        read.pointer("/pullRequest/pullRequestStatus")
            .and_then(Value::as_str),
        Some("OPEN"),
        "case {case:?}: a refused call must leave the pull request open, got {read}"
    );
    for (branch, expected) in [
        (DESTINATION, &fixture.base),
        (SOURCE, &fixture.source_tip),
    ] {
        let got = ok(
            &fixture.router,
            "GetBranch",
            &json!({ "repositoryName": REPOSITORY, "branchName": branch }),
        )
        .await;
        assert_eq!(
            &string_at(&got, "/branch/commitId"),
            expected,
            "case {case:?}: a refused call must leave {branch} at {expected}, got {got}"
        );
    }
}

#[tokio::test]
async fn a_merge_at_a_superseded_source_tip_is_refused_with_no_message_at_all() {
    let fixture = fixture().await;

    // Every operation that merges a pull request takes the same pinned
    // `sourceCommitId` and raises the same class for one that is no longer the tip.
    for operation in [
        "MergePullRequestByFastForward",
        "MergePullRequestBySquash",
        "MergePullRequestByThreeWay",
    ] {
        let (code, message) = error_with_message(
            &fixture.router,
            operation,
            &json!({
                "repositoryName": REPOSITORY,
                "pullRequestId": fixture.pull_request_id,
                "sourceCommitId": fixture.base,
            }),
            CLIENT_ERROR_STATUS,
        )
        .await;
        assert_eq!(
            code, "TipOfSourceReferenceIsDifferentException",
            "case {operation:?}: expected TipOfSourceReferenceIsDifferentException, got {code:?} \
             with {message:?}"
        );
        assert_eq!(
            message, NO_MESSAGE,
            "case {operation:?}: this class carries no message content, got {message:?}"
        );
        unchanged(&fixture, operation).await;
    }

    // The contrast: the same member carrying a value that is no commit id at all is a
    // DIFFERENT class, and that one carries the words the service answers it with.
    let (code, message) = error_with_message(
        &fixture.router,
        "MergePullRequestByFastForward",
        &json!({
            "repositoryName": REPOSITORY,
            "pullRequestId": fixture.pull_request_id,
            "sourceCommitId": "not-a-commit-id",
        }),
        CLIENT_ERROR_STATUS,
    )
    .await;
    assert_eq!(
        code, "InvalidCommitIdException",
        "case \"a source commit id that is no commit id\": expected InvalidCommitIdException, got \
         {code:?} with {message:?}"
    );
    assert!(
        !message.is_empty(),
        "case \"a source commit id that is no commit id\": that class carries its own words, got \
         {message:?}"
    );
}

#[tokio::test]
async fn a_call_naming_an_untargeted_repository_is_refused_with_no_message_at_all() {
    let fixture = fixture().await;

    // One pull request id, one repository that does not target it, and every
    // operation that takes both a `repositoryName` and a `pullRequestId`.
    let rows: Vec<(&str, Value)> = vec![
        (
            "PostCommentForPullRequest",
            json!({
                "pullRequestId": fixture.pull_request_id,
                "repositoryName": OTHER_REPOSITORY,
                "afterCommitId": fixture.source_tip,
                "beforeCommitId": fixture.base,
                "content": "a comment on a pull request this repository does not hold",
                "clientRequestToken": fresh_client_request_token(),
            }),
        ),
        (
            "GetCommentsForPullRequest",
            json!({
                "pullRequestId": fixture.pull_request_id,
                "repositoryName": OTHER_REPOSITORY,
                "afterCommitId": fixture.source_tip,
                "beforeCommitId": fixture.base,
            }),
        ),
        (
            "MergePullRequestByFastForward",
            json!({
                "pullRequestId": fixture.pull_request_id,
                "repositoryName": OTHER_REPOSITORY,
            }),
        ),
        (
            "MergePullRequestBySquash",
            json!({
                "pullRequestId": fixture.pull_request_id,
                "repositoryName": OTHER_REPOSITORY,
            }),
        ),
        (
            "MergePullRequestByThreeWay",
            json!({
                "pullRequestId": fixture.pull_request_id,
                "repositoryName": OTHER_REPOSITORY,
            }),
        ),
    ];

    for (operation, body) in rows {
        let (code, message) =
            error_with_message(&fixture.router, operation, &body, CLIENT_ERROR_STATUS).await;
        assert_eq!(
            code, "RepositoryNotAssociatedWithPullRequestException",
            "case {operation:?}: expected RepositoryNotAssociatedWithPullRequestException, got \
             {code:?} with {message:?}"
        );
        assert_eq!(
            message, NO_MESSAGE,
            "case {operation:?}: this class carries no message content, got {message:?}"
        );
        unchanged(&fixture, operation).await;
    }

    // The contrast: naming a repository the service holds NOTHING for is a different
    // class, which carries the words the service answers it with.
    let (code, message) = error_with_message(
        &fixture.router,
        "GetCommentsForPullRequest",
        &json!({
            "pullRequestId": fixture.pull_request_id,
            "repositoryName": "no-such-repository",
            "afterCommitId": fixture.source_tip,
            "beforeCommitId": fixture.base,
        }),
        CLIENT_ERROR_STATUS,
    )
    .await;
    assert_eq!(
        code, "RepositoryDoesNotExistException",
        "case \"a repository the service holds nothing for\": expected \
         RepositoryDoesNotExistException, got {code:?} with {message:?}"
    );
    assert!(
        !message.is_empty(),
        "case \"a repository the service holds nothing for\": that class carries its own words, \
         got {message:?}"
    );
}

#[tokio::test]
async fn an_event_type_outside_the_modeled_enum_is_refused_with_no_message_at_all() {
    let fixture = fixture().await;

    // Each row is a value outside `PullRequestEventType`: a name no member spells, a
    // member's name lower-cased, a member's name with a suffix, one with a leading
    // space, and a value carrying no characters.
    for event_type in [
        "PULL_REQUEST_REOPENED",
        "PULL_REQUEST_COMMENTED",
        "pull_request_created",
        "Pull_Request_Created",
        "PULL_REQUEST_CREATED_AGAIN",
        " PULL_REQUEST_CREATED",
        "",
    ] {
        let (code, message) = error_with_message(
            &fixture.router,
            "DescribePullRequestEvents",
            &json!({
                "pullRequestId": fixture.pull_request_id,
                "pullRequestEventType": event_type,
            }),
            CLIENT_ERROR_STATUS,
        )
        .await;
        assert_eq!(
            code, "InvalidPullRequestEventTypeException",
            "case {event_type:?}: expected InvalidPullRequestEventTypeException, got {code:?} \
             with {message:?}"
        );
        assert_eq!(
            message, NO_MESSAGE,
            "case {event_type:?}: this class carries no message content, got {message:?}"
        );
    }

    // The contrast: a value the enum DOES declare is served, and a pull request id
    // that is no id at all is a different class carrying its own words.
    let served = ok(
        &fixture.router,
        "DescribePullRequestEvents",
        &json!({
            "pullRequestId": fixture.pull_request_id,
            "pullRequestEventType": "PULL_REQUEST_CREATED",
        }),
    )
    .await;
    assert!(
        served
            .pointer("/pullRequestEvents")
            .and_then(Value::as_array)
            .is_some_and(|events| !events.is_empty()),
        "a declared event type must still be served from the log, got {served}"
    );
    let (code, message) = error_with_message(
        &fixture.router,
        "DescribePullRequestEvents",
        &json!({
            "pullRequestId": "not-an-id",
            "pullRequestEventType": "PULL_REQUEST_CREATED",
        }),
        CLIENT_ERROR_STATUS,
    )
    .await;
    assert_eq!(
        code, "InvalidPullRequestIdException",
        "case \"a pull request id that is no id\": expected InvalidPullRequestIdException, got \
         {code:?} with {message:?}"
    );
    assert!(
        !message.is_empty(),
        "case \"a pull request id that is no id\": that class carries its own words, got \
         {message:?}"
    );
}
