Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.inspectorscan#InspectorScan
Issue-Commit: 53116d8b7ca85ef3b4acba01abf2fbd980d26be2

# The 1.5 `metadata.tools.components[]` entries escape the component accessor rule the identical member is validated by when submitted in the deprecated 1.4 form

_Filed: 2026-12-10T21:56:43Z_
_Operation: ScanSbom | Class: validation_

> _Note: this issue was identified against the code base at commit `53116d8b7ca85ef3b4acba01abf2fbd980d26be2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ScanSbom` validates a submitted CycloneDX document member-by-member through the accessors in `src/ops/scan_sbom.rs`, and the crate states one rule for every `components[]` array the report carries over: a member of a type the specification does not allow is refused, "wherever in that subtree it was submitted". That rule is applied to the DEPRECATED 1.4 `metadata.tools` array form (each entry goes through `tool_component` -> `validate_component_members` + `required_component_name` + `validate_component_subtree` for its children) but NOT to the 1.5 OBJECT form of the same member, even though the 1.4 entries are carried over into exactly that place in the answer (`metadata.tools.components[]`).

In `validate_report_members` the `SubmittedTools::Object(tools)` arm type-checks only `tools.services`; `tools.components` is never read through `submitted_components` / `validate_component_subtree` at all (the only call site of `validate_component_subtree` in the crate is inside `tool_component`). `cyclonedx_report` then clones that tools object verbatim, so the unchecked value is copied straight into a report whose `bomFormat`/`specVersion` the same response re-stamps as CycloneDX 1.5.

Consequences, all HTTP 200:

* `metadata.tools = {"components": [{"name": 42}]}` is scanned and the report carries a tool component whose `name` is a number, while the same data submitted as `metadata.tools = [{"name": 42}]` is refused HTTP 400 `Input SBOM failed validation: Invalid value for "name"`.
* `metadata.tools = {"components": "none"}` is scanned and the string is echoed at a member CycloneDX types an array, while the sibling member in the SAME object, `metadata.tools = {"services": "none"}`, is refused HTTP 400 `Invalid value for "services"` by `submitted_services`.
* A 1.5 tool component stating no `type`/`name`, or a nested assembly under it with a mistyped member, is likewise accepted where the 1.4 equivalent is refused.

The crate already owns every helper the missing check needs (`submitted_components`, `validate_component_subtree`), and a sibling arm of the very same `match` already calls them — so this is a path that skips a helper the crate has, not a new feature.

## Evidence

The rule the crate states for a carried-over `components[]` subtree — services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs:1223-1240:
```
/// Read every entry of a `components[]` array the report CARRIES OVER as
/// submitted, and everything nested under it, by the rule one component of the
/// report is read by ([`validate_component_members`] plus the two members the
/// component form requires).
...
/// The rule holds at every DEPTH, not only at the top of an array: CycloneDX
/// 1.5 lets a component carry its own `components[]` (an assembly), and a
/// carried-over subtree is part of the document the response presents as a
/// CycloneDX 1.5 BOM, so a member the specification does not allow is refused
/// wherever in that subtree it was submitted.
```

The side that APPLIES it (the deprecated 1.4 array form) — scan_sbom.rs:1069-1080:
```
        // Each entry of the deprecated 1.4 array form is carried over into the
        // report as a tool component, so its own members are read through the
        // accessors that build that component, and an entry that component
        // cannot be built from — a mistyped member, or none at the `name` the
        // component form requires — is refused here rather than written into
        // the report.
        SubmittedTools::Entries(entries) => {
            for entry in entries {
                let _component = tool_component(entry)?;
            }
        }
```
and scan_sbom.rs:2222-2226 (inside `tool_component`):
```
    // An assembly's children are carried over with it, so they are components
    // of the report too and the same rule reads them.
    if let Some(children) = submitted_components(object)? {
        validate_component_subtree(children, 1)?;
    }
```

The side that SKIPS it (the 1.5 object form of the same member) — scan_sbom.rs:1064-1068, where only `services` is read:
```
    match submitted_tools(metadata)? {
        SubmittedTools::Absent => {}
        SubmittedTools::Object(tools) => {
            let _services = submitted_services(tools)?;
        }
```
…and the unchecked object is copied verbatim into the answer — scan_sbom.rs:2389-2391:
```
    let mut tools = match submitted_tools(&metadata)? {
        SubmittedTools::Absent => Map::new(),
        SubmittedTools::Object(existing) => existing.clone(),
```
(`grep` for `validate_component_subtree` in the crate returns exactly two hits in src: its definition at scan_sbom.rs:1248 and the `tool_component` call at scan_sbom.rs:2225 — nothing validates `tools.components` in the object form.)

The array-member rule the member breaks — scan_sbom.rs:879-886:
```
/// The array counterpart of [`submitted_string`], for the members CycloneDX
/// types an array of its own objects — `components` ([`submitted_components`]),
/// `properties`, `services` and `vulnerabilities`
/// ([`submitted_vulnerabilities`]), and the `hashes` and `externalReferences`
/// of a tool ([`tool_component`]): a value of
/// another JSON type is not a value that member can hold, so the document is
/// refused for the member it is rather than reported with a member of a type no
/// consumer of a CycloneDX document can read.
```

Test coverage proving the asymmetry is uncovered rather than intended:
* tests/all/scan_sbom_tool_entry_component_members.rs:6-9 states the rule for this very member: "The deprecated array form of `metadata.tools` is carried over into the 1.5 object form's `components[]`, so an entry of it is an object a COMPONENT of the answered document is built from — exactly as a `components[]` entry is. One rule therefore decides both" — every row of that suite submits the 1.4 ARRAY form (`document_with_tool_entries`, tests/all/scan_sbom_tool_entry_members.rs:39-48), never `{"components": [...]}`.
* tests/all/scan_sbom_array_members.rs:140 "Every site the handler reads a submitted array member at" lists `the tools' services` (lines 171-177) and the document's/assembly's `components`, but no row for `metadata.tools.components`.
* The only rows that submit the 1.5 object form carry well-typed data and assert preservation: tests/all/scan_report_annotations.rs:697-703 and tests/all/scan_sbom_refusals.rs:743-749.

## Steps to Reproduce

1. POST /scan/sbom with {"outputFormat":"CYCLONE_DX_1_5","sbom":{"bomFormat":"CycloneDX","specVersion":"1.5","version":1,"metadata":{"tools":{"components":[{"type":"application","name":42}]}},"components":[{"type":"library","name":"left-pad","version":"1.0.0","purl":"pkg:npm/left-pad@1.0.0"}]}}
2. Observe HTTP 200 and read the answered `sbom`: `metadata.tools.components[0].name` is still the number 42, in a document the same response re-stamps "bomFormat":"CycloneDX","specVersion":"1.5" (src/ops/scan_sbom.rs:2333-2340).
3. Submit the identical tool data in the deprecated form instead — "metadata":{"tools":[{"name":42}]} — and the call is refused HTTP 400 `Input SBOM failed validation: Invalid value for "name"` (src/ops/scan_sbom.rs:1075-1079 -> tool_component -> required_component_name; pinned by tests/all/scan_sbom_tool_entry_members.rs:171-211).
4. Repeat step 1 with "metadata":{"tools":{"components":"none"}} — HTTP 200, the string echoed at a member CycloneDX types an array — then with "metadata":{"tools":{"services":"none"}} — HTTP 400 `Invalid value for "services"` (src/ops/scan_sbom.rs:1067), showing two sibling members of one object decided by different rules.
5. Repeat step 1 with a nested assembly under the 1.5 tool component — "metadata":{"tools":{"components":[{"type":"application","name":"gen","components":{"name":"child"}}]}} — HTTP 200, whereas the same nesting under a 1.4 entry is refused `Invalid value for "components"` via validate_component_subtree (src/ops/scan_sbom.rs:2224-2226).
