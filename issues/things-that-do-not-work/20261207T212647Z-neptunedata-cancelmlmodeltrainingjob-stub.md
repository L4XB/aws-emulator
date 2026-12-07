Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: neptunedata.job-and-query-list-requests-with-bad-ids-or-flags-rejected
Issue-Shape-Id: com.amazonaws.neptunedata#AmazonNeptuneDataplane
Issue-Key: neptunedata.job-and-query-list-requests-with-bad-ids-or-flags-rejected|run#25|AssertionError|assert got == want, f"{what} on an unknown id: expected {want!r}, got {got!r}"
Issue-Commit: f2b243562c92f3697f8f442c2d8ef57640aefeb4

# Implement neptunedata CancelMLModelTrainingJob: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `f2b243562c92f3697f8f442c2d8ef57640aefeb4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CancelMLModelTrainingJob

## Description
`CancelMLModelTrainingJob` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-neptunedata-amazonneptunedataplane/src/ops/cancel_ml_model_training_job.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `CancelMLModelTrainingJob` call, so each one unblocks only when `CancelMLModelTrainingJob` works: `neptunedata.job-and-query-list-requests-with-bad-ids-or-flags-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-neptunedata-amazonneptunedataplane/src/ops/cancel_ml_model_training_job.rs`. Replaying the corpus, the emulator refused the `CancelMLModelTrainingJob` call: File "run.py", line 461, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_neptunedata_job_and_query_list_requests_with_bad_ids_or_flags_rejected.py", line 80, in run
    assert got == want, f"{what} on an unknown id: expected {want!r}, got {got!r}"
           ^^^^^^^^^^^
AssertionError: CancelMLModelTrainingJob on an unknown id: expected (404, 'MLResourceNotFoundException', 'Invalid ID provided. Please check whether a resource with the given ID exists.'), got (501, 'NotImplemented', 'operation CancelMLModelTrainingJob is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the neptunedata emulator
Call CancelMLModelTrainingJob and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
