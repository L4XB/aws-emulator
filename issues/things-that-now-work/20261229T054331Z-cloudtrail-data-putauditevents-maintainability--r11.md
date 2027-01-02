Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.cloudtraildata#CloudTrailDataService
Issue-Commit: 333c434ccdb0ab710a869caac29a65d04b541382

# The "a query parameter bound with no value carries nothing" rule is written twice in authorization.rs

_Filed: 2026-12-29T05:43:31Z_
_Operation: PutAuditEvents | Class: maintainability_

> _Note: this issue was identified against the code base at commit `333c434ccdb0ab710a869caac29a65d04b541382`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The authorization gate reads both of this operation's query-bound members (`channelArn` and `externalId`) off the request line, and each reader applies the SAME rule — "a parameter bound with no value carries nothing" — in its own copy: `bound_parameter(uri, <name>)?` followed by `(!value.is_empty()).then_some(value)`. `external_id_named`'s own doc claims it is not a second reading ("Read exactly as the channel reference is ([`channel_reference_named`])"), yet the code re-implements that reading instead of sharing it, so the claim holds only as long as the two copies happen to agree. The one place this service's readings of a bound value PART is exactly that emptiness rule — `channel_reference_bound` deliberately keeps `Some("")` while both of these drop it (authorization.rs:175-183) — so a change to how a value-less binding is treated has to be made in two places, and a change made in one silently splits the gate's reading of the two members. The fix is one helper (e.g. `bound_nonempty(uri, name)`) that both call, which changes no response and no existing test.

## Evidence

Copy 1 — services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/service/authorization.rs:170-173:
```
fn channel_reference_named(uri: &str) -> Option<String> {
    let reference = channel_reference_bound(uri)?;
    (!reference.is_empty()).then_some(reference)
}
```
Copy 2 — same file, authorization.rs:194-197, under a doc that states the two are ONE reading (authorization.rs:192-193: "Read exactly as the channel reference is ([`channel_reference_named`]), so the gate decides a policy's condition against the very value the handler holds that policy to."):
```
fn external_id_named(uri: &str) -> Option<String> {
    let supplied = bound_parameter(uri, EXTERNAL_ID_PARAMETER)?;
    (!supplied.is_empty()).then_some(supplied)
}
```
The shared half both copies already go through is `bound_parameter` (authorization.rs:201-204), which ends at `::service_common::bound_query_parameter` — the tree's one reader of a query-bound member, documented as returning "`Some("")` both for a pair bound with no value and for a bare key" (services/common/src/lib.rs:1902-1905). Only the emptiness verdict on top of it is written twice.

Test coverage that must stay green and unchanged: the channel copy is pinned by `the_resource_judged_is_the_bound_channel_reference` (services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/service/authorization.rs:764-827, including the rows that resolve to `ANY_CHANNEL`), and by the "a reference bound with no value" row of `a_channel_reference_is_answered_first_even_when_the_body_cannot_be_read` (tests/all/constraint_refusals.rs:769); the external-id copy is pinned by the external-id grant table in src/state/control_plane_seam.rs:815-840 (which drives both a carried and an absent `externalId`) and by tests/all/channel_arn_refusals.rs.

## Steps to Reproduce

1. Open services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/service/authorization.rs
2. Read `channel_reference_named` (lines 170-173) and `external_id_named` (lines 194-197): both call the shared `bound_parameter` and then re-apply the identical `(!value.is_empty()).then_some(value)` rule
3. Read the doc above `external_id_named` (lines 192-193), which asserts it is "Read exactly as the channel reference is" — a claim that depends on the two copies staying identical
4. Note that `channel_reference_bound` (lines 184-186) deliberately does NOT apply that rule, so the emptiness verdict is the one knob this service turns per member, and it exists twice
