Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.inspectorscan#InspectorScan
Issue-Commit: 7f2de553c527acc975b84ab669339da449de63d8

# A non-string `bom-ref` at a site the report keeps verbatim is neither refused nor checked for uniqueness, so the answered BOM can name two elements by one ref

_Filed: 2026-12-21T03:46:06Z_
_Operation: ScanSbom | Class: validation_

> _Note: this issue was identified against the code base at commit `7f2de553c527acc975b84ab669339da449de63d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ScanSbom` applies two rules to `bom-ref`: (1) the member must carry the STRING CycloneDX types it as — enforced at every site the crate reads a component from (`submitted_bom_ref` for a `components[]` entry, `validate_component_members` for `metadata.component`, for a 1.5 `metadata.tools.components[]` entry and for a deprecated 1.4 `metadata.tools[]` entry) — and (2) one ref names exactly one element of the ANSWERED document, enforced for the carried-over sites by `claim_carried_ref`.

Both rules are skipped for a `bom-ref` of any non-string JSON type sitting at a site the report keeps VERBATIM but reads no component off: a submitted `vulnerabilities[]` node, a `services[]` entry, a component's `pedigree.ancestors[]`, etc. `ReportRefs::carried_over` walks those sites through `collect_carried_refs`, which only claims the value when `member_value.as_str()` yields `Some` (src/ops/scan_sbom.rs:1680-1684). A `"bom-ref": 5` is therefore read as nothing at all: the document is accepted with HTTP 200 and `cyclonedx_report` copies both sites through unchanged (`let mut report = submitted.clone();`), so the answered document — which the same response re-stamps `"bomFormat":"CycloneDX","specVersion":"1.5"` — names two of its elements by the same `bom-ref` value.

That is exactly the escape the crate's own accessor documentation says must not happen ("an unreadable `bom-ref` would escape the uniqueness rule the specification states for it"), and exactly the ambiguity the FIXED issue 20261208T205629Z closed for the STRING spelling at those same sites. The type of the value decides whether either rule applies: `"bom-ref": "dup"` twice at two kept sites is refused HTTP 400, while `"bom-ref": 5` twice at the same two sites answers 200. The crate already owns both halves of the rule (`submitted_string` and `claim_carried_ref`) and applies them at the neighbouring component sites; only this walk drops them.

## Evidence

The walk over the sites the report keeps verbatim claims only a STRING — services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs:1678-1686:
```
        Value::Object(members) => {
            for (member, member_value) in members {
                if member.as_str() == "bom-ref" {
                    if let Some(carried) = member_value.as_str() {
                        claim_carried_ref(carried, into)?;
                    }
                }
                collect_carried_refs(member_value, depth + 1, into)?;
```
so a `bom-ref` of any other JSON type is neither claimed nor refused.

The SAME member at every component site is refused for carrying another type — src/ops/scan_sbom.rs:1287-1295:
```
fn submitted_bom_ref(object: &Map<String, Value>) -> Result<Option<&str>, ScanSbomError> {
    let Some(submitted) = submitted_string(object, "bom-ref")?.filter(|r| !r.is_empty()) else {
        return Ok(None);
    };
```
and src/ops/scan_sbom.rs:1431-1434:
```
    let _bom_ref = match site {
        ComponentSite::ArrayEntry => submitted_bom_ref(object)?,
        ComponentSite::Single => submitted_string(object, "bom-ref")?,
    };
```

The crate's own stated reason for that type rule — src/ops/scan_sbom.rs:1155-1159 (`submitted_string`):
```
/// would be answered 200 — reported clean, or annotated as having no supported rules —
/// and an unreadable `bom-ref` would escape the uniqueness rule the
/// specification states for it.
```

The invariant the handler claims for the ANSWER — src/ops/scan_sbom.rs:33-40:
```
//! Those assigned refs hold the uniqueness rule CycloneDX states for the
//! member, on the ANSWER as well as on the input: a document is refused for
//! naming two components by one ref ([`collect_component_refs`]) and for naming
//! two of the elements the report KEEPS by one ref ([`ReportRefs::carried_over`],
//! which the report cannot rename)
```
and the carried-over sites it names — src/ops/scan_sbom.rs:1569-1572: "while every OTHER ref the document carries (`metadata.component`, a tool component, a submitted `vulnerabilities[]` node, a component's `pedigree`, a service, …) is carried over into the report and therefore does."

Test coverage, both sides of the hole:
* tests/all/scan_carried_ref_collisions.rs:190-202 pins the STRING case at two kept sites as refused 400 (`{ "bom-ref": "vuln", "id": "CVE-1999-0001" }` twice under `vulnerabilities`); every row of `colliding_cases()` and of the accepted table (lines 294-356) uses string refs only — no row sends a non-string ref at a kept site.
* tests/all/scan_sbom_refusals.rs:954-968 pins the non-string case for `components[]` entries as refused, with the stated reason "Two components whose refs are both unreadable: the uniqueness rule cannot be applied to a ref that is not a string, so the member is refused first." — the same reasoning the kept sites get no check from.
* tests/all/scan_sbom_refusals.rs:838-840 restates it: "and an unreadable `bom-ref` escapes the uniqueness rule the specification states for it."

## Steps to Reproduce

1. POST /scan/sbom with {"outputFormat":"CYCLONE_DX_1_5","sbom":{"bomFormat":"CycloneDX","specVersion":"1.5","version":1,"vulnerabilities":[{"bom-ref":5,"id":"CVE-1999-0001"},{"bom-ref":5,"id":"CVE-1999-0002"}],"components":[{"type":"library","name":"lodash","version":"4.17.20","purl":"pkg:npm/lodash@4.17.20"}]}}
2. Observe HTTP 200: `collect_carried_refs` (src/ops/scan_sbom.rs:1680-1684) saw `member_value.as_str() == None` for both nodes, so `claim_carried_ref` was never called and nothing refused the document.
3. Read the answered `sbom`: both `vulnerabilities[0].bom-ref` and `vulnerabilities[1].bom-ref` are 5 — one ref naming two elements of a document the same response re-stamps as "bomFormat":"CycloneDX","specVersion":"1.5" (src/ops/scan_sbom.rs:2697-2704).
4. Send the identical document with "bom-ref":"5" (a string) at both nodes: the call is refused HTTP 400 `Input SBOM failed validation: Invalid value for "bom-ref"` (src/ops/scan_sbom.rs:1700-1707; pinned by tests/all/scan_carried_ref_collisions.rs:190-202). The JSON type of the value is the only difference.
5. Send the same non-string ref at a `components[]` entry instead ({"components":[{"type":"library","name":"lodash","version":"4.17.20","purl":"pkg:npm/lodash@4.17.20","bom-ref":5}]}): refused HTTP 400 `Invalid value for "bom-ref"` (src/ops/scan_sbom.rs:1287-1295, pinned by tests/all/scan_sbom_refusals.rs:914-927) — so the member's type rule holds everywhere except the kept sites.
6. Repeat step 1 with the collision at other kept sites — two `metadata.tools.services[]` entries both carrying "bom-ref":5, or a component's `pedigree.ancestors[0].bom-ref` and `metadata.component`-sibling site both 5 — and the same 200-with-duplicate-ref follows, since all of them reach the answer through `collect_carried_refs`.
