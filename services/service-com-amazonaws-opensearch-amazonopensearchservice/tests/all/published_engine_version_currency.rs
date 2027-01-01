// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests that the published engine-version catalog is CURRENT.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The harness and the version-order helpers come from
//! [`super::domain_lifecycle`], [`super::version_catalog`] and
//! [`super::compatible_versions`]; this suite adds no second copy of them.
//!
//! The sibling suites assert the SHAPE of the two catalog reads against the catalog
//! itself, so a catalog that stops a release short satisfies them. This suite asserts its
//! CONTENT instead: the service publishes the releases it runs NOW, so the catalog carries
//! the current engine line through its newest minor, and both reads project that one set —
//!
//! * `ListVersions` enumerates every release of the current line and leads with its newest,
//!   with nothing published later than that release;
//! * the `GetCompatibleVersions` table reaches the newest release from every earlier
//!   release of that line and from the end of the line before it, while a release in the
//!   middle of that earlier line still stops at the end of its own;
//! * the newest release is the end of the path: it heads the listing, it has no row of its
//!   own, and it is the release a `CreateDomain` naming no version runs.
//!
//! The rows span releases the report that asked for this suite did not cite, so the rule is
//! stated over the generation rather than over one cited entry.

use serde_json::json;

use super::compatible_versions::{compatible, entries, rank, target_versions};
use super::domain_lifecycle::{settled_domain, string_member, Emulator};
use super::version_catalog::{list, versions};

/// The releases of the engine line the service currently runs — the OpenSearch 3 line —
/// oldest first, the newest release the service publishes last.
///
/// Source: the service's own published engine-version catalog
/// (`crate::state::SUPPORTED_ENGINE_VERSIONS`, the set `ListVersions` serves and
/// `GetCompatibleVersions` builds its table from). The Smithy model constrains only the
/// SPELLING of a version — `VersionString`'s pattern
/// `^Elasticsearch_[0-9]{1}\.[0-9]{1,2}$|^OpenSearch_[0-9]{1,2}\.[0-9]{1,2}$` — and carries
/// no list of releases, so the catalog's CONTENT is the service's own statement. It is
/// restated here rather than imported from `crate::state`, so a catalog that stops a
/// release short fails this suite instead of being asserted against itself.
const CURRENT_LINE: [&str; 5] = [
    "OpenSearch_3.1",
    "OpenSearch_3.3",
    "OpenSearch_3.5",
    "OpenSearch_3.7",
    "OpenSearch_3.9",
];

/// The newest release the service publishes: the last entry of [`CURRENT_LINE`].
const NEWEST: &str = "OpenSearch_3.9";

/// The last release of the line BEFORE the current one — the release an upgrade crosses
/// into the current line from, so its targets are that whole line.
const PRECEDING_LINE_END: &str = "OpenSearch_2.19";

/// A release in the MIDDLE of that earlier line, which reaches the end of its own line and
/// stops there: the distinction that makes the row above a crossing rather than a blanket
/// answer.
const PRECEDING_LINE_MIDDLE: &str = "OpenSearch_2.17";

/// The releases of [`CURRENT_LINE`] strictly later than `source`, oldest first: the targets
/// the published table gives a source inside that line.
fn later_in_current_line(source: &str) -> Vec<String> {
    CURRENT_LINE
        .iter()
        .filter(|candidate| rank(candidate) > rank(source))
        .map(|candidate| (*candidate).to_string())
        .collect()
}

/// The `TargetVersions` the published table states for `source`, or `None` when the table
/// carries no row for it.
fn table_row(table: &[serde_json::Value], source: &str) -> Option<Vec<String>> {
    table
        .iter()
        .find(|entry| string_member(entry, "SourceVersion", source) == source)
        .map(|entry| target_versions(entry, source))
}

#[tokio::test]
async fn the_published_listing_carries_the_current_line_and_leads_with_its_newest_release() {
    let emulator = Emulator::new();
    let catalog = versions(&list(&emulator, "").await, "the published listing");

    for release in CURRENT_LINE {
        assert!(
            catalog.contains(&release.to_string()),
            "case {release}: expected the published listing to carry every release of the \
             current engine line, got {catalog:?}"
        );
    }

    assert_eq!(
        catalog.first().map(String::as_str),
        Some(NEWEST),
        "case the head of the listing: expected the newest release the service publishes, got \
         {catalog:?}"
    );

    // Nothing published is later than that release, which is what makes the head of the
    // listing the latest version a client can pick.
    for version in &catalog {
        assert!(
            rank(version) <= rank(NEWEST),
            "case {version}: expected no release later than {NEWEST} to be published, got rank \
             {:?} against {:?}",
            rank(version),
            rank(NEWEST)
        );
    }
}

#[tokio::test]
async fn the_upgrade_table_reaches_the_newest_release_from_the_releases_behind_it() {
    let emulator = Emulator::new();
    let table = entries(
        &compatible(&emulator, None).await,
        "the published upgrade table",
    );

    // Every release of the current line except its newest has a row, and that row's targets
    // are exactly the releases of the line ahead of it — the newest among them.
    for release in CURRENT_LINE.iter().filter(|release| **release != NEWEST) {
        let targets = table_row(&table, release).unwrap_or_else(|| {
            panic!(
                "case {release}: expected the published table to have a row for a release the \
                 service offers an upgrade from, got rows for {:?}",
                table
                    .iter()
                    .map(|entry| string_member(entry, "SourceVersion", release))
                    .collect::<Vec<_>>()
            )
        });
        assert_eq!(
            targets,
            later_in_current_line(release),
            "case {release}: expected the releases of its own line ahead of it, got {targets:?}"
        );
        assert!(
            targets.contains(&NEWEST.to_string()),
            "case {release}: expected the newest published release among its targets, got \
             {targets:?}"
        );
    }

    // The end of the line before it crosses into the whole of the current line.
    let crossing = table_row(&table, PRECEDING_LINE_END).unwrap_or_else(|| {
        panic!("case {PRECEDING_LINE_END}: expected the published table to have a row for it")
    });
    assert_eq!(
        crossing,
        CURRENT_LINE
            .iter()
            .map(|release| (*release).to_string())
            .collect::<Vec<_>>(),
        "case {PRECEDING_LINE_END}: expected the whole of the line it crosses into, got \
         {crossing:?}"
    );

    // A release in the middle of that earlier line reaches the end of its own line and stops
    // there, so the crossing above is published from the end of a line and not from every
    // release of it.
    let inside = table_row(&table, PRECEDING_LINE_MIDDLE).unwrap_or_else(|| {
        panic!("case {PRECEDING_LINE_MIDDLE}: expected the published table to have a row for it")
    });
    assert_eq!(
        inside,
        vec![PRECEDING_LINE_END.to_string()],
        "case {PRECEDING_LINE_MIDDLE}: expected the releases of its own line ahead of it only, \
         got {inside:?}"
    );

    // The newest release is the end of the path: there is nowhere to go from it, so the
    // table lists no row for it at all.
    assert!(
        table_row(&table, NEWEST).is_none(),
        "case {NEWEST}: expected no row for the newest published release, got {:?}",
        table_row(&table, NEWEST)
    );
}

#[tokio::test]
async fn a_domain_created_without_a_version_runs_the_newest_published_release() {
    let emulator = Emulator::new();
    let name = "catalog-currency-default";

    let created = emulator.create(json!({ "DomainName": name })).await;
    assert_eq!(
        created.status, 200,
        "case a create naming no EngineVersion: expected 200, got {} with {:?}",
        created.status, created.body
    );

    // Read back through `DescribeDomain`, so what the catalog's head means for a domain is
    // asserted on stored state rather than on the create's own answer.
    let status = settled_domain(&emulator, name).await;
    let engine_version = string_member(&status, "EngineVersion", "the default engine version");
    assert_eq!(
        engine_version, NEWEST,
        "case a create naming no EngineVersion: expected the newest published release, got \
         {engine_version:?}"
    );

    let catalog = versions(&list(&emulator, "").await, "the published listing");
    assert_eq!(
        catalog.first().map(String::as_str),
        Some(engine_version.as_str()),
        "case the default against the listing: expected the version a domain defaults to at the \
         head of the published listing, got {catalog:?}"
    );
}
