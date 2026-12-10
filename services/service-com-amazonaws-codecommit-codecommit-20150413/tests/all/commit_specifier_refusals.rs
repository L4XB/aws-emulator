// SPDX-License-Identifier: CC0-1.0

//! What this service answers a request whose COMMIT SPECIFIER names no commit,
//! over the wire — and how that differs from one the request did not send at all.
//!
//! The rule under test, over every member the model types `CommitName` and marks
//! `@required`
//! (`smithy_query(query="operation",operation="GetDifferences,GetMergeOptions")` and
//! the sibling merge operations — `sourceCommitSpecifier`,
//! `destinationCommitSpecifier` and a comparison's `afterCommitSpecifier`):
//!
//! * a member the request did NOT SEND is `CommitRequiredException`, HTTP 400, with
//!   the error code and the status ALONE — the body carries no `message` member at
//!   all, because the service associates no message with that refusal and an error
//!   shape's documentation sentence is not a wire message (`message` is "any message
//!   associated with the exception",
//!   `smithy_query(query="shape",shape="CommitRequiredException")`);
//! * a member that IS present and carries no character names no commit, which is a
//!   value the service rejects rather than one it is missing: `InvalidCommitException`,
//!   HTTP 400, with the fixed sentence [`COMMIT_SPECIFIER_CANNOT_BE_EMPTY`]. Both
//!   codes are modelled by every operation below
//!   (`errorKind: client`, `httpError: 400` on each).
//!
//! So the tables vary what the rule generalises over: which operation resolves the
//! specifier, which of its specifier members is at fault, and what else the request
//! carried — never one recorded request. A specifier that carries characters which
//! cannot name a commit at all is a third refusal, pinned by the suites of the
//! operations that raise it (`merge_conflicts.rs`, `git_object_and_commit_specifier_messages.rs`).

use serde_json::{json, Value};

use crate::harness::{error_with_message, with_members};
use crate::repository_lifecycle::{call, emulator, ok, string_at};

/// The HTTP status both refusals model.
const CLIENT_ERROR_STATUS: u16 = 400;

/// `InvalidCommitException`'s text for a commit specifier that was sent and carries
/// no character, spelled out here rather than read from the crate so the suite states
/// the requirement rather than echoing the implementation.
const COMMIT_SPECIFIER_CANNOT_BE_EMPTY: &str = "Commit Specifier cannot be empty";

/// The error code an awsJson error body names, which may be namespace-qualified.
fn code_of(body: &Value) -> String {
    let named = string_at(body, "/__type");
    match named.rsplit_once('#') {
        Some((_, shape)) => shape.to_string(),
        None => named,
    }
}

/// One override of a request body: the member `member` set to `value`, or removed
/// when `value` is null ([`with_members`]). Built as a map rather than through the
/// `json!` macro, whose keys are literals.
fn override_of(member: &str, value: Value) -> Value {
    let mut overrides = serde_json::Map::new();
    overrides.insert(member.to_string(), value);
    Value::Object(overrides)
}

/// One operation that resolves a `@required` commit specifier: an otherwise valid
/// request, and the specifier members it carries.
struct Resolver {
    operation: &'static str,
    body: Value,
    members: &'static [&'static str],
}

/// The two sides a merge is evaluated between.
const BOTH_SIDES: &[&str] = &["sourceCommitSpecifier", "destinationCommitSpecifier"];

/// Every operation that takes a `@required` commit specifier, with a request that is
/// valid but for the member each row below changes. `repository` is a repository this
/// account holds, so nothing but the specifier is at fault.
fn resolvers(repository: &str) -> Vec<Resolver> {
    let sides = json!({
        "repositoryName": repository,
        "sourceCommitSpecifier": "feature",
        "destinationCommitSpecifier": "main",
    });
    let merge = with_members(sides.clone(), json!({ "mergeOption": "THREE_WAY_MERGE" }));
    vec![
        Resolver {
            operation: "GetDifferences",
            body: json!({
                "repositoryName": repository,
                "afterCommitSpecifier": "main",
            }),
            members: &["afterCommitSpecifier"],
        },
        Resolver {
            operation: "GetMergeOptions",
            body: sides.clone(),
            members: BOTH_SIDES,
        },
        Resolver {
            operation: "GetMergeCommit",
            body: sides.clone(),
            members: BOTH_SIDES,
        },
        Resolver {
            operation: "MergeBranchesByFastForward",
            body: sides.clone(),
            members: BOTH_SIDES,
        },
        Resolver {
            operation: "MergeBranchesBySquash",
            body: sides.clone(),
            members: BOTH_SIDES,
        },
        Resolver {
            operation: "MergeBranchesByThreeWay",
            body: sides,
            members: BOTH_SIDES,
        },
        Resolver {
            operation: "GetMergeConflicts",
            body: merge.clone(),
            members: BOTH_SIDES,
        },
        Resolver {
            operation: "BatchDescribeMergeConflicts",
            body: merge.clone(),
            members: BOTH_SIDES,
        },
        Resolver {
            operation: "CreateUnreferencedMergeCommit",
            body: merge.clone(),
            members: BOTH_SIDES,
        },
        Resolver {
            operation: "DescribeMergeConflicts",
            body: with_members(merge, json!({ "filePath": "README.md" })),
            members: BOTH_SIDES,
        },
    ]
}

/// A repository holding one commit on `main`, so a request that names a specifier
/// correctly is refused for nothing but the member under test.
async fn seeded(router: &smithy_server_runtime::MultiServiceRouter, repository: &str) {
    ok(
        router,
        "CreateRepository",
        &json!({ "repositoryName": repository }),
    )
    .await;
    ok(
        router,
        "PutFile",
        &json!({
            "repositoryName": repository,
            "branchName": "main",
            "filePath": "README.md",
            "fileContent": crate::repository_lifecycle::base64(b"# commit specifiers\n"),
        }),
    )
    .await;
}

#[tokio::test]
async fn a_commit_specifier_the_request_did_not_send_is_refused_with_no_message() {
    let router = emulator();
    let repository = "absent-commit-specifier";
    seeded(&router, repository).await;

    for resolver in resolvers(repository) {
        let operation = resolver.operation;
        for member in resolver.members {
            // The one thing this row changes: the member is not sent at all.
            let body = with_members(resolver.body.clone(), override_of(member, Value::Null));
            let (status, answered) = call(&router, operation, &body).await;
            assert_eq!(
                status, CLIENT_ERROR_STATUS,
                "case ({operation}, no {member}): expected HTTP {CLIENT_ERROR_STATUS}, got \
                 {status} with {answered}"
            );
            assert_eq!(
                code_of(&answered),
                "CommitRequiredException",
                "case ({operation}, no {member}): expected CommitRequiredException, got \
                 {answered}"
            );
            assert!(
                answered.get("message").is_none() && answered.get("Message").is_none(),
                "case ({operation}, no {member}): this refusal carries no message member at \
                 all, got {answered}"
            );
        }
    }
}

#[tokio::test]
async fn a_commit_specifier_that_carries_no_character_is_an_invalid_commit() {
    let router = emulator();
    let repository = "empty-commit-specifier";
    seeded(&router, repository).await;

    for resolver in resolvers(repository) {
        let operation = resolver.operation;
        for member in resolver.members {
            let body =
                with_members(resolver.body.clone(), override_of(member, json!("")));
            let (code, message) =
                error_with_message(&router, operation, &body, CLIENT_ERROR_STATUS).await;
            assert_eq!(
                code, "InvalidCommitException",
                "case ({operation}, empty {member}): expected InvalidCommitException, got \
                 {code:?} saying {message:?}"
            );
            assert_eq!(
                message, COMMIT_SPECIFIER_CANNOT_BE_EMPTY,
                "case ({operation}, empty {member}): expected {COMMIT_SPECIFIER_CANNOT_BE_EMPTY:?}, \
                 got {message:?}"
            );
            assert!(
                !message.contains(repository),
                "case ({operation}, empty {member}): the sentence names nothing of the request, \
                 got {message:?}"
            );
        }
    }
}

/// Neither refusal displaces another: a request that SENT its specifiers is refused
/// for whatever else is at fault, in that member's own words.
///
/// The rows differ along which other member is wrong and how: a repository name left
/// out, one outside the modelled pattern, and a repository this account does not
/// hold.
#[tokio::test]
async fn a_request_that_sent_its_specifiers_is_refused_for_what_is_actually_at_fault() {
    let router = emulator();
    let repository = "specifiers-sent";
    seeded(&router, repository).await;

    let elsewhere: Vec<(&str, Value, &str)> = vec![
        (
            "no repository name at all",
            json!({ "repositoryName": null }),
            "RepositoryNameRequiredException",
        ),
        (
            // `RepositoryName`'s modelled pattern is ^[\w\.-]+$.
            "a repository name outside the modelled pattern",
            json!({ "repositoryName": "not a name!" }),
            "InvalidRepositoryNameException",
        ),
        (
            "a repository this account does not hold",
            json!({ "repositoryName": "no-such-repository" }),
            "RepositoryDoesNotExistException",
        ),
    ];

    for resolver in resolvers(repository) {
        let operation = resolver.operation;
        for (case, overrides, expected) in &elsewhere {
            let body = with_members(resolver.body.clone(), overrides.clone());
            let (status, answered) = call(&router, operation, &body).await;
            assert_eq!(
                status, CLIENT_ERROR_STATUS,
                "case ({operation}, {case}): expected HTTP {CLIENT_ERROR_STATUS}, got {status} \
                 with {answered}"
            );
            assert_eq!(
                code_of(&answered),
                *expected,
                "case ({operation}, {case}): expected {expected}, got {answered}"
            );
        }
    }
}
