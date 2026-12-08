// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the two things an add-on's PUBLISHED LISTING says about a
//! build beside its version string — the Kubernetes versions it is published for,
//! and which Kubernetes version it is the DEFAULT build for — and for the member
//! order the published configuration documents read in. Everything here is driven
//! over the wire through the same `MultiServiceRouter` the production binary
//! mounts.
//!
//! The RULES under test:
//!
//! 1. `AddonVersionInfo$compatibilities` is the run of Kubernetes minor versions
//!    the add-on's listing publishes THAT BUILD for — one entry per minor version,
//!    newest first, both ends the build's own. A build Amazon EKS published years
//!    ago was published for the versions that were current then, so its run reaches
//!    back past the oldest row the cluster-version calendar still carries, and the
//!    `kubernetesVersion` filter selects on the build's own run rather than on that
//!    calendar.
//! 2. `Compatibility$defaultVersion` marks, per Kubernetes version, the build
//!    Amazon EKS installs on a cluster of that version when the caller names no
//!    `addonVersion`: the add-on's current default build — the newest one it
//!    publishes — over every version that build is published for, the ONLY build
//!    published for a version just one build is published for (nothing else can be
//!    installed on such a cluster), and no build at all for a version several
//!    builds are published for that the current default is not among. So at most
//!    ONE build is marked per Kubernetes version, and a marked build is a build
//!    the catalog publishes, which `DescribeAddonConfiguration` resolves.
//! 3. `DescribeAddonConfiguration$configurationSchema` is a published DOCUMENT
//!    carried as a string, and its members read in ascending name order at every
//!    level of it.
//!
//! The rows differ along what the rules generalise over: every add-on the catalog
//! publishes (the ones Amazon EKS builds, the upstream projects it curates, the
//! AWS Marketplace listings and the vendor rebuilds), every build of each of them,
//! every Kubernetes version any of those builds names — the ones the calendar
//! still carries and the older ones it does not — and, for the documents, both
//! shapes the catalog publishes (the ones that declare their keys at the root and
//! the ones that reference a `definitions` section) at the newest and the oldest
//! build of each add-on. Nothing here writes an add-on, a build or a Kubernetes
//! version out: they are read from `DescribeAddonVersions` and
//! `DescribeClusterVersions`, so these cases keep asserting the rules as the
//! published tables grow.

use std::collections::{BTreeMap, BTreeSet};

use smithy_server_runtime::MultiServiceRouter;

use crate::addon_versions::{
    addons, calendar_cluster_versions, compatibilities_of, describe_addon_configuration,
    describe_addon_versions, expected_default_build, marked_default_builds, string_member,
    supported_minors, versions_of, whole_catalog,
};
use crate::cluster_versions::version_key;
use crate::wire::{emulator, encode_label, Answer};

/// Every add-on the catalog publishes, with its builds newest first — the whole
/// published catalog as one listing reports it.
async fn published_catalog(router: &MultiServiceRouter) -> Vec<serde_json::Value> {
    let catalog = addons(&whole_catalog(router).await);
    assert!(
        catalog.len() > 1,
        "setup: the catalog must publish add-ons, got {catalog:?}"
    );
    catalog
}

// ---------------------------------------------------------------------------
// RULE 1: a build's compatibilities are the run of Kubernetes minor versions its
// listing publishes that build for — newest first, one per minor version, and
// reaching back past the oldest row the cluster-version calendar still carries
// where the build was published that long ago. The `kubernetesVersion` filter
// reads that run.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_builds_compatibility_run_is_published_per_build() {
    let router = emulator();
    let calendar = calendar_cluster_versions(&router, true).await;
    let oldest_calendar_row = calendar
        .iter()
        .map(|minor| version_key(minor))
        .min()
        .unwrap_or_else(|| panic!("setup: the calendar must publish a version, got {calendar:?}"));
    let newest_calendar_row = calendar
        .iter()
        .map(|minor| version_key(minor))
        .max()
        .unwrap_or_else(|| panic!("setup: the calendar must publish a version, got {calendar:?}"));

    // The versions published builds name that the calendar no longer carries: the
    // case this rule exists for.
    let mut below_the_calendar: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
    for addon in &published_catalog(&router).await {
        let addon_name = string_member(addon, "addonName");
        for build in versions_of(addon) {
            let addon_version = string_member(&build, "addonVersion");
            let case = format!("{addon_name}/{addon_version}");
            let run = supported_minors(&build);
            assert!(
                !run.is_empty(),
                "case {case}: a published build names the Kubernetes versions it supports, got \
                 {build:?}"
            );
            // One entry per minor version, newest first, with nothing missing out
            // of the middle: a client reading one build learns the whole span it
            // covers.
            let (major, newest) = version_key(&run[0]);
            let expected: Vec<String> = (0..run.len())
                .map(|step| format!("{major}.{}", newest - step as u32))
                .collect();
            assert_eq!(
                run, expected,
                "case {case}: expected one unbroken run of Kubernetes versions newest first \
                 from {}, got {run:?}",
                run[0]
            );
            // And never a version Amazon EKS has not released.
            assert!(
                version_key(&run[0]) <= newest_calendar_row,
                "case {case}: a build is published for released Kubernetes versions, got \
                 {run:?} against {calendar:?}"
            );
            if let Some(older) = run
                .iter()
                .find(|minor| version_key(minor) < oldest_calendar_row)
            {
                below_the_calendar
                    .insert(older.clone(), (addon_name.clone(), run.clone()));
            }
        }
    }
    assert!(
        !below_the_calendar.is_empty(),
        "case the published runs: a build published before the calendar's window moved on still \
         names the versions it was published for, got none below {oldest_calendar_row:?}"
    );

    // The `kubernetesVersion` filter reads the build's own run: asking for a
    // version the calendar no longer carries still finds the builds published for
    // it, each reporting its WHOLE run.
    for (minor, (addon_name, run)) in &below_the_calendar {
        let answer = describe_addon_versions(
            &router,
            &format!("kubernetesVersion={minor}&maxResults=100"),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case kubernetesVersion {minor}: expected HTTP 200, got {answer:?}"
        );
        let listed = addons(&answer);
        let named = listed
            .iter()
            .find(|addon| string_member(addon, "addonName") == *addon_name)
            .unwrap_or_else(|| {
                panic!(
                    "case kubernetesVersion {minor}: expected {addon_name}, published for it, \
                     got {:?}",
                    answer.body["addons"]
                )
            });
        let reported: Vec<Vec<String>> = versions_of(named).iter().map(supported_minors).collect();
        assert!(
            reported.contains(run),
            "case kubernetesVersion {minor}: expected the whole published run {run:?} of \
             {addon_name}, got {reported:?}"
        );
        for build in versions_of(named) {
            let addon_version = string_member(&build, "addonVersion");
            assert!(
                supported_minors(&build).contains(minor),
                "case kubernetesVersion {minor}: a build the filter keeps supports that \
                 version, got {addon_version} over {:?}",
                supported_minors(&build)
            );
        }
    }
}

// ---------------------------------------------------------------------------
// RULE 2: the `defaultVersion` flag answers, per Kubernetes version, which build
// an install on a cluster of that version is given — the add-on's current default
// build over every version it is published for, the ONLY build published for a
// version just one build is published for (nothing else can be installed on such
// a cluster), and NO build for a version several builds are published for that
// the current default is not among.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_default_build_is_published_per_kubernetes_version() {
    let router = emulator();
    let catalog = published_catalog(&router).await;

    // Every class the rule distinguishes must be exercised, or the case says
    // nothing about the ones it misses.
    let mut defaulted_by_the_current_build = 0_usize;
    let mut defaulted_by_the_only_build = 0_usize;
    let mut left_without_a_default = 0_usize;
    for addon in &catalog {
        let addon_name = string_member(addon, "addonName");
        let builds = versions_of(addon);
        let newest = builds
            .first()
            .map(|build| string_member(build, "addonVersion"))
            .unwrap_or_else(|| panic!("case {addon_name}: a published add-on reports its builds"));
        let newest_run: BTreeSet<String> = builds
            .first()
            .map(supported_minors)
            .unwrap_or_default()
            .into_iter()
            .collect();
        let published_for: BTreeSet<String> = builds.iter().flat_map(supported_minors).collect();

        for minor in &published_for {
            let case = format!("{addon_name}/{minor}");
            let marked = marked_default_builds(addon, minor);
            // The published answer, stated from the builds the catalog reports
            // for this add-on rather than from the flag being read.
            assert_eq!(
                marked,
                expected_default_build(addon, minor),
                "case {case}: expected the published default build for that Kubernetes version, \
                 got {marked:?}"
            );
            let published_builds: Vec<String> = builds
                .iter()
                .filter(|build| supported_minors(build).contains(minor))
                .map(|build| string_member(build, "addonVersion"))
                .collect();
            if newest_run.contains(minor) {
                assert_eq!(
                    marked,
                    vec![newest.clone()],
                    "case {case}: expected the add-on's current default build {newest}, got \
                     {marked:?}"
                );
                defaulted_by_the_current_build += 1;
            } else if published_builds.len() == 1 {
                assert_eq!(
                    marked, published_builds,
                    "case {case}: expected the only build published for that version, got \
                     {marked:?}"
                );
                defaulted_by_the_only_build += 1;
            } else {
                assert_eq!(
                    marked,
                    Vec::<String>::new(),
                    "case {case}: several builds are published for a version the current default \
                     build is not, so the listing publishes no default for it, got {marked:?} \
                     against {published_builds:?}"
                );
                left_without_a_default += 1;
            }

            // The same answer through the filter a client resolving its own
            // cluster's build sends: a filter selects builds, it does not move the
            // flag.
            let answer = describe_addon_versions(
                &router,
                &format!(
                    "addonName={}&kubernetesVersion={minor}",
                    encode_label(&addon_name)
                ),
            )
            .await;
            assert_eq!(
                answer.status, 200,
                "case {case}: expected HTTP 200, got {answer:?}"
            );
            let listed = addons(&answer);
            assert_eq!(
                listed.len(),
                1,
                "case {case}: a listing filtered to an add-on published for that version reports \
                 it, got {:?}",
                answer.body["addons"]
            );
            assert_eq!(
                marked_default_builds(&listed[0], minor),
                marked,
                "case {case}: expected the filtered listing to mark the same default, got {:?}",
                listed[0]["addonVersions"]
            );
        }
    }
    assert!(
        defaulted_by_the_current_build > 1,
        "setup: the catalog must publish add-ons whose current default build is a default, got \
         {defaulted_by_the_current_build}"
    );
    assert!(
        defaulted_by_the_only_build > 0,
        "setup: the catalog must publish a Kubernetes version just one build is published for, \
         got {defaulted_by_the_only_build}"
    );
    assert!(
        left_without_a_default > 0,
        "setup: the catalog must publish a Kubernetes version several superseded builds are \
         published for, got {left_without_a_default}"
    );
}

// ---------------------------------------------------------------------------
// RULE 2, read back: a build the listing marks as a default is a build the
// catalog publishes, so `DescribeAddonConfiguration` resolves the
// `(addonName, addonVersion)` pair it names.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_marked_default_build_resolves_through_describe_addon_configuration() {
    let router = emulator();
    let mut resolved = 0_usize;
    for addon in &published_catalog(&router).await {
        let addon_name = string_member(addon, "addonName");
        let marked: BTreeSet<String> = versions_of(addon)
            .iter()
            .filter(|build| {
                compatibilities_of(build)
                    .iter()
                    .any(|row| row["defaultVersion"].as_bool() == Some(true))
            })
            .map(|build| string_member(build, "addonVersion"))
            .collect();
        for addon_version in &marked {
            let case = format!("{addon_name}/{addon_version}");
            let answer = describe_addon_configuration(&router, &addon_name, addon_version).await;
            assert_eq!(
                answer.status, 200,
                "case {case}: a marked default build is one the catalog publishes, got {answer:?}"
            );
            assert_eq!(
                answer.body["addonName"],
                serde_json::json!(addon_name),
                "case {case}: expected the add-on asked about, got {:?}",
                answer.body
            );
            assert_eq!(
                answer.body["addonVersion"],
                serde_json::json!(addon_version),
                "case {case}: expected the build asked about, got {:?}",
                answer.body
            );
            resolved += 1;
        }
    }
    assert!(
        resolved > 1,
        "setup: the catalog must mark default builds to resolve, got {resolved}"
    );
}

// ---------------------------------------------------------------------------
// RULE 3: a published configuration document's members read in ascending name
// order, at its root and inside every object it declares.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_published_configuration_document_reads_in_member_order() {
    let router = emulator();
    let mut documents = 0_usize;
    let mut shapes: BTreeSet<&'static str> = BTreeSet::new();
    for addon in &published_catalog(&router).await {
        let addon_name = string_member(addon, "addonName");
        let builds = versions_of(addon);
        // The newest and the oldest build of every add-on: the documents are
        // published per build, so both ends of each add-on's line are read.
        let ends: BTreeSet<String> = [builds.first(), builds.last()]
            .into_iter()
            .flatten()
            .map(|build| string_member(build, "addonVersion"))
            .collect();
        for addon_version in &ends {
            let case = format!("{addon_name}/{addon_version}");
            let answer = describe_addon_configuration(&router, &addon_name, addon_version).await;
            assert_eq!(
                answer.status, 200,
                "case {case}: expected HTTP 200, got {answer:?}"
            );
            let document = published_document(&case, &answer);
            shapes.insert(if document.get("definitions").is_some() {
                "definitions"
            } else {
                "root-declared"
            });
            assert_members_in_order(&case, "$", &document);
            documents += 1;
        }
    }
    assert!(
        documents > 1,
        "setup: the catalog must publish configuration documents, got {documents}"
    );
    // Both shapes the catalog publishes are covered, so the order is asserted of
    // the documents that declare their keys at the root and of the ones that
    // reference a `definitions` section alike.
    assert_eq!(
        shapes.len(),
        2,
        "setup: both published document shapes must be covered, got {shapes:?}"
    );
}

/// The document one answer publishes, parsed out of the string member it is
/// carried in.
fn published_document(case: &str, answer: &Answer) -> serde_json::Value {
    let text = answer.body["configurationSchema"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected a configurationSchema, got {answer:?}"));
    serde_json::from_str(text)
        .unwrap_or_else(|error| panic!("case {case}: {text:?} is not a JSON document: {error}"))
}

/// Assert that every object inside `document` carries its members in ascending
/// name order, naming the path at fault.
fn assert_members_in_order(case: &str, path: &str, document: &serde_json::Value) {
    match document {
        serde_json::Value::Object(members) => {
            let read: Vec<&String> = members.keys().collect();
            let mut sorted = read.clone();
            sorted.sort();
            assert_eq!(
                read, sorted,
                "case {case} at {path}: expected the published document's members in name \
                 order, got {read:?}"
            );
            for (name, value) in members {
                assert_members_in_order(case, &format!("{path}.{name}"), value);
            }
        }
        serde_json::Value::Array(entries) => {
            for (index, entry) in entries.iter().enumerate() {
                assert_members_in_order(case, &format!("{path}[{index}]"), entry);
            }
        }
        _ => {}
    }
}
