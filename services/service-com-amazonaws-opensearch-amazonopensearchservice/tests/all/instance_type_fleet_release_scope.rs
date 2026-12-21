// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH releases the published instance-type catalog offers a
//! family on — the per-release projection `ListInstanceTypeDetails` applies to the
//! catalog, and the admission `DescribeInstanceTypeLimits` applies to the same pairing.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees. The harness comes from [`super::domain_lifecycle`] and the per-operation calls
//! from the suites that own those operations ([`super::instance_type_catalog`],
//! [`super::instance_type_limits`]); this suite adds no second copy of them.
//!
//! The rule it states, which the sibling suites state only for the waves that predate the
//! engine fork: what a family's release scope follows is the ENGINE that family needs, not
//! the release the family arrived in.
//!
//! * a HARDWARE family needs no particular engine, so every release at or past the one its
//!   fleet is published from offers it — of EITHER engine line, and however much older
//!   than the family the release is. A release the service still supports is therefore
//!   offered hardware the service added years after it;
//! * a family that needs the OpenSearch ENGINE is offered on every release of that line,
//!   the first as much as the newest, and on no release of the legacy Elasticsearch line;
//! * the releases that predate the fleet entirely offer none of it, which is the other
//!   side of the first rule;
//! * and a release scopes what a listing PUBLISHES, not what a request may NAME: the
//!   accepted-value set a refusal enumerates is the catalog itself, stated alike whichever
//!   release the refused request named.
//!
//! Each row's premise is read off the service's own answer rather than against a second
//! copy of its table: the listing is asked for every release, and each pairing is then
//! asked of the limits read, so publication and admission cannot disagree.

use std::collections::BTreeSet;

use super::domain_lifecycle::{error_code, Emulator};
use super::instance_type_catalog::{family, instance_types, whole_listing};
use super::instance_type_limits::describe_limits;

/// The families of the fleet the service is still adding to: the seventh-generation Intel
/// families, the Graviton4 ones and the storage-optimized generations that arrived beside
/// them. Source of the rows: the published catalog itself
/// (`crate::state::INSTANCE_TYPE_CATALOG`, read here through the answers), one family per
/// class of the fleet — general purpose, compute, memory, storage, and both halves of a
/// generation the service publishes as a pair.
const FLEET_FAMILIES: [&str; 9] = [
    "m7i", "m8g", "c7i", "r7i", "r8g", "r8gd", "i7i", "i8g", "i8ge",
];

/// The families that need the OpenSearch engine: the OpenSearch-optimized line, every
/// generation of it.
const OPENSEARCH_ENGINE_FAMILIES: [&str; 4] = ["or1", "or2", "om2", "oi2"];

/// Releases at or past the one the fleet is published from, spanning both engine lines and
/// both sides of the fork: the first release of the fleet, the last Elasticsearch release,
/// the first OpenSearch one and OpenSearch releases up to a current one. The
/// Elasticsearch rows and the early OpenSearch ones are all OLDER than every family in
/// [`FLEET_FAMILIES`], which is what makes them the interesting cases.
const RELEASES_WITH_THE_FLEET: [&str; 7] = [
    "Elasticsearch_7.9",
    "Elasticsearch_7.10",
    "OpenSearch_1.0",
    "OpenSearch_1.3",
    "OpenSearch_2.3",
    "OpenSearch_2.11",
    "OpenSearch_3.7",
];

/// Releases that predate the fleet: the release just before it, one a generation earlier
/// and the oldest release the service publishes.
const RELEASES_BEFORE_THE_FLEET: [&str; 3] =
    ["Elasticsearch_7.8", "Elasticsearch_6.8", "Elasticsearch_1.5"];

/// Releases of the legacy engine line, which offers no family of the OpenSearch engine:
/// the oldest the service publishes, one in the middle of the line and the last one.
const ELASTICSEARCH_RELEASES: [&str; 4] = [
    "Elasticsearch_1.5",
    "Elasticsearch_5.1",
    "Elasticsearch_7.9",
    "Elasticsearch_7.10",
];

/// Releases of the OpenSearch line, from the first to a current one.
const OPENSEARCH_RELEASES: [&str; 5] = [
    "OpenSearch_1.0",
    "OpenSearch_1.3",
    "OpenSearch_2.11",
    "OpenSearch_2.19",
    "OpenSearch_3.7",
];

/// The instance types one release's listing publishes, as a set.
async fn published(emulator: &Emulator, release: &str) -> BTreeSet<String> {
    instance_types(&whole_listing(emulator, release, "").await)
        .into_iter()
        .collect()
}

/// The entries of a listing whose family is `named`.
fn sizes_of(listing: &BTreeSet<String>, named: &str) -> BTreeSet<String> {
    listing
        .iter()
        .filter(|instance_type| family(instance_type) == named)
        .cloned()
        .collect()
}

#[tokio::test]
async fn a_release_at_or_past_the_fleet_is_offered_every_family_of_it() {
    let emulator = Emulator::new();

    // The sizes each family is published in are read off the newest release's listing, so
    // the table below weighs every release against the service's own answer for the family
    // rather than against a size list of this suite's.
    let newest = published(&emulator, "OpenSearch_3.7").await;
    let mut checked = 0_usize;
    for release in RELEASES_WITH_THE_FLEET {
        let listing = published(&emulator, release).await;
        for fleet_family in FLEET_FAMILIES {
            let case = format!("{fleet_family} on {release}");
            let expected = sizes_of(&newest, fleet_family);
            assert!(
                expected.len() > 1,
                "case {case}: expected the catalog to publish several sizes of the family, \
                 got {expected:?}"
            );
            let reported = sizes_of(&listing, fleet_family);
            assert_eq!(
                reported, expected,
                "case {case}: expected a release at or past the fleet to publish the whole \
                 family, got {} of {} sizes",
                reported.len(),
                expected.len()
            );
            checked += 1;
        }
    }
    assert!(
        checked >= 50,
        "case the fleet table: expected a case per family per release, got {checked}"
    );
}

#[tokio::test]
async fn a_release_predating_the_fleet_is_offered_none_of_it() {
    let emulator = Emulator::new();

    for release in RELEASES_BEFORE_THE_FLEET {
        let listing = published(&emulator, release).await;
        // The release publishes a catalog of its own era — the premise of the row, read
        // off the answer — and nothing of the fleet.
        assert!(
            listing.len() > 10,
            "case {release}: expected the release to publish its own era's catalog, got {} \
             entries",
            listing.len()
        );
        for fleet_family in FLEET_FAMILIES {
            let case = format!("{fleet_family} on {release}");
            let reported = sizes_of(&listing, fleet_family);
            assert!(
                reported.is_empty(),
                "case {case}: expected a release predating the fleet to publish none of it, \
                 got {reported:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_family_that_needs_the_opensearch_engine_follows_the_line_and_not_a_release() {
    let emulator = Emulator::new();

    // Every OpenSearch release offers the whole line, the FIRST release as much as the
    // newest: the sizes are the newest release's answer, so each row is weighed against
    // what the service publishes rather than against a list here.
    let newest = published(&emulator, "OpenSearch_3.7").await;
    for release in OPENSEARCH_RELEASES {
        let listing = published(&emulator, release).await;
        for engine_family in OPENSEARCH_ENGINE_FAMILIES {
            let case = format!("{engine_family} on {release}");
            let expected = sizes_of(&newest, engine_family);
            assert!(
                expected.len() > 1,
                "case {case}: expected the catalog to publish several sizes of the family, \
                 got {expected:?}"
            );
            let reported = sizes_of(&listing, engine_family);
            assert_eq!(
                reported, expected,
                "case {case}: expected every release of the engine's own line to publish \
                 the whole family, got {} of {} sizes",
                reported.len(),
                expected.len()
            );
        }
    }

    // And no release of the legacy line publishes any of it, however late the release.
    for release in ELASTICSEARCH_RELEASES {
        let listing = published(&emulator, release).await;
        for engine_family in OPENSEARCH_ENGINE_FAMILIES {
            let case = format!("{engine_family} on {release}");
            let reported = sizes_of(&listing, engine_family);
            assert!(
                reported.is_empty(),
                "case {case}: expected the legacy engine line to publish no family of the \
                 OpenSearch engine, got {reported:?}"
            );
        }
    }
}

/// An instance type the catalog publishes no entry for, which is what makes a refusal
/// state the accepted-value set. Its form satisfies `InstanceTypeString`'s
/// `^.*\..*\.search$`, so what refuses it is the value set and not the pattern.
const OUTSIDE_THE_CATALOG: &str = "t9.nonexistent.search";

/// The accepted-value set a refusal enumerates, read out of its message.
fn accepted_set(answer: &super::domain_lifecycle::Answer, case: &str) -> BTreeSet<String> {
    let message = answer.body["message"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected a message, got {:?}", answer.body))
        .to_owned();
    message
        .rsplit_once("enum value set: [")
        .and_then(|(_, tail)| tail.strip_suffix(']'))
        .unwrap_or_else(|| panic!("case {case}: expected a bracketed value set, got {message:?}"))
        .split(", ")
        .map(str::to_owned)
        .collect()
}

#[tokio::test]
async fn the_accepted_value_set_is_the_catalog_and_no_release_narrows_it() {
    let emulator = Emulator::new();

    // The set a refusal enumerates is what the SERVICE accepts, which is the catalog
    // itself: a release scopes what a listing PUBLISHES and not what a request may name,
    // so the same set is stated whichever release the refused request named — including a
    // release of the legacy line, which publishes no family of the OpenSearch engine.
    let mut sets: Vec<BTreeSet<String>> = Vec::new();
    for release in ["Elasticsearch_1.5", "Elasticsearch_7.10", "OpenSearch_2.19"] {
        let case = format!("{OUTSIDE_THE_CATALOG} on {release}");
        let answer = describe_limits(&emulator, release, OUTSIDE_THE_CATALOG, "").await;
        assert_eq!(
            answer.status, 400,
            "case {case}: expected a value the catalog publishes no entry for to be \
             refused, got {} {:?}",
            answer.status, answer.body
        );
        let accepted = accepted_set(&answer, &case);

        // Every family of the fleet and of the OpenSearch-engine line is stated as
        // accepted, whichever release was named — the whole family, read off the newest
        // release's listing rather than against a size list of this suite's.
        let published_everywhere = published(&emulator, "OpenSearch_3.7").await;
        for named in FLEET_FAMILIES.iter().chain(OPENSEARCH_ENGINE_FAMILIES.iter()) {
            let sizes = sizes_of(&published_everywhere, named);
            assert!(
                sizes.len() > 1,
                "case {case}: expected the catalog to publish several sizes of {named}, got \
                 {sizes:?}"
            );
            for size in &sizes {
                assert!(
                    accepted.contains(size),
                    "case {case}: expected the accepted set to state {size}, which the \
                     catalog publishes, got {} values",
                    accepted.len()
                );
            }
        }
        assert!(
            !accepted.contains(OUTSIDE_THE_CATALOG),
            "case {case}: expected the accepted set to leave out the value the service \
             publishes no entry for, got {} values",
            accepted.len()
        );
        sets.push(accepted);
    }
    let first = sets
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case the accepted set: expected a set per release"));
    for other in &sets {
        assert_eq!(
            *other, first,
            "case the accepted set: expected one accepted set for every release, got {} \
             values against {}",
            other.len(),
            first.len()
        );
    }
}

#[tokio::test]
async fn what_a_release_publishes_is_what_the_limits_read_admits() {
    let emulator = Emulator::new();

    // One pairing per rule, each asked of the SIBLING read: a pairing the listing
    // publishes is served, and a pairing it does not publish is refused with the modelled
    // unsupported-type shape — so admission and publication are one answer.
    let offered: [(&str, &str); 6] = [
        ("Elasticsearch_7.9", "m7i.2xlarge.search"),
        ("Elasticsearch_7.10", "r8g.12xlarge.search"),
        ("OpenSearch_1.0", "i8ge.12xlarge.search"),
        ("OpenSearch_2.3", "r7i.12xlarge.search"),
        ("OpenSearch_1.3", "or1.medium.search"),
        ("OpenSearch_2.11", "oi2.8xlarge.search"),
    ];
    for (release, instance_type) in offered {
        let case = format!("{instance_type} on {release}");
        let listing = published(&emulator, release).await;
        assert!(
            listing.contains(instance_type),
            "case {case}: expected the release's listing to publish it, got {} entries",
            listing.len()
        );
        let answer = describe_limits(&emulator, release, instance_type, "").await;
        assert_eq!(
            answer.status, 200,
            "case {case}: expected the limits read to serve a pairing the catalog \
             publishes, got {} {:?}",
            answer.status, answer.body
        );
    }

    let unoffered: [(&str, &str); 4] = [
        ("Elasticsearch_7.8", "m7i.2xlarge.search"),
        ("Elasticsearch_1.5", "r8g.12xlarge.search"),
        ("Elasticsearch_7.10", "or2.large.search"),
        ("Elasticsearch_5.1", "om2.2xlarge.search"),
    ];
    for (release, instance_type) in unoffered {
        let case = format!("{instance_type} on {release}");
        let listing = published(&emulator, release).await;
        assert!(
            !listing.contains(instance_type),
            "case {case}: expected the release's listing to publish none of it, got {} \
             entries",
            listing.len()
        );
        let answer = describe_limits(&emulator, release, instance_type, "").await;
        assert_eq!(
            answer.status, 409,
            "case {case}: expected the modelled unsupported-type status, got {} {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            error_code(&answer),
            "InvalidTypeException",
            "case {case}: expected the modelled unsupported-type shape, got {:?}",
            answer.body
        );
    }
}
