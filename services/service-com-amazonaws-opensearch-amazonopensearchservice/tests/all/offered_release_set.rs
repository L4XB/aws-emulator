// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests that the engine-version catalog this service publishes is the set of
//! releases the endpoint OFFERS — its membership, not only its shape.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The harness and the catalog readers come from
//! [`super::domain_lifecycle`], [`super::version_catalog`], [`super::compatible_versions`]
//! and [`super::instance_type_catalog`]; this suite adds no second copy of them.
//!
//! [`super::engine_version_catalog_is_one_published_set`] states that every version-aware
//! answer projects ONE set, whatever that set holds, and
//! [`super::published_engine_version_currency`] states that the set runs up to the release
//! the service currently offers. What neither states is WHICH releases the set is, which is
//! what lets a release the endpoint does not offer be added to it — an extrapolated further
//! minor of the current line, say — and be advertised by every read derived from it. So
//! this suite pins the membership:
//!
//! * the published listing is exactly [`OFFERED_RELEASES`], entry for entry and in that
//!   order — nothing missing and nothing extra;
//! * the refusal a read keyed on a release states for a release the endpoint does not offer
//!   enumerates exactly that set, over a table of well-formed values outside it: the next
//!   minor past the newest offered release, a further minor of it, the first minor of the
//!   major after it, a gap inside the span the set covers, and a major of the older engine
//!   line the service never ran — and a create naming any of them is refused as well;
//! * the published upgrade table names no release outside that set, on either side of a
//!   row, and a create that names no release at all runs its newest member — which the
//!   delete of that domain echoes, so the release the set leads with is what the service
//!   STORES and not only what the create answered.

use serde_json::json;

use super::compatible_versions::{compatible, entries, target_versions};
use super::constraint_refusal_messages::message;
use super::domain_lifecycle::{error_code, string_member, Emulator};
use super::instance_type_catalog::list as instance_type_details;
use super::version_catalog::{list, versions};

/// The engine releases this endpoint OFFERS, in the order it publishes them: newest first,
/// each line descending by major then minor, down to the oldest release it still runs.
///
/// Source: the released set this endpoint publishes — the `Versions` list `ListVersions`
/// answers with and the bracketed set the `Unsupported Version: …, allowed Versions are:
/// [ … ]` refusal enumerates, which are the same set. The Smithy model carries no list of
/// releases (`VersionString` constrains only the SPELLING of one: `@length(14..18)` and
/// `^Elasticsearch_[0-9]{1}\.[0-9]{1,2}$|^OpenSearch_[0-9]{1,2}\.[0-9]{1,2}$`,
/// `smithy_query(query="shape",shape="com.amazonaws.opensearch#VersionString")`), so which
/// releases exist is the endpoint's own statement and is written out here rather than read
/// off `crate::state`, so a catalog that gains a release the endpoint does not offer — or
/// drops one it does — fails this suite instead of being asserted against itself.
const OFFERED_RELEASES: [&str; 37] = [
    "OpenSearch_3.9",
    "OpenSearch_3.7",
    "OpenSearch_3.5",
    "OpenSearch_3.3",
    "OpenSearch_3.1",
    "OpenSearch_2.19",
    "OpenSearch_2.17",
    "OpenSearch_2.15",
    "OpenSearch_2.13",
    "OpenSearch_2.11",
    "OpenSearch_2.9",
    "OpenSearch_2.7",
    "OpenSearch_2.5",
    "OpenSearch_2.3",
    "OpenSearch_1.3",
    "OpenSearch_1.2",
    "OpenSearch_1.1",
    "OpenSearch_1.0",
    "Elasticsearch_7.10",
    "Elasticsearch_7.9",
    "Elasticsearch_7.8",
    "Elasticsearch_7.7",
    "Elasticsearch_7.4",
    "Elasticsearch_7.1",
    "Elasticsearch_6.8",
    "Elasticsearch_6.7",
    "Elasticsearch_6.5",
    "Elasticsearch_6.4",
    "Elasticsearch_6.3",
    "Elasticsearch_6.2",
    "Elasticsearch_6.0",
    "Elasticsearch_5.6",
    "Elasticsearch_5.5",
    "Elasticsearch_5.3",
    "Elasticsearch_5.1",
    "Elasticsearch_2.3",
    "Elasticsearch_1.5",
];

/// Well-formed releases the endpoint does NOT offer: values inside `VersionString`'s own
/// constraints that [`OFFERED_RELEASES`] does not carry — the next minor past its newest
/// release, a further minor of that line, the first minor of the major after it, a gap
/// inside the span the set covers, and a major of the older engine line the service never
/// ran. Each is refused for its MEMBERSHIP of the set rather than for its spelling.
const UNOFFERED_RELEASES: [&str; 5] = [
    "OpenSearch_3.11",
    "OpenSearch_3.13",
    "OpenSearch_4.0",
    "OpenSearch_2.18",
    "Elasticsearch_8.1",
];

/// The set as the refusal and the listing render it: the offered releases in the order the
/// endpoint publishes them, separated by `, `.
fn offered_set() -> String {
    OFFERED_RELEASES.join(", ")
}

#[tokio::test]
async fn the_published_listing_is_the_offered_release_set() {
    let emulator = Emulator::new();
    let catalog = versions(&list(&emulator, "").await, "the published listing");

    for release in OFFERED_RELEASES {
        assert!(
            catalog.contains(&release.to_string()),
            "case {release}: expected the published listing to carry every release the endpoint \
             offers, got {catalog:?}"
        );
    }
    for served in &catalog {
        assert!(
            OFFERED_RELEASES.contains(&served.as_str()),
            "case {served}: expected the published listing to carry no release the endpoint does \
             not offer, got {catalog:?}"
        );
    }
    assert_eq!(
        catalog,
        OFFERED_RELEASES
            .iter()
            .map(|release| (*release).to_string())
            .collect::<Vec<_>>(),
        "case the published listing: expected the offered releases in the published order, got \
         {catalog:?}"
    );
}

#[tokio::test]
async fn a_read_keyed_on_an_unoffered_release_enumerates_the_offered_set() {
    let emulator = Emulator::new();

    for (index, candidate) in UNOFFERED_RELEASES.iter().enumerate() {
        let refused = instance_type_details(&emulator, candidate, "").await;
        assert_eq!(
            refused.status, 400,
            "case {candidate}: expected the read keyed on it to be refused 400, got {} with {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {candidate}: expected ValidationException, got {:?}",
            refused.body
        );
        assert_eq!(
            message(&refused, candidate),
            format!(
                "Unsupported Version: {candidate}, allowed Versions are: [{}]",
                offered_set()
            ),
            "case {candidate}: expected the refusal to enumerate the offered releases, got {:?}",
            refused.body
        );

        // And nothing admits it by another door: no domain runs a release the endpoint does
        // not offer.
        let created = emulator
            .create(json!({
                "DomainName": format!("unoffered-release-{index}"),
                "EngineVersion": candidate,
            }))
            .await;
        assert_eq!(
            created.status, 400,
            "case {candidate}: expected a create naming it to be refused 400, got {} with {:?}",
            created.status, created.body
        );
    }

    // The same read keyed on a release the set DOES carry is served, so what refuses the
    // cases above is the set's membership and not the read itself: the newest offered
    // release, one from the middle of the set and the oldest.
    for served in [
        OFFERED_RELEASES[0],
        OFFERED_RELEASES[OFFERED_RELEASES.len() / 2],
        OFFERED_RELEASES[OFFERED_RELEASES.len() - 1],
    ] {
        let answer = instance_type_details(&emulator, served, "").await;
        assert_eq!(
            answer.status, 200,
            "case {served}: expected the read keyed on an offered release to be served, got {} \
             with {:?}",
            answer.status, answer.body
        );
    }
}

#[tokio::test]
async fn the_upgrade_table_and_a_versionless_create_stay_inside_the_offered_set() {
    let emulator = Emulator::new();
    let table = entries(
        &compatible(&emulator, None).await,
        "the published upgrade table",
    );
    assert!(
        !table.is_empty(),
        "case the published upgrade table: expected a row per release an upgrade is offered \
         from, got {table:?}"
    );

    let newest = OFFERED_RELEASES[0];
    let mut reaches_the_newest = false;
    for entry in &table {
        let source = string_member(entry, "SourceVersion", "a row of the published upgrade table");
        assert!(
            OFFERED_RELEASES.contains(&source.as_str()),
            "case {source}: expected every source of the table to be a release the endpoint \
             offers, got {entry:?}"
        );
        assert_ne!(
            source, newest,
            "case {source}: expected no row for the newest offered release, got {entry:?}"
        );
        for target in target_versions(entry, &source) {
            assert!(
                OFFERED_RELEASES.contains(&target.as_str()),
                "case {source} -> {target}: expected every target of the table to be a release \
                 the endpoint offers, got {entry:?}"
            );
            reaches_the_newest |= target == newest;
        }
    }
    assert!(
        reaches_the_newest,
        "case {newest}: expected the newest offered release to be a target of the table, got rows \
         {table:?}"
    );

    // A create that names no release runs the newest offered one, and the delete reports
    // the same release, so that is what the service STORED rather than what one answer said.
    let name = "offered-set-default";
    let created = emulator.create(json!({ "DomainName": name })).await;
    assert_eq!(
        created.status, 200,
        "case a create naming no EngineVersion: expected 200, got {} with {:?}",
        created.status, created.body
    );
    assert_eq!(
        string_member(
            &created.body["DomainStatus"],
            "EngineVersion",
            "a create naming no EngineVersion",
        ),
        newest,
        "case a create naming no EngineVersion: expected the newest offered release, got {:?}",
        created.body["DomainStatus"]
    );

    let deleted = emulator.delete(name).await;
    assert_eq!(
        deleted.status, 200,
        "case the delete of that domain: expected 200, got {} with {:?}",
        deleted.status, deleted.body
    );
    assert_eq!(
        string_member(
            &deleted.body["DomainStatus"],
            "EngineVersion",
            "the delete of that domain",
        ),
        newest,
        "case the delete of that domain: expected the release the domain was created on, got {:?}",
        deleted.body["DomainStatus"]
    );
}
