Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.delete-app-image-config-removes-it-from-describe-and-list sagemaker.list-app-image-configs-name-contains-sorted-by-creation-time sagemaker.list-app-image-configs-name-sort-with-name-filter-rejected sagemaker.update-app-image-config-replaces-kernel-gateway-config sagemaker.update-app-image-config-unknown-name-rejected
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|ListAppImageConfigs|NotImplemented
Issue-Commit: f5b69fe9023f6f573bbf24a5ef82c398151c80c1

# Implement sagemaker ListAppImageConfigs: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `f5b69fe9023f6f573bbf24a5ef82c398151c80c1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAppImageConfigs

## Description
`ListAppImageConfigs` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-sagemaker-sagemaker/src/ops/list_app_image_configs.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

5 recorded unit(s) fail on their `ListAppImageConfigs` call, so each one unblocks only when `ListAppImageConfigs` works: `sagemaker.delete-app-image-config-removes-it-from-describe-and-list`, `sagemaker.list-app-image-configs-name-contains-sorted-by-creation-time`, `sagemaker.list-app-image-configs-name-sort-with-name-filter-rejected`, `sagemaker.update-app-image-config-replaces-kernel-gateway-config`, `sagemaker.update-app-image-config-unknown-name-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-sagemaker-sagemaker/src/ops/list_app_image_configs.rs`. Replaying the corpus, the emulator refused the `ListAppImageConfigs` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListAppImageConfigs operation: operation ListAppImageConfigs is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the sagemaker emulator
Call ListAppImageConfigs and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
