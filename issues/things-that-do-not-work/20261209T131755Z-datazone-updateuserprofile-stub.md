Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone.update-user-profile-unsupported-status-rejected
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone.update-user-profile-unsupported-status-rejected|run#10|AssertionError|assert code == "ValidationException", f"ASSIGNED was refused with {got!r}"
Issue-Commit: 714f28c0b070a9dab816d04fef7c098c95f0de0f

# Implement datazone UpdateUserProfile: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `714f28c0b070a9dab816d04fef7c098c95f0de0f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateUserProfile

## Description
`UpdateUserProfile` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-datazone-datazone/src/ops/update_user_profile.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `UpdateUserProfile` call, so each one unblocks only when `UpdateUserProfile` works: `datazone.update-user-profile-unsupported-status-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-datazone-datazone/src/ops/update_user_profile.rs`. Replaying the corpus, the emulator refused the `UpdateUserProfile` call: File "run.py", line 461, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_datazone_update_user_profile_unsupported_status_rejected.py", line 160, in run
    assert code == "ValidationException", f"ASSIGNED was refused with {got!r}"
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: ASSIGNED was refused with ('NotImplemented', 'operation UpdateUserProfile is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the datazone emulator
Call UpdateUserProfile and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
