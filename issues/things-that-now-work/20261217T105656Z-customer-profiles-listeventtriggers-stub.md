Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: customer-profiles.get-event-trigger-reflects-update-and-is-gone-after-delete
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|ListEventTriggers|NotImplemented
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: 9769e7dc541502f973e8ebf07cfc5283b7fd807c

# Implement customer-profiles ListEventTriggers: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `9769e7dc541502f973e8ebf07cfc5283b7fd807c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListEventTriggers

## Description
`ListEventTriggers` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/ops/list_event_triggers.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `ListEventTriggers` call, so each one unblocks only when `ListEventTriggers` works: `customer-profiles.get-event-trigger-reflects-update-and-is-gone-after-delete`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/ops/list_event_triggers.rs`. Replaying the corpus, the emulator refused the `ListEventTriggers` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListEventTriggers operation: operation ListEventTriggers is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the customer-profiles emulator
Call ListEventTriggers and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
