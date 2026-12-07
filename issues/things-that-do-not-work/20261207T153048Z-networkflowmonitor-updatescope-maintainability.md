Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: f3ec1f6eb7ad4f1cc706d86b3d440f44feb66975

# The add/remove set-merge rule is implemented twice in state.rs (resource lists and scope targets)

_Filed: 2026-12-07T15:30:47Z_
_Operation: UpdateScope | Class: maintainability_

> _Note: this issue was identified against the code base at commit `f3ec1f6eb7ad4f1cc706d86b3d440f44feb66975`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state.rs` carries two copies of the same three-step rule — build the identity set of the removals, keep the stored entries it does not name, then append the additions whose identity is not already present — one generic over `MonitorResource` (monitor lists, performance-monitor targets) and one hand-written for `TargetResource` (scope targets). The overlap check and the list comparison are duplicated the same way. The only difference is the identity tuple's arity (2 members vs 3), so one implementation parameterised by an associated key type would serve both and the copies could not drift apart (today a fix to the merge order or the dedupe rule has to be made twice). Responses and existing tests stay unchanged.

## Evidence

Copy 1, src/state.rs:749-767:
```
fn merged_resources<T: MonitorResource + Clone>(stored: &[T], to_remove: &[T], to_add: &[T]) -> Vec<T> {
    let removed: BTreeSet<(String, String)> = to_remove.iter().map(identity).collect();
    let mut merged: Vec<T> = stored.iter().filter(|entry| !removed.contains(&identity(*entry))).cloned().collect();
    let mut present: BTreeSet<(String, String)> = merged.iter().map(identity).collect();
    for addition in to_add { if present.insert(identity(addition)) { merged.push(addition.clone()); } }
    merged
}
```
Copy 2, src/state.rs:978-998, whose own doc calls it "the target counterpart of [`merged_resources`]":
```
pub fn merged_targets(stored: &[TargetResource], to_delete: &[TargetResource], to_add: &[TargetResource]) -> Vec<TargetResource> {
    let deleted: BTreeSet<(String, String, String)> = to_delete.iter().map(target_identity).collect();
    let mut merged: Vec<TargetResource> = stored.iter().filter(|target| !deleted.contains(&target_identity(target))).cloned().collect();
    let mut present: BTreeSet<(String, String, String)> = merged.iter().map(target_identity).collect();
    for addition in to_add { if present.insert(target_identity(addition)) { merged.push(addition.clone()); } }
    merged
}
```
The same pairing repeats for the other two helpers: `overlapping_resources` (src/state.rs:729-737) / `overlapping_targets` (src/state.rs:945-954, "the target counterpart of [`overlapping_resources`], for the same reason"), and `same_resources` (src/state.rs:911-917) / `same_targets` (src/state.rs:922-928, "for the same reason as [`same_targets`]").

Existing coverage that must stay green: tests/all/control_plane_updates.rs:259 `update_scope_edits_the_targets_and_get_scope_reflects_it`, :499 `update_scope_refuses_a_target_in_both_lists`, tests/all/scope_quota.rs:455 `adding_a_target_the_scope_already_holds_is_refused`, tests/all/monitor_update.rs:183/:304 (monitor lists as sets), tests/all/scope_monitor_lifecycle.rs:1629 (performance-monitor targets as a set).

## Steps to Reproduce

1. Read src/state.rs:749-767 (`merged_resources`) and src/state.rs:978-998 (`merged_targets`): the same algorithm, differing only in the identity tuple.
2. Read src/state.rs:729-737 vs :945-954 and :911-917 vs :922-928 for the same duplication of the overlap check and the list comparison.
3. Note that `UpdateScope` (src/ops/update_scope.rs:231,259) calls the target copies while `UpdateMonitor`/`UpdatePerformanceMonitor` call the generic ones, so any change to the merge rule has to be made in both places.
