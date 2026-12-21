Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.evs#AmazonElasticVMwareService
Issue-Commit: 25c0b49c2726aa6cb7ddae79f8421ff3a85e20fb

# UpdateEnvironmentConnector skips the shared "environment deletion already accepted" gate, so it answers not-found about a connector the service still reports

_Filed: 2026-12-14T02:49:35Z_
_Operation: UpdateEnvironmentConnector | Class: error-response_

> _Note: this issue was identified against the code base at commit `25c0b49c2726aa6cb7ddae79f8421ff3a85e20fb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Once `DeleteEnvironment` has been accepted for an environment, `StoredEnvironment::start_dependent_deletions` moves every live connector of that environment to `DELETING`. `UpdateEnvironmentConnector` resolves the environment with `live_environment_in_region_mut` (which still resolves a `DELETING` environment) and then resolves the connector with `live_connector_mut`, which excludes `DELETING` records — so the call answers `ResourceNotFoundException` naming the connector, even though `ListEnvironmentConnectors` against the same environment still returns 200 and still reports that very connector record.

This is exactly the failure mode the crate single-homes a gate for: `StoredEnvironment::refuse_once_deleting`, "the refusal every operation that would ADD a resource to this environment, or otherwise change the resources it holds, answers once this service has ACCEPTED the environment's deletion". `UpdateEnvironmentConnector` is by its own comment such an operation ("Reconfiguring a connector changes a record the environment holds, which is part of the environment"), and all three siblings that change an environment's resources — `CreateEnvironmentConnector`, `CreateEntitlement`, `AssociateEipToVlan` — call that gate before resolving the child resource. `CreateEntitlement`'s comment states the reason in so many words, and the equivalent defect on `CreateEntitlement` was already filed and fixed (20261206T013142Z-evs-createentitlement-error-response). `UpdateEnvironmentConnector` is the remaining handler that never calls the gate, so the caller is told the connector does not exist instead of being told, through the operation's `ValidationException` on `environmentId`, that the environment's deletion has been accepted.

## Evidence

The gate the crate single-homes, `src/state.rs:1923-1945`:

    /// The refusal every operation that would ADD a resource to this environment, or
    /// otherwise change the resources it holds, answers once this service has ACCEPTED
    /// the environment's deletion — `Ok(())` while it has not.
    ...
    /// Stated once here so every such operation applies the same rule: the one predicate
    /// that says a delete is in flight ([`Self::is_deleting`]), the member the refusal
    /// names (`environmentId`, ...), and the error class
    pub fn refuse_once_deleting(&self, consequence: &str) -> Result<(), ValidationException> {

The sibling that states WHY it must run before the connector lookup, `src/ops/create_entitlement.rs:258-270`:

    // Asked BEFORE the connector below, exactly as `AssociateEipToVlan` asks it before
    // the VLAN it would associate into: the deletion has already moved every connector
    // of this environment out of its live states
    // ([`crate::state::StoredEnvironment::start_dependent_deletions`]), so the
    // connector lookup would otherwise report a connector that is not found while the
    // same environment still holds and reports the record — the environment's accepted
    // deletion is the reason, and this is where it is stated.
    environment
        .refuse_once_deleting(
            "its entitlements stop tracking usage with it, so no entitlement can be \
             created in it",
        )
        .map_err(CreateEntitlementErrorModeled::ValidationException)?;

The same gate in the other two siblings: `src/ops/create_environment_connector.rs:375-379` (`refuse_once_deleting("its connectors are deleted with it, so no connector can be created in it")`) and `src/ops/associate_eip_to_vlan.rs:263-268`.

The handler under review — no `refuse_once_deleting` anywhere in the file; it goes straight from the environment to the connector, `src/ops/update_environment_connector.rs:257-275`:

        let environment = state
            .live_environment_in_region_mut(&region, &input.environment_id)
            .ok_or_else(|| { ... ResourceNotFoundException( environment_not_found(...) ) })?;
        let environment_id = environment.environment_id.clone();
        // The connector the request reconfigures must be one it can still act on: a
        // connector whose teardown `DeleteEnvironmentConnector` (or the deletion of its
        // environment) already started resolves to nothing, ...
        let connector = crate::state::live_connector_mut(environment, &input.connector_id)
            .ok_or_else(|| {
                UpdateEnvironmentConnectorErrorModeled::ResourceNotFoundException(
                    crate::state::connector_not_found(&input.connector_id),
                )
            })?;

That it is an operation the gate's own doc covers, from this handler, `src/ops/update_environment_connector.rs:400-401`:

            // Reconfiguring a connector changes a record the environment holds, which is
            // part of the environment, so the environment is re-stamped too

And the reader that still reports the record in that window — the connector map is paged unfiltered, `src/ops/list_environment_connectors.rs:225-236`:

        let mut remaining = environment.connectors.range::<str, _>(( ... ));
        let connectors: Vec<Connector> = remaining.by_ref().take(page_size)
            .map(|(_, connector)| connector.to_wire(&input.environment_id)).collect();

while `src/state.rs:2045-2059` is what put that connector into `DELETING`:

    pub fn start_dependent_deletions(&mut self, deletion: &PendingTransition, now_ms: i64) {
        for connector in self.connectors.values_mut() {
            if !connector.is_live() { continue; }
            connector.state = CONNECTOR_DELETING.to_string();

Test coverage: `tests/all/connector_update_while_deleting.rs` and `tests/all/connector_create_in_deleting_environment.rs` / `tests/all/entitlement_create_in_deleting_environment.rs` exist for this family; the latter two pin the shared gate for the create paths, and `tests/all/refusal_wording.rs` pins the refusal wording the gate produces.

## Steps to Reproduce

1. CreateEnvironment and let it settle to CREATED (no hosts), then CreateEnvironmentConnector with type VCENTER and let it settle to ACTIVE.
2. Call DeleteEnvironment for that environment — it is accepted, the environment goes DELETING, and start_dependent_deletions moves the VCENTER connector to DELETING.
3. Before the deletion comes due, call ListEnvironmentConnectors for the environment: 200, and the connector is reported (state DELETING).
4. Call UpdateEnvironmentConnector for that same environmentId/connectorId with a new applianceFqdn.
5. Observed: ResourceNotFoundException naming the connector the previous step just reported. Expected (by the crate's own single-homed rule): the operation's ValidationException naming environmentId, stating that the environment's deletion has been accepted — the answer CreateEnvironmentConnector, CreateEntitlement and AssociateEipToVlan give through StoredEnvironment::refuse_once_deleting in the same situation.
