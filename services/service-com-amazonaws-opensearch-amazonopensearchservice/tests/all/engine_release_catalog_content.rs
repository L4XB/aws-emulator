// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH engine releases this service offers, and for the reads that
//! project that set.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The harness and the catalog readers come from
//! [`super::domain_lifecycle`], [`super::version_catalog`], [`super::compatible_versions`],
//! [`super::instance_type_catalog`] and [`super::constraint_refusal_messages`]; this suite
//! adds no second copy of them.
//!
//! The rule, asserted over a table of releases rather than over one recorded call: the
//! service offers exactly the releases its published catalog carries, whose newest member is
//! the newest release it runs, and every read derived from that catalog projects it — the
//! published listing, the upgrade table, the clause a read keyed on a release enumerates
//! when it refuses one, the release a `CreateDomain` naming no version runs, and the release
//! a descriptor, the engine-version property being modified and the delete answer report for
//! a domain. So a well-formed value the
//! catalog does not carry is offered by no read, and a release it does carry is served by
//! every one of them.
//!
//! [`super::engine_version_set_membership`] states the same projection over candidates
//! DERIVED from whatever the listing happens to carry; this suite states the catalog's
//! CONTENT, so a catalog that gains a release the service does not run, or loses one it
//! does, fails here instead of being asserted against itself.

use serde_json::{json, Value};

use super::compatible_versions::{compatible, entries, target_versions};
use super::constraint_refusal_messages::message;
use super::domain_lifecycle::{error_code, settled_domain, string_member, Emulator, PREFIX};
use super::instance_type_catalog::{details, list as instance_type_details};
use super::version_catalog::{list, versions};

/// Releases the service OFFERS: members of the engine-version catalog it publishes.
///
/// Source: the service's own published catalog — the set `ListVersions` serves and the
/// `Unsupported Version: …, allowed Versions are: [ … ]` clause enumerates, newest release
/// first. The Smithy model carries no list of releases (`VersionString` constrains only the
/// SPELLING of one: `@length(14..18)` and
/// `^Elasticsearch_[0-9]{1}\.[0-9]{1,2}$|^OpenSearch_[0-9]{1,2}\.[0-9]{1,2}$`,
/// `smithy_query(query="shape",shape="com.amazonaws.opensearch#VersionString")`), so which
/// releases exist is the service's own statement and is restated here.
///
/// The rows span the set: the newest release, the release before it, releases in the middle
/// of the two OpenSearch lines and of two Elasticsearch lines, and the oldest release the
/// catalog carries — including releases no report cited.
const OFFERED: [&str; 7] = [
    "OpenSearch_3.9",
    "OpenSearch_3.7",
    "OpenSearch_2.17",
    "OpenSearch_1.2",
    "Elasticsearch_6.3",
    "Elasticsearch_7.10",
    "Elasticsearch_1.5",
];

/// Well-formed releases the service does NOT offer: values inside `VersionString`'s own
/// constraints that the published catalog above does not carry — a minor past the newest
/// release of the current line, a further minor of it, the first minor of the major after
/// it, a gap inside the span the catalog covers, and a release of a major of the older
/// engine line the service never ran.
///
/// Same source as [`OFFERED`]: a release is offered only by being a member of the published
/// set, so each of these is refused for its membership rather than for its spelling.
const NOT_OFFERED: [&str; 5] = [
    "OpenSearch_3.11",
    "OpenSearch_3.13",
    "OpenSearch_4.1",
    "OpenSearch_2.18",
    "Elasticsearch_8.1",
];

/// The newest release the service offers: the head of [`OFFERED`], which every read of the
/// catalog reports as the latest version — the head of the published listing, the version a
/// create naming none runs, and the end of every upgrade path.
const NEWEST_OFFERED: &str = "OpenSearch_3.9";

/// A release of the current line OLDER than the newest one, which a create may name: it is
/// what the delete case below pins the echoed version on, so that answer is shown to report
/// the domain's STORED release rather than the catalog's head again.
const OLDER_OFFERED: &str = "OpenSearch_2.17";

/// An instance type the service publishes, so a refusal of a read keyed on both a release
/// and an instance type is the release's. Source: the published instance-type catalog
/// ([`super::instance_type_catalog`]'s own suite).
const INSTANCE_TYPE: &str = "r6g.large.search";

/// A `DomainName` for the row at `index`: `@length(3..28)`, `^[a-z][a-z0-9\-]+$`.
fn domain_name(prefix: &str, index: usize) -> String {
    format!("{prefix}-{index}")
}

/// `PropertyValueType`'s `PLAIN_TEXT`, as `ModifyingProperties$ValueType` reports a "direct
/// value" (`smithy_query(query="shape",shape="com.amazonaws.opensearch#PropertyValueType")`) —
/// which an engine release is, being a version string rather than a JSON document.
const PLAIN_TEXT: &str = "PLAIN_TEXT";

/// The `ModifyingProperties` entry a `DomainStatus` carries for the property `name`: one per
/// property the change in flight is applying, each naming the value it is moving to.
fn pending_property(status: &Value, name: &str, case: &str) -> Value {
    status["ModifyingProperties"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: expected ModifyingProperties, got {status:?}"))
        .iter()
        .find(|entry| entry["Name"].as_str() == Some(name))
        .cloned()
        .unwrap_or_else(|| {
            panic!("case {case}: expected a {name} property being modified, got {status:?}")
        })
}

/// Every `TargetVersions` entry of the published upgrade table, beside the row's source.
fn table_targets(table: &[serde_json::Value]) -> Vec<(String, Vec<String>)> {
    table
        .iter()
        .map(|entry| {
            let source = string_member(entry, "SourceVersion", "a row of the upgrade table");
            let targets = target_versions(entry, &source);
            (source, targets)
        })
        .collect()
}

/// RULE: every release the service offers is carried by the published listing and served by
/// every read keyed on a release — and a domain can be created on it and reports it back.
#[tokio::test]
async fn every_offered_release_is_published_and_served() {
    let emulator = Emulator::new();
    let catalog = versions(&list(&emulator, "").await, "the published listing");

    for (index, release) in OFFERED.iter().enumerate() {
        assert!(
            catalog.contains(&(*release).to_string()),
            "case {release}: expected the published listing to carry a release the service \
             offers, got {catalog:?}"
        );

        let answer = instance_type_details(&emulator, release, "").await;
        let rows = details(&answer, release);
        assert!(
            !rows.is_empty(),
            "case {release}: expected the instance types published for an offered release, got \
             {} with {:?}",
            answer.status,
            answer.body
        );

        let name = domain_name("offered-release", index);
        let created = emulator
            .create(json!({ "DomainName": name, "EngineVersion": release }))
            .await;
        assert_eq!(
            created.status, 200,
            "case {release}: expected a domain to be created on an offered release, got {} with \
             {:?}",
            created.status, created.body
        );
        let stamped = string_member(&created.body["DomainStatus"], "EngineVersion", release);
        assert_eq!(
            stamped, *release,
            "case {release}: expected the created domain to run the release it named, got \
             {stamped:?}"
        );
    }
}

/// RULE: a well-formed release the service does not offer is offered by no read — the
/// listing does not carry it, no row of the upgrade table is sourced on it or reaches it,
/// each read keyed on a release refuses it with the clause enumerating the published
/// catalog, and no domain is created on it.
#[tokio::test]
async fn a_release_the_service_does_not_offer_is_offered_by_no_read() {
    let emulator = Emulator::new();
    let catalog = versions(&list(&emulator, "").await, "the published listing");
    let table = entries(
        &compatible(&emulator, None).await,
        "the published upgrade table",
    );
    let enumerated = catalog.join(", ");

    for (index, release) in NOT_OFFERED.iter().enumerate() {
        assert!(
            !catalog.contains(&(*release).to_string()),
            "case {release}: expected the published listing not to carry a release the service \
             does not offer, got {catalog:?}"
        );

        for (source, targets) in table_targets(&table) {
            assert!(
                source != *release && !targets.contains(&(*release).to_string()),
                "case {release}: expected the upgrade table neither to be sourced on it nor to \
                 reach it, got {source} -> {targets:?}"
            );
        }

        // The refusal is the authoritative discovery path for the set, so it enumerates the
        // published listing itself — the same releases in the same order — and names no
        // release the service does not offer.
        let expected =
            format!("Unsupported Version: {release}, allowed Versions are: [{enumerated}]");
        for (read, uri) in [
            (
                "the instance types published for a release",
                format!("{PREFIX}/opensearch/instanceTypeDetails/{release}"),
            ),
            (
                "the limits of one instance type on a release",
                format!("{PREFIX}/opensearch/instanceTypeLimits/{release}/{INSTANCE_TYPE}"),
            ),
        ] {
            let case = format!("{release} / {read}");
            let refused = emulator.call("GET", &uri, None).await;
            assert_eq!(
                (refused.status, error_code(&refused).as_str()),
                (400, "ValidationException"),
                "case {case}: expected the modelled refusal of an unoffered release, got {} with \
                 {:?}",
                refused.status,
                refused.body
            );
            let stated = message(&refused, &case);
            assert_eq!(
                stated, expected,
                "case {case}: expected the refusal to enumerate the published catalog, got \
                 {stated:?}"
            );
        }

        let name = domain_name("unoffered-release", index);
        let created = emulator
            .create(json!({ "DomainName": name, "EngineVersion": release }))
            .await;
        assert_eq!(
            created.status, 400,
            "case {release}: expected a create naming an unoffered release to be refused, got {} \
             with {:?}",
            created.status, created.body
        );
    }
}

/// RULE: the newest release the catalog carries is the newest the service runs — it heads the
/// published listing, nothing is published later than it, the upgrade table gives it no row of
/// its own, and it is the release a `CreateDomain` naming no version runs; while the release a
/// domain was created on is the one its descriptor and its delete answer report, whatever the
/// catalog's head is.
#[tokio::test]
async fn the_newest_offered_release_heads_the_catalog_and_a_domain_keeps_the_release_it_runs() {
    let emulator = Emulator::new();
    let catalog = versions(&list(&emulator, "").await, "the published listing");

    assert_eq!(
        catalog.first().map(String::as_str),
        Some(NEWEST_OFFERED),
        "case the head of the listing: expected the newest release the service offers, got \
         {catalog:?}"
    );
    for release in &NOT_OFFERED {
        assert!(
            !catalog.contains(&(*release).to_string()),
            "case {release}: expected nothing later than {NEWEST_OFFERED} to be published, got \
             {catalog:?}"
        );
    }

    let table = entries(
        &compatible(&emulator, None).await,
        "the published upgrade table",
    );
    let rows = table_targets(&table);
    assert!(
        rows.iter().all(|(source, _)| source != NEWEST_OFFERED),
        "case {NEWEST_OFFERED}: expected no upgrade row for the newest offered release, got \
         sources {:?}",
        rows.iter().map(|(source, _)| source).collect::<Vec<_>>()
    );
    // It IS the end of the path: the release before it reaches it.
    let (_, from_the_release_before) = rows
        .iter()
        .find(|(source, _)| source == OFFERED[1])
        .unwrap_or_else(|| {
            panic!(
                "case {}: expected the published table to have a row for it, got sources {:?}",
                OFFERED[1],
                rows.iter().map(|(source, _)| source).collect::<Vec<_>>()
            )
        });
    assert!(
        from_the_release_before.contains(&NEWEST_OFFERED.to_string()),
        "case {}: expected the newest offered release among its targets, got {:?}",
        OFFERED[1],
        from_the_release_before
    );

    // A create naming no version runs that release, read back through `DescribeDomain` so the
    // answer comes from stored state, and the delete answer reports the same release.
    let defaulted = "catalog-content-default";
    let created = emulator.create(json!({ "DomainName": defaulted })).await;
    assert_eq!(
        created.status, 200,
        "case a create naming no EngineVersion: expected 200, got {} with {:?}",
        created.status, created.body
    );
    assert_eq!(
        string_member(&created.body["DomainStatus"], "EngineVersion", defaulted),
        NEWEST_OFFERED,
        "case a create naming no EngineVersion: expected the newest offered release, got {:?}",
        created.body
    );
    // The property the provisioning is applying for the engine version carries that same
    // release: a client walking the properties being modified reads the release the domain is
    // coming up on, as the direct value it is.
    let pending = pending_property(
        &created.body["DomainStatus"],
        "EngineVersion",
        "a create naming no EngineVersion",
    );
    assert_eq!(
        (
            pending["PendingValue"].as_str(),
            pending["ValueType"].as_str()
        ),
        (Some(NEWEST_OFFERED), Some(PLAIN_TEXT)),
        "case a create naming no EngineVersion: expected the engine-version property to carry the \
         release being applied, got {pending:?}"
    );

    // And a domain created on an OLDER offered release keeps that release on both read paths,
    // so neither re-derives the catalog's head.
    let named = "catalog-content-named";
    let created = emulator
        .create(json!({ "DomainName": named, "EngineVersion": OLDER_OFFERED }))
        .await;
    assert_eq!(
        created.status, 200,
        "case a create naming {OLDER_OFFERED}: expected 200, got {} with {:?}",
        created.status, created.body
    );
    let pending = pending_property(
        &created.body["DomainStatus"],
        "EngineVersion",
        &format!("a create naming {OLDER_OFFERED}"),
    );
    assert_eq!(
        (
            pending["PendingValue"].as_str(),
            pending["ValueType"].as_str()
        ),
        (Some(OLDER_OFFERED), Some(PLAIN_TEXT)),
        "case a create naming {OLDER_OFFERED}: expected the engine-version property to carry the \
         release being applied, got {pending:?}"
    );

    for (name, expected) in [(defaulted, NEWEST_OFFERED), (named, OLDER_OFFERED)] {
        let status = settled_domain(&emulator, name).await;
        assert_eq!(
            string_member(&status, "EngineVersion", name),
            expected,
            "case {name} (DescribeDomain): expected the release the domain runs, got {status:?}"
        );

        let deleted = emulator.delete(name).await;
        assert_eq!(
            deleted.status, 200,
            "case {name} (DeleteDomain): expected 200, got {} with {:?}",
            deleted.status, deleted.body
        );
        assert_eq!(
            string_member(&deleted.body["DomainStatus"], "EngineVersion", name),
            expected,
            "case {name} (DeleteDomain): expected the deleted domain's own release, got {:?}",
            deleted.body
        );
    }
}
