// SPDX-License-Identifier: CC0-1.0

//! The ONE rule for what a submitted CycloneDX `properties` may hold, checked
//! at BOTH sites the report appends its own entries to that member.
//!
//! The rule: absent, or present as `null`, states no value and the appended
//! entries are the member's first ones; an array is the value and the appended
//! entries follow what the caller submitted, in submitted order; a value of any
//! other JSON type is refused with `ValidationException` naming `properties`.
//!
//! The report appends at two sites — a skipped component's own `properties` and
//! the scan summary on the document's `metadata.properties` — and this suite
//! drives the same table of submitted forms through each of them, asserting both
//! answer alike: one rule, so neither site can decide the member differently
//! from the other.
//!
//! The advisory catalog these cases are written against is
//! `src/state.rs::seed_vulnerability_db`: `left-pad` is a package it holds no
//! rule for, so the scan skips that component and annotates it.

use super::scan_sbom::{bom, component, emulator, post_scan};
use super::scan_sbom_refusals::invalid_value;
use serde_json::{json, Value};

/// The namespace the scan's own `properties` entries live under.
const NAMESPACE: &str = "amazon:inspector:sbom_scanner";

/// Which of the report's two appending sites a case is driven through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Site {
    /// A skipped component's own `properties`, appended by the annotation pass.
    SkippedComponent,
    /// The document's `metadata.properties`, appended by the scan summary.
    Metadata,
}

impl Site {
    /// The path, from the report root, of the `properties` this site appends at.
    fn path(self) -> &'static [&'static str] {
        match self {
            Site::SkippedComponent => &["components", "0", "properties"],
            Site::Metadata => &["metadata", "properties"],
        }
    }
}

/// Every site the report appends `properties` at, so one table covers both.
const SITES: &[Site] = &[Site::SkippedComponent, Site::Metadata];

/// One row: the JSON form submitted at `properties`, and whether the document
/// carrying it is scanned or refused.
#[derive(Debug)]
struct PropertiesCase {
    what: &'static str,
    /// The value submitted at the member, or `None` to leave it out entirely.
    submitted: Option<Value>,
    /// The entries the report must carry ahead of the scan's own, empty for a
    /// form stating no value.
    kept: Vec<Value>,
    /// Whether the document is scanned (`true`) or refused (`false`).
    scanned: bool,
}

/// A CycloneDX document whose only component is a skipped one, with `value`
/// written at the `properties` of `site` (or left out when `value` is `None`).
fn document_for(site: Site, value: Option<&Value>) -> Value {
    let mut sbom = bom(vec![component(
        "ref-own",
        "left-pad",
        "1.0.0",
        "pkg:npm/left-pad@1.0.0",
    )]);
    if let Some(value) = value {
        match site {
            Site::SkippedComponent => sbom["components"][0]["properties"] = value.clone(),
            Site::Metadata => sbom["metadata"]["properties"] = value.clone(),
        }
    }
    sbom
}

/// The value at `path` of a report, walking array indices as decimal keys.
fn at<'r>(report: &'r Value, path: &[&str]) -> &'r Value {
    let mut cursor = report;
    for key in path {
        cursor = match key.parse::<usize>() {
            Ok(index) if cursor.is_array() => &cursor[index],
            _ => &cursor[*key],
        };
    }
    cursor
}

/// The table. Rows differ along the submitted member's JSON TYPE (absent, null,
/// array, object, string, number, boolean) and, for the arrays, along the COUNT
/// of entries it already carries — which is what the rule generalises over.
fn properties_cases() -> Vec<PropertiesCase> {
    let one = json!({ "name": "internal:team", "value": "platform" });
    let two = json!({ "name": "internal:tier", "value": "1" });
    vec![
        PropertiesCase {
            what: "the member left out entirely",
            submitted: None,
            kept: Vec::new(),
            scanned: true,
        },
        PropertiesCase {
            what: "the member present as null",
            submitted: Some(Value::Null),
            kept: Vec::new(),
            scanned: true,
        },
        PropertiesCase {
            what: "an empty array",
            submitted: Some(json!([])),
            kept: Vec::new(),
            scanned: true,
        },
        PropertiesCase {
            what: "an array of one entry",
            submitted: Some(json!([one.clone()])),
            kept: vec![one.clone()],
            scanned: true,
        },
        PropertiesCase {
            what: "an array of two entries",
            submitted: Some(json!([one.clone(), two.clone()])),
            kept: vec![one.clone(), two.clone()],
            scanned: true,
        },
        PropertiesCase {
            what: "an object",
            submitted: Some(json!({ "internal:team": "platform" })),
            kept: Vec::new(),
            scanned: false,
        },
        PropertiesCase {
            what: "a string",
            submitted: Some(json!("internal:team=platform")),
            kept: Vec::new(),
            scanned: false,
        },
        PropertiesCase {
            what: "a number",
            submitted: Some(json!(42)),
            kept: Vec::new(),
            scanned: false,
        },
        PropertiesCase {
            what: "a boolean",
            submitted: Some(json!(true)),
            kept: Vec::new(),
            scanned: false,
        },
    ]
}

#[tokio::test]
async fn both_appending_sites_read_properties_by_the_same_rule() {
    let (_engine, router) = emulator();
    for case in properties_cases() {
        for site in SITES {
            let request = json!({
                "sbom": document_for(*site, case.submitted.as_ref()),
                "outputFormat": "CYCLONE_DX_1_5",
            });
            let (status, response) = post_scan(&router, &request).await;

            if !case.scanned {
                let expected = invalid_value("properties");
                assert_eq!(
                    status, 400,
                    "case {:?} at {site:?}: expected HTTP 400, got {status}: {response}",
                    case.what
                );
                assert_eq!(
                    response["__type"].as_str(),
                    Some("ValidationException"),
                    "case {:?} at {site:?}: expected the ValidationException error code, got \
                     {response}",
                    case.what
                );
                assert_eq!(
                    response["message"].as_str(),
                    Some(expected.as_str()),
                    "case {:?} at {site:?}: expected message {expected:?}, got {response}",
                    case.what
                );
                assert!(
                    response.get("sbom").is_none(),
                    "case {:?} at {site:?}: a refused call carries no report, got {response}",
                    case.what
                );
                continue;
            }

            assert_eq!(
                status, 200,
                "case {:?} at {site:?}: expected HTTP 200, got {status}: {response}",
                case.what
            );
            let reported = at(&response["sbom"], site.path());
            let reported = reported.as_array().unwrap_or_else(|| {
                panic!(
                    "case {:?} at {site:?}: expected an array at {:?}, got {reported}",
                    case.what,
                    site.path()
                )
            });
            assert_eq!(
                &reported[..case.kept.len().min(reported.len())],
                case.kept.as_slice(),
                "case {:?} at {site:?}: expected the submitted entries first, got {reported:?}",
                case.what
            );
            let appended = &reported[case.kept.len().min(reported.len())..];
            assert!(
                !appended.is_empty(),
                "case {:?} at {site:?}: expected the scan's own entries after the submitted \
                 ones, got {reported:?}",
                case.what
            );
            for entry in appended {
                let name = entry["name"].as_str().unwrap_or_default();
                assert!(
                    name.starts_with(&format!("{NAMESPACE}:")),
                    "case {:?} at {site:?}: expected an appended entry namespaced \
                     {NAMESPACE}, got {entry}",
                    case.what
                );
            }
        }
    }
}
