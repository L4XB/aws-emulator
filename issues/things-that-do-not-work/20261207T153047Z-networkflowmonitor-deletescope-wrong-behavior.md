Issue-Severity: HIGH
Issue-Gap-Class: wrong-behavior
Issue-Commit: f3ec1f6eb7ad4f1cc706d86b3d440f44feb66975

# DeleteScope's referential guard ignores performance monitors and leaves the scope's workload-insights queries behind

_Filed: 2026-12-07T15:30:47Z_
_Operation: DeleteScope | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f3ec1f6eb7ad4f1cc706d86b3d440f44feb66975`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

DeleteScope refuses to remove a scope that a *monitor* still references, but it consults only the `monitors` store. A PERFORMANCE monitor also holds the `scopeArn` it was created under (`PerformanceMonitor::scope_arn`), and `CreatePerformanceMonitor` enforces that reference exactly as `CreateMonitor` does (403 when the ARN resolves to no scope). So a scope that a performance monitor names deletes with 200, and the stored performance monitor is left pointing at an ARN this store no longer resolves (DeleteScope also drops it from `arn_index`) — precisely the harm the handler's own comment says the guard exists to prevent.

Second symptom of the same destructive path: `DeleteMonitor` and `DeletePerformanceMonitor` both call `state.drop_queries(..)` for the queries started under the resource they remove, and `drop_queries`' own doc states that is the rule for "a resource that is being deleted". DeleteScope removes the scope, its ARN and its idempotency records but never drops the `WorkloadInsightsTopContributors` / `WorkloadInsightsTopContributorsData` queries whose owner is that `scopeId`. Those records are unreachable afterwards (every reader of them resolves the owner first and refuses) yet keep occupying slots counted against `MAX_QUERIES`, so repeated scope create/start-query/delete cycles eventually make every `StartQuery*` answer the modelled 402 for queries that no longer exist.

## Evidence

Guard side, src/state.rs:1091-1102:
```
/// Whether any monitor this store holds was created under the scope `scope_arn`
/// names.
...
pub fn scope_is_referenced(&self, scope_arn: &str) -> bool {
    self.monitors
        .values()
        .any(|monitor| monitor.scope_arn == scope_arn)
}
```
src/ops/delete_scope.rs:189-198: "The referential guard: a monitor was created against this scope's ARN and holds it as a `@required` member ... Deleting it anyway would leave every one of those monitors naming an ARN this store no longer resolves, with nothing having told the caller." followed by `if state.scope_is_referenced(&scope_arn)`.

The reference it skips, src/state/performance_monitors.rs:77-80:
```
/// The `scopeArn` this monitor was created under, when the create named one:
/// unlike `CreateMonitor`'s, `CreatePerformanceMonitor`'s `scopeArn` is
/// OPTIONAL, so a performance monitor can exist without naming a scope.
pub scope_arn: Option<String>,
```
and src/ops/create_performance_monitor.rs:219-226, which treats it as a live reference: `if state.scope_by_arn(scope_arn).is_none() { ... AccessDeniedException(crate::state::reference_denied(crate::state::SCOPE_RESOURCE)) ... }`.

Query cleanup side, src/state.rs:1241-1254 (`drop_queries`): "A query is only reachable under the resource it was started for, so the queries of a resource that is being deleted are reachable by nobody afterwards: dropping them with the resource is what keeps the store bounded by what is still live, the way a deleted resource's ARN and idempotency records go with it." Both siblings do it — src/ops/delete_monitor.rs:175-178 `state.drop_queries(crate::state::QueryKind::MonitorTopContributors, &monitor.monitor_name)` and src/ops/delete_performance_monitor.rs:177-180 `state.drop_queries(crate::state::QueryKind::PerformanceMonitor, ...)` — while src/ops/delete_scope.rs:205-209 only does:
```
state.scopes.remove(&input.scope_id);
state.arn_index.remove(&scope_arn);
state
    .scope_idempotency
    .retain(|_, scope_id| scope_id != &input.scope_id);
```

Test coverage: tests/all/scope_referential_integrity.rs:174 `delete_scope_is_refused_while_a_monitor_references_the_scope` and :303 `only_the_addressed_scopes_own_monitors_block_its_delete` exercise the guard with `create_monitor` only — no test creates a performance monitor under a scope and then deletes the scope. tests/all/query_owner_resolution.rs:470-474 deletes a scope while a workload-insights query of each family is live and only asserts the later readers' refusals, so the leaked records are untested either way.

## Steps to Reproduce

1. CreateScope(targets=[{region:<request region>, targetIdentifier:{targetId:{accountId:<account>}, targetType:'ACCOUNT'}}]) and keep `scopeId` and `scopeArn`.
2. CreatePerformanceMonitor(monitorName='perf-ref', scopeArn=<that scopeArn>, targets=[{type:'AWS::EC2::VPC', identifier:'vpc-1'}]) — 201.
3. DeleteScope(scopeId=<that scopeId>) — answers 200, although the performance monitor still holds the scope's ARN (a plain monitor in the same position is refused by src/ops/delete_scope.rs:194).
4. GetPerformanceMonitor('perf-ref') — still 200: the stored record references a scope ARN nothing resolves, which CreatePerformanceMonitor would now refuse with 403.
5. Query leak: CreateScope again, StartQueryWorkloadInsightsTopContributors(scopeId=<new scope>) , then DeleteScope(<new scope>). The `Query` record stays in `state.queries` (no `drop_queries` call), unlike the DeleteMonitor/DeletePerformanceMonitor paths; repeating the cycle fills `MAX_QUERIES` (200) and every later StartQuery* answers the modelled ServiceQuotaExceededException.
