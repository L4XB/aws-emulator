// SPDX-License-Identifier: CC0-1.0

//! A commit id addresses an object of ONE repository, over the wire.
//!
//! The rule under test: a `commitId` is the name of a git object held in a single
//! repository's object store (`PostCommentForComparedCommit`'s `afterCommitId` and
//! `beforeCommitId` are typed `CommitId`, raw object names rather than specifiers to
//! resolve — `smithy_query(query="operation",operation="PostCommentForComparedCommit")`),
//! so a call addressed at a comparison IN a repository is served only where THAT
//! repository holds every side the request names, and a side only another repository
//! holds is refused `CommitDoesNotExistException` (`errorKind: client`, `httpError:
//! 400`) naming that id. A commit object carries the instant it was written beside its
//! tree, so whether two repositories' commits happen to share an object name is not
//! something a caller — or a test — may rely on: each repository is asked for its own.
//!
//! The tables vary what the rule generalises over: which side of the comparison carries
//! the foreign id (the after side, the before side, both), whether the call is a write
//! or the read of what was written, and both outcomes of each — every refusal here has
//! a positive control naming the addressed repository's own commits. The wording a read
//! answers with also varies with which side is missing: the comparison's INITIAL commit
//! (its before side when the request names one, else its after side) is stated as the
//! initial commit that is not there, the later side as the lookup's own miss.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::error_with_message;
use crate::repository_lifecycle::{base64, emulator, is_object_id, ok, string_at};
use crate::wire::fresh_client_request_token;

/// The HTTP status the refusals asserted here model.
const CLIENT_ERROR_STATUS: u16 = 400;

/// The modelled error code a side of a comparison the repository holds no commit for
/// is refused with.
const COMMIT_DOES_NOT_EXIST: &str = "CommitDoesNotExistException";

/// `CommitDoesNotExistException`'s text where the lookup of a side of a comparison
/// found no commit to work from: the fixed words and then the id the call named.
/// Spelled out here rather than read from the crate, so a change to the crate's own
/// template cannot change what this suite expects.
fn could_not_find_commit(commit_id: &str) -> String {
    format!("Could not find commit {commit_id}")
}

/// Its text for the INITIAL commit of a comparison a comment listing reports.
fn initial_commit_absent(commit_id: &str) -> String {
    format!("The initial commit {commit_id} does not exist")
}

/// A repository with two commits on its default branch, named `base` and `tip`.
struct Seeded {
    name: String,
    base: String,
    tip: String,
}

/// Which commit a row names: one of the addressed repository's own two, or one of the
/// OTHER repository's.
#[derive(Debug, Clone, Copy)]
enum Which {
    OwnBase,
    OwnTip,
    OtherBase,
    OtherTip,
}

/// Create `name` and write two commits to `main` in it. The content of every write
/// names the repository, so the two repositories of a table hold four distinct
/// commits whatever the clock did between the writes.
async fn seeded(router: &MultiServiceRouter, name: &str) -> Seeded {
    ok(
        router,
        "CreateRepository",
        &json!({ "repositoryName": name }),
    )
    .await;
    let mut written: Vec<String> = Vec::new();
    for index in 0..2 {
        let mut body = json!({
            "repositoryName": name,
            "branchName": "main",
            "filePath": "README.md",
            "fileContent": base64(format!("revision {index} of {name}\n").as_bytes()),
            "commitMessage": format!("revision {index} of {name}"),
        });
        // Every write after the one that created the branch names the tip it builds on.
        if let Some(parent) = written.last() {
            body["parentCommitId"] = json!(parent);
        }
        let put = ok(router, "PutFile", &body).await;
        written.push(string_at(&put, "/commitId"));
    }
    Seeded {
        name: name.to_string(),
        base: written[0].clone(),
        tip: written[1].clone(),
    }
}

/// The two repositories every table here is run over: the one the calls address, and
/// the one whose commits are foreign to it.
async fn two_seeded(router: &MultiServiceRouter, prefix: &str) -> (Seeded, Seeded) {
    let addressed = seeded(router, &format!("{prefix}-addressed")).await;
    let elsewhere = seeded(router, &format!("{prefix}-elsewhere")).await;
    // The premise of every row: four distinct, well-formed object names.
    let ids = [
        ("the addressed repository's base", &addressed.base),
        ("the addressed repository's tip", &addressed.tip),
        ("the other repository's base", &elsewhere.base),
        ("the other repository's tip", &elsewhere.tip),
    ];
    for (case, id) in ids {
        assert!(
            is_object_id(id),
            "case {case:?}: expected a full git object name, got {id:?}"
        );
        assert_eq!(
            ids.iter().filter(|(_, other)| other == &id).count(),
            1,
            "case {case:?}: every seeded commit must be an object of its own, got {id:?} more \
             than once"
        );
    }
    (addressed, elsewhere)
}

/// The id a row's `Which` names.
fn commit_of(addressed: &Seeded, elsewhere: &Seeded, which: Which) -> String {
    match which {
        Which::OwnBase => addressed.base.clone(),
        Which::OwnTip => addressed.tip.clone(),
        Which::OtherBase => elsewhere.base.clone(),
        Which::OtherTip => elsewhere.tip.clone(),
    }
}

/// A comment write is served only where the repository it names holds both sides of
/// the comparison; a side another repository holds is refused, naming that id, and
/// nothing is stored for the refused call.
#[tokio::test]
async fn a_comment_write_judges_each_side_against_the_repository_it_names() {
    let router = emulator();
    let (addressed, elsewhere) = two_seeded(&router, "post-scope").await;

    // (case, the after side, the before side, which side the refusal must name —
    //  `None` for a comparison the repository holds).
    let cases: &[(&str, Which, Option<Which>, Option<Which>)] = &[
        (
            "the repository's own tip alone",
            Which::OwnTip,
            None,
            None,
        ),
        (
            "the repository's own pair",
            Which::OwnTip,
            Some(Which::OwnBase),
            None,
        ),
        (
            "an after side only the other repository holds",
            Which::OtherTip,
            None,
            Some(Which::OtherTip),
        ),
        (
            "a before side only the other repository holds",
            Which::OwnTip,
            Some(Which::OtherBase),
            Some(Which::OtherBase),
        ),
        (
            "both sides only the other repository holds",
            Which::OtherTip,
            Some(Which::OtherBase),
            // The after side is the one the call is anchored on, so it is the side
            // reported when neither is held.
            Some(Which::OtherTip),
        ),
    ];

    let mut served = 0usize;
    for (case, after, before, refused_on) in cases {
        let mut body = json!({
            "repositoryName": addressed.name,
            "afterCommitId": commit_of(&addressed, &elsewhere, *after),
            "content": "a note",
            "clientRequestToken": fresh_client_request_token(),
        });
        if let Some(before) = before {
            body["beforeCommitId"] = json!(commit_of(&addressed, &elsewhere, *before));
        }
        let Some(refused_on) = refused_on else {
            let posted = ok(&router, "PostCommentForComparedCommit", &body).await;
            assert_eq!(
                string_at(&posted, "/afterCommitId"),
                commit_of(&addressed, &elsewhere, *after),
                "case {case:?}: the comment must be filed on the comparison the call named, got \
                 {posted}"
            );
            served += 1;
            continue;
        };
        let named = commit_of(&addressed, &elsewhere, *refused_on);
        let (code, message) = error_with_message(
            &router,
            "PostCommentForComparedCommit",
            &body,
            CLIENT_ERROR_STATUS,
        )
        .await;
        assert_eq!(
            code, COMMIT_DOES_NOT_EXIST,
            "case {case:?}: expected {COMMIT_DOES_NOT_EXIST}, got {code:?} saying {message:?}"
        );
        assert_eq!(
            message,
            could_not_find_commit(&named),
            "case {case:?}: expected {:?}, got {message:?}",
            could_not_find_commit(&named)
        );
    }

    // Only the served writes were stored: the comparison the repository holds carries
    // one comment per served row, and the other repository carries none at all.
    let here = ok(
        &router,
        "GetCommentsForComparedCommit",
        &json!({ "repositoryName": addressed.name, "afterCommitId": addressed.tip }),
    )
    .await;
    let posted: usize = here
        .get("commentsForComparedCommitData")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry.get("comments").and_then(Value::as_array))
                .map(Vec::len)
                .sum()
        })
        .unwrap_or_default();
    assert_eq!(
        posted, served,
        "expected the {served} served writes to be the only stored comments, got {here}"
    );
    let there = ok(
        &router,
        "GetCommentsForComparedCommit",
        &json!({ "repositoryName": elsewhere.name, "afterCommitId": elsewhere.tip }),
    )
    .await;
    assert_eq!(
        there
            .get("commentsForComparedCommitData")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(0),
        "a refused write must have stored nothing in the repository whose commit it named, got \
         {there}"
    );
}

/// The read of a comparison's comments judges its sides the same way, and words the
/// refusal by WHICH side the repository does not hold.
#[tokio::test]
async fn a_comment_read_judges_each_side_against_the_repository_it_names() {
    let router = emulator();
    let (addressed, elsewhere) = two_seeded(&router, "read-scope").await;

    /// How a refusal must read: which side it names, and the template it is worded in.
    #[derive(Clone, Copy)]
    struct Refusal {
        named: Which,
        wording: fn(&str) -> String,
    }
    /// A row: the two sides the read names, and the refusal it must answer — `None`
    /// for a comparison the repository holds.
    struct Case {
        label: &'static str,
        after: Which,
        before: Option<Which>,
        refusal: Option<Refusal>,
    }
    let cases: &[Case] = &[
        Case {
            label: "the repository's own tip alone",
            after: Which::OwnTip,
            before: None,
            refusal: None,
        },
        Case {
            label: "the repository's own pair",
            after: Which::OwnTip,
            before: Some(Which::OwnBase),
            refusal: None,
        },
        Case {
            label: "an after side only the other repository holds, with no before side",
            after: Which::OtherTip,
            before: None,
            // With no before side the after side IS the comparison's initial commit.
            refusal: Some(Refusal {
                named: Which::OtherTip,
                wording: initial_commit_absent,
            }),
        },
        Case {
            label: "a before side only the other repository holds",
            after: Which::OwnTip,
            before: Some(Which::OtherBase),
            refusal: Some(Refusal {
                named: Which::OtherBase,
                wording: initial_commit_absent,
            }),
        },
        Case {
            label: "an after side only the other repository holds, beside a held before side",
            after: Which::OtherTip,
            before: Some(Which::OwnBase),
            // The later side of a named pair answers the lookup's own miss.
            refusal: Some(Refusal {
                named: Which::OtherTip,
                wording: could_not_find_commit,
            }),
        },
    ];

    for case in cases {
        let label = case.label;
        let mut body = json!({
            "repositoryName": addressed.name,
            "afterCommitId": commit_of(&addressed, &elsewhere, case.after),
        });
        if let Some(before) = case.before {
            body["beforeCommitId"] = json!(commit_of(&addressed, &elsewhere, before));
        }
        let Some(refusal) = case.refusal else {
            let read = ok(&router, "GetCommentsForComparedCommit", &body).await;
            assert!(
                read.get("commentsForComparedCommitData")
                    .and_then(Value::as_array)
                    .is_some(),
                "case {label:?}: a comparison the repository holds must be read, got {read}"
            );
            continue;
        };
        let named = commit_of(&addressed, &elsewhere, refusal.named);
        let (code, message) = error_with_message(
            &router,
            "GetCommentsForComparedCommit",
            &body,
            CLIENT_ERROR_STATUS,
        )
        .await;
        assert_eq!(
            code, COMMIT_DOES_NOT_EXIST,
            "case {label:?}: expected {COMMIT_DOES_NOT_EXIST}, got {code:?} saying {message:?}"
        );
        assert_eq!(
            message,
            (refusal.wording)(&named),
            "case {label:?}: expected {:?}, got {message:?}",
            (refusal.wording)(&named)
        );
    }
}
