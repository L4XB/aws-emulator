// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the DISCOVERY CHAIN a client drives the read-only workload
//! catalogue through, driven over HTTP through the same router the production emulator
//! serves with.
//!
//! RULE: a reference catalogue the API only reads publishes a fixed set of entries, and
//! every name it hands a client in one read resolves in the reads keyed by that name — so
//! a client that enumerates the catalogue and then lists each entry's deployment patterns
//! never meets a refusal mid-enumeration, and the not-found refusal is reserved for a name
//! the catalogue publishes nothing under. The per-entry metadata the catalogue publishes
//! beyond the names (what the entry deploys, the document published for it, the team that
//! publishes it) is reported by every view of that entry and is reported by being LEFT OUT
//! for an entry the catalogue publishes none — never standing in a value composed from the
//! entry's name or taken from a neighbouring entry.
//!
//! The rows span the whole catalogue rather than the entry a report cites: both kinds of
//! entry (the applications Launch Wizard deploys itself and the AWS Solutions Library
//! solutions it deploys for their owners), entries publishing one pattern and entries
//! publishing eight, entries documented in two different guides, and entries published
//! with an owner and entries published without one — read off the listing itself, so an
//! entry added to the catalogue is covered here without this suite being edited. The
//! refusal rows are names that LOOK published: a published solution id with its number
//! moved on, a published name truncated, lower-cased and extended, and a plainly unknown
//! name.

use serde_json::{json, Value};
use service_com_amazonaws_launchwizard_launchwizard::state::WORKLOAD_NOT_FOUND_MESSAGE;

use crate::harness::{catalogue, Harness};

/// The routes the model binds the catalogue reads to.
const WORKLOADS_PATH: &str = "/listWorkloads";
/// See [`WORKLOADS_PATH`].
const PATTERNS_PATH: &str = "/listWorkloadDeploymentPatterns";
/// See [`WORKLOADS_PATH`].
const WORKLOAD_PATH: &str = "/getWorkload";
/// See [`WORKLOADS_PATH`].
const PATTERN_PATH: &str = "/getWorkloadDeploymentPattern";
/// See [`WORKLOADS_PATH`].
const VERSIONS_PATH: &str = "/listDeploymentPatternVersions";

/// The HTTP status and wire error code a name the catalogue publishes nothing under is
/// refused with (`ResourceNotFoundException`, `errorKind: client`, `httpError: 404`).
const NOT_FOUND: u16 = 404;
/// See [`NOT_FOUND`].
const NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// The `WorkloadStatus` / `WorkloadDeploymentPatternStatus` a published entry carries.
const ACTIVE: &str = "ACTIVE";

/// The members the catalogue publishes PER ENTRY: each is reported by every view of the
/// entry that declares it, read off that entry's own record.
const PER_ENTRY_MEMBERS: [&str; 2] = ["documentationUrl", "workloadOwnerDisplayName"];

/// The member of [`PER_ENTRY_MEMBERS`] the catalogue carries for some entries only, so an
/// entry it publishes no owner for reports it by leaving it out while others carry it (the
/// SAP and SQL Server entries publish none).
const OPTIONAL_PER_ENTRY_MEMBER: &str = "workloadOwnerDisplayName";

/// The `workloads` summaries the catalogue listing reports, in the order it reports them.
async fn listed_entries(harness: &Harness) -> Vec<Value> {
    let body = harness.ok("listWorkloads", WORKLOADS_PATH, json!({})).await;
    let listed = body["workloads"]
        .as_array()
        .unwrap_or_else(|| panic!("ListWorkloads must report a workloads list: {body}"))
        .clone();
    assert!(
        listed.len() >= 2,
        "the catalogue must publish more than one entry for these rows to span it, got {body}"
    );
    listed
}

/// A string member of a reported record, required to be present.
fn text(case: &str, record: &Value, member: &str) -> String {
    record[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: {member} must be reported as text, got {record}"))
        .to_string()
}

/// An optional member of a reported record: its text, or `None` when the record leaves it
/// out (JSON `null` counts as left out, which is how an absent member reads back).
fn optional(record: &Value, member: &str) -> Option<String> {
    record
        .get(member)
        .and_then(Value::as_str)
        .map(str::to_string)
}

#[tokio::test]
async fn every_name_the_catalogue_publishes_resolves_in_the_reads_keyed_by_a_workload_name() {
    let harness = Harness::new();

    // One row per published entry, read off the listing itself: the chain starts where a
    // client's does, at the enumeration, so an entry the catalogue publishes cannot be
    // left out of the table.
    for summary in listed_entries(&harness).await {
        let workload = text("listWorkloads", &summary, "workloadName");

        // The entry's own read answers for the name the listing handed out.
        let read = harness
            .ok(&workload, WORKLOAD_PATH, json!({"workloadName": workload}))
            .await;
        assert_eq!(
            read["workload"]["workloadName"].as_str(),
            Some(workload.as_str()),
            "case {workload:?}: GetWorkload must answer for the name the listing published, \
             got {read}"
        );

        // And so does the pattern listing: a published name is never answered with the
        // not-found refusal, whatever kind of entry it names or how many patterns it
        // publishes.
        let body = harness
            .ok(&workload, PATTERNS_PATH, json!({"workloadName": workload}))
            .await;
        let patterns = body["workloadDeploymentPatterns"]
            .as_array()
            .unwrap_or_else(|| panic!("case {workload:?}: no workloadDeploymentPatterns: {body}"))
            .clone();
        assert!(
            !patterns.is_empty(),
            "case {workload:?}: a published entry must offer at least one deployment pattern, \
             got {body}"
        );

        // Every pattern reports the entry it belongs to, the one version its entry is
        // published at on both of its version members, and the published status; and the
        // name it carries resolves in the two reads keyed by a pattern name.
        let version = text(&workload, &patterns[0], "workloadVersionName");
        for summary in &patterns {
            let pattern = text(&workload, summary, "deploymentPatternName");
            let case = format!("{workload}/{pattern}");
            assert_eq!(
                summary["workloadName"].as_str(),
                Some(workload.as_str()),
                "case {case:?}: a pattern must report the entry that publishes it, got {summary}"
            );
            for member in ["workloadVersionName", "deploymentPatternVersionName"] {
                let got = text(&case, summary, member);
                assert_eq!(
                    got, version,
                    "case {case:?}: expected {member} {version:?}, got {got:?}"
                );
            }
            let status = text(&case, summary, "status");
            assert_eq!(
                status, ACTIVE,
                "case {case:?}: expected status {ACTIVE:?}, got {status:?}"
            );

            let pattern_read = harness
                .ok(
                    &case,
                    PATTERN_PATH,
                    json!({"workloadName": workload, "deploymentPatternName": pattern}),
                )
                .await;
            for member in ["displayName", "description", "status"] {
                assert_eq!(
                    pattern_read["workloadDeploymentPattern"][member], summary[member],
                    "case {case:?}: the pattern read's {member} must be the listing's, got {} vs {}",
                    pattern_read["workloadDeploymentPattern"][member], summary[member]
                );
            }
            let versions = harness
                .ok(
                    &case,
                    VERSIONS_PATH,
                    json!({"workloadName": workload, "deploymentPatternName": pattern}),
                )
                .await;
            let line = versions["deploymentPatternVersions"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: no deploymentPatternVersions: {versions}"))
                .clone();
            assert!(
                line.iter().any(|published| {
                    published["deploymentPatternVersionName"].as_str() == Some(version.as_str())
                }),
                "case {case:?}: the version line must publish the version the pattern reports \
                 ({version:?}), got {line:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_name_the_catalogue_publishes_nothing_under_is_the_only_one_refused_as_not_found() {
    let harness = Harness::new();
    let published = catalogue(&harness).await;

    // Rows that LOOK like published names, spanning the forms `WorkloadName` admits (len
    // 1..100, `^[A-Za-z][a-zA-Z0-9-_]*$`): a published solution id with its number moved
    // on, every published name truncated by a character, lower-cased, extended by a
    // character, and a plainly unknown name.
    let mut unpublished: Vec<(String, String)> = vec![
        (
            "a plainly unknown name".to_string(),
            "NotAPublishedWorkload".to_string(),
        ),
        (
            "a solution id next to a published one".to_string(),
            "SO0311".to_string(),
        ),
        (
            "a solution id one digit short of a published one".to_string(),
            "SO031".to_string(),
        ),
    ];
    for name in &published {
        unpublished.push((
            format!("the published name {name} lower-cased"),
            name.to_lowercase(),
        ));
        unpublished.push((
            format!("the published name {name} with a character added"),
            format!("{name}X"),
        ));
        if name.len() > 1 {
            unpublished.push((
                format!("the published name {name} with its last character dropped"),
                name[..name.len() - 1].to_string(),
            ));
        }
    }

    for (label, absent) in unpublished {
        if published.contains(&absent) {
            // A row that collides with a published name (one entry's name is another's
            // prefix, say) is not a row of this rule: the name resolves, and the test
            // above is what asserts it does.
            continue;
        }
        let body = harness
            .refused(
                &label,
                PATTERNS_PATH,
                json!({"workloadName": &absent}),
                NOT_FOUND,
                NOT_FOUND_CODE,
            )
            .await;
        // One fixed message per kind of resource looked up, carrying nothing the caller
        // sent: the refusal says the workload is not there, and does not disclose through
        // its wording which names the catalogue holds.
        let message = body["message"].as_str().unwrap_or_default();
        assert_eq!(
            message, WORKLOAD_NOT_FOUND_MESSAGE,
            "case {label:?}: expected the workload-lookup message \
             {WORKLOAD_NOT_FOUND_MESSAGE:?}, got {message:?}"
        );
        assert!(
            !message.contains(&absent),
            "case {label:?}: the refusal must not echo the requested name, got {message:?}"
        );
    }
}

#[tokio::test]
async fn the_per_entry_metadata_is_reported_where_the_catalogue_publishes_it_and_left_out_elsewhere()
{
    let harness = Harness::new();
    let listed = listed_entries(&harness).await;

    // One row per published entry, and one column per member the catalogue publishes per
    // entry: the rule is about the member being read off the entry's own record, so each
    // column is asserted over the whole catalogue.
    let mut carried: Vec<(String, String)> = Vec::new();
    let mut omitted: Vec<(String, String)> = Vec::new();
    for summary in &listed {
        let workload = text("listWorkloads", summary, "workloadName");
        let read = harness
            .ok(&workload, WORKLOAD_PATH, json!({"workloadName": workload}))
            .await;
        let data = read["workload"].clone();

        for member in PER_ENTRY_MEMBERS {
            let reported = optional(summary, member);
            match &reported {
                Some(value) => {
                    assert!(
                        !value.trim().is_empty(),
                        "case {workload:?}: an entry that carries {member} must carry the value \
                         published for it, got {value:?}"
                    );
                    carried.push((workload.clone(), member.to_string()));
                }
                None => omitted.push((workload.clone(), member.to_string())),
            }
            // `WorkloadData` declares the document but not the owner, so only the
            // document is compared against the entry's own read — where the listing
            // carries one, so does the record, down to being left out.
            if member == "documentationUrl" {
                assert_eq!(
                    optional(&data, member),
                    reported,
                    "case {workload:?}: the entry read's {member} must be the listing's, got {} vs \
                     {reported:?}",
                    data[member]
                );
            }
        }

        // Reading an entry changes nothing a later caller sees: the listing answers the
        // same metadata after the entry's own read as before it.
        let again = listed_entries(&harness).await;
        assert_eq!(
            &again, &listed,
            "case {workload:?}: reading an entry must not change what the listing reports"
        );
    }

    // The owner is published PER ENTRY and the catalogue names one for some entries only:
    // it is carried for the entries it names one for and left out for the others, rather
    // than standing in one name for the whole catalogue or being omitted everywhere.
    assert!(
        carried
            .iter()
            .any(|(_, column)| column == OPTIONAL_PER_ENTRY_MEMBER)
            && omitted
                .iter()
                .any(|(_, column)| column == OPTIONAL_PER_ENTRY_MEMBER),
        "the catalogue publishes {OPTIONAL_PER_ENTRY_MEMBER} per entry: expected entries \
         both with and without one, got carried {carried:?} and omitted {omitted:?}"
    );
}
