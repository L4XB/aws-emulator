Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: af93e56ab54424a12b08ecb0180959688a61ff90

# token_replay decides the parameter conflict before the "resource no longer in state" branch, so a clientToken whose resource was deleted is refused 409 forever and the 409 names the deleted resource

_Filed: 2026-12-09T08:37:19Z_
_Operation: CreatePolicyStore | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `af93e56ab54424a12b08ecb0180959688a61ff90`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::ops::token_replay` is the one `@idempotencyToken` replay decision all four creates of this crate reach (`CreatePolicyStore`, `CreatePolicy`, `CreatePolicyTemplate`, `CreateIdentitySource`). Its own `TokenReplay::FreshCreate` documentation enumerates three cases that must answer "not an answerable replay — carry on as a fresh create", the third being "it holds one whose resource is no longer in state", with the stated reason that "a modelled error would make the token unusable for ever because the resource it once named was deleted".

The implementation only reaches that third case AFTER the parameter comparison. So the branch it documents is conditional on the parameters matching:

* same token + SAME parameters, recorded resource deleted -> `recorded(..)` is `None` -> `FreshCreate` (the documented outcome);
* same token + DIFFERENT parameters, recorded resource deleted -> `ConflictException`, which is exactly the "modelled error [that] would make the token unusable for ever because the resource it once named was deleted" the doc says must not happen. The token stays unusable for the rest of `crate::state::CLIENT_TOKEN_TTL` (eight hours), even though the ledger entry points at nothing.

Second symptom of the same defect: the `ConflictException` that path raises is built from `record.resource_id`, i.e. the id of a resource that is no longer in state and that this request never referenced — while `crate::ops::conflict`'s own doc quotes the model for that member as "the list of resources referenced with this failed request". A client that reads `resources` to learn what it collided with is handed an id that `GetPolicyStore` answers 404 for.

The fix is an ordering one inside `token_replay`: establish whether the recorded resource is still in state before deciding the conflict, so the documented `FreshCreate` branch applies to a stale record whatever the parameters are.

## Evidence

The rule the helper states for itself — services/service-com-amazonaws-verifiedpermissions-verifiedpermissions/src/ops/mod.rs:1121-1130:
```
pub enum TokenReplay<Resource> {
    /// This call is not an answerable replay: it carried no `clientToken`, the
    /// ledger holds no unexpired record for that token under this operation, or
    /// it holds one whose resource is no longer in state (only a delete can do
    /// that, so there is nothing to answer the replay with, and a modelled error
    /// would make the token unusable for ever because the resource it once named
    /// was deleted). The call carries on as a fresh create, whose
    /// `record_idempotency` then replaces a stale record.
    FreshCreate,
```

The code under it, which checks that condition only on the matching-parameters branch — src/ops/mod.rs:1176-1189:
```
    let Some(record) = state.idempotency_replay(operation, token) else {
        return Ok(TokenReplay::FreshCreate);
    };
    if record.parameters != parameters {
        return Err(conflict([resource_conflict(
            &record.resource_id,
            resource_type,
        )]));
    }
    Ok(match recorded(state, &record.resource_id) {
        Some(resource) => TokenReplay::FirstCall(resource),
        None => TokenReplay::FreshCreate,
    })
```

What that conflict's `resources` member is documented to be — src/ops/mod.rs:1001-1004 (doc of `conflict`):
```
/// `resources` is "the list of resources referenced with this failed request"
/// (`smithy_query(query="shape", shape="ConflictException")`), so a client
/// learns WHICH resource it collided with by reading structured members rather
/// than by regexing prose
```

The ledger entry outlives the resource: `record_idempotency` (src/state.rs:1219-1248) is the only writer of `client_tokens` and nothing removes an entry when the resource it names is deleted — `DeletePolicyStore` removes the store and the aliases pointing at it and touches `client_tokens` not at all (src/ops/delete_policy_store.rs:172-175):
```
        state.policy_stores.remove(&store_id);
        state
            .aliases
            .retain(|_, alias| alias.policy_store_id != store_id);
```
and the record is only forgotten by the clock, after `CLIENT_TOKEN_TTL` (src/state.rs:323, `idempotency_replay`'s `retain` at src/state.rs:1208-1211).

Test coverage: the crate's idempotency suites (tests/all/idempotency_parameter_escaping.rs, tests/all/create_time_tag_limit.rs) exercise replay and conflict for live resources only; no case deletes the recorded resource first, so neither the forever-409 nor the stale `resources` entry is pinned by a test.

## Steps to Reproduce

1. CreatePolicyStore { clientToken: "t1", validationSettings: { mode: "OFF" } } -> note the returned policyStoreId S.
2. DeletePolicyStore { policyStoreId: S } -> 200 (the ledger entry ("CreatePolicyStore", "t1") -> S survives).
3. CreatePolicyStore { clientToken: "t1", validationSettings: { mode: "STRICT" } } -> observed: 409 ConflictException whose resources list is [{ resourceId: S, resourceType: "POLICY_STORE" }] — a resource that no longer exists and that this request never referenced; the token answers 409 for any differing parameters until CLIENT_TOKEN_TTL (8 h) expires.
4. Contrast: CreatePolicyStore { clientToken: "t1", validationSettings: { mode: "OFF" } } after step 2 takes the `recorded(..) == None` branch and creates a NEW store — the `FreshCreate` the TokenReplay doc says a record "whose resource is no longer in state" must produce.
5. The same two steps reproduce on CreatePolicy / CreatePolicyTemplate / CreateIdentitySource via DeletePolicy / DeletePolicyTemplate / DeleteIdentitySource, since all four call the one `token_replay`.
