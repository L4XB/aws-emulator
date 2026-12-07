Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone.lineage-event-processed-listed-then-deleted-not-found
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|DeleteLineageEvent|NotImplemented
Issue-Commit: a6b9e3561b003b1253b8c2299f4ce57963439038

# Implement datazone DeleteLineageEvent: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `a6b9e3561b003b1253b8c2299f4ce57963439038`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteLineageEvent

## Description
`DeleteLineageEvent` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-datazone-datazone/src/ops/delete_lineage_event.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `DeleteLineageEvent` call, so each one unblocks only when `DeleteLineageEvent` works: `datazone.lineage-event-processed-listed-then-deleted-not-found`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-datazone-datazone/src/ops/delete_lineage_event.rs`. Replaying the corpus, the emulator refused the `DeleteLineageEvent` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the DeleteLineageEvent operation: operation DeleteLineageEvent is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the datazone emulator
Call DeleteLineageEvent and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
