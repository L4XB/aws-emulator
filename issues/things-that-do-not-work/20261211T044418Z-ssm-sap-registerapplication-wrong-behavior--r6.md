Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: 0cea42d51abf26055e7bf71823bc44da32f7d3cf

# An unanswered EC2 hop is reported as a SUCCESSful discovery, which run_document's own contract says None never means

_Filed: 2026-12-11T04:44:18Z_
_Operation: RegisterApplication | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0cea42d51abf26055e7bf71823bc44da32f7d3cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::discovery::run_document` answers `Option<String>`: `Some(refusal)` means the discovery could not be carried out, `None` means it can complete. Its own doc fixes that contract, and the module doc states the rule for a hop that gets no answer about the instance: nothing may be invented from it.

But two of the function's own code paths return `None` WITHOUT the instance having been answered for:

1. EC2 answered the `DescribeInstances` but reported no state for the instance (`reported_state` -> `None`): the arm only logs at `warn` and falls through to the loop's `None` at the end.
2. EC2 refused the hop with anything outside the `InvalidInstanceID` family — including "no EC2 mounted beside this service" and "a hop that reached no service that could answer": the arm only logs at `warn` and falls through.

`RegisterApplication` then reads `discovery_refusal.is_some()` as the WHOLE decision, so both of those paths land the application in `APPLICATION_STATUS_ACTIVATED` / `DISCOVERY_STATUS_SUCCESS` and file the registration's operation record as `SUCCESS` (`record_operation_outcome(..., discovery_refusal)` with `None` -> `OPERATION_STATUS_SUCCESS`). That is precisely "a discovery result it did not get", and it also flips `discovery_completed` to true (`StoredApplication::settle`), which is what `registered_successfully()` gates `StartConfigurationChecks`, `UpdateApplicationSettings` and `StartApplicationRefresh` on. So a registration naming an Amazon EC2 instance nobody holds a record of is reported as a fully discovered, managed SAP system whenever EC2's reply is anything other than an `InvalidInstanceID.*` refusal.

`StartApplicationRefresh` calls the same helper and reads its answer the same way, so a re-discovery that was never carried out settles as `DISCOVERY_STATUS_SUCCESS` and clears the `StatusMessage` of a previous genuine failure.

## Evidence

The contract the helper documents for `None` — services/service-com-amazonaws-ssmsap-ssmsap/src/state/discovery.rs:61-63:
```
/// `None` is a discovery that can complete: every instance named is one the owner of
/// instances answers for and reports ready to take a document. Otherwise the refusal
/// [`document_refusal`] words for the FIRST instance no document could be run on
```

The rule the module states for an unanswered hop — services/service-com-amazonaws-ssmsap-ssmsap/src/state/discovery.rs:20-23:
```
//! Nothing is invented when EC2 cannot be ASKED either (no EC2 mounted beside this
//! service, or a hop that reached no service that could answer): the hop is logged at
//! `warn` and the discovery is not judged by it, because this service observed nothing
//! about the instance and must not report a discovery result it did not get.
```

The code that breaks it — services/service-com-amazonaws-ssmsap-ssmsap/src/state/discovery.rs:102-112 (EC2 answered nothing about the instance; the comment claims no result is invented, yet the function falls through to `None`):
```
                None => {
                    // A describe of ONE instance either reports it or refuses the id, so a
                    // reply that reports nothing about it is no answer about the instance:
                    // this service observed nothing, and invents no discovery result.
                    ::tracing::warn!(
```
and services/service-com-amazonaws-ssmsap-ssmsap/src/state/discovery.rs:134-137 (only an `InvalidInstanceID` code returns a refusal; everything else falls through):
```
                if unresolved {
                    return Some(document_refusal(region, instance_id));
                }
```
with services/service-com-amazonaws-ssmsap-ssmsap/src/state/discovery.rs:140 closing the loop as `None`.

The caller that turns that `None` into a reported discovery result — services/service-com-amazonaws-ssmsap-ssmsap/src/ops/register_application.rs:443-452:
```
                    status: if discovery_refusal.is_some() {
                        crate::state::APPLICATION_STATUS_FAILED.to_string()
                    } else {
                        crate::state::APPLICATION_STATUS_ACTIVATED.to_string()
                    },
                    discovery_status: if discovery_refusal.is_some() {
                        crate::state::DISCOVERY_STATUS_REGISTRATION_FAILED.to_string()
                    } else {
                        crate::state::DISCOVERY_STATUS_SUCCESS.to_string()
                    },
```
and the handler doc that states the same two-way reading — services/service-com-amazonaws-ssmsap-ssmsap/src/ops/register_application.rs:436-439:
```
//! A discovery that can be carried out
//! leaves it ACTIVATED with a SUCCESS discovery — the instant its components exist —
//! and one that cannot leaves it FAILED with a REGISTRATION_FAILED
```

The same read in the refresh path — services/service-com-amazonaws-ssmsap-ssmsap/src/ops/start_application_refresh.rs:239-243:
```
                discovery_status: if discovery_refusal.is_some() {
                    crate::state::DISCOVERY_STATUS_REFRESH_FAILED.to_string()
                } else {
                    crate::state::DISCOVERY_STATUS_SUCCESS.to_string()
                },
```

Test coverage: `tests/all/registration_outcome.rs`, `tests/all/component_discovery.rs` and `tests/all/refresh_discovery.rs` drive the harness with no EC2 mounted beside the service, i.e. exactly the unanswered-hop path, and assert the ACTIVATED/SUCCESS outcome; nothing in the crate exercises an EC2 reply that reports no state for the instance.

## Steps to Reproduce

1. Read services/service-com-amazonaws-ssmsap-ssmsap/src/state/discovery.rs:61-63 — the documented meaning of the helper's `None`: "every instance named is one the owner of instances answers for and reports ready to take a document".
2. Read discovery.rs:102-112 — EC2 answered but reported no state for the instance: the arm only logs and falls through, so `run_document` ends at discovery.rs:140 with `None`.
3. Read discovery.rs:121-137 — any error whose code is not in the `InvalidInstanceID` family (including no EC2 mounted) also only logs and falls through to that same `None`.
4. Read register_application.rs:443-452 — `discovery_refusal.is_some()` is the whole decision, so `None` stores `APPLICATION_STATUS_ACTIVATED` + `DISCOVERY_STATUS_SUCCESS`, and register_application.rs:488-494 files the operation record with no refusal, i.e. terminal `SUCCESS`.
5. Observe the consequence: `StoredApplication::settle` (state.rs:923-925) sets `discovery_completed = true` on that SUCCESS, so `registered_successfully()` (state.rs:1053-1055) now admits StartConfigurationChecks / UpdateApplicationSettings / StartApplicationRefresh against an application whose instance was never answered for — the discovery result the module doc at discovery.rs:20-23 says must not be reported.
