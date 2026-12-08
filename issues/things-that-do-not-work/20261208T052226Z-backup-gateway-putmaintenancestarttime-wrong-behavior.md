Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Commit: 768b837936ae8511cfbd9cf6772d288b40417472

# PutMaintenanceStartTime takes the service-wide store guard before the two request-only gates its own comments say are settled "before the store is asked anything"

_Filed: 2026-12-08T05:22:26Z_
_Operation: PutMaintenanceStartTime | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `768b837936ae8511cfbd9cf6772d288b40417472`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`PutMaintenanceStartTime` is the only one of this crate's 22 ARN-resolving handlers that acquires the service-wide state guard (`state.lock()`) BEFORE the refusals that are decided from the request alone. Its handler locks the store first, and only then runs (a) the `DayOfWeek`/`DayOfMonth` mutual-exclusion body rule and (b) the shared resource-identifier gate `crate::state::resolve_resource_arn`.

That contradicts the handler's own comment two lines below the gate — "so it is settled before the store is asked anything" — and it contradicts the ordering every sibling keeps. The two other `Put*` handlers, which have exactly the same shape (one body rule, then the ARN gate, then one lookup-and-write under a guard), run both request-only gates BEFORE `state.lock()` and say so in their comments: "before the store is consulted at all". `crate::state`'s module doc states the rule once for the whole service: the region/resource-type question and the body rules are "decided from the REQUEST alone, so nothing this STORE holds may answer them".

The consequence is not a different response — the refusal bodies and statuses are identical, and the existing suites still pass — it is that a request this service is going to refuse on its body alone, or on an ARN segment alone, now serialises every other request of this service behind the one global mutex while that refusal is composed, where the two sibling put handlers hold nothing. It also makes the one handler whose guard is documented as spanning "the gate and the write" the odd one out against siblings whose guard spans only "the lookup and the write", so a maintainer reading the crate's single stated rule cannot tell from this file which scope is intended.

The fix is to move `let mut store = state.lock();` below the day-exclusion check and below `resolve_resource_arn`, so the guard spans the lookup and the write as it does in `put_bandwidth_rate_limit_schedule.rs` and `put_hypervisor_property_mappings.rs`. No response and no existing test changes.

## Evidence

The outlier — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/put_maintenance_start_time.rs:195-215`, the guard taken first and the body rule refused under it:
```
        // One guard spans the gate and the write, so the record the gate passed is the
        // record the window is written to.
        let mut store = state.lock();

        // `GatewayArn`'s length and pattern and the range of every time member are refused
        // by the boundary validator before `handle` runs, ... What the model cannot express is
        // that the two DAY members are alternatives ... and is refused before anything is written.
        if input.day_of_week.is_some() && input.day_of_month.is_some() {
            return Err(PutMaintenanceStartTimeErrorModeled::ValidationException(
```
and the same file's own claim about the gate it then runs INSIDE that guard — `src/ops/put_maintenance_start_time.rs:223-233`:
```
        // that condition) and NOTHING is written. Like the rule above it this is a fact of
        // the REQUEST — the ARN's own segments against the member and the region the
        // request was signed for — so it is settled before the store is asked anything, and
        // after the rule about the window's own members, ...
        crate::state::resolve_resource_arn(
            &input.gateway_arn,
            &[crate::state::MintedResource::Gateway],
            ctx.parts(),
            PutMaintenanceStartTimeErrorModeled::ValidationException,
        )?;
```

The sibling that keeps the ordering — `src/ops/put_bandwidth_rate_limit_schedule.rs:199-203` (body rule, stated as pre-store), with its body rule at `:212-226`, its gate at `:239-244`, and the guard only at `:251`:
```
        // ... A schedule
        // that fails that is refused as a fact of the REQUEST alone, before the store is
        // consulted at all, and nothing is written.
```
```
        // One guard spans the lookup and the write, so the record resolved is the record
        // the schedule is written to. ...
        let mut store = state.lock();            // :251
```

The other sibling — `src/ops/put_hypervisor_property_mappings.rs:224-225`, body rule at `:226-235`, gate at `:247-252`, guard at `:260`:
```
        // `crate::state::validate_tag_mappings` states and refuses, as `tag_map` does for
        // a request's `Tags`. It is a fact of the REQUEST, so it is answered before the
        // store is consulted at all and nothing is written.
```

The rule stated once for the whole service — `src/state.rs:112-115`:
```
//! ... Both questions
//! are decided from the REQUEST alone, so nothing this STORE holds may answer them: every
//! operation asks them before it resolves the ARN and before every precondition of its own
//! that is judged against a stored record ...
```

That PutMaintenanceStartTime is the sole outlier: `grep -n "resolve_resource_arn|state.lock()" src/ops/*.rs` puts `state.lock()` AFTER `resolve_resource_arn` in every handler that calls both — `get_gateway.rs:152/165`, `delete_gateway.rs:151/170`, `update_gateway_information.rs:157/174`, `update_gateway_software_now.rs:157/174`, `get_bandwidth_rate_limit_schedule.rs:166/183`, `put_bandwidth_rate_limit_schedule.rs:239/251`, `disassociate_gateway_from_server.rs:165/190`, `associate_gateway_to_server.rs:199/224`, `get_hypervisor.rs:153/166`, `update_hypervisor.rs:170/205`, `delete_hypervisor.rs:157/178`, `get_hypervisor_property_mappings.rs:161/178`, `put_hypervisor_property_mappings.rs:247/260`, `start_virtual_machines_metadata_sync.rs:214/234`, `tag_resource.rs:186/199`, `untag_resource.rs:166/179`, `list_tags_for_resource.rs:157/170`, `get_virtual_machine.rs:157/170`, `test_hypervisor_configuration.rs:194/216` — and BEFORE it only in `put_maintenance_start_time.rs:197/228`.

Test coverage of the behaviour that must not change: `tests/all/request_body_rules_precede_the_arn_gate.rs` (drives PutMaintenanceStartTime's day-exclusion rule against all four kinds of ARN beside it and asserts the whole-store snapshot is untouched), `tests/all/maintenance_start_time.rs`, `tests/all/regional_single_resource_scope.rs`, `tests/all/region_scope_is_an_arn_validation_fault.rs:221` (the PutMaintenanceStartTime row).

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/put_maintenance_start_time.rs` and read `handle` from :184: `service_state` at :184, then `let mut store = state.lock();` at :197, then the `DayOfWeek`/`DayOfMonth` refusal at :205-215, then `crate::state::resolve_resource_arn(..)` at :228 — both request-only gates run with the service-wide guard held.
2. Read the comment at :223-227 under which that gate sits: "so it is settled before the store is asked anything" — the guard over the store has already been taken at :197.
3. Open the sibling `src/ops/put_bandwidth_rate_limit_schedule.rs`: body rule at :212-226 and gate at :239-244 both precede `let mut store = state.lock();` at :251, with the comment at :199-203 stating the body rule is refused "before the store is consulted at all".
4. Open `src/ops/put_hypervisor_property_mappings.rs`: body rule at :226-235 and gate at :247-252 both precede `let mut store = state.lock();` at :260, with the comment at :224-225 saying the same.
5. Run `grep -n 'resolve_resource_arn\|state\.lock()' src/ops/*.rs` and compare the two line numbers per file: `put_maintenance_start_time.rs` is the only file where `state.lock()` (197) comes before `resolve_resource_arn` (228).
6. Read `src/state.rs:112-115`, the one place the rule is stated: both questions are "decided from the REQUEST alone, so nothing this STORE holds may answer them", asked "before it resolves the ARN" — i.e. before the store is involved at all.
7. Conclude the guard in `put_maintenance_start_time.rs` should be taken after the day-exclusion check and after `resolve_resource_arn`, spanning only the lookup and the write as every sibling's does; the responses and the suites above stay unchanged.
