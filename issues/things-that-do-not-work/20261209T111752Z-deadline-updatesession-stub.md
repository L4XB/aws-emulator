Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: deadline.update-session-on-a-session-the-job-never-had-rejected deadline.update-session-to-ended-cancels-the-running-action-and-ends-the-session
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline.update-session-on-a-session-the-job-never-had-rejected|run#8|AssertionError|assert refused == (404, "ResourceNotFoundException", f"Resource of type session with id {stranger} does not exist."), (
Issue-Key: deadline|UpdateSession|NotImplemented
Issue-Commit: 790678ceb6030621ceab3857d3e9679dc94ad01f

# Implement deadline UpdateSession: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `790678ceb6030621ceab3857d3e9679dc94ad01f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateSession

## Description
`UpdateSession` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-deadline-deadline/src/ops/update_session.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `UpdateSession` call, so each one unblocks only when `UpdateSession` works: `deadline.update-session-on-a-session-the-job-never-had-rejected`, `deadline.update-session-to-ended-cancels-the-running-action-and-ends-the-session`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-deadline-deadline/src/ops/update_session.rs`. Replaying the corpus, the emulator refused the `UpdateSession` call: File "run.py", line 461, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_deadline_update_session_on_a_session_the_job_never_had_rejected.py", line 257, in run
    assert refused == (404, "ResourceNotFoundException", f"Resource of type session with id {stranger} does not exist."), (
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: an unknown session id should be not found, got (501, 'NotImplemented') with message 'operation UpdateSession is scaffolded but not implemented in this emulator'

## Steps to Reproduce
Boot the deadline emulator
Call UpdateSession and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
