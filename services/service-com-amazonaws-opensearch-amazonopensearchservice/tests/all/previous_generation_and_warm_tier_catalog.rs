// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for three statements the published catalogs make about themselves:
//! which instance families the two encryption features are available on, which capability
//! each entry member reports (the HARDWARE's or the ENGINE's), and the one name the service
//! gives the warm tier's node role — plus the currency of the engine-version catalog every
//! other reader resolves a release against.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The harness comes from [`super::domain_lifecycle`],
//! the listing readers from [`super::instance_type_catalog`], the limits readers from
//! [`super::instance_type_limits`] and the two version readers from
//! [`super::version_catalog`] and [`super::compatible_versions`]; this suite adds no second
//! copy of any of them.
//!
//! The rules under test, each over a SET of inputs rather than one recorded call:
//!
//! * a capability member of a catalog entry reports what the member says it reports. The
//!   two encryption features are the INSTANCE's — `InstanceTypeDetails$EncryptionEnabled`
//!   is "whether encryption at rest and node-to-node encryption are supported for the
//!   instance type" — so they follow the family (the generation that predates them offers
//!   neither) and the release the service offers encryption from; fine-grained access
//!   control is the ENGINE's, so `AdvancedSecurityEnabled` follows the release that
//!   introduced it and nothing else, and is reported for a type whose family offers neither
//!   encryption feature as much as for one that offers both;
//! * `InstanceTypeDetails$WarmEnabled` reports whether UltraWarm can be attached to a
//!   cluster whose tier runs on the type, so it is off for the warm tier's own hardware,
//!   which is no such cluster, and on for the hot-tier families that take it;
//! * a node role carries ONE name wherever the service states it: the role the listing
//!   reports for the warm family is the role the limit catalog keys that type's limits by
//!   (`LimitsByRole`'s own documentation names its roles `data`, `master` and
//!   `ultra_warm`), so the two reads of one instance type cannot disagree about it;
//! * the engine-version catalog carries the newest release the service offers, and every
//!   reader of that catalog reports it: it heads the published listing, it is the last
//!   target of the upgrade rows that reach it and the source of none, the instance-type
//!   catalog answers for it, and a domain can be created on it and read back.

use std::collections::BTreeSet;

use serde_json::json;

use super::compatible_versions::{compatible, entries, target_versions};
use super::domain_lifecycle::{settled_domain, string_member, Emulator};
// The two release gates and the reading of a release are the sibling suite's, which owns the
// capability rules this one reads from the other side; this suite keeps no second copy of
// either.
use super::instance_type_capability_flags::{has_engine_feature, ADVANCED_SECURITY_RELEASE};
use super::instance_type_catalog::{
    flag, instance_types, list_type, narrowed, roles, whole_listing, ENCRYPTION_RELEASE,
};
use super::instance_type_limits::{describe_limits, limits_by_role};
use super::version_catalog::{list, versions};

/// The engine releases the capability table spans: one older than every feature, the
/// release the two encryption features arrive in, one between that and fine-grained access
/// control, the release fine-grained access control arrives in, the last Elasticsearch
/// release, and OpenSearch releases from the first to the newest the service publishes — so
/// every row is asked on both sides of each gate and on both engine lines. Source of the
/// set: the engine versions `ListVersions` publishes, which [`super::version_catalog`]
/// holds.
const RELEASES: [&str; 8] = [
    "Elasticsearch_1.5",
    "Elasticsearch_5.1",
    "Elasticsearch_6.0",
    "Elasticsearch_6.7",
    "Elasticsearch_7.10",
    "OpenSearch_1.0",
    "OpenSearch_2.19",
    NEWEST_RELEASE,
];

/// The newest engine release the service publishes, which every reader of the catalog
/// reports. Source: the service's own published engine-version catalog, whose head the
/// recorded `ListVersions` answer carries; the Smithy model fixes only the SPELLING of a
/// version (`VersionString`'s pattern), so the catalog's content is the service's own
/// statement. Stated here rather than read off the answer under test, so a catalog that
/// stops a release short fails this suite instead of being asserted against itself.
const NEWEST_RELEASE: &str = "OpenSearch_3.9";

/// One row of the capability table: an instance type and whether its FAMILY is one the two
/// encryption features are available on at all.
///
/// The rows span the property the rule generalises over: each family the service publishes
/// the features as unavailable on (the general-purpose and memory-optimized previous
/// generations and the burstable family beside them), at more than one size for the
/// family the recorded listing reports unencrypted; and families the features ARE available
/// on, one per class and over several generations, the storage-optimized PREVIOUS generation
/// among them — the capability is published per family, not per hardware generation —
/// including the largest size of the Intel
/// storage-optimized generation and the warm tier's own family — neither of which the
/// report that asked for this suite cited.
const ENCRYPTION_ROWS: [(&str, bool); 12] = [
    ("m3.medium.search", false),
    ("m3.2xlarge.search", false),
    ("r3.large.search", false),
    ("r3.8xlarge.search", false),
    ("i2.xlarge.search", true),
    ("t2.medium.search", false),
    ("r4.2xlarge.search", true),
    ("c4.large.search", true),
    ("m5.large.search", true),
    ("i4i.32xlarge.search", true),
    ("or1.medium.search", true),
    ("ultrawarm1.large.search", true),
];

/// The instance types the warm-tier rules are read on: every size the warm family is
/// published in, and hot-tier types of three classes beside them, so "off for the warm
/// tier's own hardware" is a distinction rather than a blanket answer.
const WARM_ROWS: [(&str, bool); 6] = [
    ("ultrawarm1.medium.search", false),
    ("ultrawarm1.large.search", false),
    ("m5.large.search", true),
    ("r6g.2xlarge.search", true),
    ("i4i.32xlarge.search", true),
    ("t3.medium.search", false),
];

/// The role the service names the warm tier by, in both of the reads that state it.
/// Source: `LimitsByRole`'s own documentation, which names its three roles `data`, `master`
/// and `ultra_warm` (`smithy_query(query="doc",shape="LimitsByRole")`).
const WARM_ROLE: &str = "ultra_warm";

/// The role the limit catalog publishes no block for: a dedicated coordinator node holds no
/// data and is scaled with the cluster's request load, so the listing reports the role and
/// the limit catalog keys nothing by it. Source: that same `LimitsByRole` documentation,
/// which names three roles and not this one.
const ROLE_WITHOUT_LIMITS: &str = "coordinator";

/// A release that offers every row of [`WARM_ROWS`] — one of the OpenSearch line, so the
/// OpenSearch-optimized and warm families are both published.
const CURRENT_RELEASE: &str = "OpenSearch_2.19";

/// The one entry a narrowed read reports for `instance_type`, or `None` when the release
/// does not offer that type — so a row's premise is read off the ANSWER rather than assumed.
async fn entry_of(
    emulator: &Emulator,
    release: &str,
    instance_type: &str,
) -> Option<serde_json::Value> {
    let case = format!("{instance_type} on {release}");
    let listed = instance_types(&whole_listing(emulator, release, "").await);
    if !listed.contains(&instance_type.to_string()) {
        return None;
    }
    let entries = narrowed(&list_type(emulator, release, instance_type).await, &case);
    assert_eq!(
        entries.len(),
        1,
        "case {case}: the filter names one instance type, got {entries:?}"
    );
    Some(entries[0].clone())
}

/// RULE: `EncryptionEnabled` reports the INSTANCE's capability and `AdvancedSecurityEnabled`
/// the ENGINE's, so the first follows the family and the release the features arrived in
/// while the second follows that release alone.
#[tokio::test]
async fn an_encryption_member_follows_the_family_and_a_security_member_follows_the_release() {
    let emulator = Emulator::new();

    // The crossing the rule is about — a type whose family offers neither encryption
    // feature, on a release that HAS fine-grained access control — is counted, so the two
    // members are not asserted to agree by a table that never pulls them apart.
    let mut crossings = 0_usize;
    let mut cases = 0_usize;

    for release in RELEASES {
        for (instance_type, encryptable) in ENCRYPTION_ROWS {
            let Some(entry) = entry_of(&emulator, release, instance_type).await else {
                continue;
            };
            let case = format!("{instance_type} on {release}");
            cases += 1;

            let expected = encryptable && has_engine_feature(release, ENCRYPTION_RELEASE);
            let reported = flag(&entry, "EncryptionEnabled", &case);
            assert_eq!(
                reported, expected,
                "case {case}: expected the two encryption features to follow the family's \
                 support and the release ({expected}), got {reported}"
            );

            let expected = has_engine_feature(release, ADVANCED_SECURITY_RELEASE);
            let advanced = flag(&entry, "AdvancedSecurityEnabled", &case);
            assert_eq!(
                advanced, expected,
                "case {case}: expected fine-grained access control to follow the release \
                 alone ({expected}), got {advanced}"
            );

            if advanced && !reported {
                crossings += 1;
            }
        }
    }

    assert!(
        crossings > 1 && cases > ENCRYPTION_ROWS.len(),
        "the table must ask the two members apart on more than one entry, got {crossings} \
         crossing(s) over {cases} case(s)"
    );
}

/// RULE: `WarmEnabled` reports whether the warm tier can be attached to a cluster running on
/// the type, so it is off for the warm tier's own hardware and for the burstable families,
/// and on for the hot-tier families that take it — on every release that offers the type.
#[tokio::test]
async fn the_warm_member_is_off_for_the_warm_tiers_own_hardware() {
    let emulator = Emulator::new();

    let mut covered = 0_usize;
    for release in RELEASES {
        for (instance_type, warm) in WARM_ROWS {
            let Some(entry) = entry_of(&emulator, release, instance_type).await else {
                continue;
            };
            let case = format!("{instance_type} on {release}");
            covered += 1;
            let reported = flag(&entry, "WarmEnabled", &case);
            assert_eq!(
                reported, warm,
                "case {case}: expected the family's warm-tier support ({warm}) whatever the \
                 release, got {reported}"
            );
        }
    }

    assert!(
        covered > WARM_ROWS.len(),
        "every row is answered on more than one release, got {covered} case(s)"
    );
}

/// RULE: a node role carries one name wherever the service states it, so the roles the
/// listing reports for an instance type are the roles the limit catalog keys that type's
/// limits by — the coordinator role, which publishes no limit block, excepted.
#[tokio::test]
async fn the_two_reads_of_one_type_agree_about_its_role_names() {
    let emulator = Emulator::new();

    for (instance_type, _) in WARM_ROWS {
        let case = format!("{instance_type} on {CURRENT_RELEASE}");
        let entry = entry_of(&emulator, CURRENT_RELEASE, instance_type)
            .await
            .unwrap_or_else(|| panic!("case {case}: the release publishes every row's type"));
        let published: Vec<String> = roles(&entry, &case);
        assert!(
            !published.is_empty(),
            "case {case}: expected the roles an instance of the family serves"
        );

        let limited: BTreeSet<String> = limits_by_role(
            &describe_limits(&emulator, CURRENT_RELEASE, instance_type, "").await,
            &case,
        )
        .as_object()
        .unwrap_or_else(|| panic!("case {case}: expected a LimitsByRole map"))
        .keys()
        .cloned()
        .collect();
        let expected: BTreeSet<String> = published
            .iter()
            .filter(|role| *role != ROLE_WITHOUT_LIMITS)
            .cloned()
            .collect();
        assert_eq!(
            limited, expected,
            "case {case}: expected the limit catalog to publish a block under each role the \
             listing reports, got {limited:?} against {published:?}"
        );
    }

    // The warm family's role is that ONE name on every size it is published in, which is
    // what the agreement above is read on for that family.
    for (instance_type, _) in WARM_ROWS
        .iter()
        .filter(|(instance_type, _)| instance_type.starts_with("ultrawarm1."))
    {
        let case = format!("{instance_type} on {CURRENT_RELEASE}");
        let entry = entry_of(&emulator, CURRENT_RELEASE, instance_type)
            .await
            .unwrap_or_else(|| panic!("case {case}: the release publishes the warm family"));
        assert_eq!(
            roles(&entry, &case),
            vec![WARM_ROLE.to_string()],
            "case {case}: expected the warm tier's one published role"
        );
    }
}

/// RULE: the published engine-version catalog carries the newest release the service offers,
/// and every reader of that catalog reports it — the flat listing it heads, the upgrade
/// table that ends on it, the instance-type catalog that answers for it, and a create that
/// names it.
#[tokio::test]
async fn every_reader_of_the_version_catalog_reports_the_newest_release() {
    let emulator = Emulator::new();

    // The flat listing: newest first, so the newest release is its head.
    let catalog = versions(&list(&emulator, "").await, "the published listing");
    assert_eq!(
        catalog.first().map(String::as_str),
        Some(NEWEST_RELEASE),
        "case the head of the listing: expected the newest release the service offers, got \
         {catalog:?}"
    );

    // The upgrade table: the newest release is where every path that reaches it ends, and
    // it is the source of no row, because there is nothing ahead of it.
    let table = entries(&compatible(&emulator, None).await, "the published upgrade table");
    let mut reaching = 0_usize;
    for entry in &table {
        let source = string_member(entry, "SourceVersion", "a published upgrade row");
        assert_ne!(
            source, NEWEST_RELEASE,
            "case {source}: expected no upgrade row for the newest release, got {entry:?}"
        );
        let targets = target_versions(entry, &source);
        if targets.iter().any(|target| target == NEWEST_RELEASE) {
            reaching += 1;
            assert_eq!(
                targets.last().map(String::as_str),
                Some(NEWEST_RELEASE),
                "case {source}: expected the newest release last among the targets, got \
                 {targets:?}"
            );
        }
    }
    assert!(
        reaching > 1,
        "expected the newest release to be an upgrade target of the releases behind it, got \
         {reaching} row(s) naming it"
    );

    // The instance-type catalog resolves a request's release against the same set, so the
    // newest release has a catalog of its own.
    let listed = instance_types(&whole_listing(&emulator, NEWEST_RELEASE, "").await);
    assert!(
        listed.len() > 1,
        "case {NEWEST_RELEASE}: expected the release's instance-type catalog, got {listed:?}"
    );

    // And a domain is created on it and reads back running it.
    let name = "newest-release-domain";
    let created = emulator
        .create(json!({ "DomainName": name, "EngineVersion": NEWEST_RELEASE }))
        .await;
    assert_eq!(
        created.status,
        200,
        "case CreateDomain({NEWEST_RELEASE}): expected a release the service offers to create, \
         got {} {:?}",
        created.status,
        created.body
    );
    let stored = settled_domain(&emulator, name).await;
    assert_eq!(
        stored["EngineVersion"],
        json!(NEWEST_RELEASE),
        "case DescribeDomain({name}): expected the created release to read back, got {stored:?}"
    );
}
