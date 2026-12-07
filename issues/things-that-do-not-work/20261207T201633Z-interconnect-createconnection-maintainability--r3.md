Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 25dda770200181d76dff660481015442c4fa7fdf

# The attach-point member-constraint refusal is mapped by hand in direct_connect::judge_attach_point, although the crate already shares that mapping as judge_attach_point_value

_Filed: 2026-12-07T20:16:33Z_
_Operation: CreateConnection | Class: maintainability_

> _Note: this issue was identified against the code base at commit `25dda770200181d76dff660481015442c4fa7fdf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate states, and shares, exactly one rule for "the value an `AttachPoint` carries is outside its own member's modelled @length/@pattern, so the request is at fault": `crate::state::judge_attach_point_value`, which turns `attach_point_violation`'s verdict into the calling operation's `AttachPointRefusal::invalid_attach_point`. One of the two halves of the attach-point judgement calls that helper (`judge_attach_point_in_store`). The other half, `direct_connect::judge_attach_point`, re-implements the identical two lines inline instead of calling it — same input (`&AttachPoint`), same generic bound (`E: AttachPointRefusal`), same verdict function, same refusal constructor. So the same rule exists twice in this crate's own code and the two copies can drift: a change to how a malformed attach point is refused (for instance routing it through a different refusal method, or pre-normalising the value before the verdict) reaches one writer's path and silently not the other's, even though both paths are reached by the SAME request — `CreateConnection`/`AcceptConnectionProposal` run `judge_attach_point_in_store` under the store lock and then `direct_connect::judge_attach_point` off it.

The fix is to replace the inline block in `direct_connect::judge_attach_point` with the call the sibling already makes, `crate::state::judge_attach_point_value::<E>(attach_point)?;`. Because `judge_attach_point_value` is literally a `match` over the same `attach_point_violation` into the same `E::invalid_attach_point`, every status, error code and message stays byte-identical and every existing test keeps passing.

## Evidence

The shared rule, with the refusal mapping, in `services/service-com-amazonaws-interconnect-interconnect/src/state.rs:938-945`:

```
pub fn judge_attach_point_value<E: direct_connect::AttachPointRefusal>(
    attach_point: &AttachPoint,
) -> Result<(), E> {
    match attach_point_violation(attach_point) {
        Some(message) => Err(E::invalid_attach_point(message)),
        None => Ok(()),
    }
}
```

Its own doc states it is meant to be the one place: "The judgement itself stays in one place, so the same malformed value is refused the same way and worded the same way whichever operation carried it." (`src/state.rs:935-937`)

Copy 1 — the sibling half calls it, `src/state.rs:1096-1102`:

```
pub fn judge_attach_point_in_store<E: direct_connect::AttachPointRefusal>(
    store: &ComAmazonawsInterconnectInterconnectState,
    region: &str,
    attach_point: &AttachPoint,
    environment_id: &str,
) -> Result<(), E> {
    judge_attach_point_value::<E>(attach_point)?;
```

Copy 2 — the gateway half hand-rolls it, `src/state/direct_connect.rs:256-265`:

```
pub async fn judge_attach_point<E: AttachPointRefusal>(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    attach_point: &AttachPoint,
    environment: Option<&Environment>,
    environment_id: &str,
) -> Result<(), E> {
    if let Some(message) = crate::state::attach_point_violation(attach_point) {
        return Err(E::invalid_attach_point(message));
    }
```

Both copies are reached by one request: `src/ops/create_connection.rs:386-391` calls `judge_attach_point_in_store::<CreateConnectionError>(..)` and `src/ops/create_connection.rs:457-464` then calls `direct_connect::judge_attach_point::<CreateConnectionError>(..)`; `src/ops/accept_connection_proposal.rs:378-383` and `:492-499` do the same pair.

The module doc of `direct_connect::judge_attach_point` itself names the shared helper as the owner of this half of the rule (`src/state/direct_connect.rs:231-235`): "The value the union carries is held to its member's OWN modelled constraints FIRST ([`crate::state::attach_point_violation`]), so a value that is not an identifier of its kind is invalid input" — the judgement it then duplicates rather than delegates.

Test coverage that pins the responses this change must not alter: `tests/all/attach_point_member_constraints.rs` ("RULE: the value an `AttachPoint` carries is held to its OWN member's modelled `@length` and `@pattern` by every operation the union reaches", lines 6-13, with rows over both members, both writers and two Regions) and `tests/all/attach_point_judgement_is_shared.rs` ("The ONE attach-point judgement both writers of a connection's attach point are held to", lines 3-13), plus `tests/all/create_connection_attach_point_validation.rs` and `tests/all/refusals_and_gateway_attach_points.rs`.

## Steps to Reproduce

1. Open services/service-com-amazonaws-interconnect-interconnect/src/state.rs and read `judge_attach_point_value` at lines 938-945 — the shared `attach_point_violation` -> `E::invalid_attach_point` mapping.
2. Read `judge_attach_point_in_store` at lines 1096-1102 in the same file: its first statement is `judge_attach_point_value::<E>(attach_point)?;`.
3. Open services/service-com-amazonaws-interconnect-interconnect/src/state/direct_connect.rs and read `judge_attach_point` at lines 256-265: the same mapping is written out inline as `if let Some(message) = crate::state::attach_point_violation(attach_point) { return Err(E::invalid_attach_point(message)); }` instead of calling the helper.
4. Confirm one request reaches both copies: src/ops/create_connection.rs:386-391 (in-store half) and src/ops/create_connection.rs:457-464 (gateway half); likewise src/ops/accept_connection_proposal.rs:378-383 and :492-499.
5. Verify the two copies are interchangeable: `judge_attach_point` is already generic over `E: AttachPointRefusal`, the exact bound `judge_attach_point_value` requires, so substituting the call changes no response.
6. Run the suites that pin the wording and class of the refusal — tests/all/attach_point_member_constraints.rs, tests/all/attach_point_judgement_is_shared.rs, tests/all/create_connection_attach_point_validation.rs — and confirm they are unchanged before and after.
