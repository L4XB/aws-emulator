Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 8e5b8ed202cfe92a23f0b851a2e38c72a9455d35

# The `metadata.tools` entry-object rule is implemented twice (submitted_tools and tool_component), so the two copies can drift

_Filed: 2026-12-07T16:26:34Z_
_Operation: ScanSbom | Class: maintainability_

> _Note: this issue was identified against the code base at commit `8e5b8ed202cfe92a23f0b851a2e38c72a9455d35`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

One rule — "an entry of the deprecated 1.4 `metadata.tools` array that is not a JSON object is refused with `Invalid value for \"tools\"`" — is decided in two places in this crate's own code.

`submitted_tools` decides it for the whole member: it only yields `SubmittedTools::Entries` when EVERY entry is an object, and refuses the member otherwise. `tool_component` then re-decides the same thing for each entry it is handed, with `Value::as_object()` and the identical refusal clause.

The second copy can never be the one that answers: both call sites of `tool_component` (`validate_report_members`'s `SubmittedTools::Entries(entries)` arm and `cyclonedx_report`'s `SubmittedTools::Entries(entries)` arm) obtain their entries exclusively from that variant, which `submitted_tools` already gated. So the entry-type rule exists twice, and the copies can drift: changing one of them (reading a `null` entry as absent, refusing it under a different `SbomDefect`, or naming a different member in the clause) silently changes nothing or everything depending on which site is reached first. It also forces `tool_component` to take `&Value` instead of the `&Map<String, Value>` every other member accessor in this file takes (`submitted_string`, `submitted_array`, `submitted_component_type`, `required_component_name`), which is why the second check exists at all.

This is the one member whose entry-type rule is held twice; the crate states the opposite convention everywhere else ("ONE accessor for the ONE rule this member is read by", `submitted_components` delegating to `submitted_array`). A fix — have `submitted_tools` hand back the entries already typed as objects (or drop the redundant check) and let `tool_component` take the map — leaves every response byte and every existing test unchanged.

## Evidence

Copy 1 — the member-level rule, services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs:925-934:
```rust
fn submitted_tools(metadata: &Map<String, Value>) -> Result<SubmittedTools<'_>, ScanSbomError> {
    match metadata.get("tools") {
        None | Some(Value::Null) => Ok(SubmittedTools::Absent),
        Some(Value::Object(tools)) => Ok(SubmittedTools::Object(tools)),
        Some(Value::Array(entries)) if entries.iter().all(Value::is_object) => {
            Ok(SubmittedTools::Entries(entries))
        }
        Some(_) => Err(invalid(SbomDefect::InvalidValue("tools"))),
    }
}
```
Its own doc states the rule it owns (scan_sbom.rs:919-921): "An ENTRY of the array form is a tool object; one of another type names no tool, and [`tool_component`] reads a member off it with none to read, so it would be reported as a tool component carrying nothing the caller sent."

Copy 2 — the same rule again, scan_sbom.rs:1873-1876:
```rust
fn tool_component(entry: &Value) -> Result<Value, ScanSbomError> {
    let object = entry
        .as_object()
        .ok_or_else(|| invalid(SbomDefect::InvalidValue("tools")))?;
```

The only two callers both come out of the already-gated variant:
- scan_sbom.rs:1061-1065: `SubmittedTools::Entries(entries) => { for entry in entries { let _component = tool_component(entry)?; } }`
- scan_sbom.rs:2055-2067: `SubmittedTools::Entries(entries) => { ... entries.iter().map(tool_component).collect::<Result<Vec<Value>, ScanSbomError>>()? ... }`

The crate's stated one-rule-one-site convention, which this member alone breaks — scan_sbom.rs:1095-1097: "ONE accessor for the ONE rule this member is read by, at both sites a component of the report is built"; scan_sbom.rs:828-830: "The array rule itself lives in [`submitted_array`], which this accessor delegates to, so `components` is read by the one rule every other array member of a submitted document is read by and the two cannot drift apart."

Tests that pin the behaviour the fix must not change (they all take the `submitted_tools` path, so the `tool_component` copy is never exercised):
- tests/all/scan_sbom_refusals.rs:598-610 — "a metadata.tools array of strings" and "a metadata.tools array mixing a tool object and a string", both expecting `member: "tools"`.
- tests/all/scan_sbom_tool_entry_members.rs:171-211 and :367-407 — the per-member refusals and the carry-over of well-typed entries.

## Steps to Reproduce

1. Open services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs and read `submitted_tools` (lines 925-934): the array form is accepted only when `entries.iter().all(Value::is_object)`, and anything else is refused with `invalid(SbomDefect::InvalidValue("tools"))`.
2. Read `tool_component` (lines 1873-1876): it re-tests the same entry with `entry.as_object()` and refuses with the identical `invalid(SbomDefect::InvalidValue("tools"))`.
3. Follow the only two callers of `tool_component` (lines 1061-1065 and 2055-2067): both iterate `SubmittedTools::Entries(entries)`, the variant `submitted_tools` constructs only after its own all-objects guard — so the check inside `tool_component` is a second copy of the rule that never answers.
4. Run the suites that cover the member (tests/all/scan_sbom_refusals.rs rows "a metadata.tools array of strings" / "a metadata.tools array mixing a tool object and a string", and tests/all/scan_sbom_tool_entry_members.rs): every row is answered by the guard in `submitted_tools`, confirming the second copy is unexercised and that removing it changes no response.
