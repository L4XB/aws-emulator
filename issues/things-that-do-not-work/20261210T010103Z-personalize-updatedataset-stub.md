Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: personalize.users-schema-replacement-dropping-a-field-rejected
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize.users-schema-replacement-dropping-a-field-rejected|run#16|AssertionError|assert got == expected, f"dropping LOCALE was answered {got!r}"
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: 02077853f33c0b7ddb4d43fa13c3bda80d507d64

# Implement personalize UpdateDataset: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `02077853f33c0b7ddb4d43fa13c3bda80d507d64`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateDataset

## Description
`UpdateDataset` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/update_dataset.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `UpdateDataset` call, so each one unblocks only when `UpdateDataset` works: `personalize.users-schema-replacement-dropping-a-field-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/update_dataset.rs`. Replaying the corpus, the emulator refused the `UpdateDataset` call: File "run.py", line 461, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_personalize_users_schema_replacement_dropping_a_field_rejected.py", line 135, in run
    assert got == expected, f"dropping LOCALE was answered {got!r}"
           ^^^^^^^^^^^^^^^
AssertionError: dropping LOCALE was answered ('NotImplemented', 'operation UpdateDataset is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the personalize emulator
Call UpdateDataset and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
