Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: f3ec1f6eb7ad4f1cc706d86b3d440f44feb66975

# CreateScope applies none of UpdateScope's target checks, so it mints scopes UpdateScope can never edit

_Filed: 2026-12-07T15:30:47Z_
_Operation: CreateScope | Class: validation_

> _Note: this issue was identified against the code base at commit `f3ec1f6eb7ad4f1cc706d86b3d440f44feb66975`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateScope` stores `input.targets` verbatim: the handler checks neither the per-scope target ceiling nor the Region rule that `UpdateScope` enforces on exactly the same list.

1. Ceiling. `MAX_SCOPE_TARGETS` (100) is documented as what "caps what the STORE ends up holding across calls", justified by the claim that the boundary validator already caps one request at `@length(1, 99)`. The model actually gives `TargetResourceList` `@length(min 1, max 1000)`, so up to 1000 targets reach the handler and CreateScope stores all of them. `CreateMonitor` guards its own lists for precisely this reason ("so the cap cannot be sidestepped by creating the oversized monitor instead of growing it"); CreateScope does not. Worse, the resulting record is permanently un-editable: `UpdateScope` decides the ceiling on the MERGED list, so every later update of that scope — including a delete-only request that carries no additions at all — is refused with a ValidationException naming `resourcesToAdd`.

2. Region. `UpdateScope` refuses any target whose `region` is not the request's Region. CreateScope accepts one, so the store can hold a Region/account pair that the update path declares invalid: the same pair is admissible through create and inadmissible through update.

## Evidence

Model (smithy_query operation=CreateScope): `"targets": {"target": "TargetResourceList", "length": {"min": 1, "max": 1000}, "required": true, "type": "list"}` — and the same shape on UpdateScope's two members.

The crate's contradicting claim, src/state.rs:186-199: "The most targets one scope's `targets` list holds, and the most targets one request may name in either of `UpdateScope`'s two lists. ... `TargetResourceList` carries `@length(1, 99)` on `UpdateScope`'s own members, so the boundary validator already caps ONE request's lists; this is what caps what the STORE ends up holding across calls." (`pub const MAX_SCOPE_TARGETS: usize = 100;`)

CreateScope's handler never looks at the length — src/ops/create_scope.rs:240-257 mints the record with `targets: input.targets,` (line 248) and the only refusals before it are the idempotency replay and the two scope quotas (lines 192-234).

The sibling that does guard it, src/ops/create_monitor.rs:267-284: "Neither resource list carries a `@length`, so the boundary validator caps neither: a monitor this emulator cannot hold is refused here, with the same ceiling `UpdateMonitor` enforces, so the cap cannot be sidestepped by creating the oversized monitor instead of growing it."

The stuck-state half, src/ops/update_scope.rs:274-282:
```
if targets.len() > crate::state::MAX_SCOPE_TARGETS {
    return Err(UpdateScopeErrorModeled::ValidationException(
        crate::state::field_validation(
            "resourcesToAdd",
            crate::state::too_many_targets(targets.len()),
        ),
    )
```
(`targets` is `merged_targets(&scope.targets, &to_delete, &to_add)`, so a request carrying only `resourcesToDelete` trips it too.)

The Region rule CreateScope skips, src/ops/update_scope.rs:220-226: "Network Flow Monitor generates metrics for the Region it runs in, so a target this request would ADD has to name the Region the request is made in." + `if to_add.iter().any(|target| target.region != region) { ... cross_region_target() ... }`. Two tests incidentally build cross-Region-target scopes through the create path and assert 200 (tests/all/scope_referential_integrity.rs:308-323, signed `us-west-2` with target `us-east-1`; tests/all/wire_status_and_error_classes.rs:504-509), but neither states a reason for the mismatch — the Region rule itself is pinned only for UpdateScope (tests/all/control_plane_updates.rs:340-416, "RULE B is about the Region the REQUEST is made in").

## Steps to Reproduce

1. CreateScope with 200 distinct targets (well inside the model's `@length(1, 1000)`, well past `MAX_SCOPE_TARGETS = 100`) — accepted, 200, and GetScope reports all 200 targets.
2. UpdateScope(scopeId=<that scope>, {"resourcesToDelete": [<one of those targets>]}) — refused 400 `resourcesToAdd: 199 targets, more than the 100 one scope holds in this emulator`, although the request carries no addition and would have shrunk the list. Every later edit of the scope is refused the same way.
3. Region half: sign a request for `us-west-2` and CreateScope(targets=[{region:'us-east-1', ...}]) — accepted and stored; UpdateScope on the same scope with `resourcesToAdd=[{region:'us-east-1', ...}]` is refused with "The target region must match the service region".
