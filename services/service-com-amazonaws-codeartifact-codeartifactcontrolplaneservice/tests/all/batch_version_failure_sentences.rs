// SPDX-License-Identifier: CC0-1.0

//! What a `failedVersions` entry SAYS, over the wire, for every batch package-version write.
//!
//! The RULE under test: **the `errorMessage` of a `PackageVersionError` is the service's own
//! sentence for that `PackageVersionErrorCode`, built from the CALL — the version string the
//! request named, and, where the code reports a precondition, the value the stored record
//! holds beside the value the request pinned — and never from anything the service knows
//! internally about the repository or the coordinate** (`PackageVersionError` carries only
//! `errorCode` and `errorMessage`, and the model constrains neither's text —
//! `smithy_query(query="shape",shape="PackageVersionError")`).
//!
//! Every case drives real `restJson1` requests through the `MultiServiceRouter` the
//! production emulator serves with, so what is asserted is the body a CodeArtifact client
//! reads.
//!
//! The rows span what the rule generalises over, not one recorded example:
//!
//! * WHICH operation of the family reports the entry — `CopyPackageVersions`,
//!   `DeletePackageVersions`, `DisposePackageVersions`, `UpdatePackageVersionsStatus`;
//! * WHICH code the entry carries — `NOT_FOUND`, `ALREADY_EXISTS`, `MISMATCHED_STATUS`,
//!   `MISMATCHED_REVISION`, and the `SKIPPED` every sibling of a stopped batch carries;
//! * WHICH version string the request named, and which status or revision the precondition
//!   compared — so a sentence that hard-codes any of them cannot pass.
//!
//! The codes themselves, and the all-or-nothing rule that produces the `SKIPPED` siblings,
//! are pinned by `tests/all/batch_version_writes_are_whole.rs`; this suite is about the one
//! member those rows do not read.

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::batch_version_writes_are_whole::{copy_versions, delete_versions, DESTINATION};
use crate::domain_repository_lifecycle::create_repository;
use crate::harness::{Answer, REGION};
use crate::package_version_publish::{
    binary_content, describe, emulator_with_repository, publish, Publish, DOMAIN, REPOSITORY,
};
use crate::update_operations_persist::{dispose_versions, update_versions_status};

/// A revision no version this suite publishes can be at, which is what makes a
/// `versionRevisions` entry carrying it a precondition that cannot hold.
const WRONG_REVISION: &str = "not-the-held-revision";

/// The `PackageVersionStatus` a published version carries, and the one a row's precondition
/// pins against it.
const PUBLISHED: &str = "Published";
const ARCHIVED: &str = "Archived";

/// The status the `UpdatePackageVersionsStatus` rows move a version to.
const UNLISTED: &str = "Unlisted";

/// Which operation of the family a row drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Copy,
    Delete,
    Dispose,
    Update,
}

/// What makes the version the row names impossible to write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Failure {
    /// The addressed side holds no such version.
    Absent,
    /// The destination repository already holds it, and `allowOverwrite` is not set.
    AlreadyHeld,
    /// `expectedStatus` names a status it is not in.
    WrongStatus,
    /// A `versionRevisions` entry pins a revision it is not at.
    WrongRevision,
}

/// One row: the call, the version it stops on, the version named beside it, and the modelled
/// code the stopping version's entry must carry.
#[derive(Debug)]
struct Row {
    case: &'static str,
    op: Op,
    failure: Failure,
    /// The version the call cannot write, as the request names it.
    stopping: &'static str,
    /// The version named beside it, which the stopped call reports `SKIPPED`.
    sibling: &'static str,
    code: &'static str,
}

/// The entry `failedVersions` reports for one version: its `errorCode` and `errorMessage`.
fn entry(answer: &Answer, version: &str) -> (Option<String>, Option<String>) {
    let entry = answer
        .body
        .get("failedVersions")
        .and_then(Value::as_object)
        .and_then(|map| map.get(version));
    let member = |name: &str| {
        entry
            .and_then(|entry| entry.get(name))
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    (member("errorCode"), member("errorMessage"))
}

/// The revision `DescribePackageVersion` reports for one version.
async fn held_revision(router: &MultiServiceRouter, request: &Publish, case: &str) -> String {
    let answer = describe(router, request).await;
    answer.body["packageVersion"]["revision"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a published revision, got {answer:?}"))
        .to_string()
}

/// RULE: every `failedVersions` entry states the service's sentence for its code, built from
/// the version the request named and the values the precondition compared.
#[tokio::test]
async fn every_failed_version_entry_states_the_sentence_of_its_code() {
    let rows: [Row; 10] = [
        Row {
            case: "a copy naming a version the source does not hold",
            op: Op::Copy,
            failure: Failure::Absent,
            stopping: "9.9.9",
            sibling: "1.4.0",
            code: "NOT_FOUND",
        },
        Row {
            case: "a copy of a version the destination already holds",
            op: Op::Copy,
            failure: Failure::AlreadyHeld,
            stopping: "5.0.0",
            sibling: "5.1.0",
            code: "ALREADY_EXISTS",
        },
        Row {
            case: "a copy pinning a revision the source version is not at",
            op: Op::Copy,
            failure: Failure::WrongRevision,
            stopping: "0.0.1-rc.1",
            sibling: "2.4.0",
            code: "MISMATCHED_REVISION",
        },
        Row {
            case: "a delete naming a version the package does not hold",
            op: Op::Delete,
            failure: Failure::Absent,
            stopping: "8.8.8",
            sibling: "3.1.4",
            code: "NOT_FOUND",
        },
        Row {
            case: "a delete with an expectedStatus one version is not in",
            op: Op::Delete,
            failure: Failure::WrongStatus,
            stopping: "4.0.0",
            sibling: "3.9.0",
            code: "MISMATCHED_STATUS",
        },
        Row {
            case: "a disposal naming a version the package does not hold",
            op: Op::Dispose,
            failure: Failure::Absent,
            stopping: "13.0.3",
            sibling: "1.16.0",
            code: "NOT_FOUND",
        },
        Row {
            case: "a disposal with an expectedStatus one version is not in",
            op: Op::Dispose,
            failure: Failure::WrongStatus,
            stopping: "4.0.0",
            sibling: "3.9.0",
            code: "MISMATCHED_STATUS",
        },
        Row {
            case: "a disposal pinning a revision one version is not at",
            op: Op::Dispose,
            failure: Failure::WrongRevision,
            stopping: "2.1.0",
            sibling: "1.4.2-SNAPSHOT",
            code: "MISMATCHED_REVISION",
        },
        Row {
            case: "a status move naming a version the package does not hold",
            op: Op::Update,
            failure: Failure::Absent,
            stopping: "7.0.0-beta",
            sibling: "6.0.0",
            code: "NOT_FOUND",
        },
        Row {
            case: "a status move with an expectedStatus one version is not in",
            op: Op::Update,
            failure: Failure::WrongStatus,
            stopping: "4.0.0",
            sibling: "3.9.0",
            code: "MISMATCHED_STATUS",
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let op = row.op;
        let failure = row.failure;
        let stopping = row.stopping;
        let sibling = row.sibling;
        let code = row.code;
        let router = emulator_with_repository().await;
        if op == Op::Copy {
            let created = create_repository(&router, DOMAIN, DESTINATION, None, &[]).await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: the destination repository must be created, got {created:?}"
            );
        }

        // One package per row, so no row can see what another wrote.
        let package = format!("sentence-pkg-{index}");
        let request = |version: &str| {
            Publish::new(
                &package,
                version,
                "payload.bin",
                binary_content(24 + index, index as u8),
            )
        };

        let published = publish(&router, &request(sibling)).await;
        assert_eq!(
            published.status, 200,
            "case {case:?}: publishing the sibling must succeed, got {published:?}"
        );
        if failure != Failure::Absent {
            let published = publish(&router, &request(stopping)).await;
            assert_eq!(
                published.status, 200,
                "case {case:?}: publishing {stopping} must succeed, got {published:?}"
            );
        }

        // What the row's failure needs beyond the publishes: a status the stopping version is
        // NOT in (the sibling is moved to it, so only the stopping version's precondition
        // fails), or a destination that already holds it.
        let expected_status = if failure == Failure::WrongStatus {
            let moved =
                update_versions_status(&router, &request(sibling), &[sibling], ARCHIVED, None, None)
                    .await;
            assert_eq!(
                moved.status, 200,
                "case {case:?}: archiving the sibling must succeed, got {moved:?}"
            );
            Some(ARCHIVED)
        } else {
            None
        };
        if failure == Failure::AlreadyHeld {
            // DIFFERING content, because a destination version at the source's own revision
            // is the copy the caller asked for rather than a conflict: the `ALREADY_EXISTS`
            // outcome is a destination version whose content is not the source's.
            let differing = Publish {
                repository: DESTINATION.to_string(),
                content: binary_content(48 + index, (index as u8).wrapping_add(31)),
                ..request(stopping)
            };
            let seeded = publish(&router, &differing).await;
            assert_eq!(
                seeded.status, 200,
                "case {case:?}: the destination must already hold {stopping} with other \
                 content, got {seeded:?}"
            );
        }

        // The `versionRevisions` precondition the row pins: the TRUE revision for the
        // sibling, so only the stopping version's entry can fail.
        let mut pinned: Vec<(String, String)> = Vec::new();
        if failure == Failure::WrongRevision {
            let revision = held_revision(&router, &request(sibling), case).await;
            pinned.push((sibling.to_string(), revision));
            pinned.push((stopping.to_string(), WRONG_REVISION.to_string()));
        }
        let pinned_refs: Vec<(&str, &str)> = pinned
            .iter()
            .map(|(version, revision)| (version.as_str(), revision.as_str()))
            .collect();
        let revisions = (!pinned_refs.is_empty()).then_some(pinned_refs.as_slice());

        // The sentence the stopping version's entry must carry, built here from the row and
        // from what the store holds rather than from the implementation's own text.
        let expected_message = match failure {
            Failure::Absent => format!("Could not find version {stopping}"),
            Failure::AlreadyHeld => format!("Version {stopping} already exists"),
            Failure::WrongStatus => {
                format!("current status: {PUBLISHED}, expected status: {ARCHIVED}")
            }
            Failure::WrongRevision => {
                let held = held_revision(&router, &request(stopping), case).await;
                format!("current revision: {held}, expected revision: {WRONG_REVISION}")
            }
        };
        // A sibling the stopped call did not write is `SKIPPED`, in the wording the operation
        // that reports it uses.
        let expected_skipped = match op {
            Op::Copy => format!("Version {sibling} was skipped"),
            Op::Delete | Op::Dispose | Op::Update => format!("version {sibling} is skipped"),
        };

        let named: Vec<&str> = vec![sibling, stopping];
        let answer = match op {
            Op::Copy => {
                let body = match revisions {
                    Some(pins) => serde_json::json!({
                        "versionRevisions": Value::Object(
                            pins.iter()
                                .map(|(version, revision)| {
                                    ((*version).to_string(), serde_json::json!(revision))
                                })
                                .collect(),
                        ),
                    }),
                    None => serde_json::json!({ "versions": named }),
                };
                copy_versions(&router, &request(stopping), body).await
            }
            Op::Delete => delete_versions(&router, &request(stopping), &named, expected_status).await,
            Op::Dispose => {
                dispose_versions(
                    &router,
                    &request(stopping),
                    &named,
                    expected_status,
                    revisions,
                )
                .await
            }
            Op::Update => {
                update_versions_status(
                    &router,
                    &request(stopping),
                    &named,
                    UNLISTED,
                    expected_status,
                    revisions,
                )
                .await
            }
        };
        assert_eq!(
            (answer.status, answer.code()),
            (200, String::new()),
            "case {case:?}: a per-version outcome is answered 200, got {answer:?}"
        );
        assert_eq!(
            entry(&answer, stopping),
            (Some(code.to_string()), Some(expected_message.clone())),
            "case {case:?}: expected {code} / {expected_message:?} for {stopping}, got {answer:?}"
        );
        assert_eq!(
            entry(&answer, sibling),
            (Some("SKIPPED".to_string()), Some(expected_skipped.clone())),
            "case {case:?}: expected SKIPPED / {expected_skipped:?} for {sibling}, got {answer:?}"
        );

        // Nothing the service knows internally about the repository or the coordinate is in
        // either sentence: a caller reading `failedVersions` asked about the versions it
        // named.
        for (version, message) in [(stopping, expected_message), (sibling, expected_skipped)] {
            for leaked in [
                package.as_str(),
                REPOSITORY,
                DESTINATION,
                DOMAIN,
                REGION,
                "PackageVersionCoordinateEntity",
                "repoId",
            ] {
                assert!(
                    !message.contains(leaked),
                    "case {case:?}: the sentence for {version} must not name {leaked:?}, got \
                     {message:?}"
                );
            }
        }
    }
}
