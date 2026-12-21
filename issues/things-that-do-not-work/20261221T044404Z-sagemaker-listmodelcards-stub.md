Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__sagemaker.deploy-sagemaker-cfn-modelcard-invalid-status-rejected
Issue-Key: sagemaker|ListModelCards|NotImplemented
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.sagemaker#SageMaker
Issue-Commit: b106e0f694d4db3965c91fc98da43ffb6f656526

# Implement sagemaker ListModelCards: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `b106e0f694d4db3965c91fc98da43ffb6f656526`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListModelCards

## Description
`ListModelCards` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-sagemaker-sagemaker/src/ops/list_model_cards.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `ListModelCards` call, so each one unblocks only when `ListModelCards` works: `cloudformation__sagemaker.deploy-sagemaker-cfn-modelcard-invalid-status-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-sagemaker-sagemaker/src/ops/list_model_cards.rs`. Replaying the corpus, the emulator refused the `ListModelCards` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListModelCards operation: operation ListModelCards is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the sagemaker emulator
Call ListModelCards and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
