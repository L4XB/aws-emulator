Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.interconnect#Interconnect
Issue-Commit: ae78e1a06efe60bd0eeedb90887c2519ca02aa35

# The provider- and attach-point-filter verdicts are mapped to refusals by hand in the two listings, although every other verdict in this crate travels through a shared refusal trait

_Filed: 2026-12-11T02:43:55Z_
_Operation: ListConnections | Class: maintainability_

> _Note: this issue was identified against the code base at commit `ae78e1a06efe60bd0eeedb90887c2519ca02aa35`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate has one established way of turning a shared verdict into an operation's own modelled refusal: the verdict function decides WHAT is wrong and the wording, a `*Refusal` trait decides only WHICH variant of the calling operation's error channel it travels in, and the shared `judge_*` function does the mapping once. `TagInputRefusal`/`judge_tag_write`, `CursorRefusal`/`judge_cursor`, `EnvironmentRefusal`/`environment_in_region_or_refuse`, `ArnRefusal`/`judge_connection_arn` and `AttachPointRefusal`/`judge_attach_point_value` are all built that way, and each trait's own doc states why ("A handler therefore cannot classify or word this refusal differently from its neighbour").

Two filter verdicts escape that pattern, in the two listings:

1. `provider_violation` is mapped to `InterconnectValidationException` by hand TWICE — once in `ListConnections` and once in `ListEnvironments`. The same rule ("the value a `Provider` member carries is outside its modelled length, so the request is at fault") is turned into a refusal in two independent places, so one copy can be changed (to a different modelled shape, or to wrap the message) without the other.

2. `ListConnections` maps the attach-point VALUE verdict by hand too — calling `crate::state::attach_point_violation` directly and constructing the error itself — although the crate already owns exactly that mapping as `crate::state::judge_attach_point_value::<E>`, which both writers of a connection's attach point (`CreateConnection`, `AcceptConnectionProposal`) call. Its own doc says the judgement is kept in one place so "the same malformed value is refused the same way and worded the same way whichever operation carried it", and `ListConnections`' comment claims to apply "the one rule every reader of an `AttachPoint` applies" while in fact reaching past the sharing helper to the raw verdict.

No response changes: both hand-rolled copies already produce the same code and the same sentence the shared path would. The defect is purely that one rule's class-and-wording decision exists in three places instead of one, so the copies can drift.

## Evidence

The crate's stated sharing pattern — services/service-com-amazonaws-interconnect-interconnect/src/state.rs:1843-1859:
```
/// The refusal a TAG-INPUT verdict can call for, in the error channel of the operation
/// that asked for it.
///
/// Every operation of this service carries its own modelled error enum, so the rule
/// deciding WHICH refusal a verdict about the tags a request would write
/// ... lives once — in [`judge_tag_write`] ... and an operation that writes or removes tags supplies only
/// this: which variant of its own channel that refusal travels in. A handler therefore
/// cannot classify or word this refusal differently from its neighbour.
pub trait TagInputRefusal: Sized {
```
and the same construction for cursors — state.rs:2534-2548 (`pub trait CursorRefusal`), for environments — state.rs:2845-2862 (`pub trait EnvironmentRefusal`), for ARNs — state.rs:1627-1643 (`pub trait ArnRefusal`), and for attach points — state.rs:953-972:
```
/// Judge the VALUE an `AttachPoint` carries against its own member's modelled
/// constraints ([`attach_point_violation`]), through the refusal channel the calling
/// operation declares ...
/// The judgement itself stays in one place, so
/// the same malformed value is refused the same way and worded the same way whichever
/// operation carried it.
pub fn judge_attach_point_value<E: direct_connect::AttachPointRefusal>(
    attach_point: &AttachPoint,
) -> Result<(), E> {
    match attach_point_violation(attach_point) {
        Some(message) => Err(E::invalid_attach_point(message)),
        None => Ok(()),
    }
}
```

COPY 1 of the provider mapping — src/ops/list_connections.rs:194-203:
```
        if let Some(message) = input
            .provider
            .as_ref()
            .and_then(crate::state::provider_violation)
        {
            return Err(ListConnectionsErrorModeled::InterconnectValidationException(
                InterconnectValidationException { message },
            )
            .into());
        }
```

COPY 2 of the provider mapping — src/ops/list_environments.rs:183-192:
```
        if let Some(message) = input
            .provider
            .as_ref()
            .and_then(crate::state::provider_violation)
        {
            return Err(ListEnvironmentsErrorModeled::InterconnectValidationException(
                InterconnectValidationException { message },
            )
            .into());
        }
```

The attach-point value verdict mapped by hand, bypassing the crate's own `judge_attach_point_value` — src/ops/list_connections.rs:175-187:
```
        // invalid input by the one rule every reader of an `AttachPoint` applies
        // (`crate::state::attach_point_violation`), rather than compared against every
        // stored connection and answered with the empty page it can never match.
        if let Some(message) = input
            .attach_point
            .as_ref()
            .and_then(crate::state::attach_point_violation)
        {
            return Err(ListConnectionsErrorModeled::InterconnectValidationException(
                InterconnectValidationException { message },
            )
            .into());
        }
```
while the two sibling readers of the same union go through the shared mapping — src/ops/create_connection.rs:242:
```
    crate::state::judge_attach_point_value::<CreateConnectionError>(&input.attach_point)
```
and src/ops/accept_connection_proposal.rs:232:
```
    crate::state::judge_attach_point_value::<AcceptConnectionProposalError>(&input.attach_point)
```

The one verdict both provider copies call — state.rs:739-749 (`pub fn provider_violation(provider: &Provider) -> Option<String>`), which already owns the wording.

Test coverage that pins the responses a refactor must leave unchanged: tests/all/provider_member_constraints.rs:134-138 drives BOTH listings (`("ListConnections", "connections"), ("ListEnvironments", "environments")`) and asserts the same status, code and sentence for an over-long provider name (lines 181, 257); tests/all/attach_point_member_constraints.rs:318-332 and 530 drive the `ListConnections` `attachPoint` filter against the same `not_a_connection_arn_message` the writers are asserted on (line 131), and tests/all/attach_point_value_refusal_is_one_judgement.rs pins the writers' side.

## Steps to Reproduce

1. Open src/ops/list_connections.rs:194-203 and src/ops/list_environments.rs:183-192 — the same `provider_violation` verdict is turned into `InterconnectValidationException` by two independent blocks.
2. Open src/ops/list_connections.rs:178-187 — the attach-point value verdict is likewise mapped by hand, calling `crate::state::attach_point_violation` directly.
3. Compare with src/ops/create_connection.rs:242 and src/ops/accept_connection_proposal.rs:232, which reach the same verdict through `crate::state::judge_attach_point_value::<E>` (state.rs:965-972), the crate's own single mapping for it.
4. Compare with how every other shared verdict in this crate is mapped: state.rs:1853 (`TagInputRefusal`), state.rs:2542 (`CursorRefusal`), state.rs:2855 (`EnvironmentRefusal`), state.rs:1636 (`ArnRefusal`) — each trait's doc states that a handler supplies only which variant of its own channel the refusal travels in.
5. Observe that changing the class or wording in one of the two provider blocks leaves the other answering differently, which is exactly what those traits exist to prevent; tests/all/provider_member_constraints.rs and tests/all/attach_point_member_constraints.rs pin the current responses, so consolidating the mapping must change no response.
