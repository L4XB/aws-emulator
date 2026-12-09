Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.update-table-optimizer-absent-type-rejected
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.update-table-optimizer-absent-type-rejected|run#28|AssertionError|assert code == "EntityNotFoundException", f"update of an absent compaction optimizer: {code!r} {message!r}"
Issue-Commit: 09f0d0c9d5bdd31177246b61018822329c07eac5

# Implement glue UpdateTableOptimizer: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `09f0d0c9d5bdd31177246b61018822329c07eac5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateTableOptimizer

## Description
`UpdateTableOptimizer` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-glue-awsglue/src/ops/update_table_optimizer.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `UpdateTableOptimizer` call, so each one unblocks only when `UpdateTableOptimizer` works: `glue.update-table-optimizer-absent-type-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-glue-awsglue/src/ops/update_table_optimizer.rs`. Replaying the corpus, the emulator refused the `UpdateTableOptimizer` call: File "run.py", line 461, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_glue_update_table_optimizer_absent_type_rejected.py", line 149, in run
    assert code == "EntityNotFoundException", f"update of an absent compaction optimizer: {code!r} {message!r}"
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: update of an absent compaction optimizer: 'NotImplemented' 'operation UpdateTableOptimizer is scaffolded but not implemented in this emulator'

## Steps to Reproduce
Boot the glue emulator
Call UpdateTableOptimizer and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
