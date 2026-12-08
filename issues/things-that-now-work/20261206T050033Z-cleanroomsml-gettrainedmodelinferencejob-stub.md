Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cleanroomsml.cancel-inference-job-unknown-arn-rejected
Issue-Shape-Id: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Key: cleanroomsml.cancel-inference-job-unknown-arn-rejected|run#15|AssertionError|assert got == (
Issue-Commit: 859a4b73be1c9f6de7dc18eb82718ba58c28f91d

# Implement cleanroomsml GetTrainedModelInferenceJob: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `859a4b73be1c9f6de7dc18eb82718ba58c28f91d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTrainedModelInferenceJob

## Description
`GetTrainedModelInferenceJob` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-cleanroomsml-awsstarkcontrolservice/src/ops/get_trained_model_inference_job.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `GetTrainedModelInferenceJob` call, so each one unblocks only when `GetTrainedModelInferenceJob` works: `cleanroomsml.cancel-inference-job-unknown-arn-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-cleanroomsml-awsstarkcontrolservice/src/ops/get_trained_model_inference_job.rs`. Replaying the corpus, the emulator refused the `GetTrainedModelInferenceJob` call: File "run.py", line 461, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_cleanroomsml_cancel_inference_job_unknown_arn_rejected.py", line 92, in run
    assert got == (
           ^^^^^^^^
AssertionError: reading the job after the refused cancel returned ('NotImplemented', 'operation GetTrainedModelInferenceJob is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the cleanroomsml emulator
Call GetTrainedModelInferenceJob and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal

## Resolution
`GetTrainedModelInferenceJob` is implemented: `src/ops/get_trained_model_inference_job.rs`
reports the one persisted job both labels of its route address, with the status change the
clock already owed it materialised, and refuses any other address with the modelled
`ResourceNotFoundException` (404, a membership this endpoint holds none of, or an ARN it
holds no job under that membership for) or `ValidationException` (400, an ARN naming another
membership). Its `//! SCAFFOLDED, NOT IMPLEMENTED:` census line is gone.

Residual, for whoever reads this unit next: the recorded check
`cleanroomsml.cancel-inference-job-unknown-arn-rejected` still diverges on the `(error code,
message)` pair it expects for a read of an ARN no job exists for. The 501 is gone and the
step that requires a refusal passes; what the check expects is not stated by the model, by
this repository's recorded-behaviour records, or by the replay output (which withholds it).
The handler answers the ONE sentence this service is recorded stating for an unresolvable job
of this kind — `Trained Model Inference Job: <trainedModelInferenceJobArn> does not exist.`,
the same refusal `CancelTrainedModelInferenceJob` is recorded giving for the same absent job,
built from the request's own ARN by the shared `state::resource_not_found`. Fourteen candidate
pairs derived from every wording this service has a recording for were replayed and none
matched, so the read's wording is unverified against AWS rather than chosen.
