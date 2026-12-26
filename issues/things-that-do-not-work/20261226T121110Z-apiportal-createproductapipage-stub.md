Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apiportal.product-api-page-calls-with-unknown-ids-rejected
Issue-Shape-Id: com.amazonaws.apiportal#APIPortalControlService
Issue-Key: apiportal.product-api-page-calls-with-unknown-ids-rejected|run#15|AssertionError|assert got == ("ResourceNotFoundException", "Managed API not found"), (
Issue-Finder-Service: com.amazonaws.apiportal#APIPortalControlService
Issue-Trace-Services: com.amazonaws.apiportal#APIPortalControlService
Issue-Commit: c41297790e806c7f9948f0d025885a06e5f333e8

# Implement apiportal CreateProductApiPage: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `c41297790e806c7f9948f0d025885a06e5f333e8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProductApiPage

## Description
`CreateProductApiPage` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-apiportal-apiportalcontrolservice/src/ops/create_product_api_page.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `CreateProductApiPage` call, so each one unblocks only when `CreateProductApiPage` works: `apiportal.product-api-page-calls-with-unknown-ids-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-apiportal-apiportalcontrolservice/src/ops/create_product_api_page.rs`. Replaying the corpus, the emulator refused the `CreateProductApiPage` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_apiportal_product_api_page_calls_with_unknown_ids_rejected.py", line 126, in run
    assert got == ("ResourceNotFoundException", "Managed API not found"), (
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: an API page for an unknown Managed API on an owned product answered ('NotImplemented', 'operation CreateProductApiPage is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the apiportal emulator
Call CreateProductApiPage and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
