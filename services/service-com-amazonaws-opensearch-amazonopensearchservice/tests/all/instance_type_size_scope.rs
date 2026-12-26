// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what the instance-type catalog publishes PER SIZE: which sizes of a
//! family a release's listing reports, and which of them carry the dedicated-coordinator
//! role.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The harness comes from [`super::domain_lifecycle`] and
//! the per-operation calls from the suites that own those operations
//! ([`super::instance_type_catalog`], [`super::instance_type_limits`]); this suite adds no
//! second copy of them, and states the rules neither of them does:
//!
//! * a generation is published WHOLE — the compute-optimized half of the service's newest
//!   Graviton generation beside its general-purpose and memory-optimized halves — from the
//!   release the fleet it belongs to is offered from, on either engine line, and on no
//!   earlier release. Every size of it is a pairing the limits read serves and a type the
//!   accepted-value set carries;
//! * the dedicated-coordinator role is published per instance TYPE and not per family
//!   alone: a coordinator-capable family publishes it on the sizes up to
//!   [`super::instance_type_catalog::COORDINATOR_CEILING_SIZE`] and reports the two other
//!   hot-tier roles alone on its larger sizes, whatever the class of the family, and the
//!   limit catalog publishes a block for neither — a dedicated coordinator node has no
//!   published instance count or storage.

use super::domain_lifecycle::Emulator;
use super::instance_type_catalog::{
    coordinator_size, family, instance_types, roles, whole_listing, COORDINATOR_CEILING_SIZE,
};
use super::instance_type_limits::{describe_limits, limits_by_role};

/// `InstanceRole`'s dedicated-coordinator role, which a listing publishes for an instance
/// type that can be provisioned as one.
const COORDINATOR: &str = "coordinator";

/// The releases every table below spans: one that predates the current fleet, the release
/// the fleet is offered from, the last Elasticsearch release and two OpenSearch ones — so
/// each rule is asserted over both engine lines and over listings of several lengths.
/// Source of the set: the engine versions `ListVersions` publishes, which
/// [`super::version_catalog`] holds.
const RELEASES: [&str; 5] = [
    "Elasticsearch_7.8",
    "Elasticsearch_7.9",
    "Elasticsearch_7.10",
    "OpenSearch_1.0",
    "OpenSearch_2.19",
];

/// The release the current fleet — the generations the service is still adding families to —
/// is published from, and the release before it. Read off the catalog through the answers
/// below rather than restated: the general-purpose half of the same generation is offered
/// from it, which [`super::release_generation_scope`] holds.
const FLEET_FROM: &str = "Elasticsearch_7.9";

/// The release before [`FLEET_FROM`], which offers no family of the fleet.
const BEFORE_THE_FLEET: &str = "Elasticsearch_7.8";

/// A release past every published prerequisite, so every row below is offered on it.
const CURRENT_RELEASE: &str = "OpenSearch_2.19";

/// The published size ladder of the compute-optimized half of the newest Graviton
/// generation, smallest first — the family the recorded listings publish beside the
/// general-purpose (`m8g`) and memory-optimized (`r8g`, `r8gd`) halves of that generation.
///
/// Source of the ladder: the sizes this line is published in, the way every other family's
/// ladder in `crate::state::INSTANCE_TYPE_CATALOG` is stated — the compute-optimized line is
/// published from the `large` size up, and the generation's other halves are published to
/// the `24xlarge` size.
const GRAVITON_COMPUTE_LADDER: [&str; 8] = [
    "c8g.large.search",
    "c8g.xlarge.search",
    "c8g.2xlarge.search",
    "c8g.4xlarge.search",
    "c8g.8xlarge.search",
    "c8g.12xlarge.search",
    "c8g.16xlarge.search",
    "c8g.24xlarge.search",
];

/// One row per CLASS of coordinator-capable family, each naming the largest size the family
/// publishes the dedicated-coordinator role on and the smallest size above the ceiling that
/// publishes it no longer — so each row states the boundary rather than one value.
///
/// Source of the rows: the catalog `ListInstanceTypeDetails` publishes, read back through the
/// answer. The classes span the general-purpose line, the compute-optimized line (both the
/// Intel and the newest Graviton generation of it) and the memory-optimized one, so the rule
/// is asserted where it holds rather than on the family that prompted it.
const CEILING_ROWS: [(&str, &str); 4] = [
    ("m8g.12xlarge.search", "m8g.16xlarge.search"),
    ("c7i.12xlarge.search", "c7i.16xlarge.search"),
    ("c8g.12xlarge.search", "c8g.16xlarge.search"),
    ("r8g.12xlarge.search", "r8g.16xlarge.search"),
];

/// RULE: a generation is published whole — the compute-optimized half of the newest Graviton
/// generation is published, its whole ladder, from the release the fleet is offered from and
/// on no earlier release, with the roles the catalog publishes for each of its sizes.
#[tokio::test]
async fn the_graviton_compute_generation_is_published_whole() {
    let emulator = Emulator::new();

    let offered = instance_types(&whole_listing(&emulator, FLEET_FROM, "").await);
    let before = instance_types(&whole_listing(&emulator, BEFORE_THE_FLEET, "").await);
    let current = whole_listing(&emulator, CURRENT_RELEASE, "").await;
    let current_types = instance_types(&current);

    for instance_type in GRAVITON_COMPUTE_LADDER {
        let case = format!("{instance_type} on {FLEET_FROM}");
        assert!(
            offered.contains(&instance_type.to_string()),
            "case {case}: expected the release the fleet is offered from to publish it, got \
             {} entries",
            offered.len()
        );
        assert!(
            current_types.contains(&instance_type.to_string()),
            "case {instance_type} on {CURRENT_RELEASE}: expected a current release to publish \
             it too, got {} entries",
            current_types.len()
        );
        assert!(
            !before.contains(&instance_type.to_string()),
            "case {instance_type} on {BEFORE_THE_FLEET}: expected a release predating the \
             fleet to publish none of it"
        );

        // Read back through the sibling limits read: a type the catalog offers a caller is a
        // type the caller may then name, and the limit catalog answers for the roles that
        // have limits to publish.
        let answer = describe_limits(&emulator, CURRENT_RELEASE, instance_type, "").await;
        let limits = limits_by_role(&answer, &case);
        let mut keys: Vec<&String> = limits
            .as_object()
            .map(|entries| entries.keys().collect())
            .unwrap_or_default();
        keys.sort();
        assert_eq!(
            keys,
            vec!["data", "master"],
            "case {case}: expected the limit catalog to publish the roles that carry limits, \
             got {limits:?}"
        );

        // The entry the listing reports for it carries the family's roles, narrowed to the
        // sizes the service publishes the coordinator role on.
        let entry = current
            .iter()
            .find(|entry| entry["InstanceType"].as_str() == Some(instance_type))
            .unwrap_or_else(|| panic!("case {case}: expected the listing to report the entry"));
        let reported = roles(entry, &case);
        let expected: Vec<String> = if coordinator_size(instance_type) {
            ["data", "master", COORDINATOR]
                .iter()
                .map(|role| (*role).to_owned())
                .collect()
        } else {
            ["data", "master"]
                .iter()
                .map(|role| (*role).to_owned())
                .collect()
        };
        assert_eq!(
            reported, expected,
            "case {case}: expected the roles the catalog publishes for the size, got \
             {reported:?}"
        );
    }

    // The generation really is published as a set of halves rather than as this one family:
    // its general-purpose and memory-optimized halves are published for the same release.
    for sibling in ["m8g.12xlarge.search", "r8g.12xlarge.search"] {
        assert!(
            offered.contains(&sibling.to_string()),
            "case {sibling} on {FLEET_FROM}: expected the generation's other halves to be \
             published beside it, got {} entries",
            offered.len()
        );
    }
}

/// RULE: the dedicated-coordinator role is published per instance TYPE — a coordinator-capable
/// family publishes it up to the published ceiling and reports the two other hot-tier roles
/// alone above it, on every release that offers the family and in every class of family.
#[tokio::test]
async fn the_coordinator_role_is_published_up_to_the_published_size() {
    let emulator = Emulator::new();

    let mut asserted = 0_usize;
    for release in RELEASES {
        let listing = whole_listing(&emulator, release, "").await;
        for (at_the_ceiling, above_it) in CEILING_ROWS {
            let case = format!("{at_the_ceiling} and {above_it} on {release}");
            let (Some(inside), Some(outside)) = (
                listing
                    .iter()
                    .find(|entry| entry["InstanceType"].as_str() == Some(at_the_ceiling)),
                listing
                    .iter()
                    .find(|entry| entry["InstanceType"].as_str() == Some(above_it)),
            ) else {
                // A release that does not offer the family contributes no case rather than a
                // wrong one: the premise of each row is read off the ANSWER.
                continue;
            };
            asserted += 1;
            let inside_roles = roles(inside, &case);
            let outside_roles = roles(outside, &case);
            assert!(
                inside_roles.iter().any(|role| role == COORDINATOR),
                "case {case}: expected the size at the published ceiling of \
                 {COORDINATOR_CEILING_SIZE} to publish the dedicated-coordinator role, got \
                 {inside_roles:?}"
            );
            assert!(
                !outside_roles.iter().any(|role| role == COORDINATOR),
                "case {case}: expected the size above the published ceiling to publish no \
                 dedicated-coordinator role, got {outside_roles:?}"
            );
            let expected: Vec<String> = inside_roles
                .iter()
                .filter(|role| *role != COORDINATOR)
                .cloned()
                .collect();
            assert_eq!(
                outside_roles, expected,
                "case {case}: expected the larger size to publish the family's other roles \
                 unchanged, got {outside_roles:?}"
            );
            assert_eq!(
                family(at_the_ceiling),
                family(above_it),
                "case {case}: the two sizes of a row belong to one family"
            );
        }
    }

    // The table is not vacuous: every row is asserted on more than one release.
    assert!(
        asserted >= CEILING_ROWS.len() * 2,
        "case the release table: expected each row asserted on several releases, got \
         {asserted} cases"
    );
}
