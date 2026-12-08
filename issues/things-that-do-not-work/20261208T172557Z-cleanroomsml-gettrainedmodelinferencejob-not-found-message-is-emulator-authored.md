Issue-Source: trace-sweep-divergence
Issue-Trace: cleanroomsml-trained-model-inference-job-refusals-in-membership
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cleanroomsml-trained-model-inference-job-refusals-in-membership
Issue-Shape-Id: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Key: cleanroomsml|GetTrainedModelInferenceJob|4xx->4xx|$.message
Issue-Commit: d221215e73af6fe810d8c23729ed7c0fe789dc92

# cleanroomsml GetTrainedModelInferenceJob not-found message is emulator-authored, dropping AWS's collaboration clause

> _Note: this issue was identified against the code base at commit `d221215e73af6fe810d8c23729ed7c0fe789dc92`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTrainedModelInferenceJob

## Description
Cause 1 of 1: the ResourceNotFoundException the emulator raises when a trained-model inference job cannot be resolved inside a membership carries emulator-authored message text instead of AWS's wording (operation GetTrainedModelInferenceJob, service cleanroomsml).

AWS: GetTrainedModelInferenceJob is GET /memberships/{membershipIdentifier}/trained-model-inference-jobs/{trainedModelInferenceJobArn} and models ResourceNotFoundException (httpError 404, required member `message`, doc "The resource you are requesting does not exist.") among AccessDeniedException (403), ThrottlingException (429) and ValidationException (400) — Smithy: services/service-com-amazonaws-cleanroomsml-awsstarkcontrolservice/smithy-model, GetTrainedModelInferenceJob errors + shape ResourceNotFoundException. The model does not state the message text, so the wording is recorded behavior only, and the recording states it exactly: 404 with `message` = "Trained Model Inference Job: <trainedModelInferenceJobArn> not found in collaboration <collaborationId>." Fixed text of that message: the resource-kind prefix "Trained Model Inference Job: ", the clause " not found in collaboration " and the terminating ".". Variable parts: the trained-model-inference-job ARN, taken verbatim from the request's trainedModelInferenceJobArn path label, and the collaboration id of the membership addressed by membershipIdentifier, taken from the emulator's state (in the recording that id is the same uuid as the membership's, which is a per-run value and not part of the template). The HTTP status (404) and the error code (ResourceNotFoundException) are correct and are not at issue.

Emulator: the same request answers 404 ResourceNotFoundException but with `message` = "Trained Model Inference Job: <arn> does not exist." — the resource-kind prefix and the ARN are right, but AWS's " not found in collaboration <collaborationId>." clause is replaced by " does not exist.", so the collaboration the lookup was scoped to is never named (replay detail: "$.message: value_mismatch (expected 'Trained Model Inference Job: arn:aws:cleanrooms-ml:...:membership/<id>/trained-model-inference-job/<id> not found in collaboration <id>.', got 'Trained Model Inference Job: arn:aws:cleanrooms-ml:...:membership/<id>/trained-model-inference-job/<id> does not exist.')").

Why: the error message is part of the contract a client sees. A caller that matches, logs or surfaces AWS's text (and in particular one that parses the collaboration id out of the refusal to tell "the job does not exist anywhere" from "the job is not visible in THIS collaboration/membership scope") gets no collaboration id at all, so scope-resolution and cross-membership diagnostics behave differently against the emulator than against AWS, and message assertions in client test suites fail for a reason unrelated to the behavior under test.

Fix: the GetTrainedModelInferenceJob handler's not-found path in the cleanroomsml crate (and the shared resource-not-found message builder it uses for membership-scoped trained-model resources), which must format the message as "<resource kind>: <arn> not found in collaboration <collaborationId>." with the ARN from the request and the collaboration id from state.

Traces: cleanroomsml-trained-model-inference-job-refusals-in-membership#task#5 (expected 404 / actual 404, cluster key service=cleanroomsml|GetTrainedModelInferenceJob|status=404->404|keys=$.message, affected_count 1; stub_path and owned_by empty in the replay report). Open cleanroomsml issues that do NOT carry this step and do not cover it: 20261208T053957Z-cleanroomsml-starttrainedmodelexportjob-refuses-a-member-without-can-receive-model.md and 20261207T003253Z-cleanrooms-cleanroomsml-cloudformation-the-emulator-s-ambient-aws-account-id-is.md.

## Evidence
Fixture cleanroomsml-trained-model-inference-job-refusals-in-membership, step task#5, operation GetTrainedModelInferenceJob, service cleanroomsml, expected 404 / actual 404 (status and error code ResourceNotFoundException both correct; only `message` diverges).
Expected (recorded) message: "Trained Model Inference Job: arn:aws:cleanrooms-ml:us-west-2:000000000000:membership/0531d6c5-8184-459a-8264-384748062414/trained-model-inference-job/9b4f6a20-3e7d-4c1a-b5f8-9ab39240c747 not found in collaboration 0531d6c5-8184-459a-8264-384748062414."
Actual message: "Trained Model Inference Job: arn:aws:cleanrooms-ml:us-west-2:000000000000:membership/0531d6c5-8184-459a-8264-384748062414/trained-model-inference-job/9b4f6a20-3e7d-4c1a-b5f8-9ab39240c747 does not exist."
Fixed text vs values: fixed — "Trained Model Inference Job: ", " not found in collaboration ", trailing "."; values from the request/state — the trained-model-inference-job ARN (request path label trainedModelInferenceJobArn) and the collaboration id of the addressed membership (state). The region, account id and the two uuids in the quoted strings are per-run values, not literals to reproduce.
Replay cluster: divergence_key service=cleanroomsml|GetTrainedModelInferenceJob|status=404->404|keys=$.message; affected ['cleanroomsml-trained-model-inference-job-refusals-in-membership#task#5'] (affected_count 1); verdict mismatch; stub_path empty; owned_by empty.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture cleanroomsml-trained-model-inference-job-refusals-in-membership through step task#5: GET /memberships/{membershipIdentifier}/trained-model-inference-jobs/{trainedModelInferenceJobArn} for a trained-model-inference-job ARN that the membership does not hold.
3. Observe the 404 ResourceNotFoundException body's `message` ends in " does not exist." and names no collaboration.
4. Expected: `message` = "Trained Model Inference Job: <requested arn> not found in collaboration <collaboration id of the addressed membership>."
