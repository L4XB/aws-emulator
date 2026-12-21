Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.inspectorscan#InspectorScan
Issue-Commit: 35d1a8cc2768360f7f9e70f5b1f4951a15142c84

# The component-ceiling pass runs AFTER the whole component tree has already been walked and its carried refs retained, contradicting the guarantee the pass documents

_Filed: 2026-12-14T03:20:56Z_
_Operation: ScanSbom | Class: error-response_

> _Note: this issue was identified against the code base at commit `35d1a8cc2768360f7f9e70f5b1f4951a15142c84`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`collect_component_refs` is the first pass over the submitted `components[]` tree, and it documents an explicit ordering guarantee for the component ceiling: the limit is checked "as the count passes it" so that "a document declaring far more components than a scan accepts is not walked (and its refs not retained) before it is refused".

`parse_sbom` breaks that guarantee by the order it calls its own passes. `ReportRefs::carried_over(object)` runs at scan_sbom.rs:1657, BEFORE the first pass at scan_sbom.rs:1679. For the top-level `components` member `carried_over` calls `collect_carried_tree_refs`, which iterates every entry of the tree at every level (bounded only by `MAX_SBOM_DEPTH`, not by the component count) and retains, in a `BTreeSet`, every `bom-ref` string found under any member of any of those entries. So the whole oversized tree IS walked, and its carried refs ARE retained, before `MAX_COMPONENTS` is ever consulted — exactly what the quoted comment says does not happen.

There are two consequences, both of one cause:

1. Cost: a document declaring an arbitrary number of components is traversed in full (and its nested ref strings retained) before the ceiling refuses it, so the refusal costs what the caller submitted rather than "what the limit allows", which is the property the comment claims for it.
2. Which refusal the caller is answered: `carried_over` can itself refuse (`claim_carried_ref` -> `invalid(SbomDefect::InvalidValue("bom-ref"))`, scan_sbom.rs:1429-1435). So an over-ceiling document that also repeats a `bom-ref` at a carried-over site (a `pedigree`, a `vulnerabilities[]` node, a nested non-component object) is answered `Input SBOM failed validation: Invalid value for "bom-ref"` instead of the ceiling clause `Input SBOM failed validation: Max number of components exceeded (5000)` that the documented order would give it.

The crate already owns both passes and already orders the per-entry checks inside `collect_component_refs` so the count fires first (scan_sbom.rs:822-831); only the two top-level passes in `parse_sbom` are in the order the comment denies. This is not a new bound and not a new behaviour — it is the stated rule of an existing pass that the call site defeats.

## Evidence

The guarantee the pass documents — services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs:806-810:
```rust
/// The documented [`MAX_COMPONENTS`] limit is enforced HERE, as the count passes
/// it, rather than on the total afterwards: the refusal then costs what the
/// limit allows instead of what the caller submitted, so a document declaring
/// far more components than a scan accepts is not walked (and its refs not
/// retained) before it is refused.
```
and the pass itself, where the count is indeed checked before the entry's own ref — scan_sbom.rs:820-831:
```rust
    for entry in entries {
        let object = component_object(entry)?;
        *counted += 1;
        if *counted > MAX_COMPONENTS {
            return Err(invalid(SbomDefect::TooManyComponents(MAX_COMPONENTS)));
        }
        if let Some(submitted) = submitted_bom_ref(object)? {
```

The call site that defeats it — scan_sbom.rs:1651-1679 (`parse_sbom`), where the carried-ref walk is line 1657 and the counting pass is line 1679:
```rust
    let mut refs = ReportRefs::carried_over(object)?;        // 1657

    let Some(components) = submitted_components(object)? else {   // 1662
        ...
    };

    // Count the WHOLE tree against the documented limit, not just the top
    // level: a nested assembly's components are scanned, so they count. The
    // limit is enforced inside the walk, as the count passes it.
    ...
    collect_component_refs(components, 0, &mut submitted_refs, &mut total)?;   // 1679
```

That earlier walk covers the entire component tree — scan_sbom.rs:1312-1320 (`ReportRefs::carried_over`):
```rust
        for (member, value) in document {
            if member.as_str() == "components" {
                collect_carried_tree_refs(value, 0, &mut used)?;
            } else {
                collect_carried_refs(value, 0, &mut used)?;
            }
        }
```
and scan_sbom.rs:1456-1472 (`collect_carried_tree_refs`), which iterates EVERY entry and descends every member of it, with no component count in sight:
```rust
    for entry in entries {
        let Some(object) = entry.as_object() else {
            collect_carried_refs(entry, depth + 1, into)?;
            continue;
        };
        for (member, value) in object {
            match member.as_str() {
                // Re-assigned by this scan, so it reserves nothing.
                "bom-ref" => {}
                "components" => collect_carried_tree_refs(value, depth + 1, into)?,
                _ => collect_carried_refs(value, depth + 1, into)?,
            }
        }
    }
```
and the refusal that walk can answer first — scan_sbom.rs:1429-1435 (`claim_carried_ref`):
```rust
fn claim_carried_ref(carried: &str, into: &mut BTreeSet<String>) -> Result<(), ScanSbomError> {
    if into.insert(carried.to_string()) {
        return Ok(());
    }
    // CycloneDX requires `bom-ref` to be unique within a document, so a repeat
    // is not a value that member can hold.
    Err(invalid(SbomDefect::InvalidValue("bom-ref")))
```

Test coverage: the ceiling is pinned only for documents whose sole defect is the count — tests/all/scan_sbom_refusal_member_set.rs:246-261 (`"one component more than a scan accepts"` and `"an assembly whose tree is one component over the ceiling"`, both built from `many_components(COMPONENT_LIMIT + 1)` where `const COMPONENT_LIMIT: usize = 5000;` at :47) and the carried-ref refusal only for documents that are within the ceiling (tests/all/scan_carried_ref_collisions.rs, tests/all/scan_report_ref_uniqueness.rs). No test submits a document that is BOTH over the ceiling and carries a repeated ref, and no test or comment states a reason for walking the tree before the count check — the only statement about the order is the one quoted above, which says the opposite.

## Steps to Reproduce

1. Read services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs:806-810: the first pass documents that a document declaring far more components than a scan accepts "is not walked (and its refs not retained) before it is refused".
2. Read `parse_sbom` at scan_sbom.rs:1657 and :1679: `ReportRefs::carried_over(object)?` (which walks the whole `components` tree through `collect_carried_tree_refs`, scan_sbom.rs:1456-1472, retaining every carried `bom-ref` it finds) runs BEFORE `collect_component_refs(...)`, the pass that enforces `MAX_COMPONENTS`.
3. POST /scan/sbom with a CycloneDX 1.5 document carrying 5001 components (as tests/all/scan_sbom_refusal_member_set.rs:246-250 builds with `many_components(COMPONENT_LIMIT + 1)`): the whole 5001-entry tree and every value nested under it is traversed by the line-1657 walk before the line-1679 pass refuses it.
4. POST the same 5001-component document with two of its components each carrying the SAME ref at a carried-over site, e.g. `"pedigree": {"ancestors": [{"type": "library", "name": "a", "bom-ref": "shared"}]}` on both: the response is HTTP 400 `Input SBOM failed validation: Invalid value for "bom-ref"` (from claim_carried_ref, scan_sbom.rs:1435) rather than `Input SBOM failed validation: Max number of components exceeded (5000)` (scan_sbom.rs:824), i.e. the ceiling pass the comment says runs first is reached only after the tree walk has already refused the document.
