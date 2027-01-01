Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 72e0f7916199ff5a303221195bfa41d1f31d7612

# "Resolve the query's owner in the store its family hangs off, or refuse" is spelled out in twelve query handlers instead of once beside QueryKind

_Filed: 2026-12-29T10:52:35Z_
_Operation: StartQueryMonitorTopContributors | Class: maintainability_

> _Note: this issue was identified against the code base at commit `72e0f7916199ff5a303221195bfa41d1f31d7612`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every operation of this service's query interface that resolves the resource a query hangs off writes the same two-part decision inline: WHICH store a query family's `owner` lives in (`state.monitors` for the monitor top-contributors family, `state.scopes` for the two workload-insights families, `state.performance_monitors` for the performance-monitor family) and WHICH renderer words an owner the store does not hold (`state::query_owner_missing(MONITOR_RESOURCE)`, `state::query_owner_missing(SCOPE_RESOURCE)`, `state::performance_monitor_not_found`). That pairing is written out twelve times across `src/ops/` — eight `contains_key` + `query_owner_missing` copies on the top-contributors planes and four `performance_monitors.contains_key` + `performance_monitor_not_found` copies on the performance-monitor plane — differing only in the store field, the resource constant and the operation's own error enum.

The family-to-owner-store mapping already exists as data in the state module: `QueryKind` names each family and `QueryKind::SCOPE_OWNED` already states which of them a SCOPE owns, which is how the delete path decides the same thing once (`drop_scope_queries`). The resolve path does not use it, so the same mapping lives twelve more times in the handlers and the copies can drift: changing which store a family resolves against, or which of the two refusal renderers a plane uses, means editing twelve handlers, and a handler that is missed keeps the old pairing while `query_owner_missing`'s own census in `state.rs` keeps describing one rule for all of them. This is the same shape of duplication this crate already consolidated twice — `list_overflow` ("The ONE place this service decides that rule") and `resume_at` ("made once here, beside the codec whose rule it is, rather than once per listing").

A single `ComAmazonawsNetworkflowmonitorNetworkflowmonitorState` method — e.g. `query_owner_held(kind: QueryKind, owner: &str) -> bool`, or one returning the already-rendered refusal — with each handler only lifting the refusal into its own modelled error variant leaves every status, every sentence and every existing assertion byte-identical: the four operations that resolve NO owner keep resolving none, and the eight that do keep their current wording.

## Evidence

The mapping already stated ONCE as data in the state module — services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state.rs:555-562:
```
    /// The families whose `owner` is a SCOPE — the `scopeId` their URI carries —
    /// rather than a monitor name. A scope owns every query of these, so a delete of
    /// the scope takes all of them with it
    /// ([`...::drop_scope_queries`]).
    pub const SCOPE_OWNED: [Self; 2] = [
        Self::WorkloadInsightsTopContributors,
        Self::WorkloadInsightsTopContributorsData,
    ];
```
and the census that claims one rule for all the resolving sites — src/state.rs:2149-2161: "The modelled 400 for a query-interface call whose OWNER — the monitor or the scope the query hangs off — this store does not hold. / Eight of the twelve operations of the top-contributors families resolve that owner, and each of them does it first, before any `queryId` is looked at".

Copy 1 (monitor store + MONITOR_RESOURCE) — src/ops/start_query_monitor_top_contributors.rs:209-216:
```
        if !state.monitors.contains_key(&input.monitor_name) {
            return Err(
                StartQueryMonitorTopContributorsErrorModeled::ValidationException(
                    crate::state::query_owner_missing(crate::state::MONITOR_RESOURCE),
                )
                .into(),
            );
        }
```

Copy 2 (same pairing, other handler) — src/ops/get_query_results_monitor_top_contributors.rs:210-217:
```
        if !state.monitors.contains_key(&input.monitor_name) {
            return Err(
                GetQueryResultsMonitorTopContributorsErrorModeled::ValidationException(
                    crate::state::query_owner_missing(crate::state::MONITOR_RESOURCE),
                )
                .into(),
            );
        }
```

Copy 3 (scope store + SCOPE_RESOURCE) — src/ops/get_query_results_workload_insights_top_contributors.rs:217-224:
```
        if !state.scopes.contains_key(&input.scope_id) {
            return Err(
                GetQueryResultsWorkloadInsightsTopContributorsErrorModeled::ValidationException(
                    crate::state::query_owner_missing(crate::state::SCOPE_RESOURCE),
                )
                .into(),
            );
        }
```
The same scope copy also appears at src/ops/get_query_results_workload_insights_top_contributors_data.rs:229-236, src/ops/get_query_status_workload_insights_top_contributors.rs:205-212, src/ops/get_query_status_workload_insights_top_contributors_data.rs:206-213, src/ops/start_query_workload_insights_top_contributors.rs:228-235 and src/ops/start_query_workload_insights_top_contributors_data.rs:230-237.

Copy 4 (performance-monitor store + its own renderer) — src/ops/stop_query_performance_monitor.rs:161-171:
```
        if !state
            .performance_monitors
            .contains_key(&input.monitor_name)
        {
            return Err(
                StopQueryPerformanceMonitorErrorModeled::ResourceNotFoundException(
                    crate::state::performance_monitor_not_found(&region, &input.monitor_name),
                )
                .into(),
            );
        }
```
repeated verbatim at src/ops/get_query_results_performance_monitor.rs:180-190, src/ops/get_query_status_performance_monitor.rs:175-185 and src/ops/start_query_performance_monitor.rs:204-214.

The consolidation precedent this crate already applies twice — src/state.rs:1003-1013: "The ONE place this service decides that rule. Every list a record of this service holds is bounded by a stored ceiling, and a request past it is always refused the same way" (`list_overflow`), and src/state/page_tokens.rs:107-111: "This is the WHOLE of the decision a paginated listing of this service makes about an incoming cursor, so it is made once here, beside the codec whose rule it is, rather than once per listing: a handler names its own page tag and lifts the refusal into its own `ValidationException` variant."

Test coverage that must stay green and unchanged: tests/all/query_owner_gate_census.rs:3-24 is the operation-by-operation census of exactly this partition ("what is asserted here, and nowhere else, is the partition itself — the whole answer on both sides of it, and the count of operations on each side — so that neither reinstating the owner gate on one of the four that serve nor dropping it from one of the eight that refuse can pass"), pinning the sentences `"Specified monitor does not exist."` (line 34) and `"Specified scope does not exist."` (line 37); tests/all/query_owner_resolution.rs spans the FORM of the absent identifier over the same interface; tests/all/query_store_census.rs:291-348 drives all four families end to end; tests/all/surfaced_refusal_envelope.rs:482-505 pins the performance-monitor absence wording.

## Steps to Reproduce

1. Open src/state.rs:555-562 and read `QueryKind::SCOPE_OWNED`, and src/state.rs:1635-1639 `drop_scope_queries`: the delete path already decides WHICH owner store a query family hangs off from that one constant.
2. Open the twelve query handlers listed in the evidence and compare the owner gate in each: `state.monitors.contains_key` + `query_owner_missing(MONITOR_RESOURCE)` (2 copies), `state.scopes.contains_key` + `query_owner_missing(SCOPE_RESOURCE)` (6 copies), `state.performance_monitors.contains_key` + `performance_monitor_not_found` (4 copies) — the same decision written twelve times, differing only in the store field, the resource constant and the operation's error enum.
3. Change the pairing in one copy (for example, make the monitor top-contributors results reader resolve against a different store, or word its refusal with the other renderer): the other eleven keep the old pairing while `query_owner_missing`'s census in src/state.rs:2149-2172 keeps describing one rule for all of them.
4. Consolidate the lookup into one `state`-level method keyed by `QueryKind`, leaving each handler to lift the refusal into its own modelled variant, then run tests/all/query_owner_gate_census.rs, tests/all/query_owner_resolution.rs, tests/all/query_store_census.rs and tests/all/surfaced_refusal_envelope.rs to confirm every status, sentence and assertion is unchanged.
