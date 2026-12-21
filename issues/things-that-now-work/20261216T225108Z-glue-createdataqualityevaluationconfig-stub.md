Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.create-data-quality-evaluation-config-repeated-client-token-has-no-second-effect glue.data-quality-evaluation-config-reads-back-ruleset-window-and-run-options glue.deleted-data-quality-evaluation-config-is-not-found-and-name-reusable glue.dq-evaluation-config-list-item-agrees-with-get glue.list-data-quality-evaluation-configs-single-item-pages-cover-unpaged-list glue__lakeformation.data-quality-evaluation-config-rejected-without-lake-formation-describe-on-its-table
Issue-Key: glue|CreateDataQualityEvaluationConfig|NotImplemented
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.lakeformation#AWSLakeFormation
Issue-Commit: b698fc55bfeb3f2528b88aed065372c874683937

# Implement glue CreateDataQualityEvaluationConfig: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `b698fc55bfeb3f2528b88aed065372c874683937`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDataQualityEvaluationConfig

## Description
`CreateDataQualityEvaluationConfig` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-glue-awsglue/src/ops/create_data_quality_evaluation_config.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

6 recorded unit(s) fail on their `CreateDataQualityEvaluationConfig` call, so each one unblocks only when `CreateDataQualityEvaluationConfig` works: `glue.create-data-quality-evaluation-config-repeated-client-token-has-no-second-effect`, `glue.data-quality-evaluation-config-reads-back-ruleset-window-and-run-options`, `glue.deleted-data-quality-evaluation-config-is-not-found-and-name-reusable`, `glue.dq-evaluation-config-list-item-agrees-with-get`, `glue.list-data-quality-evaluation-configs-single-item-pages-cover-unpaged-list`, `glue__lakeformation.data-quality-evaluation-config-rejected-without-lake-formation-describe-on-its-table`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-glue-awsglue/src/ops/create_data_quality_evaluation_config.rs`. Replaying the corpus, the emulator refused the `CreateDataQualityEvaluationConfig` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the CreateDataQualityEvaluationConfig operation: operation CreateDataQualityEvaluationConfig is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the glue emulator
Call CreateDataQualityEvaluationConfig and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
