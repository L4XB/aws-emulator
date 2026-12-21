Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.ssmguiconnect#SSMGuiConnect
Issue-Commit: b5e7eb6a010a4720c980bc266625acca02bbc348

# Just-in-time gate reports an unreachable store as "account not enrolled" (403) instead of the modelled server error

_Filed: 2026-12-16T22:23:27Z_
_Operation: UpdateConnectionRecordingPreferences | Class: error-response_

> _Note: this issue was identified against the code base at commit `b5e7eb6a010a4720c980bc266625acca02bbc348`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateConnectionRecordingPreferences` is gated on `crate::state::just_in_time_node_access::account_is_enrolled`, which answers the gate from Systems Manager's store handle with `Option::is_some_and`. That folds TWO different conditions into one answer: "the account holds no approval policy" (a true fact about the account) and "this emulator could not obtain the store handle at all" (an infrastructure failure, which is `None` rather than `Some(store-with-no-policy)`). In the second case the handler answers HTTP 403 `AccessDeniedException` with the message `Just-in-time node access is not enabled. You must set up just-in-time node access to record RDP connections.` — a claim about the account's state that the emulator never established.

This crate states the opposite rule for exactly that situation in two places: `crate::state::service_state`'s own contract sentence, and the Update handler's store branch, which answers `InternalServerException` (the modelled 500) when the handle for this service's store is `None`. Both `service_state` helpers resolve the handle the same way (a downcast of the engine), so the two are `None` under the same condition, yet one answers the modelled server error and the other answers a denial. The crate's other cross-service store read (`crate::state::authorization::caller`) documents its own missing-store default explicitly; the gate documents only two causes of `false`, neither of them an unobtainable store handle.

## Evidence

The gate conflates the two cases — `services/service-com-amazonaws-ssmguiconnect-ssmguiconnect/src/state/just_in_time_node_access.rs:48-50`:
```rust
    let region = super::request_region(parts);
    ssm_store::service_state(engine)
        .is_some_and(|ssm| ssm.lock().has_access_request_approval_policy(&region))
```
while its own doc enumerates only two causes of `false` (`just_in_time_node_access.rs:40-42`): "`false` for a fresh account, which holds no approval policy anywhere — the state AWS leaves an account in until the workflow is set up — and `false` again once the policy that enrolled a Region is gone."

The rule this crate states for a `None` store handle — `services/service-com-amazonaws-ssmguiconnect-ssmguiconnect/src/state.rs:1095-1104`:
```rust
/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsSsmguiconnectSsmguiconnectState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsSsmguiconnectSsmguiconnectState>)
}
```
and the Update handler honouring it — `src/ops/update_connection_recording_preferences.rs:260-269`:
```rust
        let Some(state) = crate::state::service_state(&*self.engine) else {
            audit(Self::NAME, ctx, AuditOutcome::StoreUnavailable);
            return Err(UpdateConnectionRecordingPreferencesErrorModeled::InternalServerException(
                InternalServerException {
                    message: "the connection recording preferences store is unavailable"
```
The same handler's doc (`src/ops/update_connection_recording_preferences.rs:44-47`) states the separation the gate breaks: "so a store this emulator cannot reach is reported to a call nothing earlier refused, and never in place of the refusal an earlier stage owes" — here an unreachable store is reported AS the earlier stage's refusal. The 403 it answers with is wired at `src/ops/update_connection_recording_preferences.rs:242-253`.

The sibling cross-crate read in this crate takes the opposite, documented default — `src/state/authorization.rs:287-289`:
```rust
        // No STS store on this engine: the only identity a request can present is the
        // account's own published credential, which holds no identity policy.
        None => Ok(sts_store::ambient_identity()),
```

Test coverage: `tests/all/jit_node_access_gate_and_error_messages.rs` exercises the gate only with the store present (enrolled / not enrolled), so no test pins the unobtainable-handle case either way.

## Steps to Reproduce

1. Read `src/state/just_in_time_node_access.rs:48-50`: the gate answers `false` both when the store exists without an approval policy and when `ssm_store::service_state(engine)` yields `None`.
2. Read `services/service-com-amazonaws-ssm-amazonssm/src/state.rs:4896-4902` and `src/state.rs:1098-1104`: both `service_state` helpers are the same engine downcast, so they are `None` under the same condition.
3. Serve `UpdateConnectionRecordingPreferences` on an engine for which the handle cannot be obtained: the gate at `src/ops/update_connection_recording_preferences.rs:242-253` runs first and answers 403 `AccessDeniedException` ("Just-in-time node access is not enabled..."), so the 500 `InternalServerException` branch at lines 260-269 — the branch this crate declares for an unreachable store — is never reached.
4. Compare with `src/state/authorization.rs:287-289`, where the same crate documents and takes the opposite default for a store it cannot read.
