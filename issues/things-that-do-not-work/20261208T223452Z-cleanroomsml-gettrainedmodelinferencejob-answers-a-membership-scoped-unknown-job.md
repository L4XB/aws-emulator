Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cleanroomsml.cancel-inference-job-unknown-arn-rejected
Issue-Shape-Id: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Key: cleanroomsml.cancel-inference-job-unknown-arn-rejected|run#15|AssertionError|assert got == (
Issue-Commit: 3156c3ea09781f85f6f9bce4853c048b45529345

# cleanroomsml GetTrainedModelInferenceJob answers a membership-scoped unknown job with "does not exist." instead of AWS's " not found in collaboration <id>." message

> _Note: this issue was identified against the code base at commit `3156c3ea09781f85f6f9bce4853c048b45529345`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTrainedModelInferenceJob

## Description
Cause 1 of 1: GetTrainedModelInferenceJob's ResourceNotFoundException message is emulator-authored. When a well-formed trained-model-inference-job ARN scoped to a membership the caller DOES hold names no job, the emulator reuses the Cancel-style "does not exist." wording and never names the collaboration/membership scope the lookup was performed in. Failing check: cleanroomsml.cancel-inference-job-unknown-arn-rejected.

AWS: GetTrainedModelInferenceJob is GET /memberships/{membershipIdentifier}/trained-model-inference-jobs/{trainedModelInferenceJobArn}; both path labels are required @httpLabel UUID / TrainedModelInferenceJobArn, and the operation models ResourceNotFoundException (httpError 404) alongside AccessDeniedException (403), ThrottlingException (429) and ValidationException (400) — Smithy: services/service-com-amazonaws-cleanroomsml-awsstarkcontrolservice/smithy-model/com-amazonaws-cleanroomsml-awsstarkcontrolservice.json, GetTrainedModelInferenceJob errors + http binding. The model does not state message text, so the wording is recorded behavior only: the recording shows 404 ResourceNotFoundException with message = "Trained Model Inference Job: <trainedModelInferenceJobArn> not found in collaboration <identifier of the scope the read was performed in>." FIXED text of that template: the resource-kind prefix "Trained Model Inference Job: ", the clause " not found in collaboration ", and the terminating ".". VARIABLE parts: the job ARN, echoed verbatim from the request's trainedModelInferenceJobArn path label, and the scope identifier, which in the replayed recording is the value of the request's membershipIdentifier (that membership's collaboration id and membership id coincide in the recording, so the recorded value fits either reading — it is a per-run uuid and never a literal to reproduce). Note the sibling operation differs deliberately: CancelTrainedModelInferenceJob on the same unknown ARN answers 404 ResourceNotFoundException with "Trained Model Inference Job: <arn> does not exist." and the emulator already matches that — only Get's wording is wrong.

Emulator: the same GET answers 404 with error code ResourceNotFoundException (status and code are correct and not at issue) but message = "Trained Model Inference Job: <arn> does not exist." The resource-kind prefix and the ARN are right; AWS's " not found in collaboration <id>." clause is replaced by " does not exist.", so the scope identifier is absent entirely. Replay detail: AssertionError: reading the job after the refused cancel returned ('ResourceNotFoundException', 'Trained Model Inference Job: arn:aws:cleanrooms-ml:us-west-2:<account>:membership/<membership-uuid>/trained-model-inference-job/<job-uuid> does not exist.'). This is the same root cause already filed from the wire corpus as 20261208T172557Z-cleanroomsml-gettrainedmodelinferencejob-not-found-message-is-emulator-authored.md; that issue carries a fixture#step key and does not carry this behavioral check id, so this entry records the behavioral check that must be re-replayed.

Why: the error message is part of the contract a client sees. A caller that matches, logs or surfaces AWS's text — in particular one that parses the scope identifier out of the refusal to distinguish "this job does not exist anywhere" from "this job is not visible in THIS membership/collaboration scope" — gets no identifier at all, so scope-resolution and cross-membership diagnostics diverge from AWS, and message assertions in client suites fail for reasons unrelated to the behavior under test. It also erases the deliberate AWS distinction between Cancel's wording and Get's wording.

Fix: the GetTrainedModelInferenceJob handler's not-found path in the cleanroomsml crate, and the shared membership-scoped resource-not-found message builder it calls, which must emit "<resource kind>: <arn> not found in collaboration <scope id>." with the ARN taken from the request path label and the scope id from emulator state for the addressed membership — rather than falling through to the generic "<kind>: <arn> does not exist." builder used by Cancel.

Traces: cleanroomsml.cancel-inference-job-unknown-arn-rejected (the check creates a collaboration and membership, confirms the membership lists no inference jobs, cancels an unknown job ARN under that membership — which is refused correctly — then reads the same ARN and gets the wrong message).

## Evidence
Failing check: cleanroomsml.cancel-inference-job-unknown-arn-rejected (verdict: mismatch), at check_cleanroomsml_cancel_inference_job_unknown_arn_rejected.py line 92.

Request: GET /memberships/{membershipIdentifier}/trained-model-inference-jobs/{trainedModelInferenceJobArn} where membershipIdentifier is a membership the caller holds and the ARN is arn:aws:cleanrooms-ml:<region>:<account>:membership/<that membership id>/trained-model-inference-job/<random uuid> (no such job).

Expected (AWS, recorded): HTTP 404, code ResourceNotFoundException, message "Trained Model Inference Job: <requested arn> not found in collaboration <scope identifier (the request's membershipIdentifier in the recording)>."
Actual (emulator): HTTP 404, code ResourceNotFoundException, message "Trained Model Inference Job: <requested arn> does not exist."

Verbatim replay line: AssertionError: reading the job after the refused cancel returned ('ResourceNotFoundException', 'Trained Model Inference Job: arn:aws:cleanrooms-ml:us-west-2:000000000000:membership/9cf9a0c6-6681-45c5-aad6-8ca2d80dcaa2/trained-model-inference-job/caac2a02-d039-4a37-bf91-ad140ddd5078 does not exist.')

Fixed vs variable: fixed — "Trained Model Inference Job: ", " not found in collaboration ", trailing "."; variable — the job ARN (from the request path label) and the scope identifier (from the request/state). The region, account id and the two uuids in the quoted strings are per-run values, not literals to reproduce. The preceding CancelTrainedModelInferenceJob assertion on the same ARN passed, so only Get's message diverges.

Smithy citation: GetTrainedModelInferenceJob errors = AccessDeniedException(403), ResourceNotFoundException(404), ThrottlingException(429), ValidationException(400); http GET /memberships/{membershipIdentifier}/trained-model-inference-jobs/{trainedModelInferenceJobArn}. ResourceNotFoundException's message text is not modeled (recorded behavior only).

Related already-open issue (same root cause, different corpus key, does not carry this check id): 20261208T172557Z-cleanroomsml-gettrainedmodelinferencejob-not-found-message-is-emulator-authored.md.

## Steps to Reproduce
1. Boot the emulator from this checkout and run the behavioral suite (simparity-behavioral-aws-v1).
2. Replay check cleanroomsml.cancel-inference-job-unknown-arn-rejected, or reproduce by hand:
   a. cleanrooms CreateCollaboration (members=[], creatorMemberAbilities=[CAN_QUERY, CAN_RECEIVE_RESULTS], queryLogStatus=DISABLED), then CreateMembership on it; keep the membership id.
   b. cleanroomsml ListTrainedModelInferenceJobs(membershipIdentifier=<membership id>) — empty, as expected.
   c. cleanroomsml CancelTrainedModelInferenceJob(membershipIdentifier=<membership id>, trainedModelInferenceJobArn=arn:aws:cleanrooms-ml:<region>:<account>:membership/<membership id>/trained-model-inference-job/<fresh uuid>) — refused 404 ResourceNotFoundException "Trained Model Inference Job: <arn> does not exist." (correct).
   d. cleanroomsml GetTrainedModelInferenceJob with the SAME membershipIdentifier and ARN.
3. Observe step (d)'s 404 body message ends in " does not exist." and names no collaboration.
4. Expected: message = "Trained Model Inference Job: <requested arn> not found in collaboration <scope identifier of the addressed membership>."
