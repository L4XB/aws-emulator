Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.ml-evaluation-task-run-on-unlabelled-transform-rejected
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.ml-evaluation-task-run-on-unlabelled-transform-rejected|run#14|AssertionError|assert (code, message) == (
Issue-Commit: 09f0d0c9d5bdd31177246b61018822329c07eac5

# Implement glue StartMLEvaluationTaskRun: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `09f0d0c9d5bdd31177246b61018822329c07eac5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartMLEvaluationTaskRun

## Description
`StartMLEvaluationTaskRun` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-glue-awsglue/src/ops/start_ml_evaluation_task_run.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `StartMLEvaluationTaskRun` call, so each one unblocks only when `StartMLEvaluationTaskRun` works: `glue.ml-evaluation-task-run-on-unlabelled-transform-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-glue-awsglue/src/ops/start_ml_evaluation_task_run.rs`. Replaying the corpus, the emulator refused the `StartMLEvaluationTaskRun` call: File "run.py", line 461, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_glue_ml_evaluation_task_run_on_unlabelled_transform_rejected.py", line 270, in run
    assert (code, message) == (
           ^^^^^^^^^^^^^^^^^^^^
AssertionError: evaluating an unlabelled transform gave 'NotImplemented' 'operation StartMLEvaluationTaskRun is scaffolded but not implemented in this emulator'

## Steps to Reproduce
Boot the glue emulator
Call StartMLEvaluationTaskRun and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
