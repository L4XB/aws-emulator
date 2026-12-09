Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lexv2-models.deleted-slot-reads-and-updates-as-not-found
Issue-Shape-Id: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Key: lexv2-models.deleted-slot-reads-and-updates-as-not-found|run#30|AssertionError|assert got == ("PreconditionFailedException",
Issue-Commit: 70e89c15aee54d561b138ed139f223897f50e03e

# Implement lex-models-v2 UpdateSlot: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `70e89c15aee54d561b138ed139f223897f50e03e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateSlot

## Description
`UpdateSlot` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/src/ops/update_slot.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `UpdateSlot` call, so each one unblocks only when `UpdateSlot` works: `lexv2-models.deleted-slot-reads-and-updates-as-not-found`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/src/ops/update_slot.rs`. Replaying the corpus, the emulator refused the `UpdateSlot` call: File "run.py", line 461, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_lexv2_models_deleted_slot_reads_and_updates_as_not_found.py", line 178, in run
    assert got == ("PreconditionFailedException",
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: UpdateSlot on the deleted slot answered ('NotImplemented', 'operation UpdateSlot is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the lex-models-v2 emulator
Call UpdateSlot and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
