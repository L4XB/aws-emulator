// SPDX-License-Identifier: CC0-1.0

//! Every member of a deprecated 1.4-style `metadata.tools[]` entry is read by
//! the rule the identically named member of a `components[]` entry is read by.
//!
//! The deprecated array form of `metadata.tools` is carried over into the 1.5
//! object form's `components[]`, so an entry of it is an object a COMPONENT of
//! the answered document is built from — exactly as a `components[]` entry is.
//! One rule therefore decides both:
//!
//! * a member carrying a JSON type CycloneDX does not allow a component's
//!   member of that name, or a value the specification's own grammar for it
//!   rejects, is REFUSED — HTTP 400 `ValidationException` naming that member,
//!   with the same sentence the same mistyping of the same member on a
//!   `components[]` entry is refused with, in every `outputFormat`;
//! * a well-typed member is CARRIED OVER into the report's tool component as
//!   submitted.
//!
//! The rows below differ along the member, the JSON type sent for it, the
//! grammar it breaks, the entry's position in the array and the `outputFormat`
//! asked for, so a row is one instance of the rule and not the rule itself.
//!
//! Member names and their types are the CycloneDX 1.5 component object's
//! (`bom-ref`, `purl`, `properties`, `hashes`, `externalReferences`,
//! `publisher`, `components`), the same spellings `src/ops/scan_sbom.rs` reads
//! a submitted document by.
//!
//! Shares the HTTP helpers of `scan_sbom.rs`, the refusal wording of
//! `scan_sbom_refusals.rs` and the tool-entry document of
//! `scan_sbom_tool_entry_members.rs` through the `super` path the test crate
//! root gives them.

use super::scan_sbom::{bom, component, emulator, post_scan};
use super::scan_sbom_refusals::{invalid_value, named_format, OUTPUT_FORMATS};
use super::scan_sbom_tool_entry_members::document_with_tool_entries;
use serde_json::{json, Value};

/// The longest `bom-ref` the emulator accepts, as `src/ops/scan_sbom.rs`
/// states it (`MAX_BOM_REF_LEN`): the bound itself is asserted accepted, and
/// one character past it refused.
const MAX_BOM_REF_LEN: usize = 512;

/// A `bom-ref` of exactly `len` characters.
fn ref_of_len(len: usize) -> String {
    "r".repeat(len)
}

/// One refused row: the member a tool entry mistypes, the value it sends for
/// it, and the member the refusal clause must name.
#[derive(Debug)]
struct MistypedCase {
    what: String,
    entries: Vec<Value>,
    member: &'static str,
}

/// A tool entry carrying `member` set to `value`, beside the `name` the
/// component form requires.
fn tool_entry(member: &str, value: Value) -> Value {
    let mut entry = json!({ "name": "legacy-generator", "version": "1.0.0" });
    entry[member] = value;
    entry
}

fn mistyped_cases() -> Vec<MistypedCase> {
    let mut cases = vec![
        // `properties` is an ARRAY of name/value pairs: the report appends the
        // scan's own entries to it, so a value of another type cannot carry
        // them.
        MistypedCase {
            what: "a tool entry's properties sent as a string".to_string(),
            entries: vec![tool_entry("properties", json!("internal:team=platform"))],
            member: "properties",
        },
        MistypedCase {
            what: "a tool entry's properties sent as an object".to_string(),
            entries: vec![tool_entry(
                "properties",
                json!({ "internal:team": "platform" }),
            )],
            member: "properties",
        },
        MistypedCase {
            what: "a tool entry's properties sent as a number".to_string(),
            entries: vec![tool_entry("properties", json!(7))],
            member: "properties",
        },
        MistypedCase {
            what: "a tool entry's properties sent as a boolean".to_string(),
            entries: vec![tool_entry("properties", json!(true))],
            member: "properties",
        },
        // `bom-ref` is a STRING: the document-local identifier the report names
        // the element by.
        MistypedCase {
            what: "a tool entry's bom-ref sent as a number".to_string(),
            entries: vec![tool_entry("bom-ref", json!(5))],
            member: "bom-ref",
        },
        MistypedCase {
            what: "a tool entry's bom-ref sent as an array".to_string(),
            entries: vec![tool_entry("bom-ref", json!(["tool-1"]))],
            member: "bom-ref",
        },
        MistypedCase {
            what: "a tool entry's bom-ref sent as an object".to_string(),
            entries: vec![tool_entry("bom-ref", json!({ "id": "tool-1" }))],
            member: "bom-ref",
        },
        MistypedCase {
            what: "a tool entry's bom-ref sent as a boolean".to_string(),
            entries: vec![tool_entry("bom-ref", json!(false))],
            member: "bom-ref",
        },
        MistypedCase {
            what: "a tool entry's bom-ref one character past the bound".to_string(),
            entries: vec![tool_entry(
                "bom-ref",
                json!(ref_of_len(MAX_BOM_REF_LEN + 1)),
            )],
            member: "bom-ref",
        },
        // `purl` is a STRING that the package-URL grammar accepts.
        MistypedCase {
            what: "a tool entry's purl sent as a number".to_string(),
            entries: vec![tool_entry("purl", json!(1))],
            member: "purl",
        },
        MistypedCase {
            what: "a tool entry's purl sent as an array".to_string(),
            entries: vec![tool_entry("purl", json!(["pkg:npm/gen@1.0.0"]))],
            member: "purl",
        },
        MistypedCase {
            what: "a tool entry's purl naming no package URL scheme".to_string(),
            entries: vec![tool_entry("purl", json!("npm/legacy-generator@1.0.0"))],
            member: "purl",
        },
        MistypedCase {
            what: "a tool entry's purl naming no package at all".to_string(),
            entries: vec![tool_entry("purl", json!("pkg:npm"))],
            member: "purl",
        },
        // `components` is the ARRAY an assembly's children are listed in.
        MistypedCase {
            what: "a tool entry's components sent as a string".to_string(),
            entries: vec![tool_entry("components", json!("none"))],
            member: "components",
        },
        MistypedCase {
            what: "a tool entry's components sent as an object".to_string(),
            entries: vec![tool_entry(
                "components",
                json!({ "type": "library", "name": "dep" }),
            )],
            member: "components",
        },
        // A child of an assembly is a component of the report too, and is
        // carried over at whatever DEPTH it was submitted, so the rule reads it
        // there rather than only at the top of the array.
        MistypedCase {
            what: "a tool entry's child component whose properties is a string".to_string(),
            entries: vec![tool_entry(
                "components",
                json!([{ "type": "library", "name": "plugin", "properties": "oops" }]),
            )],
            member: "properties",
        },
        MistypedCase {
            what: "a tool entry's child component whose bom-ref is a number".to_string(),
            entries: vec![tool_entry(
                "components",
                json!([{ "type": "library", "name": "plugin", "bom-ref": 5 }]),
            )],
            member: "bom-ref",
        },
        MistypedCase {
            what: "a tool entry's grandchild component whose purl is no package URL".to_string(),
            entries: vec![tool_entry(
                "components",
                json!([{
                    "type": "application",
                    "name": "plugin-host",
                    "components": [
                        { "type": "library", "name": "plugin", "purl": "npm/plugin@1.0.0" },
                    ],
                }]),
            )],
            member: "purl",
        },
        MistypedCase {
            what: "a tool entry's child component naming no name".to_string(),
            entries: vec![tool_entry(
                "components",
                json!([{ "type": "library", "version": "0.1.0" }]),
            )],
            member: "name",
        },
        MistypedCase {
            // A child is an ordinary component object, not the tool object the
            // specification fixes a classification for, so the one CycloneDX
            // requires on every component is required of it.
            what: "a tool entry's child component stating no classification".to_string(),
            entries: vec![tool_entry(
                "components",
                json!([{ "name": "plugin", "version": "0.1.0" }]),
            )],
            member: "type",
        },
        MistypedCase {
            what: "a tool entry's child component naming no classification the specification \
                   states"
                .to_string(),
            entries: vec![tool_entry(
                "components",
                json!([{ "type": "plugin", "name": "plugin" }]),
            )],
            member: "type",
        },
        MistypedCase {
            what: "a tool entry's child component that is not an object".to_string(),
            entries: vec![tool_entry("components", json!(["plugin"]))],
            member: "components",
        },
        // The POSITION of the defective entry does not decide the refusal.
        MistypedCase {
            what: "a second tool entry's properties sent as a string, beside a well-typed first"
                .to_string(),
            entries: vec![
                json!({ "vendor": "Example", "name": "first-generator" }),
                tool_entry("properties", json!("internal:team=platform")),
            ],
            member: "properties",
        },
        MistypedCase {
            what: "a first tool entry's bom-ref sent as a number, beside a well-typed second"
                .to_string(),
            entries: vec![
                tool_entry("bom-ref", json!(5)),
                json!({ "name": "second-generator" }),
            ],
            member: "bom-ref",
        },
    ];
    // The bound itself is read from the same constant the accepted side is, so
    // the two rows cannot drift apart.
    cases.push(MistypedCase {
        what: format!("a tool entry's bom-ref of {} characters", MAX_BOM_REF_LEN * 2),
        entries: vec![tool_entry("bom-ref", json!(ref_of_len(MAX_BOM_REF_LEN * 2)))],
        member: "bom-ref",
    });
    cases
}

#[tokio::test]
async fn a_mistyped_component_member_of_a_tool_entry_is_refused_rather_than_copied_into_the_report()
{
    let (_engine, router) = emulator();
    for case in mistyped_cases() {
        for format in OUTPUT_FORMATS {
            let mut request = json!({ "sbom": document_with_tool_entries(case.entries.clone()) });
            if let Some(format) = format {
                request["outputFormat"] = json!(format);
            }
            let (status, response) = post_scan(&router, &request).await;
            assert_eq!(
                status,
                400,
                "case {:?} ({}): expected HTTP 400, got {status}: {response}",
                case.what,
                named_format(*format)
            );
            assert_eq!(
                response["__type"].as_str(),
                Some("ValidationException"),
                "case {:?} ({}): expected the ValidationException error code, got {response}",
                case.what,
                named_format(*format)
            );
            let expected = invalid_value(case.member);
            assert_eq!(
                response["message"].as_str(),
                Some(expected.as_str()),
                "case {:?} ({}): expected message {expected:?}, got {response}",
                case.what,
                named_format(*format)
            );
            assert!(
                response.get("sbom").is_none(),
                "case {:?} ({}): a refused call carries no report, got {response}",
                case.what,
                named_format(*format)
            );
        }
    }
}

/// A tool entry mistyping SEVERAL of its members is refused once, for one of
/// the members it mistypes: no report is built from such an entry, and which of
/// its defects the clause names is the order the document is read in rather
/// than a member the caller can choose.
#[tokio::test]
async fn a_tool_entry_mistyping_several_component_members_is_refused_for_one_of_them() {
    let (_engine, router) = emulator();
    let entries = vec![json!({
        "name": "legacy-generator",
        "properties": "internal:team=platform",
        "bom-ref": 5,
    })];
    for format in OUTPUT_FORMATS {
        let mut request = json!({ "sbom": document_with_tool_entries(entries.clone()) });
        if let Some(format) = format {
            request["outputFormat"] = json!(format);
        }
        let (status, response) = post_scan(&router, &request).await;
        assert_eq!(
            status,
            400,
            "case {}: expected HTTP 400, got {status}: {response}",
            named_format(*format)
        );
        let allowed = [invalid_value("properties"), invalid_value("bom-ref")];
        let message = response["message"].as_str().unwrap_or_default();
        assert!(
            allowed.iter().any(|clause| clause == message),
            "case {}: expected one of {allowed:?}, got {response}",
            named_format(*format)
        );
        assert!(
            response.get("sbom").is_none(),
            "case {}: a refused call carries no report, got {response}",
            named_format(*format)
        );
    }
}

/// The same value of the same member is refused with the SAME sentence
/// wherever the report builds a component from it: on a `components[]` entry
/// and on a deprecated tool entry alike.
#[tokio::test]
async fn one_component_member_mistyped_at_either_site_is_refused_with_the_same_sentence() {
    let (_engine, router) = emulator();
    // Each row: the member, and a value of a type (or of a grammar) CycloneDX
    // does not allow it there.
    let rows: &[(&str, Value)] = &[
        ("properties", json!("internal:team=platform")),
        ("properties", json!({ "internal:team": "platform" })),
        ("properties", json!(7)),
        ("bom-ref", json!(5)),
        ("bom-ref", json!(["tool-1"])),
        ("bom-ref", json!(ref_of_len(MAX_BOM_REF_LEN + 1))),
        ("purl", json!(1)),
        ("purl", json!("npm/left-pad@1.0.0")),
        ("purl", json!("pkg:npm")),
        ("publisher", json!(7)),
        ("hashes", json!("none")),
        ("externalReferences", json!(1)),
        ("components", json!("none")),
    ];
    for (member, value) in rows {
        let mut entry = component("ref-clean", "left-pad", "1.0.0", "pkg:npm/left-pad@1.0.0");
        entry[*member] = value.clone();
        let (component_status, component_response) =
            post_scan(&router, &json!({ "sbom": bom(vec![entry]) })).await;

        let (tool_status, tool_response) = post_scan(
            &router,
            &json!({
                "sbom": document_with_tool_entries(vec![tool_entry(member, value.clone())])
            }),
        )
        .await;

        assert_eq!(
            component_status, 400,
            "case {member:?} as {value}: a components[] entry carrying it is refused, \
             got {component_status}: {component_response}"
        );
        assert_eq!(
            tool_status, component_status,
            "case {member:?} as {value}: a tool entry is refused the status a components[] entry \
             is ({component_status}), got {tool_status}: {tool_response}"
        );
        assert_eq!(
            tool_response["message"].as_str(),
            component_response["message"].as_str(),
            "case {member:?} as {value}: a tool entry is refused the sentence a components[] \
             entry is ({}), got {tool_response}",
            component_response["message"]
        );
        let expected = invalid_value(member);
        assert_eq!(
            tool_response["message"].as_str(),
            Some(expected.as_str()),
            "case {member:?} as {value}: expected message {expected:?}, got {tool_response}"
        );
    }
}

/// One accepted row: the tool entry submitted, and the tool component the
/// report must carry for it.
#[derive(Debug)]
struct CarriedOverCase {
    what: String,
    entry: Value,
    component: Value,
}

fn carried_over_cases() -> Vec<CarriedOverCase> {
    let longest_ref = ref_of_len(MAX_BOM_REF_LEN);
    vec![
        CarriedOverCase {
            what: "an entry whose properties is the array CycloneDX declares".to_string(),
            entry: json!({
                "name": "legacy-generator",
                "properties": [ { "name": "internal:team", "value": "platform" } ],
            }),
            component: json!({
                "type": "application",
                "name": "legacy-generator",
                "properties": [ { "name": "internal:team", "value": "platform" } ],
            }),
        },
        CarriedOverCase {
            what: "an entry whose properties is an empty array".to_string(),
            entry: json!({ "name": "legacy-generator", "properties": [] }),
            component: json!({
                "type": "application",
                "name": "legacy-generator",
                "properties": [],
            }),
        },
        CarriedOverCase {
            what: "an entry naming itself by a string bom-ref".to_string(),
            entry: json!({ "name": "legacy-generator", "bom-ref": "tool-legacy-generator" }),
            component: json!({
                "type": "application",
                "name": "legacy-generator",
                "bom-ref": "tool-legacy-generator",
            }),
        },
        CarriedOverCase {
            what: "an entry whose bom-ref is exactly as long as the bound allows".to_string(),
            entry: json!({ "name": "legacy-generator", "bom-ref": longest_ref.clone() }),
            component: json!({
                "type": "application",
                "name": "legacy-generator",
                "bom-ref": longest_ref,
            }),
        },
        CarriedOverCase {
            what: "an entry carrying a package URL for its own distribution".to_string(),
            entry: json!({
                "name": "legacy-generator",
                "purl": "pkg:npm/%40acme/legacy-generator@2.1.0",
            }),
            component: json!({
                "type": "application",
                "name": "legacy-generator",
                "purl": "pkg:npm/%40acme/legacy-generator@2.1.0",
            }),
        },
        CarriedOverCase {
            what: "an entry whose purl, properties and bom-ref state no value".to_string(),
            entry: json!({
                "name": "legacy-generator",
                "purl": Value::Null,
                "properties": Value::Null,
                "bom-ref": Value::Null,
            }),
            component: json!({
                "type": "application",
                "name": "legacy-generator",
                "purl": Value::Null,
                "properties": Value::Null,
                "bom-ref": Value::Null,
            }),
        },
        CarriedOverCase {
            what: "an entry listing children of its own".to_string(),
            entry: json!({
                "name": "legacy-generator",
                "components": [ { "type": "library", "name": "plugin", "version": "0.1.0" } ],
            }),
            component: json!({
                "type": "application",
                "name": "legacy-generator",
                "components": [ { "type": "library", "name": "plugin", "version": "0.1.0" } ],
            }),
        },
    ]
}

#[tokio::test]
async fn a_well_typed_component_member_of_a_tool_entry_is_carried_over_into_the_report() {
    let (_engine, router) = emulator();
    for case in carried_over_cases() {
        for format in OUTPUT_FORMATS {
            let mut request =
                json!({ "sbom": document_with_tool_entries(vec![case.entry.clone()]) });
            if let Some(format) = format {
                request["outputFormat"] = json!(format);
            }
            let (status, response) = post_scan(&router, &request).await;
            assert_eq!(
                status,
                200,
                "case {:?} ({}): expected HTTP 200, got {status}: {response}",
                case.what,
                named_format(*format)
            );
            if *format != Some("CYCLONE_DX_1_5") {
                // The carry-over is a member of the CycloneDX form; the other
                // forms render the findings alone, and are asserted here only
                // to pin that a well-typed entry is accepted in every form.
                continue;
            }
            let tools = &response["sbom"]["metadata"]["tools"];
            assert_eq!(
                tools["components"],
                Value::Array(vec![case.component.clone()]),
                "case {:?}: expected tool components {:?}, got {tools}",
                case.what,
                Value::Array(vec![case.component.clone()])
            );
        }
    }
}
