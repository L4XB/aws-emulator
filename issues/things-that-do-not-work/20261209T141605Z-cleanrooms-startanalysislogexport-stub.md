Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cleanrooms.start-analysis-log-export-without-export-ability-rejected
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms.start-analysis-log-export-without-export-ability-rejected|run#27|AssertionError|assert (code, _ANY_ID.sub("<id>", message)) == (
Issue-Commit: 24a4d662d4924748a117391123b6fdcac5eeb66f

# Implement cleanrooms StartAnalysisLogExport: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `24a4d662d4924748a117391123b6fdcac5eeb66f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartAnalysisLogExport

## Description
`StartAnalysisLogExport` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/src/ops/start_analysis_log_export.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `StartAnalysisLogExport` call, so each one unblocks only when `StartAnalysisLogExport` works: `cleanrooms.start-analysis-log-export-without-export-ability-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/src/ops/start_analysis_log_export.rs`. Replaying the corpus, the emulator refused the `StartAnalysisLogExport` call: File "run.py", line 461, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_cleanrooms_start_analysis_log_export_without_export_ability_rejected.py", line 268, in run
    assert (code, _ANY_ID.sub("<id>", message)) == (
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: membership without the ability got ('NotImplemented', 'operation StartAnalysisLogExport is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the cleanrooms emulator
Call StartAnalysisLogExport and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
