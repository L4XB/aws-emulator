Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.evs#AmazonElasticVMwareService
Issue-Commit: 413de3c79c4224ba21afd4b55ecf7cf0afd1ddd7

# The "this host entry names BOTH placement mechanisms" predicate is open-coded three times, although the refusal it produces is single-homed

_Filed: 2026-12-20T02:07:04Z_
_Operation: CreateEnvironment | Class: maintainability_

> _Note: this issue was identified against the code base at commit `413de3c79c4224ba21afd4b55ecf7cf0afd1ddd7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::placement_conflict_failure` single-homes the REFUSAL for a `HostInfoForCreate` that names `dedicatedHostId` and `placementGroupId` together, and its own doc claims every operation that accepts a `HostInfoForCreate` "refuses the pair through this one helper". The PREDICATE that detects the pair, however, is open-coded three separate times in this crate — twice inside `create_environment.rs` and once in `create_environment_host.rs` — so the three copies can drift: a change to what counts as "both mechanisms named" (for example a third placement member, or a reading that treats an empty-string id as absent) has to be made in three places, and a copy missed in `create_environment.rs:553` would silently resolve EC2 placement references for an entry the sibling copy at `create_environment.rs:1276` already refused, which is exactly the double-refusal the comment above that filter says it exists to prevent ("An entry that names BOTH is already refused for that by `host_failures` … so neither kind has a reference resolved"). A fourth, equivalent reading of the same pair lives in `placement_mechanism` (`create_environment.rs:1307-1314`), whose `_ => None` arm is the same condition spelled as a match.

The fix is to state the predicate once beside the refusal it feeds — a `names_both_placement_mechanisms(host: &HostInfoForCreate) -> bool` next to `placement_conflict_failure` in `state.rs` — and call it from all three sites. Every response and every existing test stays byte-identical: the three copies compute the same boolean today.

## Evidence

The refusal is deliberately single-homed, and the state module says so:

services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state.rs:511-516
```
/// Every operation that accepts a `HostInfoForCreate` refuses the pair through this one
/// helper, at both scopes: `CreateEnvironment` per `hosts` entry and again across its
/// entries, and `CreateEnvironmentHost` for its single `host`, where the two scopes
/// coincide. ...
pub fn placement_conflict_failure(member: &str) -> crate::ops::types::ValidationExceptionField {
```

Copy 1 — services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/create_environment.rs:1272-1277
```
fn host_failures(hosts: &[HostInfoForCreate]) -> Vec<ValidationExceptionField> {
    hosts
        .iter()
        .enumerate()
        .filter(|(_, host)| host.dedicated_host_id.is_some() && host.placement_group_id.is_some())
        .map(|(index, _)| crate::state::placement_conflict_failure(&format!("hosts[{index}]")))
```

Copy 2 — services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/create_environment.rs:552-553
```
                .filter(|(index, (host, _))| {
                    !(host.dedicated_host_id.is_some() && host.placement_group_id.is_some())
```

Copy 3 — services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/create_environment_host.rs:311-315
```
        let placement_conflict =
            input.host.dedicated_host_id.is_some() && input.host.placement_group_id.is_some();
        if placement_conflict {
            failures.push(crate::state::placement_conflict_failure("host"));
        }
```

Fourth, equivalent reading — services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/create_environment.rs:1306-1314
```
fn placement_mechanism(host: &HostInfoForCreate) -> Option<PlacementMechanism> {
    match (
        host.placement_group_id.is_some(),
        host.dedicated_host_id.is_some(),
    ) {
        (true, false) => Some(PlacementMechanism::PlacementGroup),
        (false, true) => Some(PlacementMechanism::DedicatedHost),
        _ => None,
    }
}
```

Test coverage that pins the behaviour the consolidation must leave unchanged:
- services/service-com-amazonaws-evs-amazonelasticvmwareservice/tests/all/create_environment_placement_mechanism_scope.rs
- services/service-com-amazonaws-evs-amazonelasticvmwareservice/tests/all/create_environment_validation.rs
- services/service-com-amazonaws-evs-amazonelasticvmwareservice/tests/all/host_placement_references.rs
- services/service-com-amazonaws-evs-amazonelasticvmwareservice/tests/all/self_deployed_host_placement_inertness.rs
- services/service-com-amazonaws-evs-amazonelasticvmwareservice/tests/all/host_placement_group_strategy.rs

## Steps to Reproduce

1. Open services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state.rs and read the doc on `placement_conflict_failure` (lines 504-521): the refusal for a host naming both `dedicatedHostId` and `placementGroupId` is stated once, for every operation that accepts a `HostInfoForCreate`.
2. grep -n "dedicated_host_id.is_some" services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/*.rs — three independent spellings of the same predicate come back: create_environment.rs:553, create_environment.rs:1276, create_environment.rs:1308 and create_environment_host.rs:312.
3. Observe that each site recomputes `dedicated_host_id.is_some() && placement_group_id.is_some()` itself; no helper beside `placement_conflict_failure` states it, so the copies are free to drift from one another and from the `placement_mechanism` match that encodes the same case.
4. Consolidate: add `names_both_placement_mechanisms(host: &HostInfoForCreate) -> bool` to state.rs beside `placement_conflict_failure`, call it from all four sites, and re-run `cargo test -p service-com-amazonaws-evs-amazonelasticvmwareservice` — create_environment_placement_mechanism_scope.rs, create_environment_validation.rs, host_placement_references.rs and self_deployed_host_placement_inertness.rs must all still pass unchanged.
