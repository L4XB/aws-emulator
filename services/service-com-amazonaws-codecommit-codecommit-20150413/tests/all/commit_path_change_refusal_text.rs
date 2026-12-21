// SPDX-License-Identifier: CC0-1.0

//! What a refusal of one PATH a `CreateCommit` carries SAYS, over the wire, driven as
//! awsJson1_1 requests through the router that serves the real emulator.
//!
//! Two rules are under test, both about the words a per-path refusal of a commit
//! carries rather than about which refusal is raised:
//!
//! 1. A commit that asks for more than one change to ONE path is refused
//!    `SamePathRequestException` with the service's fixed text for the class — the
//!    conflict, then the two ways out of it, then the ` Path: ` suffix every per-path
//!    refusal of a write ends with, carrying the conflicting path. The path is the only
//!    thing the request contributes, so the rows below vary where that path sits and
//!    WHICH pair of changes names it twice: a write and a deletion, two deletions, a
//!    write and a mode change, a deletion and the source of a move, and two writes.
//! 2. A commit whose `sourceFile` is the placeholder `keepEmptyFolders` leaves behind
//!    is refused `RestrictedSourceFileException` with text that is fixed in full — the
//!    file it is about and the two ways out of it — carrying NOTHING from the request,
//!    not even the path. The rows vary how the placeholder is addressed (a move, a
//!    copy, a copy that says so explicitly) and how deep the folder it was left in
//!    sits.
//!
//! Both codes are client errors at HTTP 400
//! (`smithy_query(query="operation",operation="CreateCommit")` reports `errorKind`
//! client and `httpError` 400 for `SamePathRequestException` and
//! `RestrictedSourceFileException`), and neither refusal writes anything: every row
//! asserts the branch is left at the commit the request named as its parent.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::error_with_message;
use crate::repository_lifecycle::{base64, emulator, ok, string_at};

/// The HTTP status both error shapes model (`errorKind: client`, `httpError: 400`).
const CLIENT_ERROR_STATUS: u16 = 400;

/// The branch every commit below is made on.
const BRANCH: &str = "main";

/// `SamePathRequestException`'s message, asserted as a literal rather than read from
/// the crate: the fixed text the service answers that class with, then the ` Path: `
/// suffix carrying the path more than one change was requested for. The doubled full
/// stop before the suffix is the service's own.
fn same_path_message(path: &str) -> String {
    format!(
        "Cannot delete the file at the specified path because there are one or more conflicting \
         file change requests for that file. Either resolve the conflicts locally, or remove the \
         duplicate requests for the path, and then try again.. Path: {path}"
    )
}

/// `RestrictedSourceFileException`'s message, likewise a literal: fixed text in full,
/// naming the placeholder it is about and the two ways out of it, and nothing of the
/// request.
const RESTRICTED_SOURCE_FILE_MESSAGE: &str =
    "The source file is a .gitkeep file, which cannot be copied or moved. Either specify empty \
     content for the destination file, or move the .gitkeep file locally and push the change \
     using a Git client.";

/// The placeholder `keepEmptyFolders` writes into a folder a commit emptied.
const PLACEHOLDER: &str = ".gitkeep";

/// A repository holding the files below on [`BRANCH`], reporting the tip commit.
async fn seed(router: &MultiServiceRouter, repository: &str, paths: &[&str]) -> String {
    ok(
        router,
        "CreateRepository",
        &json!({ "repositoryName": repository }),
    )
    .await;
    let puts: Vec<Value> = paths
        .iter()
        .map(|path| {
            json!({
                "filePath": path,
                "fileContent": base64(format!("{path} content\n").as_bytes()),
            })
        })
        .collect();
    let written = ok(
        router,
        "CreateCommit",
        &json!({
            "repositoryName": repository,
            "branchName": BRANCH,
            "commitMessage": "the files the rows name",
            "putFiles": puts,
        }),
    )
    .await;
    string_at(&written, "/commitId")
}

/// The commit `BRANCH` of `repository` is at.
async fn branch_tip(router: &MultiServiceRouter, repository: &str) -> String {
    let branch = ok(
        router,
        "GetBranch",
        &json!({ "repositoryName": repository, "branchName": BRANCH }),
    )
    .await;
    string_at(&branch, "/branch/commitId")
}

/// One row of the same-path table: the change members one commit carries, and the
/// path they name twice.
struct SamePath {
    label: &'static str,
    change: Value,
    path: &'static str,
}

#[tokio::test]
async fn a_path_changed_twice_in_one_commit_is_refused_with_the_path_in_the_message() {
    let router = emulator();
    let repository = "same-path-refusals";
    let tip = seed(
        &router,
        repository,
        &[
            "draft.md",
            "notes/draft.md",
            "a/b/c/deep.txt",
            "release notes.txt",
            "año/informe.txt",
        ],
    )
    .await;

    // Each row names ONE path through two changes, so the path in the message is not
    // in doubt. The rows span the pairs of entry kinds that can collide and the shapes
    // a path takes: at the root, nested, four levels deep, with a space in it, and
    // non-ASCII.
    let rows: Vec<SamePath> = vec![
        SamePath {
            label: "a write and a deletion of one path",
            change: json!({
                "putFiles": [{ "filePath": "draft.md", "fileContent": base64(b"next\n") }],
                "deleteFiles": [{ "filePath": "draft.md" }],
            }),
            path: "draft.md",
        },
        SamePath {
            label: "the same deletion twice",
            change: json!({
                "deleteFiles": [
                    { "filePath": "notes/draft.md" },
                    { "filePath": "notes/draft.md" },
                ],
            }),
            path: "notes/draft.md",
        },
        SamePath {
            label: "a write and a mode change of one path",
            change: json!({
                "putFiles": [{
                    "filePath": "a/b/c/deep.txt",
                    "fileContent": base64(b"deep\n"),
                }],
                "setFileModes": [{ "filePath": "a/b/c/deep.txt", "fileMode": "EXECUTABLE" }],
            }),
            path: "a/b/c/deep.txt",
        },
        SamePath {
            label: "a deletion of the path a move takes its source from",
            change: json!({
                "putFiles": [{
                    "filePath": "moved/draft.md",
                    "sourceFile": { "filePath": "draft.md", "isMove": true },
                }],
                "deleteFiles": [{ "filePath": "draft.md" }],
            }),
            path: "draft.md",
        },
        SamePath {
            label: "two writes of one path with a space in it",
            change: json!({
                "putFiles": [
                    { "filePath": "release notes.txt", "fileContent": base64(b"one\n") },
                    { "filePath": "release notes.txt", "fileContent": base64(b"two\n") },
                ],
            }),
            path: "release notes.txt",
        },
        SamePath {
            label: "a write and a deletion of a non-ASCII path",
            change: json!({
                "putFiles": [{ "filePath": "año/informe.txt", "fileContent": base64(b"x\n") }],
                "deleteFiles": [{ "filePath": "año/informe.txt" }],
            }),
            path: "año/informe.txt",
        },
        SamePath {
            label: "a mode change requested twice",
            change: json!({
                "setFileModes": [
                    { "filePath": "draft.md", "fileMode": "EXECUTABLE" },
                    { "filePath": "draft.md", "fileMode": "NORMAL" },
                ],
            }),
            path: "draft.md",
        },
    ];

    for row in rows {
        let label = row.label;
        let mut request = json!({
            "repositoryName": repository,
            "branchName": BRANCH,
            "parentCommitId": tip.clone(),
            "commitMessage": "a commit naming one path twice",
        });
        let Value::Object(change) = row.change else {
            panic!("case {label:?}: the table builds an object");
        };
        for (member, value) in change {
            request[member] = value;
        }
        let (code, message) =
            error_with_message(&router, "CreateCommit", &request, CLIENT_ERROR_STATUS).await;
        assert_eq!(
            code, "SamePathRequestException",
            "case {label:?}: expected SamePathRequestException, got {code:?} with {message:?}"
        );
        assert_eq!(
            message,
            same_path_message(row.path),
            "case {label:?}: expected the service's text with the conflicting path, got \
             {message:?}"
        );
        // The path is the ONLY thing of the request the text carries: the repository,
        // the branch and the parent commit stay out of it.
        for named in [repository, BRANCH, tip.as_str()] {
            assert!(
                !message.contains(named),
                "case {label:?}: the message must carry only the path, but {message:?} names \
                 {named:?}"
            );
        }
    }

    // No refused commit wrote anything.
    let head = branch_tip(&router, repository).await;
    assert_eq!(
        head, tip,
        "a refused commit must leave the branch at {tip}, got {head:?}"
    );
}

/// One row of the restricted-source-file table: the folder whose placeholder is
/// addressed, and the `sourceFile` member that addresses it.
struct Restricted {
    label: &'static str,
    folder: &'static str,
    source_file: Value,
}

#[tokio::test]
async fn copying_or_moving_a_kept_folder_placeholder_is_refused_with_the_fixed_sentence() {
    let router = emulator();
    let repository = "restricted-source-refusals";
    let seeded = seed(
        &router,
        repository,
        &["assets/logo.txt", "docs/deep/manual/one.txt"],
    )
    .await;

    // The placeholders the rows address, each left behind the only way one is: a
    // commit that empties a folder with `keepEmptyFolders`.
    let mut tip = seeded;
    for emptied in ["assets/logo.txt", "docs/deep/manual/one.txt"] {
        let written = ok(
            &router,
            "CreateCommit",
            &json!({
                "repositoryName": repository,
                "branchName": BRANCH,
                "parentCommitId": tip,
                "commitMessage": format!("empty the folder holding {emptied}"),
                "keepEmptyFolders": true,
                "deleteFiles": [{ "filePath": emptied }],
            }),
        )
        .await;
        tip = string_at(&written, "/commitId");
    }
    for folder in ["assets", "docs/deep/manual"] {
        let read = ok(
            &router,
            "GetFile",
            &json!({
                "repositoryName": repository,
                "filePath": format!("{folder}/{PLACEHOLDER}"),
            }),
        )
        .await;
        assert_eq!(
            string_at(&read, "/filePath"),
            format!("{folder}/{PLACEHOLDER}"),
            "the emptied folder {folder} must hold the placeholder the rows address, got {read}"
        );
    }

    // The rows span how the placeholder is addressed — moved, copied with `isMove`
    // left out, copied with `isMove` false — and how deep the folder it sits in is.
    let rows: Vec<Restricted> = vec![
        Restricted {
            label: "a move of the placeholder of a folder at the root",
            folder: "assets",
            source_file: json!({ "filePath": "assets/.gitkeep", "isMove": true }),
        },
        Restricted {
            label: "a copy of that placeholder, with isMove left out",
            folder: "assets",
            source_file: json!({ "filePath": "assets/.gitkeep" }),
        },
        Restricted {
            label: "a copy of that placeholder, with isMove false",
            folder: "assets",
            source_file: json!({ "filePath": "assets/.gitkeep", "isMove": false }),
        },
        Restricted {
            label: "a move of the placeholder of a folder three levels in",
            folder: "docs/deep/manual",
            source_file: json!({
                "filePath": "docs/deep/manual/.gitkeep",
                "isMove": true,
            }),
        },
        Restricted {
            label: "a copy of that placeholder addressed with a leading separator",
            folder: "docs/deep/manual",
            source_file: json!({ "filePath": "/docs/deep/manual/.gitkeep" }),
        },
    ];

    for row in rows {
        let label = row.label;
        let (code, message) = error_with_message(
            &router,
            "CreateCommit",
            &json!({
                "repositoryName": repository,
                "branchName": BRANCH,
                "parentCommitId": tip.clone(),
                "commitMessage": "a commit addressing the placeholder",
                "putFiles": [{
                    "filePath": "elsewhere/kept.txt",
                    "sourceFile": row.source_file,
                }],
            }),
            CLIENT_ERROR_STATUS,
        )
        .await;
        assert_eq!(
            code, "RestrictedSourceFileException",
            "case {label:?}: expected RestrictedSourceFileException, got {code:?} with {message:?}"
        );
        assert_eq!(
            message, RESTRICTED_SOURCE_FILE_MESSAGE,
            "case {label:?}: expected the fixed sentence for the class, got {message:?}"
        );
        // Entirely fixed text: nothing of the request reaches it, not even the path.
        for named in [row.folder, repository, BRANCH, tip.as_str()] {
            assert!(
                !message.contains(named),
                "case {label:?}: the message carries nothing of the request, but {message:?} \
                 names {named:?}"
            );
        }
    }

    // Every refusal left the branch, and the placeholders, exactly as they stood.
    let head = branch_tip(&router, repository).await;
    assert_eq!(
        head, tip,
        "a refused commit must leave the branch at {tip}, got {head:?}"
    );
    for folder in ["assets", "docs/deep/manual"] {
        let read = ok(
            &router,
            "GetFile",
            &json!({
                "repositoryName": repository,
                "filePath": format!("{folder}/{PLACEHOLDER}"),
            }),
        )
        .await;
        assert_eq!(
            string_at(&read, "/filePath"),
            format!("{folder}/{PLACEHOLDER}"),
            "a refused commit must leave {folder}'s placeholder in place, got {read}"
        );
    }
}
