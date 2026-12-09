Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: inspector2.get-code-security-integration-unknown-arn-rejected
Issue-Shape-Id: com.amazonaws.inspector2#Inspector2
Issue-Key: inspector2|ListCodeSecurityIntegrations|NotImplemented
Issue-Commit: ba2da556a22554316b7718b395e1638812d0c5d5

# Implement inspector2 ListCodeSecurityIntegrations: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `ba2da556a22554316b7718b395e1638812d0c5d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCodeSecurityIntegrations

## Description
`ListCodeSecurityIntegrations` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-inspector2-inspector2/src/ops/list_code_security_integrations.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `ListCodeSecurityIntegrations` call, so each one unblocks only when `ListCodeSecurityIntegrations` works: `inspector2.get-code-security-integration-unknown-arn-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-inspector2-inspector2/src/ops/list_code_security_integrations.rs`. Replaying the corpus, the emulator refused the `ListCodeSecurityIntegrations` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListCodeSecurityIntegrations operation: operation ListCodeSecurityIntegrations is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the inspector2 emulator
Call ListCodeSecurityIntegrations and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
