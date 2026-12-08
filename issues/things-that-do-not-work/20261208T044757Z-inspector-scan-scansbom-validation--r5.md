Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: 066a5eff012d0acc091009740aae9ef8cd59d962

# A 1.4-style metadata.tools[] entry's `properties` and `bom-ref` escape the accessor rule and are copied verbatim into the report's tool component

_Filed: 2026-12-08T04:47:57Z_
_Operation: ScanSbom | Class: validation_

> _Note: this issue was identified against the code base at commit `066a5eff012d0acc091009740aae9ef8cd59d962`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tool_component` builds a CycloneDX COMPONENT out of each entry of the deprecated 1.4 `metadata.tools` array and the CycloneDX report writes it at `metadata.tools.components[]`. Its own doc states the rule it follows: every member of the entry is read through the accessor the identically named member of a `components[]` entry is read through, "so a member of a type the specification does not allow cannot be copied into it".

The type check is driven off two fixed lists — `TOOL_STRING_MEMBERS` (`vendor`, `name`, `version`, `publisher`) and `TOOL_ARRAY_MEMBERS` (`hashes`, `externalReferences`) — plus `type` and `name`. Two members that THIS CRATE already owns accessors for, and that it already applies to every `components[]` entry, are in neither list:

* `properties` — `resolve_component_tree` reads it for EVERY components[] entry through `submitted_properties` ("its type is checked for every entry, so whether a document is accepted does not depend on which of its components the advisory data happens to rule on"), and a component's `properties` sent as an object/string/number/boolean is refused HTTP 400 `Invalid value for "properties"`. On a tool entry it is unchecked.
* `bom-ref` — read for every components[] entry through `submitted_bom_ref` (string type + uniqueness), and a non-string `bom-ref` is refused HTTP 400 `Invalid value for "bom-ref"`. On a tool entry it is unchecked.

Because the carry-over loop then copies EVERY member of the entry verbatim (`component.insert(member.clone(), value.clone())`), a document carrying `metadata.tools: [{"name":"gen","properties":"oops","bom-ref":5}]` is answered HTTP 200 with a report whose `specVersion` the same response re-stamps to `1.5` and whose `metadata.tools.components[0]` holds `"properties": "oops"` and `"bom-ref": 5` — exactly the "tool component no consumer of that document can read" the function's doc says cannot be built. The identical mistyping of the identical member on a `components[]` entry is refused HTTP 400.

This is NOT the already-fixed gap for `vendor`/`name`/`version`/`hashes`/`externalReferences` (issue 20261128T113921Z) nor the one for a tool entry with no `name` (20261202T070421Z): those members are now on the lists and refused. `properties` and `bom-ref` were left off, so the same escape survives for them, and nothing in the crate justifies the two exceptions.

(`purl` is a third such member: a components[] entry's `purl` must be a string that parses as a package URL, while a tool entry's `purl` of any JSON type is copied through. It is the same omission in the same lists.)

## Evidence

The rule `tool_component` states for itself — services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs:1845-1852:
```
/// The entry's own members are read through the same accessors every other
/// member of the report is ([`submitted_string`], [`submitted_array`]): what
/// this builds is a COMPONENT of a report the response presents as a CycloneDX
/// 1.5 BOM, so a member of a type the specification does not allow cannot be
/// copied into it — the identically named `name` and `version` of a
/// `components[]` entry are refused by that same rule
/// ([`resolve_component_tree`]), and a report carrying them here would state
/// the caller sent a tool component no consumer of that document can read.
```

The lists that decide which members are actually checked — scan_sbom.rs:1821 and scan_sbom.rs:1825 (neither names `properties`, `bom-ref` or `purl`):
```
const TOOL_STRING_MEMBERS: &[&str] = &["vendor", "name", "version", "publisher"];
const TOOL_ARRAY_MEMBERS: &[&str] = &["hashes", "externalReferences"];
```
and the only checks `tool_component` runs, scan_sbom.rs:1877-1889:
```
    // Each accessor is called for its type check; the values themselves are
    // carried over below.
    for member in TOOL_STRING_MEMBERS {
        let _string = submitted_string(object, member)?;
    }
    for member in TOOL_ARRAY_MEMBERS {
        let _array = submitted_array(object, member)?;
    }
    let declared_type = submitted_component_type(object)?;
    let _name = required_component_name(object)?;
```
followed by the verbatim copy of everything, scan_sbom.rs:1891-1897:
```
    let mut component = Map::new();
    for (member, value) in object {
        if member.as_str() == "vendor" {
            continue;
        }
        component.insert(member.clone(), value.clone());
    }
```

The sibling component path, which DOES apply both accessors. `properties` — scan_sbom.rs:1186-1191:
```
        // The array the report appends the scanner's annotation to when this
        // component is one the scan draws no conclusion about: its type is
        // checked for every entry, so whether a document is accepted does not
        // depend on which of its components the advisory data happens to rule
        // on.
        let _properties = submitted_properties(object)?;
```
`bom-ref` — scan_sbom.rs:810-815:
```
        if let Some(submitted) = submitted_bom_ref(object)? {
            if !submitted_refs.insert(submitted.to_string()) {
                // CycloneDX requires `bom-ref` to be unique within a document,
                // so a repeat is not a value that member can hold.
                return Err(invalid(SbomDefect::InvalidValue("bom-ref")));
```
and the accessor the tool path skips, scan_sbom.rs:845-849 (`submitted_properties`): "CycloneDX declares `properties` an array of name/value pairs at BOTH sites, and the report APPENDS the scan's own entries to it ... so one rule reads it for both: a value of another type cannot carry the scan's entries beside what the caller submitted".

The test suites state the rule the code breaks. tests/all/scan_sbom_tool_entry_members.rs:6-15:
```
//! A `ScanSbom` report ADDS to the submitted document, and the deprecated array
//! form of `metadata.tools` is carried over into the 1.5 object form's
//! `components[]` — so every member of such an entry is a member the report is
//! built from, and the rule the rest of the document is read by holds for it:
//!
//! * a member carrying a JSON type the CycloneDX schema does not allow there is
//!   REFUSED, HTTP 400 `ValidationException`, naming that member — the same
//!   sentence the identically named member of a `components[]` entry is refused
//!   with
```
Its `mistyped_cases()` table (tests/all/scan_sbom_tool_entry_members.rs:59-168) covers `vendor`, `name`, `version`, `hashes`, `externalReferences`, `publisher`, `type` — and no row for `properties`, `bom-ref` or `purl`, so the omission is unpinned and uncovered.

The refused side for a components[] entry is pinned — tests/all/scan_sbom_refusals.rs:641-657:
```
        // A component's `properties` is an ARRAY: the scan appends its
        // annotation to it.
        MistypedCase {
            what: "a component's properties sent as an object",
            sbom: component_properties(json!({ "internal:team": "platform" })),
            member: "properties",
        },
```
(asserted HTTP 400 + `Invalid value for "properties"`), and a non-string `bom-ref` at tests/all/scan_sbom_refusals.rs:954-968 ("two components whose bom-ref is the same non-string value" → `member: "bom-ref"`).

The carry-over side is pinned only for well-typed members — tests/all/scan_sbom_tool_entry_members.rs:310-324 carries over an undeclared `description` STRING — so nothing pins a mistyped `properties`/`bom-ref` being copied.

## Steps to Reproduce

1. POST /scan/sbom with {"outputFormat":"CYCLONE_DX_1_5","sbom":{"bomFormat":"CycloneDX","specVersion":"1.5","version":1,"metadata":{"tools":[{"name":"legacy-generator","properties":"internal:team=platform","bom-ref":5}]},"components":[{"type":"library","name":"left-pad","version":"1.0.0","purl":"pkg:npm/left-pad@1.0.0"}]}}
2. Observe HTTP 200 and read `sbom.metadata.tools.components[0]`: it carries `"properties": "internal:team=platform"` and `"bom-ref": 5` verbatim (src/ops/scan_sbom.rs:1891-1897), inside a document the same response re-stamps `"specVersion": "1.5"` on (src/ops/scan_sbom.rs:2000-2003).
3. Send the same document with the mistyping moved onto the `components[]` entry instead (`"properties": "internal:team=platform"` on the library component): HTTP 400 `Input SBOM failed validation: Invalid value for "properties"` (src/ops/scan_sbom.rs:1191 via `submitted_properties`; pinned by tests/all/scan_sbom_refusals.rs:643-657).
4. Same for the ref: put `"bom-ref": 5` on the `components[]` entry and the call is refused HTTP 400 `Invalid value for "bom-ref"` (src/ops/scan_sbom.rs:810-815 via `submitted_bom_ref`; pinned by tests/all/scan_sbom_refusals.rs:954-968), while the identical value on the tool entry is answered 200.
5. Repeat step 1 with "outputFormat":"INSPECTOR" and with no `outputFormat`: still HTTP 200, so the member escapes the check in every form, contrary to `validate_report_members`' stated scope (src/ops/scan_sbom.rs:1034-1039: "ONE rule decides both what is refused and what a report carries, and the check runs for every `outputFormat`").
