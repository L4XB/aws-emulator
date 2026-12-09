Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 12035809caa3d79c338d4cdb1f2b04ee78b3c904

# CreateMonitor's idempotency replay is compared against the monitor's CURRENT state, so a verbatim retry after any later tag or resource change is refused 409 "with different parameters"

_Filed: 2026-12-09T04:39:48Z_
_Operation: CreateMonitor | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `12035809caa3d79c338d4cdb1f2b04ee78b3c904`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The `@idempotencyToken` replay on the three creates of this service decides "is this the request that minted the record?" by comparing the incoming request against the record AS IT STANDS NOW, not against what the token was recorded as having created. Every member it compares is mutable by a later, perfectly legal call: `TagResource`/`UntagResource` rewrite `tags`, and `UpdateMonitor` rewrites `localResources`/`remoteResources`. So once anything has touched the created resource, a BYTE-IDENTICAL retry of the original create carrying the original `clientToken` no longer matches and is refused with HTTP 409 whose message asserts the opposite of what happened: "the clientToken of this request already created monitor M, with different parameters" — the parameters are the same ones, it is the stored record that moved. A retried create is the exact case an `@idempotencyToken` exists for, and here it turns a success into an error.

This is not a rule the crate never attempts: the UPDATE replay of this same service stores the request's own fingerprint next to the token (`Monitor::update_tokens`) and compares the REQUEST against that remembered fingerprint, which is precisely why an update replay survives an intervening change to the record — a property the suite tests on purpose. The create path keeps only `clientToken -> monitorName` (`monitor_idempotency`), so it has nothing to compare a request against except the live record.

The same code shape sits on `CreateScope` (src/ops/create_scope.rs:192-206 with `Scope::matches_create`, src/state.rs:321-324, whose `targets` are rewritten by `UpdateScope`) and on `CreatePerformanceMonitor` (src/ops/create_performance_monitor.rs:196-210 with `PerformanceMonitor::matches_create`, src/state/performance_monitors.rs:119-124, whose `targets` are rewritten by `UpdatePerformanceMonitor`); it is filed on `CreateMonitor` because that is the resource whose comparison spans the most mutable members (two resource lists plus tags) and whose update path is the one the suite pins the contrasting rule on.

## Evidence

The replay branch, services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/ops/create_monitor.rs:204-221:
```
        // The `@idempotent` replay, before anything else this request would change:
        // the same `clientToken` answers with the monitor it already minted, and a
        // token reused with different parameters is a conflict.
        if let Some(token) = input.client_token.as_deref() {
            let minted = state.monitor_idempotency.get(token).cloned();
            if let Some(monitor) = minted.and_then(|name| state.monitors.get(&name)) {
                if monitor.matches_create(&input) {
                    return Ok(output(monitor));
                }
                return Err(CreateMonitorErrorModeled::ConflictException(
                    crate::state::idempotency_conflict(
```

The comparison it calls — against the LIVE record — src/state.rs:433-449:
```
    /// The monitor counterpart of [`Scope::matches_create`], including the scope:
    /// a token reused under a different scope is a mismatch, not a replay. ...
    pub fn matches_create(&self, input: &CreateMonitorInput) -> bool {
        self.monitor_name == input.monitor_name
            && self.scope_arn == input.scope_arn
            && same_resources(
                &self.local_resources,
                &deduped_resources(&input.local_resources),
            )
            ...
            && self.tags == tags_of(input.tags.as_ref())
```

The sentence the refusal then states, src/state.rs:1575-1584: "The modelled 409 for an `@idempotencyToken` replayed with parameters that do not match the resource it already minted." / `"the clientToken of this request already created {resource_type} {id}, with different parameters"`.

The members that comparison reads are rewritten by other operations:
- src/ops/tag_resource.rs:193-195 — `for (key, value) in input.tags { tags.insert(key, value); }` (reached through `state.tags_by_arn_mut(&input.resource_arn)`, src/ops/tag_resource.rs:163, which resolves a monitor's ARN, src/state.rs:1139-1153).
- src/ops/update_monitor.rs:268-279 — `let changed = match monitor.apply_update(&input) { ... }` with `Monitor::apply_update` assigning `self.local_resources = local; self.remote_resources = remote;` (src/state.rs:428-429).

The rule the crate already implements for the OTHER replay, src/state/update_tokens.rs:34-41: "What `token` means for a record whose applied updates are `applied`, given the change `fingerprint` the request carries ... It compares the REQUEST against the remembered update, so a token reused for a different change is not answered with a success for a write nothing applied." — backed by the stored fingerprint, src/state.rs:350-355: "The `clientToken`s of the updates already applied to this monitor, each with the fingerprint of the change it carried ([`update_fingerprint`])". The create path's store has no such fingerprint: src/state.rs:1031-1034, "`clientToken` -> `monitorName`" only.

Test coverage, which a fix leaves unchanged:
- tests/all/monitor_update.rs:454-479 pins the update replay surviving an intervening change — "Something else happens to the monitor between the call and its replay, so the replay cannot be answered by \"nothing changed anyway\"." ... `assert_eq!(replay.status, 200, ...)`.
- tests/all/scope_monitor_lifecycle.rs:701-722 (`one_monitor_name_is_one_monitor`) pins the create replay only with NO intervening mutation — "The same token and the same parameters: a replay of the monitor that token minted, not a second monitor and not a conflict."
- tests/all/scope_target_set.rs:287-336 and tests/all/scope_quota.rs:365-393 likewise replay a create with nothing having touched the record in between.
No test exercises a create replay after a tag write or an update, so nothing pins the 409.

## Steps to Reproduce

1. CreateScope so a `scopeArn` exists; note it.
2. CreateMonitor with body {"monitorName":"m1","scopeArn":"<that scope>","localResources":[{"type":"AWS::EC2::VPC","identifier":"vpc-1"}],"clientToken":"<uuid T>"} — 200, monitor `m1` stored with that one local resource and no tags.
3. TagResource(resourceArn=<m1's monitorArn>, tags={"env":"prod"}) — 204; the tag now lives on the monitor record (GetMonitor reports it).
4. Retry step 2 BYTE-IDENTICALLY (same `clientToken` T, same body) — expected: the idempotent replay answers 200 with the monitor that token minted. Actual: 409 ConflictException "the clientToken of this request already created monitor m1, with different parameters", because `Monitor::matches_create` compares `self.tags` ({"env":"prod"}) against the request's (absent).
5. Resource-list variant, no tagging needed: repeat steps 1-2 for `m2`, then UpdateMonitor(m2, {"localResourcesToAdd":[{"type":"AWS::Region","identifier":"us-east-2"}]}) — 200; then retry the create of `m2` verbatim with token T — 409 again, although the request is identical to the one that minted it.
6. Contrast the sibling replay that is immune: UpdateMonitor(m2, {"clientToken":"<uuid U>","remoteResourcesToAdd":[X]}) -> 200, then any other update that changes the monitor, then replay the U-token update verbatim -> 200 (tests/all/monitor_update.rs:469-479), because that path compares the request's fingerprint against the one remembered with the token.
