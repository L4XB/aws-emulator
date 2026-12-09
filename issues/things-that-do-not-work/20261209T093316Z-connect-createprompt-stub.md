Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connect.prompt-from-absent-object-rejected
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect.prompt-from-absent-object-rejected|run#17|AssertionError|assert got == ("InvalidRequestException", "The specified key does not exist."), (
Issue-Commit: 7b478f4d2891f127360fddff18179a35c4b626d8

# Implement connect CreatePrompt: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `7b478f4d2891f127360fddff18179a35c4b626d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePrompt

## Description
`CreatePrompt` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-connect-amazonconnectservice/src/ops/create_prompt.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `CreatePrompt` call, so each one unblocks only when `CreatePrompt` works: `connect.prompt-from-absent-object-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-connect-amazonconnectservice/src/ops/create_prompt.rs`. Replaying the corpus, the emulator refused the `CreatePrompt` call: File "run.py", line 461, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_connect_prompt_from_absent_object_rejected.py", line 154, in run
    assert got == ("InvalidRequestException", "The specified key does not exist."), (
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: CreatePrompt from a key that does not exist gave ('NotImplemented', 'operation CreatePrompt is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the connect emulator
Call CreatePrompt and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
