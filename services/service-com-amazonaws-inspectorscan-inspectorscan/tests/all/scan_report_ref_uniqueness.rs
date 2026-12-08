// SPDX-License-Identifier: CC0-1.0

//! `bom-ref` uniqueness in the document a scan ANSWERS.
//!
//! CycloneDX requires `bom-ref` to be unique within a document — the rule a
//! submitted document is refused for breaking (`scan_sbom_refusals.rs` pins
//! that refusal) — and the `CYCLONE_DX_1_5` report is a CycloneDX document
//! built by ADDING the scan's data to the submitted one. So the rule under test
//! here is the emitting half of the same invariant: every ref the scan assigns
//! itself — the one it re-identifies each scanned component by, and the one it
//! names each vulnerability node it appends by — is distinct from every ref the
//! report carries over from the submitted document and from every other ref the
//! scan assigns, so one ref in the answered document names exactly one element
//! of it and an `affects[].ref` resolves to exactly one component.
//!
//! The rows below differ in WHERE the submitted document carries the colliding
//! ref (the BOM's own `metadata.component`, a 1.5 tool component, a deprecated
//! 1.4 tool entry, a component's `pedigree`, a document-level service, a
//! submitted vulnerability node) and in WHICH ordinal it holds, since those are
//! what the rule generalises over; the case the issue reported is one row. The
//! second test drives the workflow an `@idempotent` scan invites — feeding a
//! report back in — where the ref the scan would name its own node by is
//! already taken by the node that report carries.
//!
//! Shares the HTTP helpers of `scan_sbom.rs` through the `super` path the test
//! crate root gives them. The advisory catalog the vulnerable coordinate below
//! is written against is `src/state.rs::seed_vulnerability_db`.

use super::scan_sbom::{emulator, post_scan};
use serde_json::{json, Value};

/// The `outputFormat` whose report IS the submitted document augmented, and so
/// the one the carried-over refs reach.
const CYCLONEDX_FORMAT: &str = "CYCLONE_DX_1_5";

/// The advisory the catalog holds for the vulnerable coordinate every case
/// carries, so a case can tell a reported finding from a dropped one.
const VULNERABLE_ADVISORY: &str = "CVE-2021-23337";

/// A coordinate the catalog holds a rule for, submitted WITHOUT a `bom-ref`:
/// the scan identifies the components it reports, so the ref it carries in the
/// answer is one the scan chose.
fn vulnerable_component() -> Value {
    json!({
        "type": "library",
        "name": "lodash",
        "version": "4.17.20",
        "purl": "pkg:npm/lodash@4.17.20",
    })
}

/// A coordinate the catalog holds no rule for, so a case can submit more than
/// one component without expecting more than one finding.
fn clean_component() -> Value {
    json!({
        "type": "library",
        "name": "left-pad",
        "version": "1.0.0",
        "purl": "pkg:npm/left-pad@1.0.0",
    })
}

/// A valid CycloneDX 1.5 BOM carrying `components`, with each of `members`
/// written at the document level.
fn bom_with(members: Vec<(&str, Value)>, components: Vec<Value>) -> Value {
    let mut document = json!({
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "version": 1,
        "components": components,
    });
    for (member, value) in members {
        document[member] = value;
    }
    document
}

/// Every `bom-ref` `value` carries, at any depth and under any member, with the
/// path it sits at — so a duplicate can be reported by both of the places that
/// name it.
fn bom_refs(value: &Value, path: &str, into: &mut Vec<(String, String)>) {
    match value {
        Value::Array(entries) => {
            for (index, entry) in entries.iter().enumerate() {
                bom_refs(entry, &format!("{path}[{index}]"), into);
            }
        }
        Value::Object(members) => {
            for (member, member_value) in members {
                if member == "bom-ref" {
                    if let Some(carried) = member_value.as_str() {
                        into.push((format!("{path}.{member}"), carried.to_string()));
                    }
                }
                bom_refs(member_value, &format!("{path}.{member}"), into);
            }
        }
        _ => {}
    }
}

/// The `bom-ref` of every component of a report's component tree, in document
/// order, parents before children.
fn component_refs(components: &Value, into: &mut Vec<String>) {
    for entry in components.as_array().cloned().unwrap_or_default() {
        into.push(
            entry["bom-ref"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        );
        if let Some(children) = entry.get("components") {
            component_refs(children, into);
        }
    }
}

/// The component refs of the answered report, in document order.
fn report_component_refs(response: &Value) -> Vec<String> {
    let mut refs = Vec::new();
    component_refs(&response["sbom"]["components"], &mut refs);
    refs
}

/// Every `affects[].ref` the answered report's vulnerability nodes point at.
fn affects_refs(response: &Value) -> Vec<String> {
    response["sbom"]["vulnerabilities"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .flat_map(|node| node["affects"].as_array().cloned().unwrap_or_default())
        .map(|affected| affected["ref"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The vulnerability ids the answered report lists.
fn reported_ids(response: &Value) -> Vec<String> {
    response["sbom"]["vulnerabilities"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|node| node["id"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Assert the whole invariant on one answered report: no two elements of the
/// document share a `bom-ref`, and every `affects[].ref` names exactly one
/// component of it.
fn assert_refs_name_one_element(case: &str, response: &Value) {
    let mut carried = Vec::new();
    bom_refs(&response["sbom"], "sbom", &mut carried);
    for (index, (path, value)) in carried.iter().enumerate() {
        let repeat = carried
            .iter()
            .skip(index + 1)
            .find(|(_, other)| other == value);
        assert!(
            repeat.is_none(),
            "case {case:?}: {value:?} names two elements of the answered document, \
             at {path} and at {}; every bom-ref in it is {carried:?}",
            repeat.map(|(other, _)| other.as_str()).unwrap_or_default()
        );
    }

    let refs = report_component_refs(response);
    for affected in affects_refs(response) {
        let naming = refs.iter().filter(|known| **known == affected).count();
        assert_eq!(
            naming, 1,
            "case {case:?}: affects[].ref {affected:?} must name exactly one component \
             of the report, but names {naming} of {refs:?}"
        );
    }
}

/// One row of the table: a submitted document carrying a ref at one of the
/// sites the report keeps verbatim, and what the scan must then assign.
#[derive(Debug)]
struct RefCase {
    what: &'static str,
    /// The submitted `sbom`.
    document: Value,
    /// The refs the answered report's component tree carries, in document
    /// order: the scan's own sequence, advanced past whatever the document
    /// already names something by.
    expected_component_refs: &'static [&'static str],
    /// Refs the submitted document carries at a site the report keeps verbatim,
    /// which must therefore still be in the answer.
    survives: &'static [&'static str],
}

/// The table: one row per site a carried-over ref can sit at, and per ordinal
/// it can hold.
fn ref_cases() -> Vec<RefCase> {
    vec![
        RefCase {
            what: "nothing the document carries collides",
            document: bom_with(
                vec![(
                    "metadata",
                    json!({ "component": { "type": "application", "name": "app", "bom-ref": "app" } }),
                )],
                vec![vulnerable_component(), clean_component()],
            ),
            expected_component_refs: &["comp-1", "comp-2"],
            survives: &["app"],
        },
        RefCase {
            what: "the BOM's own metadata.component holds the first ref",
            document: bom_with(
                vec![(
                    "metadata",
                    json!({ "component": { "type": "application", "name": "app", "bom-ref": "comp-1" } }),
                )],
                vec![vulnerable_component()],
            ),
            expected_component_refs: &["comp-2"],
            survives: &["comp-1"],
        },
        RefCase {
            what: "metadata.component holds the second ref, with two components submitted",
            document: bom_with(
                vec![(
                    "metadata",
                    json!({ "component": { "type": "application", "name": "app", "bom-ref": "comp-2" } }),
                )],
                vec![vulnerable_component(), clean_component()],
            ),
            expected_component_refs: &["comp-1", "comp-3"],
            survives: &["comp-2"],
        },
        RefCase {
            what: "two 1.5 tool components hold the first two refs",
            document: bom_with(
                vec![(
                    "metadata",
                    json!({
                        "tools": {
                            "components": [
                                { "type": "application", "name": "generator", "bom-ref": "comp-1" },
                                { "type": "application", "name": "linter", "bom-ref": "comp-2" },
                            ]
                        }
                    }),
                )],
                vec![vulnerable_component(), clean_component()],
            ),
            expected_component_refs: &["comp-3", "comp-4"],
            survives: &["comp-1", "comp-2"],
        },
        RefCase {
            what: "a deprecated 1.4 metadata.tools entry holds the first ref",
            document: bom_with(
                vec![(
                    "metadata",
                    json!({
                        "tools": [
                            { "vendor": "acme", "name": "generator", "version": "0.1.0", "bom-ref": "comp-1" }
                        ]
                    }),
                )],
                vec![vulnerable_component()],
            ),
            expected_component_refs: &["comp-2"],
            survives: &["comp-1"],
        },
        RefCase {
            what: "a scanned component's pedigree ancestor holds the first ref",
            document: bom_with(
                Vec::new(),
                vec![json!({
                    "type": "library",
                    "name": "lodash",
                    "version": "4.17.20",
                    "purl": "pkg:npm/lodash@4.17.20",
                    "pedigree": {
                        "ancestors": [
                            { "type": "library", "name": "lodash", "version": "4.17.19", "bom-ref": "comp-1" }
                        ]
                    },
                })],
            ),
            expected_component_refs: &["comp-2"],
            survives: &["comp-1"],
        },
        RefCase {
            what: "a document-level service holds the first ref",
            document: bom_with(
                vec![(
                    "services",
                    json!([{ "name": "billing", "bom-ref": "comp-1" }]),
                )],
                vec![vulnerable_component()],
            ),
            expected_component_refs: &["comp-2"],
            survives: &["comp-1"],
        },
        RefCase {
            what: "a submitted vulnerability node holds the first ref",
            document: bom_with(
                vec![(
                    "vulnerabilities",
                    json!([{ "bom-ref": "comp-1", "id": "CVE-1999-0001" }]),
                )],
                vec![vulnerable_component()],
            ),
            expected_component_refs: &["comp-2"],
            survives: &["comp-1"],
        },
        RefCase {
            what: "a nested assembly, with the second ref carried over",
            document: bom_with(
                vec![(
                    "metadata",
                    json!({ "component": { "type": "application", "name": "app", "bom-ref": "comp-2" } }),
                )],
                vec![json!({
                    "type": "application",
                    "name": "app-tree",
                    "version": "1.0.0",
                    "components": [vulnerable_component()],
                })],
            ),
            expected_component_refs: &["comp-1", "comp-3"],
            survives: &["comp-2"],
        },
        RefCase {
            what: "a submitted component ref the scan replaces reserves nothing",
            document: bom_with(
                Vec::new(),
                vec![
                    json!({
                        "type": "library",
                        "name": "lodash",
                        "version": "4.17.20",
                        "purl": "pkg:npm/lodash@4.17.20",
                        "bom-ref": "comp-1",
                    }),
                    json!({
                        "type": "library",
                        "name": "left-pad",
                        "version": "1.0.0",
                        "purl": "pkg:npm/left-pad@1.0.0",
                        "bom-ref": "comp-2",
                    }),
                ],
            ),
            expected_component_refs: &["comp-1", "comp-2"],
            survives: &[],
        },
    ]
}

/// For every row: the answered document names one element per `bom-ref`, the
/// scan's own component sequence skips exactly the ordinals the document
/// already holds, the carried-over refs are preserved, and the finding is still
/// reported against the component the scan identified.
#[tokio::test]
async fn a_carried_over_ref_never_names_a_component_the_scan_identified() {
    for case in ref_cases() {
        let (_engine, router) = emulator();
        let request = json!({ "sbom": case.document, "outputFormat": CYCLONEDX_FORMAT });
        let (status, response) = post_scan(&router, &request).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200, got {status}: {response}",
            case.what
        );

        assert_refs_name_one_element(case.what, &response);

        let refs = report_component_refs(&response);
        assert_eq!(
            refs, case.expected_component_refs,
            "case {:?}: expected the scan to identify its components as {:?}, got {refs:?}",
            case.what, case.expected_component_refs
        );

        let mut answered = Vec::new();
        bom_refs(&response["sbom"], "sbom", &mut answered);
        for survivor in case.survives {
            assert!(
                answered.iter().any(|(_, value)| value == survivor),
                "case {:?}: the submitted ref {survivor:?} must be carried into the report, \
                 whose refs are {answered:?}",
                case.what
            );
        }

        let ids = reported_ids(&response);
        assert!(
            ids.contains(&VULNERABLE_ADVISORY.to_string()),
            "case {:?}: expected {VULNERABLE_ADVISORY} reported for the vulnerable \
             component, got {ids:?}",
            case.what
        );
        let affected = affects_refs(&response);
        assert!(
            affected.iter().all(|r| refs.contains(r)),
            "case {:?}: every affects[].ref must be one of the report's component refs \
             {refs:?}, got {affected:?}",
            case.what
        );
    }
}

/// Feeding a report back in — the workflow an `@idempotent` scan invites — is a
/// document already carrying a node under the ref this scan would name its own
/// by, so each round keeps the caller's node AND reports the finding, under refs
/// that still name one element each.
#[tokio::test]
async fn a_report_fed_back_in_keeps_every_ref_naming_one_element() {
    let (_engine, router) = emulator();
    let mut document = bom_with(
        vec![(
            "metadata",
            json!({ "component": { "type": "application", "name": "app" } }),
        )],
        vec![vulnerable_component()],
    );

    // Three rounds: the first answers a report, and each later round submits
    // the answer of the one before it.
    for round in 1..=3usize {
        let case = format!("rescan round {round}");
        let request = json!({ "sbom": document, "outputFormat": CYCLONEDX_FORMAT });
        let (status, response) = post_scan(&router, &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status}: {response}"
        );
        assert_refs_name_one_element(&case, &response);

        let ids = reported_ids(&response);
        let reported = ids
            .iter()
            .filter(|id| *id == VULNERABLE_ADVISORY)
            .count();
        assert_eq!(
            reported, round,
            "case {case:?}: the scan appends its own finding and keeps the {} \
             node(s) the submitted report carried, so {VULNERABLE_ADVISORY} is listed \
             {round} time(s), got {ids:?}",
            round - 1
        );

        document = response["sbom"].clone();
    }
}

/// The Inspector-native form names the component by the SAME ref the CycloneDX
/// report does: the mint is a property of the scan, not of the format it is
/// rendered in.
#[tokio::test]
async fn the_inspector_form_names_the_component_by_the_minted_ref() {
    let (_engine, router) = emulator();
    let document = bom_with(
        vec![(
            "metadata",
            json!({ "component": { "type": "application", "name": "app", "bom-ref": "comp-1" } }),
        )],
        vec![vulnerable_component()],
    );

    let (status, cyclonedx) = post_scan(
        &router,
        &json!({ "sbom": document.clone(), "outputFormat": CYCLONEDX_FORMAT }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 for the CycloneDX form, got {status}: {cyclonedx}"
    );
    let refs = report_component_refs(&cyclonedx);

    let (status, inspector) = post_scan(
        &router,
        &json!({ "sbom": document, "outputFormat": "INSPECTOR" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 for the Inspector form, got {status}: {inspector}"
    );
    let named: Vec<String> = inspector["sbom"]["vulnerabilities"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .flat_map(|node| {
            node["vulnerablePackages"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .map(|package| package["bomRef"].as_str().unwrap_or_default().to_string())
        .collect();

    assert!(
        !named.is_empty(),
        "expected the Inspector form to report the vulnerable package, got {inspector}"
    );
    assert!(
        named.iter().all(|bom_ref| refs.contains(bom_ref)),
        "expected every Inspector bomRef to be one of the refs the scan assigned \
         ({refs:?}), got {named:?}"
    );
}
