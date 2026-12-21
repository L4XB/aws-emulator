Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.evs#AmazonElasticVMwareService
Issue-Commit: a9f40d235b2154c05c0a6c15b3ce80ca742c224d

# The tagging surface's "resolve the resourceArn or answer the tagging not-found" step is written out three times, once per ARN-addressed operation

_Filed: 2026-12-21T11:22:19Z_
_Operation: ListTagsForResource | Class: maintainability_

> _Note: this issue was identified against the code base at commit `a9f40d235b2154c05c0a6c15b3ce80ca742c224d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The three operations that address a resource by `resourceArn` — `ListTagsForResource`, `TagResource` and `UntagResource` — each open-code the SAME two-step: resolve the ARN through `live_environment_by_arn[_mut]` (Region-scoped, live-only) and, on a miss, answer `crate::scaffolded::Scaffolded::tagging_resource_not_found(&input.resource_arn)`. Unlike the sibling surfaces, nothing in this crate single-homes that pairing: the environment-scoped LISTS had exactly this duplication removed into `ComAmazonawsEvsAmazonelasticvmwareserviceState::listed_environment`, whose own doc states the reason ("It lives beside the two halves it joins, so no two environment-scoped listings of this service can disagree about which records a list resolves"), and each list handler now lifts the shared refusal with one `map_err`. The tagging surface has no such step, so the three copies — lookup choice AND refusal, plus an eight-line comment repeated verbatim in each — can drift apart.

That drift is not hypothetical for this crate: the already-fixed issue `20261024T163216Z-evs-listtagsforresource-validation` ("Tagging operations resolve a resourceArn without the request Region or the DELETED state") had to change all three copies at once, which is precisely the failure mode a single-homed step prevents.

The fix is a state-module step for the tagging surface — the ARN counterpart of `listed_environment` — that the three handlers call. It changes no response: every refusal still carries the same status, code, fixed message and echoed `resourceArn`, and the lookups resolve exactly the same records.

## Evidence

Copy 1 — services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/list_tags_for_resource.rs:172-181:

```
        let environment = state
            .live_environment_by_arn(&region, &input.resource_arn)
            .ok_or_else(|| {
                // The tagging surface's own not-found refusal: HTTP 400, the fixed
                // resource-agnostic message, and the request's `resourceArn` echoed.
                // NOT `crate::state::environment_not_found`, which is the
                // environmentId-addressed lookup error (404, `resourceId` /
                // `resourceType`).
                crate::scaffolded::Scaffolded::tagging_resource_not_found(&input.resource_arn)
            })?;
```

Copy 2 — src/ops/tag_resource.rs:218-230:

```
        let environment = state
            .live_environment_by_arn_mut(&region, &input.resource_arn)
            .ok_or_else(|| {
                // The tagging surface's own not-found refusal: HTTP 400, the fixed
                // resource-agnostic message, and the request's `resourceArn` echoed.
                // ... The ARN is resolved through the rule every handler
                // that acts on an environment shares (`live_environment_by_arn_mut`):
                // against the Region the request was signed for, and only to a record
                // that has not reached `DELETED`.
                crate::scaffolded::Scaffolded::tagging_resource_not_found(&input.resource_arn)
            })?;
```

Copy 3 — src/ops/untag_resource.rs:192-204: the same block again, byte-for-byte with copy 2 (`live_environment_by_arn_mut` + `Scaffolded::tagging_resource_not_found(&input.resource_arn)` under the same comment).

The crate's own single-homed counterpart for the other surface — src/state.rs:3556-3570:

```
    pub fn listed_environment(
        &self,
        region: &str,
        environment_id: &str,
    ) -> Result<&StoredEnvironment, EnvironmentListRefusal> {
        let environment = self
            .live_environment_in_region(region, environment_id)
            .ok_or_else(|| {
                EnvironmentListRefusal::NotFound(environment_not_found(environment_id))
            })?;
```

with the reason stated above it at src/state.rs:3544-3547: "It lives beside the two halves it joins, so no two environment-scoped listings of this service can disagree about which records a list resolves or about which states refuse one; a handler lifts the refusal into its own modelled errors with one `map_err`." Its callers do exactly that, e.g. src/ops/list_environment_vlans.rs:206-215.

Test coverage that pins the behaviour a de-duplication must leave unchanged: `tests/all/tagging_not_found.rs` (`every_tagging_operation_refuses_a_missing_arn_with_400_and_echoes_it`, `an_environment_id_lookup_answers_the_modelled_body_on_the_same_400`) and `tests/all/tagging_resource_arn_resolution.rs` (`a_resource_arn_resolves_only_at_the_endpoint_of_its_own_region`, `a_resource_arn_stops_resolving_once_its_environment_reaches_deleted`), both of which drive all three operations through one table.

## Steps to Reproduce

1. Open src/ops/list_tags_for_resource.rs:172-181, src/ops/tag_resource.rs:218-230 and src/ops/untag_resource.rs:192-204 side by side: the lookup-plus-refusal block and its comment are repeated three times.
2. Open src/state.rs:3540-3570 and see that the equivalent two-step for the environment-scoped lists IS single-homed as `listed_environment`, with a doc stating that this is what keeps the copies from disagreeing.
3. Read the fixed issue 20261024T163216Z-evs-listtagsforresource-validation, which had to correct the Region scoping and the DELETED state in all three tagging copies at once.
4. Confirm the fix is response-preserving: hoist the block into one state-module step returning the shared refusal, call it from the three handlers, and re-run tests/all/tagging_not_found.rs and tests/all/tagging_resource_arn_resolution.rs unchanged.
