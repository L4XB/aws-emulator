Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 48e9197cd85d251ab99b6636b37699d4024f04db

# ScanSbom mints comp-N bom-refs without checking the bom-refs it carries over, so one report can name two components by one ref

_Filed: 2026-12-07T17:55:23Z_
_Operation: ScanSbom | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `48e9197cd85d251ab99b6636b37699d4024f04db`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ScanSbom` enforces CycloneDX's document-wide `bom-ref` uniqueness on INPUT — a document whose two `components[]` entries share one ref is refused with HTTP 400 `ValidationException` — but it does not hold that invariant for the report it EMITS.

The scan re-identifies every scanned component with a ref it mints itself (`comp-1`, `comp-2`, …) and claims that "one ref names exactly one component of the report". It then builds the report by cloning the submitted document, so every OTHER `bom-ref` in that document is carried over verbatim and never compared against the refs just minted:

* `metadata.component` (the CycloneDX component the BOM is about) arrives through `let mut report = submitted.clone();` / the `metadata` clone and is re-inserted untouched;
* `metadata.tools.components[]` arrives the same way in the 1.5 object form, and in the deprecated 1.4 array form `tool_component` copies EVERY member of the entry (including `bom-ref`) into the component it builds;
* submitted `vulnerabilities[]` nodes are appended to, not replaced, so their `bom-ref` values survive beside the nodes this scan appends.

Two reachable consequences, both on input the model allows (`sbom` is an unconstrained Smithy `document`):

1. A document whose `metadata.component["bom-ref"]` (or a tool component's) is the string `comp-1` is answered HTTP 200 with a report in which TWO components carry `bom-ref: "comp-1"` — and the finding's `affects[].ref` (`"affects": [ { "ref": finding.component.bom_ref } ]`) now names both. That is exactly the ambiguity the input refusal exists to prevent ("left alone a submitted document could name two different components by one ref, which is ambiguous").
2. Feeding a previous report back in (the natural re-scan workflow for an `@idempotent` operation) duplicates vulnerability refs: the appended node's ref is `format!("vuln:{}:{}", advisory.cve_id, finding.component.bom_ref)`, which is byte-identical to the node already in the submitted `vulnerabilities[]`, so the answered document carries two entries with one `bom-ref`.

The data needed for the check is already collected and then discarded: `parse_sbom` builds `submitted_refs` purely for the input uniqueness test and drops it without consulting it when refs are minted.

## Evidence

The rule the crate states and enforces on input — `src/ops/scan_sbom.rs:785-788`:

    /// CycloneDX requires `bom-ref` to be unique within a document, so a repeat is
    /// refused — left alone a submitted document could name two different
    /// components by one ref, which is ambiguous however the report re-identifies
    /// them.

and the refusal itself, `src/ops/scan_sbom.rs:810-815`:

    if let Some(submitted) = submitted_bom_ref(object)? {
        if !submitted_refs.insert(submitted.to_string()) {
            // CycloneDX requires `bom-ref` to be unique within a document,
            // so a repeat is not a value that member can hold.
            return Err(invalid(SbomDefect::InvalidValue("bom-ref")));

pinned end-to-end by `tests/all/scan_sbom_refusal_member_set.rs:218-225` (case "two components sharing one bom-ref" → 400, `Invalid value for "bom-ref"`), and restated by the test fixtures themselves, `tests/all/scan_sbom_array_members.rs:31-33`: "`nth` distinguishes entries of one array: CycloneDX requires a document's `bom-ref` values to be unique."

The claim the emitting side makes — `src/ops/scan_sbom.rs:1146-1148`:

    /// parents before children, and `next_ref` counts across the whole tree so one
    /// ref names exactly one component of the report.

The code that breaks it. Refs are minted with no reference to what the document already carries, `src/ops/scan_sbom.rs:1230-1231`:

    *next_ref += 1;
    let bom_ref = format!("{COMPONENT_REF_PREFIX}{next_ref}");

(`COMPONENT_REF_PREFIX` is `"comp-"`, `src/ops/scan_sbom.rs:366`), while the set of submitted refs is collected and then dropped unused, `src/ops/scan_sbom.rs:1307-1313`:

    let mut submitted_refs = BTreeSet::new();
    let mut total = 0usize;
    collect_component_refs(components, 0, &mut submitted_refs, &mut total)?;

    let mut resolved = Vec::with_capacity(total);
    let mut next_ref = 0usize;
    let normalized = resolve_component_tree(components, 0, &mut next_ref, &mut resolved)?;

Everything else in the document — including every other `bom-ref` — is carried over verbatim, `src/ops/scan_sbom.rs:1992` (`let mut report = submitted.clone();`) and `src/ops/scan_sbom.rs:2040-2043`:

    let mut metadata = match submitted_metadata(&report)? {
        Some(existing) => existing.clone(),
        None => Map::new(),
    };

and for a 1.4 tool entry, `src/ops/scan_sbom.rs:1892-1897`:

    for (member, value) in object {
        if member.as_str() == "vendor" {
            continue;
        }
        component.insert(member.clone(), value.clone());
    }

The ref the finding points at, `src/ops/scan_sbom.rs:1797`: `"affects": [ { "ref": finding.component.bom_ref } ],` and the vulnerability node's own ref, `src/ops/scan_sbom.rs:1788`: `"bom-ref": format!("vuln:{}:{}", advisory.cve_id, finding.component.bom_ref),` appended to the submitted array at `src/ops/scan_sbom.rs:2092-2097`:

    let mut vulnerabilities = match submitted_vulnerabilities(&report)? {
        Some(existing) => existing.clone(),
        None => Vec::new(),
    };
    vulnerabilities.extend(findings.iter().map(cyclonedx_vulnerability));

No test covers a carried-over ref colliding with a minted one: `tests/all/scan_report_links.rs:101-107` submits a `components[]` entry whose `bom-ref` is already `"comp-1"` (which is simply overwritten), and `tests/all/scan_sbom_array_members.rs:54-60` gives submitted vulnerability nodes refs (`vuln-submitted-N`) that cannot collide with the `vuln:<cve>:<comp-ref>` form the scan mints.

## Steps to Reproduce

1. POST /scan/sbom with `outputFormat: "CYCLONE_DX_1_5"` and `sbom` = `{"bomFormat":"CycloneDX","specVersion":"1.5","version":1,"metadata":{"component":{"type":"application","name":"app","bom-ref":"comp-1"}},"components":[{"type":"library","name":"lodash","version":"4.17.20","purl":"pkg:npm/lodash@4.17.20"}]}`.
2. Observe HTTP 200. In the answered document, `components[0]["bom-ref"]` is the minted `"comp-1"` and `metadata.component["bom-ref"]` is the carried-over `"comp-1"`: two components of one CycloneDX document share one ref, and `vulnerabilities[0].affects[0].ref == "comp-1"` no longer names exactly one component.
3. Contrast with the input rule: put those two refs inside `components[]` instead (two entries with `"bom-ref":"same"`) and the same endpoint answers HTTP 400 `ValidationException` with `Input SBOM failed validation: Invalid value for "bom-ref"` (tests/all/scan_sbom_refusal_member_set.rs:218-225).
4. Second symptom: take the `sbom` document answered by a scan of a vulnerable component and POST it back as the `sbom` of a new `CYCLONE_DX_1_5` scan. The response's `vulnerabilities[]` carries the caller's node and the freshly appended node with the identical `bom-ref` (`"vuln:CVE-2021-23337:comp-1"`).
