// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage for the ONE rule the batch package-version write operations
//! share: a batch is applied WHOLE, or not at all.
//!
//! The RULE under test: **a CodeArtifact operation that names a LIST of package versions and
//! answers 200 with the `successfulVersions`/`failedVersions` pair applies the whole request
//! or none of it — one named version whose per-version precondition does not hold stops the
//! call, so nothing is written, `successfulVersions` is empty, the failing version carries
//! its own `PackageVersionErrorCode` and every other named version carries `SKIPPED`** (the
//! modelled code `PackageVersionErrorCode` = ALREADY_EXISTS | MISMATCHED_REVISION |
//! MISMATCHED_STATUS | NOT_ALLOWED | NOT_FOUND | SKIPPED keeps for exactly this outcome —
//! `smithy_query(query="shape",shape="PackageVersionErrorCode")`).
//!
//! Every case drives real `restJson1` requests through the `MultiServiceRouter` the
//! production emulator serves with, so what is asserted is the wire behaviour a CodeArtifact
//! client sees — the two per-version maps and what the store holds afterwards — never a
//! handler's return value.
//!
//! The rows span what the rule generalises over, not one recorded example:
//!
//! * WHICH operation of the family the call is — `CopyPackageVersions`,
//!   `DeletePackageVersions`, `DisposePackageVersions`, `UpdatePackageVersionsStatus`;
//! * WHICH precondition the stopping version fails — a version the addressed side does not
//!   hold (`NOT_FOUND`), a `versionRevisions` entry that pins another revision
//!   (`MISMATCHED_REVISION`), an `expectedStatus` the version is not in
//!   (`MISMATCHED_STATUS`), a destination that already holds it (`ALREADY_EXISTS`);
//! * WHERE in the `versions` list the stopping version is named (first or last);
//! * HOW MANY versions it was named beside (one or two).
//!
//! Each row also issues the SAME call without the stopping version, which must be applied:
//! that is what makes the stop a property of the batch rather than of the siblings.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::domain_repository_lifecycle::create_repository;
use crate::harness::{call, Answer};
use crate::package_version_publish::{
    binary_content, describe, emulator_with_repository, publish, Publish, DOMAIN,
};
use crate::update_operations_persist::{dispose_versions, update_versions_status};

/// The second repository of the domain, which the copy rows copy INTO.
pub(crate) const DESTINATION: &str = "batch-destination";

/// The version that stops every call below.
const STOPPING: &str = "1.0.0";

/// A revision no version this suite publishes can be at, which is what makes a
/// `versionRevisions` entry carrying it a precondition that cannot hold.
const WRONG_REVISION: &str = "not-the-held-revision";

/// `PackageVersionErrorCode$SKIPPED`, spelled out here rather than imported from the service
/// crate, so a wrong constant in the implementation cannot make this suite pass.
const SKIPPED: &str = "SKIPPED";

/// The `PackageVersionStatus` a published version carries, and the one the status rows pin
/// their siblings at (`PackageVersionStatus` = [Published, Unfinished, Unlisted, Archived,
/// Disposed, Deleted]).
const PUBLISHED: &str = "Published";
const ARCHIVED: &str = "Archived";

/// The status the `UpdatePackageVersionsStatus` rows move a version to.
const UNLISTED: &str = "Unlisted";

/// `DeletePackageVersions` for the package a [`Publish`] addresses: the coordinate is
/// `httpQuery`-bound, the version list and the optional `expectedStatus` travel in the body.
pub(crate) async fn delete_versions(
    router: &MultiServiceRouter,
    request: &Publish,
    versions: &[&str],
    expected_status: Option<&str>,
) -> Answer {
    let mut uri = format!(
        "/v1/package/versions/delete?domain={}&repository={}&format={}&package={}",
        request.domain, request.repository, request.format, request.package
    );
    if let Some(namespace) = &request.namespace {
        uri.push_str(&format!("&namespace={namespace}"));
    }
    let mut body = json!({ "versions": versions });
    if let Some(expected) = expected_status {
        body["expectedStatus"] = json!(expected);
    }
    call(router, "POST", &uri, Some(body)).await
}

/// `CopyPackageVersions` from the repository a [`Publish`] addresses into [`DESTINATION`]:
/// the coordinate and both repositories are `httpQuery`-bound, the version selector travels
/// in the body.
pub(crate) async fn copy_versions(router: &MultiServiceRouter, request: &Publish, body: Value) -> Answer {
    let mut uri = format!(
        "/v1/package/versions/copy?domain={}&source-repository={}&destination-repository={DESTINATION}&format={}&package={}",
        request.domain, request.repository, request.format, request.package
    );
    if let Some(namespace) = &request.namespace {
        uri.push_str(&format!("&namespace={namespace}"));
    }
    call(router, "POST", &uri, Some(body)).await
}

/// The versions a `successfulVersions` map reports, sorted.
fn successful(answer: &Answer) -> Vec<String> {
    let mut versions: Vec<String> = answer
        .body
        .get("successfulVersions")
        .and_then(Value::as_object)
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default();
    versions.sort();
    versions
}

/// The `errorCode` a `failedVersions` map reports for one version, `None` when it reports
/// no entry for it at all.
fn failed_code(answer: &Answer, version: &str) -> Option<String> {
    answer
        .body
        .get("failedVersions")
        .and_then(Value::as_object)
        .and_then(|map| map.get(version))
        .and_then(|entry| entry.get("errorCode"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The `packageVersionStatus` `DescribePackageVersion` reports for one version, and the
/// status of that read.
async fn described_status(router: &MultiServiceRouter, request: &Publish) -> (u16, Option<String>) {
    let answer = describe(router, request).await;
    (
        answer.status,
        answer.body["packageVersion"]["status"]
            .as_str()
            .map(str::to_string),
    )
}

/// The revision `DescribePackageVersion` reports for one version.
async fn held_revision(router: &MultiServiceRouter, request: &Publish, case: &str) -> String {
    let answer = describe(router, request).await;
    answer.body["packageVersion"]["revision"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a published revision, got {answer:?}"))
        .to_string()
}

/// Which operation of the family a row drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Copy,
    Delete,
    Dispose,
    Update,
}

/// What makes the stopping version impossible to write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stopper {
    /// The addressed side holds no such version.
    Absent,
    /// `expectedStatus` names a status the version is not in.
    MismatchedStatus,
    /// A `versionRevisions` entry pins a revision the version is not at.
    MismatchedRevision,
    /// The destination repository already holds the version, and `allowOverwrite` is not
    /// set.
    AlreadyExists,
}

/// One row: the call, what stops it, and the code the stopping version must carry.
#[derive(Debug)]
struct Row {
    case: &'static str,
    op: Op,
    stopper: Stopper,
    /// How many versions the call names BESIDE the one that stops it.
    siblings: usize,
    /// Whether the stopping version is named first or last.
    stopper_first: bool,
    expected_code: &'static str,
}

/// RULE: one named version that cannot be written stops the whole batch — nothing is
/// written, and every version that could have been written is `SKIPPED`.
#[tokio::test]
async fn one_version_that_cannot_be_written_stops_the_whole_batch() {
    let rows: [Row; 9] = [
        Row {
            case: "a copy naming a version the source does not hold",
            op: Op::Copy,
            stopper: Stopper::Absent,
            siblings: 1,
            stopper_first: false,
            expected_code: "NOT_FOUND",
        },
        Row {
            case: "a copy pinning a revision the source version is not at",
            op: Op::Copy,
            stopper: Stopper::MismatchedRevision,
            siblings: 2,
            stopper_first: true,
            expected_code: "MISMATCHED_REVISION",
        },
        Row {
            case: "a copy of a version the destination already holds",
            op: Op::Copy,
            stopper: Stopper::AlreadyExists,
            siblings: 1,
            stopper_first: false,
            expected_code: "ALREADY_EXISTS",
        },
        Row {
            case: "a delete naming a version the package does not hold",
            op: Op::Delete,
            stopper: Stopper::Absent,
            siblings: 1,
            stopper_first: true,
            expected_code: "NOT_FOUND",
        },
        Row {
            case: "a delete with an expectedStatus one version is not in",
            op: Op::Delete,
            stopper: Stopper::MismatchedStatus,
            siblings: 2,
            stopper_first: false,
            expected_code: "MISMATCHED_STATUS",
        },
        Row {
            case: "a disposal naming a version the package does not hold",
            op: Op::Dispose,
            stopper: Stopper::Absent,
            siblings: 2,
            stopper_first: false,
            expected_code: "NOT_FOUND",
        },
        Row {
            case: "a disposal with an expectedStatus one version is not in",
            op: Op::Dispose,
            stopper: Stopper::MismatchedStatus,
            siblings: 1,
            stopper_first: true,
            expected_code: "MISMATCHED_STATUS",
        },
        Row {
            case: "a disposal pinning a revision one version is not at",
            op: Op::Dispose,
            stopper: Stopper::MismatchedRevision,
            siblings: 1,
            stopper_first: false,
            expected_code: "MISMATCHED_REVISION",
        },
        Row {
            case: "a status update naming a version the package does not hold",
            op: Op::Update,
            stopper: Stopper::Absent,
            siblings: 2,
            stopper_first: true,
            expected_code: "NOT_FOUND",
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let router = emulator_with_repository().await;
        if row.op == Op::Copy {
            let created = create_repository(&router, DOMAIN, DESTINATION, None, &[]).await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: the destination repository must be created, got {created:?}"
            );
        }

        // One package per row, so no row can see what another wrote.
        let package = format!("batch-pkg-{index}");
        let request = |version: &str| {
            Publish::new(
                &package,
                version,
                "payload.bin",
                binary_content(32 + index, index as u8),
            )
        };

        // The versions named BESIDE the stopping one, each of which the call could apply.
        let sibling_versions: Vec<String> = (0..row.siblings)
            .map(|offset| format!("{}.0.0", offset + 2))
            .collect();
        for version in &sibling_versions {
            let published = publish(&router, &request(version)).await;
            assert_eq!(
                published.status, 200,
                "case {case:?}: publishing sibling {version} must succeed, got {published:?}"
            );
        }
        // The stopping version exists for every stopper but the absent one.
        if row.stopper != Stopper::Absent {
            let published = publish(&router, &request(STOPPING)).await;
            assert_eq!(
                published.status, 200,
                "case {case:?}: publishing the stopping version must succeed, got {published:?}"
            );
        }

        // What the row's stopper needs beyond the publishes: a status the stopping version
        // is NOT in (its siblings are moved to it), or a destination that already holds it.
        let expected_status = if row.stopper == Stopper::MismatchedStatus {
            for version in &sibling_versions {
                let moved = update_versions_status(
                    &router,
                    &request(version),
                    &[version.as_str()],
                    ARCHIVED,
                    None,
                    None,
                )
                .await;
                assert_eq!(
                    moved.status, 200,
                    "case {case:?}: archiving sibling {version} must succeed, got {moved:?}"
                );
            }
            Some(ARCHIVED)
        } else {
            None
        };
        if row.stopper == Stopper::AlreadyExists {
            // The destination holds the stopping version with OTHER content, which is what
            // makes it a conflict: a destination version at the SOURCE's own revision holds
            // exactly what the copy would write, so copying it again is a no-op success
            // rather than a failure.
            let seeded = publish(
                &router,
                &Publish {
                    repository: DESTINATION.to_string(),
                    content: binary_content(96 + index, (index as u8).wrapping_add(31)),
                    ..request(STOPPING)
                },
            )
            .await;
            assert_eq!(
                seeded.status, 200,
                "case {case:?}: the destination must already hold the stopping version, got \
                 {seeded:?}"
            );
        }

        // The version list, with the stopping version where the row names it.
        let mut named: Vec<String> = sibling_versions.clone();
        if row.stopper_first {
            named.insert(0, STOPPING.to_string());
        } else {
            named.push(STOPPING.to_string());
        }
        let named_refs: Vec<&str> = named.iter().map(String::as_str).collect();
        let sibling_refs: Vec<&str> = sibling_versions.iter().map(String::as_str).collect();

        // The `versionRevisions` precondition the row pins, with the TRUE revision for every
        // sibling, so only the stopping version's entry can fail.
        let mut pinned: Vec<(String, String)> = Vec::new();
        if row.stopper == Stopper::MismatchedRevision {
            for version in &sibling_versions {
                let revision = held_revision(&router, &request(version), case).await;
                pinned.push((version.clone(), revision));
            }
            pinned.push((STOPPING.to_string(), WRONG_REVISION.to_string()));
        }
        let pinned_refs: Vec<(&str, &str)> = pinned
            .iter()
            .map(|(version, revision)| (version.as_str(), revision.as_str()))
            .collect();
        let sibling_pins: Vec<(&str, &str)> = pinned_refs
            .iter()
            .copied()
            .filter(|(version, _)| *version != STOPPING)
            .collect();

        // The call itself.
        let answer = send(
            &router,
            row,
            &request(STOPPING),
            &named_refs,
            expected_status,
            &pinned_refs,
        )
        .await;
        assert_eq!(
            (answer.status, answer.code()),
            (200, String::new()),
            "case {case:?}: a per-version outcome is answered 200, got {answer:?}"
        );
        assert_eq!(
            successful(&answer),
            Vec::<String>::new(),
            "case {case:?}: a stopped batch applies nothing, got {answer:?}"
        );
        assert_eq!(
            failed_code(&answer, STOPPING).as_deref(),
            Some(row.expected_code),
            "case {case:?}: expected the stopping version to fail {}, got {answer:?}",
            row.expected_code
        );
        for version in &sibling_versions {
            assert_eq!(
                failed_code(&answer, version).as_deref(),
                Some(SKIPPED),
                "case {case:?}: sibling {version} must be SKIPPED, got {answer:?}"
            );
        }

        // Nothing the stopped call could have written is written: a copy materialized no
        // version in the destination, and every other operation left its siblings exactly as
        // it found them.
        for version in &sibling_versions {
            let addressed = match row.op {
                Op::Copy => Publish {
                    repository: DESTINATION.to_string(),
                    ..request(version)
                },
                _ => request(version),
            };
            let (status, held) = described_status(&router, &addressed).await;
            match row.op {
                Op::Copy => assert_eq!(
                    status, 404,
                    "case {case:?}: sibling {version} must not be in the destination, got \
                     {status} with status {held:?}"
                ),
                _ => {
                    let expected = expected_status.unwrap_or(PUBLISHED);
                    assert_eq!(
                        (status, held.as_deref()),
                        (200, Some(expected)),
                        "case {case:?}: sibling {version} must still be {expected}, got {status} \
                         with status {held:?}"
                    );
                }
            }
        }

        // The control: the SAME call, without the version that stopped it, is applied — so
        // nothing was wrong with the siblings themselves.
        let applied = send(
            &router,
            row,
            &request(STOPPING),
            &sibling_refs,
            expected_status,
            &sibling_pins,
        )
        .await;
        assert_eq!(
            successful(&applied),
            sibling_versions.clone(),
            "case {case:?}: the siblings must apply on their own, got {applied:?}"
        );
    }
}

/// Issue one row's call: the operation the row names, against the package `request`
/// addresses, naming `versions`.
///
/// `pinned` is the `versionRevisions` precondition — for `CopyPackageVersions` it is the
/// version SELECTOR as well, because that operation takes "versions or versionRevisions. You
/// cannot specify both" (its own documentation), so a copy that pins revisions names its
/// versions by the map alone.
async fn send(
    router: &MultiServiceRouter,
    row: &Row,
    request: &Publish,
    versions: &[&str],
    expected_status: Option<&str>,
    pinned: &[(&str, &str)],
) -> Answer {
    let revisions = (!pinned.is_empty()).then_some(pinned);
    match row.op {
        Op::Copy => {
            let body = match revisions {
                Some(pins) => json!({
                    "versionRevisions": Value::Object(
                        pins.iter()
                            .map(|(version, revision)| ((*version).to_string(), json!(revision)))
                            .collect(),
                    ),
                }),
                None => json!({ "versions": versions }),
            };
            copy_versions(router, request, body).await
        }
        Op::Delete => delete_versions(router, request, versions, expected_status).await,
        Op::Dispose => dispose_versions(router, request, versions, expected_status, revisions).await,
        Op::Update => {
            update_versions_status(
                router,
                request,
                versions,
                UNLISTED,
                expected_status,
                revisions,
            )
            .await
        }
    }
}

/// RULE, read from the other side: a batch whose every named version can be written is
/// applied in full, so the stop above is the FAILING version's doing and not the batch's
/// size. The rows span the operation and the number of versions named.
#[tokio::test]
async fn a_batch_whose_versions_all_hold_is_applied_in_full() {
    let rows: [(&str, Op, usize); 4] = [
        ("a copy of three versions", Op::Copy, 3),
        ("a delete of two versions", Op::Delete, 2),
        ("a disposal of three versions", Op::Dispose, 3),
        ("a status update of two versions", Op::Update, 2),
    ];

    for (index, (case, op, count)) in rows.iter().enumerate() {
        let router = emulator_with_repository().await;
        if *op == Op::Copy {
            let created = create_repository(&router, DOMAIN, DESTINATION, None, &[]).await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: the destination repository must be created, got {created:?}"
            );
        }
        let package = format!("whole-batch-pkg-{index}");
        let request = |version: &str| {
            Publish::new(
                &package,
                version,
                "payload.bin",
                binary_content(16 + index, index as u8),
            )
        };
        let versions: Vec<String> = (0..*count)
            .map(|offset| format!("{}.0.0", offset + 1))
            .collect();
        for version in &versions {
            let published = publish(&router, &request(version)).await;
            assert_eq!(
                published.status, 200,
                "case {case:?}: publishing {version} must succeed, got {published:?}"
            );
        }

        let named: Vec<&str> = versions.iter().map(String::as_str).collect();
        let row = Row {
            case,
            op: *op,
            stopper: Stopper::Absent,
            siblings: *count,
            stopper_first: false,
            expected_code: "",
        };
        let answer = send(&router, &row, &request(&versions[0]), &named, None, &[]).await;
        assert_eq!(
            successful(&answer),
            versions.clone(),
            "case {case:?}: every named version must be applied, got {answer:?}"
        );
        assert!(
            answer.body["failedVersions"]
                .as_object()
                .is_some_and(serde_json::Map::is_empty),
            "case {case:?}: no version may fail, got {answer:?}"
        );

        // And the writes are committed, which is what `successfulVersions` claims.
        for version in &versions {
            let addressed = match op {
                Op::Copy => Publish {
                    repository: DESTINATION.to_string(),
                    ..request(version)
                },
                _ => request(version),
            };
            let (status, held) = described_status(&router, &addressed).await;
            let expected: (u16, Option<&str>) = match op {
                Op::Copy => (200, Some(PUBLISHED)),
                Op::Delete => (404, None),
                Op::Dispose => (200, Some("Disposed")),
                Op::Update => (200, Some(UNLISTED)),
            };
            assert_eq!(
                (status, held.as_deref()),
                expected,
                "case {case:?}: expected {version} to read back as {expected:?}, got {status} \
                 with status {held:?}"
            );
        }
    }
}
