Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connect.queue-quick-connects-and-user-security-profiles-read-back
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect|AssociateQueueQuickConnects|NotImplemented
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService
Issue-Commit: ca4e20a7003e4d394a227c3be7b35507bf09a971

# Implement connect AssociateQueueQuickConnects: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `ca4e20a7003e4d394a227c3be7b35507bf09a971`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateQueueQuickConnects

## Description
`AssociateQueueQuickConnects` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-connect-amazonconnectservice/src/ops/associate_queue_quick_connects.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `AssociateQueueQuickConnects` call, so each one unblocks only when `AssociateQueueQuickConnects` works: `connect.queue-quick-connects-and-user-security-profiles-read-back`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-connect-amazonconnectservice/src/ops/associate_queue_quick_connects.rs`. Replaying the corpus, the emulator refused the `AssociateQueueQuickConnects` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the AssociateQueueQuickConnects operation: operation AssociateQueueQuickConnects is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the connect emulator
Call AssociateQueueQuickConnects and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
