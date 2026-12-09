Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: deadline.update-limit-changes-only-the-members-sent-and-stamps-the-updater deadline.update-limit-to-a-max-count-of-zero-rejected
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|UpdateLimit|NotImplemented
Issue-Key: deadline.update-limit-to-a-max-count-of-zero-rejected|run#11|AssertionError|assert got == want, f"maxCount {sent} was refused with {got!r}, expected {want!r}"
Issue-Commit: 790678ceb6030621ceab3857d3e9679dc94ad01f

# Implement deadline UpdateLimit: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `790678ceb6030621ceab3857d3e9679dc94ad01f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateLimit

## Description
`UpdateLimit` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-deadline-deadline/src/ops/update_limit.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `UpdateLimit` call, so each one unblocks only when `UpdateLimit` works: `deadline.update-limit-changes-only-the-members-sent-and-stamps-the-updater`, `deadline.update-limit-to-a-max-count-of-zero-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-deadline-deadline/src/ops/update_limit.rs`. Replaying the corpus, the emulator refused the `UpdateLimit` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the UpdateLimit operation: operation UpdateLimit is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the deadline emulator
Call UpdateLimit and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
