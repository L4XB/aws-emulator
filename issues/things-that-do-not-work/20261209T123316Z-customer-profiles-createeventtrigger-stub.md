Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: customer-profiles.create-event-trigger-on-an-undefined-object-type-rejected customer-profiles.get-event-trigger-reflects-update-and-is-gone-after-delete customer-profiles.update-event-trigger-rejects-an-object-type-the-domain-lacks
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles.create-event-trigger-on-an-undefined-object-type-rejected|run#13|AssertionError|assert got == ("ResourceNotFoundException", f"Object type with name {undefined} not found"), f"undefined object type answered {got!r}"
Issue-Key: customer-profiles|CreateEventTrigger|NotImplemented
Issue-Commit: f435937e472eb25d0a2cdcf033226b58357f9309

# Implement customer-profiles CreateEventTrigger: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `f435937e472eb25d0a2cdcf033226b58357f9309`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventTrigger

## Description
`CreateEventTrigger` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/ops/create_event_trigger.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

3 recorded unit(s) fail on their `CreateEventTrigger` call, so each one unblocks only when `CreateEventTrigger` works: `customer-profiles.create-event-trigger-on-an-undefined-object-type-rejected`, `customer-profiles.get-event-trigger-reflects-update-and-is-gone-after-delete`, `customer-profiles.update-event-trigger-rejects-an-object-type-the-domain-lacks`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/ops/create_event_trigger.rs`. Replaying the corpus, the emulator refused the `CreateEventTrigger` call: File "run.py", line 461, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_customer_profiles_create_event_trigger_on_an_undefined_object_type_rejected.py", line 92, in run
    assert got == ("ResourceNotFoundException", f"Object type with name {undefined} not found"), f"undefined object type answered {got!r}"
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: undefined object type answered ('NotImplemented', 'operation CreateEventTrigger is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the customer-profiles emulator
Call CreateEventTrigger and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
