Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.inspectorscan#InspectorScan
Issue-Commit: 4ef4b0f39b58d217007977388fcb971fb2b4e8c4

# The `properties` member's JSON-type rule is implemented twice — the `submitted_array` accessor and an inline match in `annotate_skipped_components`

_Filed: 2026-12-16T06:22:10Z_
_Operation: ScanSbom | Class: maintainability_

> _Note: this issue was identified against the code base at commit `4ef4b0f39b58d217007977388fcb971fb2b4e8c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate states exactly one rule for what a CycloneDX `properties` member may hold: absent or `null` means no value, an array is the value, anything else refuses the document with `InvalidValue("properties")`. That rule lives in `submitted_array`, reached for this member through `submitted_properties`, and `submitted_properties`' own doc says it exists so that ONE rule reads the member at both sites the report appends to it.

`annotate_skipped_components` — one of the two sites that doc names — does not use the accessor. It re-implements the same three-way branch inline over `object.get_mut("properties")`, including the same `None | Some(Value::Null)` absent-reading and the same `invalid(SbomDefect::InvalidValue("properties"))` refusal class and member name. The two copies can therefore drift: a change to what the member may hold, or to the refusal class/member name it is refused with, applied in `submitted_array` would silently leave the writing site deciding the member by the old rule, which is precisely the drift the accessor was introduced to prevent (and the drift several already-fixed issues in this crate were about).

The fix keeps every response and every existing test unchanged: have `annotate_skipped_components` take the type decision from `submitted_properties(object)?` (or an equivalent single-rule accessor) before it reaches for the mutable handle, instead of restating the branch.

## Evidence

The rule, stated once:
- `services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs:910-919`:
```
fn submitted_array<'o>(
    object: &'o Map<String, Value>,
    member: &'static str,
) -> Result<Option<&'o Vec<Value>>, ScanSbomError> {
    match object.get(member) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(values)) => Ok(Some(values)),
        Some(_) => Err(invalid(SbomDefect::InvalidValue(member))),
    }
}
```
- reached for this member by `src/ops/scan_sbom.rs:890-894`:
```
fn submitted_properties(
    object: &Map<String, Value>,
) -> Result<Option<&Vec<Value>>, ScanSbomError> {
    submitted_array(object, "properties")
}
```
- whose doc (`src/ops/scan_sbom.rs:883-889`) names the two sites it is the one rule for: "CycloneDX declares `properties` an array of name/value pairs at BOTH sites, and the report APPENDS the scan's own entries to it ([`annotate_skipped_components`] and the summary in [`cyclonedx_report`]), so one rule reads it for both".

The second copy, in the very site that doc names:
- `src/ops/scan_sbom.rs:2378-2386`:
```
            match object.get_mut("properties") {
                Some(Value::Array(list)) => list.push(property),
                // The component carries no `properties` at all, so the
                // annotation is its first one.
                None | Some(Value::Null) => {
                    object.insert("properties".to_string(), json!([property]));
                }
                Some(_) => return Err(invalid(SbomDefect::InvalidValue("properties"))),
            }
```
- and its own doc admits the duplication is deliberate rather than delegated (`src/ops/scan_sbom.rs:2345-2350`): "a `properties` of any other type was refused when the document was validated ([`submitted_properties`]), and is refused here too rather than overwritten, so the rule holds at the site that writes as well as at the site that checks."

The other append site does delegate, which is what makes this copy the odd one out — `src/ops/scan_sbom.rs:2511-2514`:
```
    let mut properties = match submitted_properties(&metadata)? {
        Some(existing) => existing.clone(),
        None => Vec::new(),
    };
```

Existing test coverage of both copies (responses must stay byte-identical):
- `tests/all/scan_sbom_array_members.rs:158-169` — a component's `properties` and `metadata.properties` of the wrong type refused with member `"properties"`, and the well-typed value echoed at `/sbom/components/0/properties` and `/sbom/metadata/properties`.
- `tests/all/scan_sbom_refusals.rs:565-579, 641-666, 729-741, 785-798` — `metadata.properties` and a component's (and a nested component's) `properties` as object/string/number/boolean refused, and as array/empty array/null accepted.
- `tests/all/scan_report_annotations.rs:524-537, 554-572, 899-995` — the `amazon:inspector:sbom_scanner:info` annotation appended to a skipped component's submitted `properties` (including the null and nested-component cases) and the summary appended to `metadata.properties`.
- `tests/all/scan_skip_reasons.rs:368-374` and `tests/all/scan_package_coordinates.rs:381-386` — the annotation read back off `components[*].properties`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs` and read `submitted_array` (lines 910-919) and `submitted_properties` (lines 890-894): absent-or-null => no value, array => value, anything else => `invalid(SbomDefect::InvalidValue(member))`.
2. Read `annotate_skipped_components` (lines 2353-2393): the same three-way branch is written out again at lines 2378-2386 over `object.get_mut("properties")`, with the same absent-reading of `null` and the same refusal class and member string.
3. Note that `submitted_properties`' doc (lines 883-889) names `annotate_skipped_components` as one of the two sites it is the ONE rule for, and that the other named site (`cyclonedx_report`, lines 2511-2514) does call the accessor — so the rule is held in two places and the copies can drift.
4. Change `submitted_array`'s accepted type set or its refusal class and observe that the annotation site keeps deciding `properties` by the old rule.
