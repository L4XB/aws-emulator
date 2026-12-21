Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: assurance.assessment-gap-lists-open-task-in-project assurance.assessment-journal-of-an-unknown-assessment-is-rejected assurance.assessment-journal-records-trace-a-document-control-run assurance.assessment-report-content-is-a-pdf-of-the-export assurance.blank-justification-refused-and-decision-kept assurance.get-task-returns-assessment-created-task assurance.get-task-unknown-task-id-rejected assurance.redeclared-requirement-decision-replaces-justification-and-time assurance.task-history-records-each-update-newest-first assurance.update-task-status-priority-due-date-read-back
Issue-Shape-Id: com.amazonaws.assurance#Assurance
Issue-Key: assurance|CreateControl|NotImplemented
Issue-Finder-Service: com.amazonaws.assurance#Assurance
Issue-Trace-Services: com.amazonaws.assurance#Assurance
Issue-Commit: 8faa7f706c8a1829a3a839a34a1bf692701934bd

# Implement assurance CreateControl: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `8faa7f706c8a1829a3a839a34a1bf692701934bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateControl

## Description
`CreateControl` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-assurance-assurance/src/ops/create_control.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

10 recorded unit(s) fail on their `CreateControl` call, so each one unblocks only when `CreateControl` works: `assurance.assessment-gap-lists-open-task-in-project`, `assurance.assessment-journal-of-an-unknown-assessment-is-rejected`, `assurance.assessment-journal-records-trace-a-document-control-run`, `assurance.assessment-report-content-is-a-pdf-of-the-export`, `assurance.blank-justification-refused-and-decision-kept`, `assurance.get-task-returns-assessment-created-task`, `assurance.get-task-unknown-task-id-rejected`, `assurance.redeclared-requirement-decision-replaces-justification-and-time`, `assurance.task-history-records-each-update-newest-first`, `assurance.update-task-status-priority-due-date-read-back`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-assurance-assurance/src/ops/create_control.rs`. Replaying the corpus, the emulator refused the `CreateControl` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the CreateControl operation: operation CreateControl is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the assurance emulator
Call CreateControl and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
