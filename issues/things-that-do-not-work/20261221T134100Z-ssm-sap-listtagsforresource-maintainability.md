Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: ca4d1e1d75b33638d12ffcc5d0c0730e3fb85f62

# The tagging surface's "resolve the resourceArn or word the tagging not-found" step is open-coded three times, against the crate's own "one place words the refusal" convention

_Filed: 2026-12-21T13:41:00Z_
_Operation: ListTagsForResource | Class: maintainability_

> _Note: this issue was identified against the code base at commit `ca4d1e1d75b33638d12ffcc5d0c0730e3fb85f62`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The three operations the model binds to `/tags/{resourceArn}` — `ListTagsForResource`, `TagResource` and `UntagResource` — each open-code the SAME two-step: ask `RegionState::holds_resource(&region, &input.resource_arn)` and, on a miss, construct that route's not-found refusal as `<Op>Error::not_found(crate::state::RESOURCE_NOT_FOUND_MESSAGE)`. The decision half IS single-homed (`holds_resource`), but the REFUSAL half — which error class the `/tags/{resourceArn}` routes answer with, and with which sentence — is written out once per handler, each under a ~12-line comment repeated almost verbatim.

That is the opposite of the convention this crate states for every other reference rule it has, in three places in `src/state.rs`: `listed_applications` ("ONE rule decides which applications such a listing reaches and how it refuses an id that reaches none, and each handler lifts the refusal into its own modelled error variant … the rule lives here, the error channel stays the handler's"), `registered_application` ("ONE rule decides whether an `ApplicationId` names an application registered here and ONE place words the refusal, while the error channel stays the handler's") and `permission_target` ("ONE place decides whether a reference names a resource of this Region AND words the refusal … So no one of them can come to resolve a target through a different predicate, nor to word its refusal differently"). The resource-permission triple therefore cannot drift; the tagging triple can — a change to the class, the status or the sentence has to be made in three files at once, and nothing in the crate fails if only two are changed.

The fix is the ARN counterpart of `permission_target`: one state-module step that asks `holds_resource` and hands back the tagging surface's refusal, which the three handlers call. It changes no response — each route still answers `crate::scaffolded::NOT_FOUND_CODE` at HTTP 404 with the same fixed `RESOURCE_NOT_FOUND_MESSAGE` — and leaves every existing test unchanged.

## Evidence

Copy 1 — services/service-com-amazonaws-ssmsap-ssmsap/src/ops/list_tags_for_resource.rs:184-188:

```
        if !region_state.holds_resource(&region, &input.resource_arn) {
            return Err(ListTagsForResourceError::not_found(
                crate::state::RESOURCE_NOT_FOUND_MESSAGE,
            ));
        }
```

Copy 2 — src/ops/tag_resource.rs:194-201:

```
        if !state
            .region(&region)
            .holds_resource(&region, &input.resource_arn)
        {
            return Err(TagResourceError::not_found(
                crate::state::RESOURCE_NOT_FOUND_MESSAGE,
            ));
        }
```

Copy 3 — src/ops/untag_resource.rs:197-204: the same block again, byte-for-byte with copy 2 apart from the error type:

```
        if !state
            .region(&region)
            .holds_resource(&region, &input.resource_arn)
        {
            return Err(UntagResourceError::not_found(
                crate::state::RESOURCE_NOT_FOUND_MESSAGE,
            ));
        }
```

The comment above each of the three is also a copy; tag_resource.rs:185-193 and untag_resource.rs:181-196 and list_tags_for_resource.rs:174-183 all state the same thing, e.g. tag_resource.rs:185-192: "The error CLASS this route reports that with is its own ([`crate::scaffolded::NOT_FOUND_CODE`], HTTP 404, carrying [`crate::state::RESOURCE_NOT_FOUND_MESSAGE`]) … Resolved through [`crate::state::RegionState::holds_resource`], the one place this service decides what an ARN names, so `TagResource` and `ListTagsForResource` cannot disagree about it."

The crate's own single-homed counterpart for the OTHER ARN-addressed surface — src/state.rs:2690-2703:

```
    pub fn permission_target(
        &self,
        region: &str,
        arn: &str,
        member_name: Option<&str>,
    ) -> Result<(), ValidationException> {
        if self
            .resolve_database(region, None, None, None, Some(arn))
            .is_some()
        {
            return Ok(());
        }
        Err(invalid_database_arn(member_name, arn))
    }
```

with the reason stated above it at src/state.rs:2667-2674: "ONE place decides whether a reference names a resource of this Region AND words the refusal, while the error channel stays the handler's — the three resource-permission calls (`PutResourcePermission`, `GetResourcePermission`, `DeleteResourcePermission`) each ask HERE and lift what comes back into their own modelled `ValidationException` variant. So no one of them can come to resolve a target through a different predicate, nor to word its refusal differently." Its three callers do exactly that: src/ops/put_resource_permission.rs:206-209, src/ops/get_resource_permission.rs:174-176, src/ops/delete_resource_permission.rs:198-201.

The same convention again at src/state.rs:2445-2453 (`listed_applications`: "ONE rule decides which applications such a listing reaches and how it refuses an id that reaches none, and each handler lifts the refusal into its own modelled error variant") and src/state.rs:2479-2483 (`registered_application`: "ONE rule decides whether an `ApplicationId` names an application registered here and ONE place words the refusal, while the error channel stays the handler's").

Test coverage that pins the behaviour a de-duplication must leave unchanged: tests/all/not_found_error_families.rs:250-361 (`the_tagging_routes_refuse_an_unresolvable_arn_on_their_own_not_found_class`), which drives all three routes (`Tagging::ALL`, tests/all/not_found_error_families.rs:115) across seven ARN forms and asserts HTTP 404, `NOT_FOUND_CODE`, the `x-amzn-errortype` header and the exact `RESOURCE_NOT_FOUND_MESSAGE`; plus tests/all/resource_tags.rs, tests/all/tag_resource.rs and tests/all/untag_resource.rs.

## Steps to Reproduce

1. Open src/ops/list_tags_for_resource.rs:174-188, src/ops/tag_resource.rs:185-201 and src/ops/untag_resource.rs:181-204 side by side: the `holds_resource`-plus-`not_found(RESOURCE_NOT_FOUND_MESSAGE)` block and its explanatory comment are repeated three times.
2. Open src/state.rs:2663-2703 and see that the equivalent two-step for the resource-permission surface IS single-homed as `permission_target`, whose doc states that this is exactly what keeps its three callers from wording the refusal differently; src/state.rs:2445-2473 and 2475-2497 state the same convention for `listed_applications` and `registered_application`.
3. Confirm the fix is response-preserving: hoist the block into one state-module step (the ARN counterpart of `permission_target`) that the three handlers call with one `map_err`/`?`, then re-run tests/all/not_found_error_families.rs, tests/all/resource_tags.rs, tests/all/tag_resource.rs and tests/all/untag_resource.rs unchanged — every refusal still carries HTTP 404, `crate::scaffolded::NOT_FOUND_CODE` and the fixed `RESOURCE_NOT_FOUND_MESSAGE`.
