Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.computeoptimizerautomation#ComputeOptimizerAutomationService
Issue-Commit: b93af200e0244328ce817ff8fa7dbabf63365c12

# The "resolve a replayed client token's event and report it" rule is open-coded in both event-initiating handlers

_Filed: 2026-12-19T21:25:03Z_
_Operation: StartAutomationEvent | Class: maintainability_

> _Note: this issue was identified against the code base at commit `b93af200e0244328ce817ff8fa7dbabf63365c12`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StartAutomationEvent` and `RollbackAutomationEvent` each open-code the same rule for an idempotent replay: read the `TokenSubject::Event` id off the ledger record, reach the event through the store's retrievable lookup at the handler's clock reading, and answer either the projected event or this service's fixed 404. The two copies are character-for-character the same apart from where `now` is bound, so they can drift: a change to how a replay resolves its subject (another `TokenSubject` kind, a different lookup, a different refusal for a subject the store can no longer reach) has to be made twice, and a change made in only one of them leaves the two event-initiating operations answering one and the same replayed token two different ways.

That is against this crate's own stated convention for a rule two handlers share. `state.rs` single-homes exactly this kind of two-handler rule and says why — the revision comparison lives in `revision_violation` so "every mutation of a rule refuses the same requests with the same report", the selection both event listings read lives once in `event_selection.rs` so "the two cannot drift apart", and the page-walk entry lives once in `page_entry_cursor`. The fix is the same shape those took: one accessor (on `TokenSubject`/`EventStore`) that answers "the event this replayed record acted on at `now`", called from both handlers. No response and no existing test changes — the resolved event, the projection and the 404 stay exactly what they are today.

## Evidence

Copy 1 — services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/src/ops/start_automation_event.rs:225-243:
```
            crate::state::TokenOutcome::Replay(record) => {
                let replayed = record
                    .subject
                    .as_ref()
                    .and_then(crate::state::TokenSubject::event_id)
                    .map(str::to_string);
                let now = ::std::time::SystemTime::now();
                return match replayed.and_then(|id| guard.events.retrievable_mut(&id, now)) {
                    // The retrievable lookup has already materialised the status
                    // the clock made due, so a replay never claims an automation
                    // is still running after it has settled.
                    Some(event) => Ok(output_for(event)),
                    // The event the token started is out of every query's reach
                    // ...
                    None => Err(not_found()),
                };
            }
```

Copy 2 — services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/src/ops/rollback_automation_event.rs:231-248:
```
            crate::state::TokenOutcome::Replay(record) => {
                let replayed = record
                    .subject
                    .as_ref()
                    .and_then(crate::state::TokenSubject::event_id)
                    .map(str::to_string);
                return match replayed.and_then(|id| guard.events.retrievable_mut(&id, now)) {
                    // The retrievable lookup has already materialised the status
                    // the clock made due, so a replay never claims a rollback is
                    // still running after it has settled.
                    Some(event) => Ok(output_for(event)),
                    // The event the token acted on is out of every query's reach
                    // ...
                    None => Err(not_found()),
                };
            }
```

The crate's own single-home convention for a rule two handlers share, quoted from this same crate:

- services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/src/ops/tag_resource.rs:271-273: "Decided by `crate::state::revision_violation`, the one home of that comparison, so every mutation of a rule refuses the same requests with the same report."
- services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/src/state/event_selection.rs:15-20: "what makes a selection refusable is judged here once as well ... a request one event operation cannot evaluate is one the other cannot evaluate either, and the two cannot drift apart over which events they report, which requests they refuse or how they word the refusal."
- services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/src/state.rs:3566-3570 (`TokenSubject`): "A replay is recomputed from the store through this, so it can never report a resource that is no longer there" — the rule both copies implement, stated once, with no accessor for it.

Test coverage that pins today's behaviour and must stay green unchanged:
- services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/tests/all/client_token_lifetime.rs:61-74 lists both `"RollbackAutomationEvent"` and `"StartAutomationEvent"` in `TOKENED_OPERATIONS`, driving the replay window for each.
- services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/tests/all/automation_event_rollback.rs and .../automation_event_completion.rs exercise the rollback/start replay answers.
- services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/tests/all/client_token_request_spellings.rs covers the fingerprint/replay classification both handlers share.

## Steps to Reproduce

1. Open src/ops/start_automation_event.rs and read lines 225-243 (the `TokenOutcome::Replay(record)` arm).
2. Open src/ops/rollback_automation_event.rs and read lines 231-248 (the `TokenOutcome::Replay(record)` arm).
3. Observe both arms perform the identical rule: `record.subject` -> `TokenSubject::event_id` -> `guard.events.retrievable_mut(&id, now)` -> `Ok(output_for(event))` / `Err(not_found())`, differing only in where `now` is bound.
4. Compare with src/state.rs:3566-3570, which states the rule (`TokenSubject` is how a replay is recomputed from the store) but exposes no accessor for it, and with the crate's single-homed counterparts quoted above (`revision_violation`, `EventSelection::resolve`, `page_entry_cursor`).
5. Confirm the drift risk: changing the replay resolution in one handler alone leaves the two event-initiating operations answering the same replayed client token differently.
