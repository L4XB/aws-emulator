// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests that the NEWEST release the published engine-version catalog offers is
//! reachable through every read and operation that projects that catalog.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The harness comes from [`super::domain_lifecycle`], the
//! catalog read from [`super::version_catalog`], the upgrade table from
//! [`super::compatible_versions`] and the upgrade call from [`super::upgrade_history`]; this
//! suite adds no second copy of any of them.
//!
//! The rule under test: the published engine-version catalog states the releases the service
//! offers NOW, so its newest entry is the latest release a client can pick, and every read
//! derived from that catalog projects THAT entry — the published listing leads with it, the
//! published upgrade table names it as a target from every earlier release that can reach
//! it, and a domain can be created on it and upgraded onto it.
//!
//! The sibling suites assert the SHAPE of those reads against the catalog itself, so a
//! catalog stopping a release short satisfies them; this suite names the newest release and
//! asserts it is served, over sources the report that asked for it did not cite.

use serde_json::json;

use super::compatible_versions::{compatible, entries, rank};
use super::domain_lifecycle::{poll_until, settled_domain, string_member, Emulator};
use super::engine_version_catalog_is_one_published_set::row;
use super::upgrade_history::upgrade;
use super::version_catalog::{list, versions};

/// The newest engine release the service offers.
///
/// Source: the service's own published engine-version catalog — the head of the `Versions`
/// list `ListVersions` answers with. The Smithy model carries no list of releases
/// (`VersionString` constrains only the SPELLING of one,
/// `smithy_query(query="shape",shape="com.amazonaws.opensearch#VersionString")`), so which
/// releases exist is the service's own statement, named here rather than read off
/// `crate::state`, so a catalog that stops a release short fails this suite instead of being
/// asserted against itself.
const NEWEST: &str = "OpenSearch_3.9";

/// The release immediately BEFORE it on the same line: the source a single upgrade onto the
/// newest release starts from.
const BEFORE_NEWEST: &str = "OpenSearch_3.7";

/// Rows: a source release of the published upgrade table, and whether the table must name
/// [`NEWEST`] among that source's targets.
///
/// The rows span what the rule generalises over — where a source sits relative to the newest
/// release: the oldest release of the current line, a release in the middle of it, the
/// release immediately before the newest, the END of the line before the current one (the
/// one release a crossing into it is published from), and a release in the MIDDLE of that
/// earlier line, which reaches the end of its own line and stops there. The last row is what
/// makes "reaches the newest release" a distinction rather than a blanket answer.
const REACHES_NEWEST: [(&str, bool); 5] = [
    ("OpenSearch_3.1", true),
    ("OpenSearch_3.3", true),
    (BEFORE_NEWEST, true),
    ("OpenSearch_2.19", true),
    ("OpenSearch_2.17", false),
];

/// RULE: the newest release the catalog offers heads the published listing, nothing later is
/// published, and the published upgrade table reaches it from every source that can.
#[tokio::test]
async fn every_published_read_reaches_the_newest_offered_release() {
    let emulator = Emulator::new();

    let catalog = versions(&list(&emulator, "").await, "the published listing");
    assert_eq!(
        catalog.first().map(String::as_str),
        Some(NEWEST),
        "case the head of the published listing: expected the newest offered release {NEWEST}, \
         got {catalog:?}"
    );
    for version in &catalog {
        assert!(
            rank(version) <= rank(NEWEST),
            "case {version}: expected no release later than {NEWEST} to be published, got \
             {catalog:?}"
        );
    }

    let table = entries(
        &compatible(&emulator, None).await,
        "the published upgrade table",
    );
    for (source, reaches) in REACHES_NEWEST {
        let targets = row(&table, source).unwrap_or_else(|| {
            panic!("case {source}: expected the published table to carry a row for it")
        });
        assert_eq!(
            targets.contains(&NEWEST.to_string()),
            reaches,
            "case {source}: expected reaching {NEWEST} to be {reaches}, got {targets:?}"
        );
        if reaches {
            // Targets ascend, so the newest release a source reaches is the last of its row.
            assert_eq!(
                targets.last().map(String::as_str),
                Some(NEWEST),
                "case {source}: expected the newest offered release at the end of its targets, \
                 got {targets:?}"
            );
        }
    }

    // The newest release is the end of every path, so the table offers no upgrade FROM it.
    assert!(
        row(&table, NEWEST).is_none(),
        "case {NEWEST}: expected no row for the newest offered release, got {:?}",
        row(&table, NEWEST)
    );
}

/// RULE, through the operations that USE the catalog: a domain can be created on the newest
/// offered release and reports it back, and a domain on the release before it can be upgraded
/// onto it — the path the published table advertises.
#[tokio::test]
async fn a_domain_runs_and_is_upgraded_onto_the_newest_offered_release() {
    let emulator = Emulator::new();

    let created_on_newest = "newest-release-created";
    let created = emulator
        .create(json!({ "DomainName": created_on_newest, "EngineVersion": NEWEST }))
        .await;
    assert_eq!(
        created.status, 200,
        "case CreateDomain({NEWEST}): expected 200, got {} with {:?}",
        created.status, created.body
    );
    let status = settled_domain(&emulator, created_on_newest).await;
    assert_eq!(
        string_member(&status, "EngineVersion", NEWEST),
        NEWEST,
        "case CreateDomain({NEWEST}): expected the domain to report the release it was created \
         on, got {status:?}"
    );

    let upgraded = "newest-release-upgraded";
    let created = emulator
        .create(json!({ "DomainName": upgraded, "EngineVersion": BEFORE_NEWEST }))
        .await;
    assert_eq!(
        created.status, 200,
        "case CreateDomain({BEFORE_NEWEST}): expected 200, got {} with {:?}",
        created.status, created.body
    );
    settled_domain(&emulator, upgraded).await;

    let case = format!("UpgradeDomain({BEFORE_NEWEST} -> {NEWEST})");
    let started = upgrade(&emulator, upgraded, NEWEST, false).await;
    assert_eq!(
        started.status, 200,
        "case {case}: expected the upgrade the published table advertises to be accepted, got {} \
         with {:?}",
        started.status, started.body
    );

    // Wait for the CONDITION the clock owes the upgrade — the domain running the release it
    // was upgraded onto — rather than for a stretch of time.
    poll_until(&case, || async {
        emulator.describe(upgraded).await.body["DomainStatus"]["EngineVersion"].as_str()
            == Some(NEWEST)
    })
    .await;

    let landed = emulator.describe(upgraded).await.body["DomainStatus"].clone();
    let build = string_member(&landed["ServiceSoftwareOptions"], "CurrentVersion", &case);
    let expected_prefix = format!("{}_R", NEWEST.replace('.', "_"));
    assert!(
        build.starts_with(&expected_prefix),
        "case {case}: expected the service software build published for the release it now runs \
         ({expected_prefix}<date>), got {build:?}"
    );
}
