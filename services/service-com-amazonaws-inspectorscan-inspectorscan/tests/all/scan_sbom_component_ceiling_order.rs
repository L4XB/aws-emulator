// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal a document declaring more components than one scan accepts is
//! answered with, end-to-end over HTTP.
//!
//! RULE: the component ceiling is decided before any other pass over the
//! submitted document's component tree, so a document declaring more components
//! than one scan accepts is refused for the COUNT — whatever else it also
//! carries at a site only a later pass reads — and nothing of the tree past the
//! ceiling is walked or retained first. The refusal then costs what the limit
//! allows rather than what the caller submitted.
//!
//! The ceiling clause itself (`Max number of components exceeded (5000)`) and
//! the repeated-`bom-ref` clause (`Invalid value for "bom-ref"`) are pinned per
//! class by `scan_sbom_refusals.rs`; what is pinned HERE is which of the two a
//! document carrying BOTH defects is answered with.
//!
//! Each row is built as a function of the component count, so the same document
//! is submitted twice: once with one component more than a scan accepts, where
//! the count decides it, and once with exactly as many as it accepts, where the
//! second defect is reached and decides it. That control is what makes the
//! first half a statement about ORDER rather than about the ceiling always
//! winning: the second defect is really there and really refused, one component
//! lower.
//!
//! The rows differ along what the rule generalises over: WHERE the second
//! defect sits (two components' `pedigree` ancestors, `metadata.component` and
//! a document-level service, two `metadata.tools` components, two submitted
//! `vulnerabilities[]` nodes), whether it sits INSIDE the component tree or
//! beside it, how DEEP in the tree it sits (the first entries, the last entry,
//! a nested assembly's child), and whether the tree is flat or nested.
//!
//! Shares the HTTP helpers of `scan_sbom.rs`, and the refusal sentence of
//! `scan_sbom_refusals.rs`, through the `super` path the test crate root gives
//! them.

use super::scan_sbom::{component, emulator, post_scan};
use super::scan_sbom_refusals::invalid_value;
use serde_json::{json, Value};

/// The component ceiling the handler enforces (`MAX_COMPONENTS` in
/// `src/ops/scan_sbom.rs`, which the `sbom` member's modeled documentation
/// states too): a tree of exactly this many entries is accepted and one more is
/// refused.
const COMPONENT_LIMIT: usize = 5000;

/// The error code the model gives an input-SBOM refusal.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The whole sentence a document declaring more components than one scan
/// accepts is refused with: the fixed text every input-SBOM refusal opens with,
/// plus the clause for the class, whose only variable part is the limit.
fn too_many_components(limit: usize) -> String {
    format!("Input SBOM failed validation: Max number of components exceeded ({limit})")
}

/// One clean component, distinct from every other by its ordinal.
fn clean(index: usize) -> Value {
    component(
        &format!("ref-{index}"),
        "left-pad",
        "1.0.0",
        "pkg:npm/left-pad@1.0.0",
    )
}

/// `count` clean components.
fn many_components(count: usize) -> Vec<Value> {
    (0..count).map(clean).collect()
}

/// A clean component carrying a `pedigree` ancestor named by `bom_ref` — a site
/// the report keeps verbatim, so the ref is read by the carried-over pass and
/// not by the counting pass.
fn component_with_ancestor(index: usize, bom_ref: &str) -> Value {
    let mut entry = clean(index);
    entry["pedigree"] = json!({
        "ancestors": [
            { "type": "library", "name": "left-pad", "version": "0.9.0", "bom-ref": bom_ref }
        ]
    });
    entry
}

/// A `services[]` entry named by `bom_ref`.
fn service(name: &str, bom_ref: &str) -> Value {
    json!({ "name": name, "bom-ref": bom_ref })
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

/// One row: what the document's second defect is, and the document itself built
/// around a tree of `count` components.
struct Case {
    what: &'static str,
    document: Value,
}

/// Every row, as a document whose component TREE holds exactly `count` entries
/// and which also names two kept elements by one `bom-ref`.
fn cases(count: usize) -> Vec<Case> {
    vec![
        Case {
            what: "the pedigree ancestors of the first two components share a ref",
            document: {
                let mut components = many_components(count);
                components[0] = component_with_ancestor(0, "shared");
                components[1] = component_with_ancestor(1, "shared");
                bom_with(Vec::new(), components)
            },
        },
        Case {
            what: "the pedigree ancestor of the LAST component repeats metadata.component's ref",
            document: {
                let mut components = many_components(count);
                components[count - 1] = component_with_ancestor(count - 1, "shared");
                bom_with(
                    vec![(
                        "metadata",
                        json!({
                            "component": {
                                "type": "application",
                                "name": "app",
                                "bom-ref": "shared",
                            }
                        }),
                    )],
                    components,
                )
            },
        },
        Case {
            what: "metadata.component and a document-level service share a ref",
            document: bom_with(
                vec![
                    (
                        "metadata",
                        json!({
                            "component": {
                                "type": "application",
                                "name": "app",
                                "bom-ref": "shared",
                            }
                        }),
                    ),
                    ("services", json!([service("billing", "shared")])),
                ],
                many_components(count),
            ),
        },
        Case {
            what: "two metadata.tools components share a ref",
            document: bom_with(
                vec![(
                    "metadata",
                    json!({
                        "tools": {
                            "components": [
                                { "type": "application", "name": "generator", "bom-ref": "tool" },
                                { "type": "application", "name": "linter", "bom-ref": "tool" },
                            ]
                        }
                    }),
                )],
                many_components(count),
            ),
        },
        Case {
            what: "two submitted vulnerabilities nodes share a ref",
            document: bom_with(
                vec![(
                    "vulnerabilities",
                    json!([
                        { "bom-ref": "vuln", "id": "CVE-1999-0001" },
                        { "bom-ref": "vuln", "id": "CVE-1999-0002" },
                    ]),
                )],
                many_components(count),
            ),
        },
        Case {
            what: "a nested assembly's child repeats a document-level service's ref",
            document: {
                // One top-level assembly holding every other entry of the tree,
                // so the count is reached one level down.
                let mut children = many_components(count - 1);
                children[0] = component_with_ancestor(0, "deep");
                bom_with(
                    vec![("services", json!([service("billing", "deep")]))],
                    vec![json!({
                        "type": "application",
                        "bom-ref": "ref-assembly",
                        "name": "assembly",
                        "version": "1.0.0",
                        "components": children,
                    })],
                )
            },
        },
    ]
}

/// A document BOTH over the ceiling and naming two kept elements by one ref is
/// refused for the count: the ceiling pass runs before the pass that reads
/// those sites, so the tree past the limit is never walked for them.
#[tokio::test]
async fn an_over_ceiling_document_is_refused_for_the_count() {
    let expected = too_many_components(COMPONENT_LIMIT);
    let (_engine, router) = emulator();
    for case in cases(COMPONENT_LIMIT + 1) {
        let request = json!({ "sbom": case.document });
        let (status, response) = post_scan(&router, &request).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected HTTP 400, got {status}: {response}",
            case.what
        );
        assert_eq!(
            response["__type"]
                .as_str()
                .map(|named| named.split('#').next_back().unwrap_or(named)),
            Some(VALIDATION_EXCEPTION),
            "case {:?}: expected the {VALIDATION_EXCEPTION} error code, got {response}",
            case.what
        );
        assert_eq!(
            response["message"].as_str(),
            Some(expected.as_str()),
            "case {:?}: expected message {expected:?}, got {response}",
            case.what
        );
        assert!(
            response.get("sbom").is_none(),
            "case {:?}: a refused call carries no report, got {response}",
            case.what
        );
    }
}

/// The control: the SAME documents with one component fewer — a tree of exactly
/// as many entries as a scan accepts — are refused for the repeated ref. The
/// second defect is therefore real and refused on its own, and the rows above
/// state which pass decides first rather than that the ceiling always wins.
#[tokio::test]
async fn at_the_ceiling_the_repeated_ref_decides() {
    let expected = invalid_value("bom-ref");
    let (_engine, router) = emulator();
    for case in cases(COMPONENT_LIMIT) {
        let request = json!({ "sbom": case.document });
        let (status, response) = post_scan(&router, &request).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected HTTP 400, got {status}: {response}",
            case.what
        );
        assert_eq!(
            response["message"].as_str(),
            Some(expected.as_str()),
            "case {:?}: expected message {expected:?}, got {response}",
            case.what
        );
    }
}

/// A document over the ceiling whose only defect IS the count is refused the
/// same way, at the top level and inside an assembly: the rows above change
/// which defect is reported, not what an over-ceiling document is reported as.
#[tokio::test]
async fn the_count_alone_is_refused_with_the_same_clause() {
    let expected = too_many_components(COMPONENT_LIMIT);
    let (_engine, router) = emulator();
    let documents = [
        (
            "a flat tree one component over the ceiling",
            bom_with(Vec::new(), many_components(COMPONENT_LIMIT + 1)),
        ),
        (
            "an assembly whose tree is one component over the ceiling",
            bom_with(
                Vec::new(),
                vec![json!({
                    "type": "application",
                    "bom-ref": "ref-assembly",
                    "name": "assembly",
                    "version": "1.0.0",
                    "components": many_components(COMPONENT_LIMIT),
                })],
            ),
        ),
    ];
    for (what, document) in documents {
        let (status, response) = post_scan(&router, &json!({ "sbom": document })).await;
        assert_eq!(
            status, 400,
            "case {what:?}: expected HTTP 400, got {status}: {response}"
        );
        assert_eq!(
            response["message"].as_str(),
            Some(expected.as_str()),
            "case {what:?}: expected message {expected:?}, got {response}"
        );
    }
}
