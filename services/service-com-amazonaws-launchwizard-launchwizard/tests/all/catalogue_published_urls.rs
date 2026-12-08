// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the URLs the service-owned workload catalogue publishes:
//! `WorkloadData$documentationUrl` and `WorkloadData$iconUrl`, reported by
//! `GetWorkload`, driven over HTTP through the same router the production emulator
//! serves with.
//!
//! The rule under test is not about one entry: a reporting operation answers every
//! member of its output shape that the catalogue entry it projects holds a value for,
//! and a catalogue entry holds the icon the service publishes for it and the document its
//! publisher documents it at, where there is one. So the icon is reported for EVERY entry
//! and the document for every entry that publishes one, as an absolute URL that is the
//! entry's own and that addresses the same artifact on every read — and a member the
//! entry holds NO value for is left out rather than filled from another record, which is
//! why a deployment pattern VERSION publishes no document of its own: the catalogue
//! publishes one deployment document per application, not one per pattern version.
//!
//! WHERE the icon address points, and the image this emulator serves there, is
//! `tests/all/workload_icon_address.rs`.
//!
//! Every assertion therefore runs over a TABLE: every workload the catalogue reports
//! (not only the one entry the report cited), every deployment pattern of each, and
//! every version each pattern publishes.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_launchwizard_launchwizard::state::catalogue_pattern_versions;

use crate::deployment_update::every_pattern;
use crate::harness::{catalogue, Harness};

/// The `WorkloadData` entry `GetWorkload` reports for `name`.
async fn get_workload(harness: &Harness, case: &str, name: &str) -> Value {
    let body = harness
        .ok(case, "/getWorkload", json!({"workloadName": name}))
        .await;
    let workload = body["workload"].clone();
    assert!(
        workload.is_object(),
        "case {case:?}: GetWorkload must report a workload, got {body}"
    );
    workload
}

/// The `DeploymentPatternVersionDataSummary` `GetDeploymentPatternVersion` reports.
async fn get_version(
    harness: &Harness,
    case: &str,
    workload: &str,
    pattern: &str,
    version: &str,
) -> Value {
    let body = harness
        .ok(
            case,
            "/getDeploymentPatternVersion",
            json!({
                "workloadName": workload,
                "deploymentPatternName": pattern,
                "deploymentPatternVersionName": version,
            }),
        )
        .await;
    let summary = body["deploymentPatternVersion"].clone();
    assert!(
        summary.is_object(),
        "case {case:?}: GetDeploymentPatternVersion must report a version, got {body}"
    );
    summary
}

/// The value of a URL member, required to be a non-empty string.
fn url_member(reported: &Value, case: &str, member: &str) -> String {
    let value = reported[member].as_str().unwrap_or_default().to_string();
    assert!(
        !value.is_empty(),
        "case {case:?}: every catalogue entry must report a non-empty {member}, got {}",
        reported[member]
    );
    value
}

/// The artifact `iconUrl` addresses: the reported URL without the query its signature
/// travels in, which is the part that does not depend on WHEN the entry was read.
fn icon_address(reported: &Value, case: &str) -> String {
    let url = url_member(reported, case, "iconUrl");
    url.split('?').next().unwrap_or_default().to_string()
}

/// `reported` with the `iconUrl` member dropped, for comparing everything a read reports
/// EXCEPT the time-limited address (compared through [`icon_address`]).
fn without_icon_url(reported: &Value) -> Value {
    let mut stripped = reported.clone();
    if let Some(members) = stripped.as_object_mut() {
        members.remove("iconUrl");
    }
    stripped
}

/// True when `value` is an absolute `https` URL: the scheme, a non-empty host, and no
/// whitespace anywhere.
///
/// The model types every one of these members as a plain `String` with no `@pattern`
/// (`smithy_query(query="shape", shape="WorkloadData,DeploymentPatternVersionDataSummary")`),
/// so what makes a reported value usable is that it is a URL a client could fetch
/// rather than a shape the model pins.
fn absolute_https_url(value: &str) -> bool {
    value
        .strip_prefix("https://")
        .is_some_and(|rest| !rest.is_empty() && !rest.starts_with('/'))
        && !value.contains(char::is_whitespace)
}

#[tokio::test]
async fn every_catalogue_entry_reports_its_own_document_and_icon_url() {
    let harness = Harness::new();
    let names = catalogue(&harness).await;
    assert!(
        names.len() >= 2,
        "the catalogue must hold more than one workload for this table to span it, got {names:?}"
    );

    // One row per catalogue entry, and one column per URL member `WorkloadData`
    // declares, so the rule is asserted over the whole catalogue rather than one entry.
    let mut documents: BTreeSet<String> = BTreeSet::new();
    let mut icons: BTreeSet<String> = BTreeSet::new();
    let mut documented: Vec<String> = Vec::new();
    for name in &names {
        let workload = get_workload(&harness, name, name).await;
        // The icon is published for every entry; the document for the entries whose
        // publisher documents them, and an entry that publishes none leaves the member
        // out rather than carrying an address built from its name.
        let icon = url_member(&workload, name, "iconUrl");
        assert!(
            absolute_https_url(&icon),
            "case {name:?}: iconUrl must be an absolute https URL, got {icon:?}"
        );
        icons.insert(icon);
        if let Some(document) = workload.get("documentationUrl").and_then(Value::as_str) {
            assert!(
                absolute_https_url(document),
                "case {name:?}: documentationUrl must be an absolute https URL, got \
                 {document:?}"
            );
            documents.insert(document.to_string());
            documented.push(name.clone());
        }

        // Reading an entry changes nothing a later caller sees: the same request
        // answers the same record, URLs included — the icon's address down to the
        // artifact it names. Its SIGNED query is left out of the comparison because
        // that address is time-limited (it is signed for the endpoint the read arrived
        // on, at the instant of the read), so the signature and signing instant of two
        // reads differ while the icon they address does not.
        let again = get_workload(&harness, name, name).await;
        assert_eq!(
            icon_address(&again, name),
            icon_address(&workload, name),
            "case {name:?}: reading a workload must not change which icon its entry addresses"
        );
        assert_eq!(
            without_icon_url(&again),
            without_icon_url(&workload),
            "case {name:?}: reading a workload must not change what a later caller sees"
        );
    }

    // Each entry that publishes a document publishes ITS OWN, and every entry its own
    // icon, so the catalogue tells its entries apart rather than answering every one with
    // a single canned URL.
    assert_eq!(
        documents.len(),
        documented.len(),
        "every documented catalogue entry must report a documentationUrl of its own, got \
         {documents:?} for {documented:?}"
    );
    assert!(
        documented.len() >= 2,
        "the rows must span entries documented in different guides, got {documented:?} of \
         {names:?}"
    );
    assert_eq!(
        icons.len(),
        names.len(),
        "every catalogue entry must report an iconUrl of its own, got {icons:?}"
    );
}

#[tokio::test]
async fn the_listing_reports_the_url_members_its_summary_shape_declares_and_no_other() {
    let harness = Harness::new();
    // `WorkloadDataSummary` declares `documentationUrl` beside the entry's name, display
    // text, description, owner and status, and declares no `iconUrl`
    // (`smithy_query(query="shape", shape="WorkloadDataSummary,WorkloadData")`): the
    // document is catalogue metadata BOTH workload views report, while the icon is a
    // member `WorkloadData` adds, so the listing must not grow it just because the detail
    // view reports it.
    let body = harness.ok("listWorkloads", "/listWorkloads", json!({})).await;
    let summaries = body["workloads"]
        .as_array()
        .unwrap_or_else(|| panic!("ListWorkloads must report a workloads list, got {body}"))
        .clone();
    assert!(
        !summaries.is_empty(),
        "the catalogue must report at least one workload, got {body}"
    );
    for summary in &summaries {
        let name = summary["workloadName"].as_str().unwrap_or_default();
        let document = summary.get("documentationUrl").and_then(Value::as_str);
        if let Some(document) = document {
            assert!(
                absolute_https_url(document),
                "case {name:?}: the listing's documentationUrl must be an absolute https \
                 URL, got {document:?}"
            );
        }
        // One record behind both views: the document the listing reports is the one the
        // entry's own read reports, down to being left out where the entry publishes none.
        let read = get_workload(&harness, name, name).await;
        assert_eq!(
            document,
            read.get("documentationUrl").and_then(Value::as_str),
            "case {name:?}: the listing's documentationUrl must be the entry read's"
        );
        assert!(
            summary.get("iconUrl").is_none_or(Value::is_null),
            "case {name:?}: WorkloadDataSummary declares no iconUrl, got {}",
            summary["iconUrl"]
        );
    }
}

#[tokio::test]
async fn no_published_version_reports_a_document_of_its_own() {
    let harness = Harness::new();
    // One row per (workload, pattern, version) the catalogue holds: the rule is about
    // the member being read off the stored record, so it holds for every version of
    // every pattern of every workload and not only the newest of one.
    for (workload, pattern) in every_pattern(&harness).await {
        let published = catalogue_pattern_versions(&workload);
        assert!(
            published.len() >= 2,
            "case {workload:?}: the entry must publish enough versions per pattern to span \
             the rule, got {published:?}"
        );
        // The document the catalogue DOES publish for the application, where it publishes
        // one, which the workload's own view reports.
        let document = get_workload(&harness, &workload, &workload)
            .await
            .get("documentationUrl")
            .and_then(Value::as_str)
            .map(str::to_string);
        for version in published {
            let case = format!("{workload}/{pattern}@{version}");
            let summary = get_version(&harness, &case, &workload, &pattern, version).await;
            // `DeploymentPatternVersionDataSummary$documentationUrl` is the document of
            // THAT VERSION, and the catalogue publishes none per version, so the member
            // is absent rather than filled with the application's document.
            assert!(
                summary.get("documentationUrl").is_none_or(Value::is_null),
                "case {case:?}: a version publishes no document of its own, so the member must \
                 be left out, got {}",
                summary["documentationUrl"]
            );
            if let Some(document) = document.as_deref() {
                assert!(
                    !summary.to_string().contains(document),
                    "case {case:?}: a version must not report the application's document \
                     {document:?} as its own, got {summary}"
                );
            }
        }
    }
}
