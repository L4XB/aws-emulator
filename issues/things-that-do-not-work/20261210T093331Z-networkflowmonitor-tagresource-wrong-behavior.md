Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: f2e44f28fdf6f078136999ce82c538ed10b7b55e

# TagResource/UntagResource rewrite a monitor's tags without moving modifiedAt, the timestamp this crate moves for every other change to the record

_Filed: 2026-12-10T09:33:31Z_
_Operation: TagResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f2e44f28fdf6f078136999ce82c538ed10b7b55e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tags` is a member of the stored monitor record and a member of what `GetMonitor` reports about the monitor, and `modifiedAt` is modelled as "The date and time when the monitor was last modified." This crate implements that member as a real rule and applies it in two places: `UpdateMonitor` moves `modified_at` exactly when the record it edited actually changed, and `Monitor::settle` moves it when the provisioning status change falls due, on the stated ground that "Reaching `ACTIVE` is a change to the monitor".

`TagResource` and `UntagResource` reach the very same record through `state.tags_by_arn_mut(...)` and mutate `monitor.tags` in place, then answer 204 without touching `modified_at`. So after a tag write `GetMonitor` reports a monitor whose `tags` differ from the previous read while `modifiedAt` still names the earlier instant, i.e. the record reports that its last modification happened before the change a caller can see in the very same response. The same two handlers mutate a scope's and a performance monitor's tags through the same helper, and `PerformanceMonitor::settle` carries the identical `modifiedAt` rule (`GetPerformanceMonitor`/`UpdatePerformanceMonitor` report `modifiedAt` off that record too), so a performance monitor is left in the same inconsistent state.

This is not a rule the crate never attempts: it is the rule the crate states for this field and already implements on both of the other paths that change the record. The tag mutation is the one writer of a monitor record that skips it. (`UntagResource` is the same defect in the same handler pair and is described here rather than filed twice.)

## Evidence

The rule, as the model states the field — `smithy_query(query="doc", shape="GetMonitorOutput", member="modifiedAt")`: "The date and time when the monitor was last modified." and `member="tags"`: "The tags for a monitor."

The rule as this crate implements it, services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/ops/update_monitor.rs:263-279:
```
        // "The last date and time that the monitor was modified" — so the timestamp
        // moves for a request that changed the record, and a request whose
        // additions and removals leave the lists as they were is a no-op. ...
        let changed = match monitor.apply_update(&input) {
            ...
        };
        if changed {
            monitor.modified_at = now;
        }
```

The same rule applied to the OTHER change to the record, src/state.rs:358-367:
```
    /// The monitor counterpart of [`Scope::settle`]. Reaching `ACTIVE` is a change
    /// to the monitor, so `modifiedAt` moves to the instant that change fell due —
    /// the stored due instant, never "now", so two readers see one value.
    fn settle(&mut self, now: SystemTime) {
        if self.monitor_status == MonitorStatus::Pending && now >= self.active_at {
            self.monitor_status = MonitorStatus::Active;
            self.modified_at = self.active_at;
        }
    }
```
(the performance-monitor copy of the same rule: src/state/performance_monitors.rs:102-111, "reaching `ACTIVE` is a change to the monitor, so `modifiedAt` moves").

The side that skips it, src/ops/tag_resource.rs:163 and 193-197 — the same record, mutated, with no `modified_at` write anywhere in the handler:
```
        let Some(tags) = state.tags_by_arn_mut(&input.resource_arn) else {
...
        for (key, value) in input.tags {
            tags.insert(key, value);
        }

        Ok(TagResourceOutput {})
```
`tags_by_arn_mut` hands back `&mut monitor.tags` of the stored record, src/state.rs:1139-1153:
```
    pub fn tags_by_arn_mut(&mut self, arn: &str) -> Option<&mut BTreeMap<String, String>> {
        match self.arn_index.get(arn)?.clone() {
            ...
            ResourceRef::Monitor(name) => self
                .monitors
                .get_mut(&name)
                .map(|monitor| &mut monitor.tags),
```
and that is the same field `GetMonitor` reports, src/ops/get_monitor.rs:196: `tags: crate::state::tags_for_output(&monitor.tags),` — beside `modified_at` on line 195.

`UntagResource` is identical, src/ops/untag_resource.rs:163 and 172-176:
```
        let Some(tags) = state.tags_by_arn_mut(&input.resource_arn) else {
...
        for key in &input.tag_keys {
            tags.remove(key);
        }

        Ok(UntagResourceOutput {})
```

Test coverage: the rule is pinned for the update path only — tests/all/monitor_update.rs:3-12 ("an update edits ... leaves every other member of the record alone, moves `modifiedAt` exactly when the record changed") and tests/all/monitor_update.rs:342-387 (`modified_at_moves_exactly_when_the_record_changed`, asserting `after > before` for a change and `after == before` for a no-op), plus tests/all/scope_monitor_lifecycle.rs:515-528 for the status transition. No test in tests/all/ reads `modifiedAt` around a tag write (`grep -n 'modifiedAt' tests/all/resource_tags.rs` matches nothing), so nothing pins the stale timestamp.

## Steps to Reproduce

1. CreateScope so a `scopeArn` exists, then CreateMonitor {"monitorName":"m1","scopeArn":"<that scope>","localResources":[{"type":"AWS::EC2::VPC","identifier":"vpc-1"}]} — 200.
2. Wait past the provisioning transition (`state::PROVISIONING_DELAY`) and GetMonitor m1 — note `modifiedAt` = T1 and `tags` absent.
3. TagResource(resourceArn=<m1's monitorArn>, tags={"env":"prod"}) — 204.
4. GetMonitor m1 again — `tags` now reports {"env":"prod"} (the record changed and the change is visible), but `modifiedAt` is still T1: expected the timestamp the crate documents as "the date and time when the monitor was last modified" to name the tag write, as it does for a resource-list change (tests/all/monitor_update.rs:342-387) and for the PENDING→ACTIVE transition (src/state.rs:362-366).
5. UntagResource(resourceArn=<m1's monitorArn>, tagKeys=["env"]) — 204; GetMonitor m1 reports no tags and `modifiedAt` is still T1.
6. Same with a performance monitor: CreatePerformanceMonitor, wait past provisioning, TagResource on its ARN, then GetPerformanceMonitor — `tags` changed, `modifiedAt` unchanged.
