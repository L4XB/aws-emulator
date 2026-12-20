// SPDX-License-Identifier: CC0-1.0

//! Whether a publish is accepted at all when the package's associated package GROUP
//! restricts publishing, over the wire.
//!
//! Every case drives real `restJson1` requests through the `MultiServiceRouter` the
//! production emulator serves with, so what is asserted here is the answer a CodeArtifact
//! client reads and whether anything was stored.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one example:
//!
//! 1. A package group's `PUBLISH` restriction decides whether new versions of the packages
//!    its pattern covers may be published: a publish into a package whose associated group
//!    resolves that restriction to `BLOCK` is refused `ValidationException` (400) with the
//!    fixed sentence the service states for that control, and NOTHING is stored — a later
//!    `DescribePackageVersion` of the same version is `ResourceNotFoundException` (404).
//! 2. The mode that decides is the EFFECTIVE one: a group whose own mode is `INHERIT` is
//!    governed by "the value of `mode` of the first parent group which does not have a value
//!    of `INHERIT`" (`PackageGroupOriginRestriction$mode`), so the restriction may sit on
//!    the group itself or on any ancestor — the root group included — at any depth.
//! 3. The restriction only reaches the packages the blocking group's pattern COVERS: a
//!    package another branch of the hierarchy holds still publishes.
//! 4. Lifting the restriction lifts the refusal: the identical publish is then accepted and
//!    round-trips through `DescribePackageVersion` — whether it is lifted by moving the
//!    blocking group's mode to `ALLOW` or by DELETING that group, after which the child
//!    re-parents to the root group and resolves its `ALLOW`.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::domain_repository_lifecycle::create_repository;
use crate::harness::{call, create_domain, emulator, Answer};
use crate::package_group_allowed_repositories::update_origin_configuration;
use crate::package_group_hierarchy::{create_package_group, describe_package_group, ROOT};
use crate::package_version_publish::{binary_content, describe, publish, Publish};

/// The repository every case publishes into.
const REPOSITORY: &str = "group-gate-repo";

/// The namespace the covered packages live under, and a second one no blocking pattern of
/// this suite covers.
const NAMESPACE: &str = "ns-covered";
const OTHER_NAMESPACE: &str = "ns-elsewhere";

/// The `PackageGroupOriginRestrictionType` under test, and the two modes a row moves it
/// between (`PackageGroupOriginRestrictionMode` = ALLOW | ALLOW_SPECIFIC_REPOSITORIES |
/// BLOCK | INHERIT).
const PUBLISH_RESTRICTION: &str = "PUBLISH";
const BLOCK: &str = "BLOCK";
const ALLOW: &str = "ALLOW";

/// The sentence a publish the associated package group blocks is refused with: entirely
/// fixed text, as CodeArtifact words it for that control.
fn blocked_message() -> String {
    "The associated package-group is configured to block new versions from being published."
        .to_string()
}

/// A router holding `domain` and [`REPOSITORY`].
async fn emulator_with_domain(domain: &str) -> MultiServiceRouter {
    let router = emulator();
    let created = create_domain(&router, domain, None).await;
    assert_eq!(created.status, 200, "CreateDomain failed: {created:?}");
    let created = create_repository(&router, domain, REPOSITORY, None, &[]).await;
    assert_eq!(created.status, 200, "CreateRepository failed: {created:?}");
    router
}

/// The publish of one version into `domain`/[`REPOSITORY`].
fn publication(domain: &str, namespace: &str, package: &str, version: &str) -> Publish {
    Publish {
        domain: domain.to_string(),
        repository: REPOSITORY.to_string(),
        ..Publish::new(package, version, "payload.bin", binary_content(64, 11)).namespace(namespace)
    }
}

/// Hold each of `patterns` as a package group of `domain`, in the order given (a parent
/// before its children, so each one's place in the hierarchy is the one the row means).
async fn given_groups(router: &MultiServiceRouter, domain: &str, patterns: &[&str], case: &str) {
    for pattern in patterns {
        let created = create_package_group(router, domain, pattern, None, None).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreatePackageGroup {pattern:?} must succeed, got {created:?}"
        );
    }
}

/// Set the `PUBLISH` mode of one group, asserted to succeed.
async fn set_publish_mode(
    router: &MultiServiceRouter,
    domain: &str,
    pattern: &str,
    mode: &str,
    case: &str,
) {
    let updated = update_origin_configuration(
        router,
        domain,
        pattern,
        json!({ "restrictions": { PUBLISH_RESTRICTION: mode } }),
    )
    .await;
    assert_eq!(
        updated.status, 200,
        "case {case:?}: setting {pattern:?} PUBLISH={mode} must succeed, got {updated:?}"
    );
}

/// The `PUBLISH` restriction the group under `pattern` reports, as
/// `(mode, effectiveMode, inheritedFrom)`.
async fn reported_publish_restriction(
    router: &MultiServiceRouter,
    domain: &str,
    pattern: &str,
    case: &str,
) -> (String, String, Option<String>) {
    let described = describe_package_group(router, domain, pattern).await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: DescribePackageGroup {pattern:?} must succeed, got {described:?}"
    );
    let restriction = described.group()["originConfiguration"]["restrictions"]
        [PUBLISH_RESTRICTION]
        .clone();
    (
        restriction["mode"].as_str().unwrap_or_default().to_string(),
        restriction["effectiveMode"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        restriction["inheritedFrom"]["pattern"]
            .as_str()
            .map(str::to_string),
    )
}

/// `DeletePackageGroup` of one pattern.
async fn delete_package_group(router: &MultiServiceRouter, domain: &str, pattern: &str) -> Answer {
    call(
        router,
        "DELETE",
        &format!("/v1/package-group?domain={domain}&package-group={pattern}"),
        None,
    )
    .await
}

/// Assert that `answer` is the modelled refusal this control states, and that the version it
/// refused was not stored.
async fn assert_blocked(router: &MultiServiceRouter, request: &Publish, answer: &Answer, case: &str) {
    assert_eq!(
        (answer.status, answer.code(), answer.message()),
        (400, "ValidationException".to_string(), blocked_message()),
        "case {case:?}: expected the modelled package-group refusal, got {answer:?}"
    );
    let described = describe(router, request).await;
    assert_eq!(
        (described.status, described.code()),
        (404, "ResourceNotFoundException".to_string()),
        "case {case:?}: a refused publish must store nothing, got {described:?}"
    );
}

/// Assert that `request` publishes and reads back as the version it stored.
async fn assert_publishes(router: &MultiServiceRouter, request: &Publish, case: &str) {
    let answer = publish(router, request).await;
    assert_eq!(
        (answer.status, answer.code()),
        (200, String::new()),
        "case {case:?}: the publish must be accepted, got {answer:?}"
    );
    let described = describe(router, request).await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: the published version must read back, got {described:?}"
    );
    assert_eq!(
        described.body["packageVersion"]["revision"].as_str(),
        answer.body["versionRevision"].as_str(),
        "case {case:?}: the stored revision must be the one the publish reported, got \
         {described:?}"
    );
}

// ---------------------------------------------------------------------------
// RULES 1, 2 and 4: where the restriction sits, and lifting it.
// ---------------------------------------------------------------------------

/// One row: the groups the domain holds, which of them carries `PUBLISH=BLOCK`, and the
/// package the publish addresses.
#[derive(Debug)]
struct Row {
    case: &'static str,
    domain: &'static str,
    /// Created in order, so each pattern's parent is already held.
    groups: &'static [&'static str],
    /// The group the row sets `PUBLISH=BLOCK` on.
    blocking: &'static str,
    /// The pattern the package resolves its association to.
    associated: &'static str,
    package: &'static str,
    version: &'static str,
}

#[tokio::test]
async fn a_publish_the_effective_publish_restriction_blocks_is_refused_and_stores_nothing() {
    // Rows differ along WHERE the blocking mode sits relative to the package's own group:
    // on that group itself, on its parent, two levels up, and on the root group every
    // domain holds — so the inheritance walk is exercised at every depth.
    let rows: [Row; 4] = [
        Row {
            case: "the package's own exact group carries the mode",
            domain: "grp-own",
            groups: &["/generic/*", "/generic/ns-covered/*", "/generic/ns-covered/release-notes$"],
            blocking: "/generic/ns-covered/release-notes$",
            associated: "/generic/ns-covered/release-notes$",
            package: "release-notes",
            version: "1.0.0",
        },
        Row {
            case: "the parent group carries the mode, the child inherits",
            domain: "grp-parent",
            groups: &["/generic/ns-covered/*", "/generic/ns-covered/release-notes$"],
            blocking: "/generic/ns-covered/*",
            associated: "/generic/ns-covered/release-notes$",
            package: "release-notes",
            version: "2.3.4",
        },
        Row {
            case: "a grandparent carries the mode, two levels inherit",
            domain: "grp-grandparent",
            groups: &["/generic/*", "/generic/ns-covered/*", "/generic/ns-covered/release-notes$"],
            blocking: "/generic/*",
            associated: "/generic/ns-covered/release-notes$",
            package: "release-notes",
            version: "0.0.1-rc.1",
        },
        Row {
            case: "the root group carries the mode, with no group of the package's own",
            domain: "grp-root",
            groups: &[],
            blocking: ROOT,
            associated: ROOT,
            package: "release-notes",
            version: "20240101",
        },
    ];

    for row in &rows {
        let case = row.case;
        let router = emulator_with_domain(row.domain).await;
        given_groups(&router, row.domain, row.groups, case).await;
        set_publish_mode(&router, row.domain, row.blocking, BLOCK, case).await;

        // The group the package resolves to reports the mode the row set, resolved: its own
        // when the row set it there, and the ancestor's with `inheritedFrom` naming that
        // ancestor otherwise.
        let (mode, effective_mode, inherited_from) =
            reported_publish_restriction(&router, row.domain, row.associated, case).await;
        let expected_mode = if row.associated == row.blocking {
            BLOCK
        } else {
            "INHERIT"
        };
        let expected_inherited_from =
            (row.associated != row.blocking).then(|| row.blocking.to_string());
        assert_eq!(
            (mode.as_str(), effective_mode.as_str(), inherited_from),
            (expected_mode, BLOCK, expected_inherited_from),
            "case {case:?}: the associated group must resolve PUBLISH to {BLOCK}"
        );

        let request = publication(row.domain, NAMESPACE, row.package, row.version);
        let answer = publish(&router, &request).await;
        assert_blocked(&router, &request, &answer, case).await;

        // RULE 3: the restriction reaches the packages the blocking pattern covers, and no
        // others — a package of another namespace still publishes (except where the row's
        // blocking pattern is one that covers the whole domain).
        let elsewhere = publication(row.domain, OTHER_NAMESPACE, row.package, row.version);
        if row.blocking == ROOT || row.blocking == "/generic/*" {
            let answer = publish(&router, &elsewhere).await;
            assert_blocked(&router, &elsewhere, &answer, case).await;
        } else {
            assert_publishes(&router, &elsewhere, case).await;
        }

        // RULE 4: moving the blocking group's mode to ALLOW lifts the refusal, and the
        // identical publish then round-trips.
        set_publish_mode(&router, row.domain, row.blocking, ALLOW, case).await;
        assert_publishes(&router, &request, case).await;
    }
}

// ---------------------------------------------------------------------------
// RULE 4, the other way a restriction is lifted: the blocking group is deleted.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn deleting_the_blocking_parent_group_lets_the_same_publish_through() {
    let domain = "grp-deleted-parent";
    let case = "a child inheriting BLOCK from a parent that is then deleted";
    let router = emulator_with_domain(domain).await;

    let parent = "/generic/ns-covered/*";
    let child = "/generic/ns-covered/release-notes$";
    given_groups(&router, domain, &[parent, child], case).await;
    set_publish_mode(&router, domain, parent, BLOCK, case).await;

    let request = publication(domain, NAMESPACE, "release-notes", "1.0.0");
    let answer = publish(&router, &request).await;
    assert_blocked(&router, &request, &answer, case).await;

    // The parent is gone, so the child's INHERIT resolves against the root group, which
    // allows — and the identical publish is accepted and readable back.
    let removed = delete_package_group(&router, domain, parent).await;
    assert_eq!(
        removed.status, 200,
        "case {case:?}: DeletePackageGroup must succeed, got {removed:?}"
    );
    let (mode, effective_mode, inherited_from) =
        reported_publish_restriction(&router, domain, child, case).await;
    assert_eq!(
        (mode.as_str(), effective_mode.as_str(), inherited_from.as_deref()),
        ("INHERIT", ALLOW, Some(ROOT)),
        "case {case:?}: the child must re-parent to the root group"
    );
    assert_publishes(&router, &request, case).await;
}

// ---------------------------------------------------------------------------
// A group that blocks nothing changes nothing.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn every_other_publish_restriction_mode_accepts_the_publish() {
    let domain = "grp-modes";
    let router = emulator_with_domain(domain).await;
    let pattern = "/generic/ns-covered/*";
    given_groups(&router, domain, &[pattern], "the covering group").await;

    // The two modes that are a decision to permit publishing, each asserted to accept the
    // publish: `ALLOW` names it directly and `INHERIT` resolves to the root group's `ALLOW`.
    // (`ALLOW_SPECIFIC_REPOSITORIES` is deliberately not a row: nothing in the model or in a
    // recording says which repositories a PUBLISH restriction in that mode admits, so a row
    // either way would pin a guess.)
    // Source: `smithy_query(query="shape", shape="PackageGroupOriginRestrictionMode")`.
    for (index, mode) in ["ALLOW", "INHERIT"].into_iter().enumerate() {
        set_publish_mode(&router, domain, pattern, mode, mode).await;
        let request = publication(domain, NAMESPACE, "mode-probe", &format!("{index}.0.0"));
        assert_publishes(&router, &request, mode).await;
    }
}

/// The restriction type the suite drives is one the model declares, so a model change moves
/// this suite rather than leaving a hand-copied name behind.
#[test]
fn the_restriction_type_under_test_is_a_modelled_one() {
    let declared = service_com_amazonaws_codeartifact_codeartifactcontrolplaneservice::ops::types::PACKAGE_GROUP_ORIGIN_RESTRICTION_TYPE_VALUES;
    assert!(
        declared.contains(&PUBLISH_RESTRICTION),
        "expected {PUBLISH_RESTRICTION} among the modelled restriction types, got {declared:?}"
    );
}
