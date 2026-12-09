Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore-control.update-dataset-examples-batch-with-unknown-id-rejected-whole
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control.update-dataset-examples-batch-with-unknown-id-rejected-whole|run#4|ParamValidationError|dataset_id = client.create_dataset(
Issue-Commit: 288f91d8f030ba0bd6f731014e881f174e211a5e

# bedrock-agentcore-control: UpdateDatasetExamples is an unimplemented scaffold (501) and its input surface disagrees with the client model, so an all-or-nothing batch update can never be exercised

> _Note: this issue was identified against the code base at commit `288f91d8f030ba0bd6f731014e881f174e211a5e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateDatasetExamples

## Description
Cause 1 of 1: `UpdateDatasetExamples` cannot serve a batch in-place update of dataset examples, and the batch-rejection contract it owes is therefore unobservable. Failing check: bedrock-agentcore-control.update-dataset-examples-batch-with-unknown-id-rejected-whole.

AWS: Smithy (services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json) models UpdateDatasetExamples as POST /datasets/{datasetId}/examples/update with success status 202. Input: `datasetId` (@httpLabel, required, pattern ^[a-zA-Z0-9_-]{1,110}$), `examples` (DatasetExampleList, required, length 1..1000), optional `clientToken` (@idempotencyToken, length 33..256). Output: `datasetArn`, `datasetId`, `status` (DatasetStatus), `updatedCount` (Long), `updatedAt` — all required. The operation doc states: "Updates multiple existing examples in-place on DRAFT. All examples are validated against the dataset's schema type before any writes occur. If any example fails validation, the entire batch is rejected (all-or-nothing semantics)." Modeled errors include ResourceNotFoundException (HTTP 404) — "thrown when a resource referenced by the operation does not exist". Recorded behavior (the check, replayed from a real-AWS recording): a batch that mixes one example id the dataset holds with one id it never held is refused whole with HTTP 404 `ResourceNotFoundException` and message `The following example IDs were not found: <exampleId>` — fixed text "The following example IDs were not found: " followed by the unknown example id(s) taken from the request (never a literal from one run); the dataset's working copy (DRAFT) is left byte-for-byte unchanged (exampleCount and every example's turns identical to before the refused call), and re-sending the same batch with the unknown id removed succeeds with `updatedCount` equal to the number of examples sent.

Emulator: the handler is a scaffold stub. services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/src/ops/update_dataset_examples.rs still carries the `SCAFFOLDED, NOT IMPLEMENTED` marker (lines 4-6) and its `handle` body ends in `Err(crate::scaffolded::Scaffolded::not_implemented("UpdateDatasetExamples"))` (line 187), i.e. every call answers HTTP 501 `NotImplemented` — neither the 202 success shape nor the 404 all-or-nothing refusal exists. Nothing in the service applies the batch, so no `updatedCount` is ever produced and the DRAFT working copy is never updated in place. In this replay the check did not even reach that 501: the SDK refused the call during serialization with `botocore.exceptions.ParamValidationError: Parameter validation failed: Missing required parameter in input: "source"`, so the input surface the client model offers for UpdateDatasetExamples requires a `source` member (the DataSourceType member the model binds to AddDatasetExamples) while the shipped Smithy model binds `examples` and no `source`. Hypothesis: the UpdateDatasetExamples input shape used to build the client is the AddDatasetExamples input shape (or the request shapes are crossed), which neither the Smithy model nor the recording states — but either way the operation's input surface must accept `datasetId` + `examples` (+ optional `clientToken`) and nothing else is required.

Why: a client that edits examples in place on DRAFT cannot do so at all — the call is rejected before it leaves the SDK, or answers 501 if it gets through. Nothing distinguishes "this batch names an id I do not hold" (a 404 the caller fixes by correcting the id) from "the service is broken", and the all-or-nothing guarantee a caller depends on (a partially-applied batch would silently corrupt a dataset) is untestable. Code that retries on 501 as a transient server fault will retry forever, and code that reads `updatedCount` to confirm the write gets no response body at all.

Fix: implement UpdateDatasetExamples in its handler — services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/src/ops/update_dataset_examples.rs — against the dataset state the Add/List dataset-example operations already maintain: resolve every `examples[].exampleId` against the dataset's DRAFT examples BEFORE any write, refuse the whole batch with the modeled ResourceNotFoundException (404, message `The following example IDs were not found: ` + the unknown ids from the request) when any id is unknown, otherwise replace each named example's fields in place and answer 202 with the required `datasetArn`/`datasetId`/`status`/`updatedCount`/`updatedAt`, and delete the SCAFFOLDED marker. The input surface wired for this operation (its request shape / the model used to build its input schema) also needs correcting so `examples` is the required member and `source` is not demanded.

Traces: bedrock-agentcore-control.update-dataset-examples-batch-with-unknown-id-rejected-whole (the one failing check; it exercises the control update, the mixed batch refusal, the unchanged working copy and the corrected batch).

## Evidence
Check: bedrock-agentcore-control.update-dataset-examples-batch-with-unknown-id-rejected-whole — verdict [error].

Replay output (tail):
  File "client.py", line 1118, in _convert_to_request_dict
    request_dict = self._serializer.serialize_to_request(
  File "validate.py", line 424, in serialize_to_request
    raise ParamValidationError(report=report.generate_report())
  botocore.exceptions.ParamValidationError: Parameter validation failed:
  Missing required parameter in input: "source"

Expected (AWS, per the recording and the model):
  - update_dataset_examples(datasetId=<id>, examples=[{exampleId, scenario_id, turns:[{input}]}]) -> HTTP 202 with updatedCount == number of examples sent.
  - A batch mixing a held example id with an id the dataset never held -> HTTP 404, Code ResourceNotFoundException, Message "The following example IDs were not found: <unknown exampleId>" (fixed prefix exactly; the id(s) come from the request).
  - After that refusal: GetDataset.exampleCount unchanged (2 in the check) and ListDatasetExamples(datasetVersion="DRAFT") turn inputs identical to before the refused call.
  - Re-sending the batch without the unknown id -> 202 with updatedCount == 1 and the named example's turns replaced.

Actual (emulator):
  - The call never completes: the client model demands a `source` member for UpdateDatasetExamples, which the shipped Smithy model does not declare for this operation (it declares required `examples`; `source` is AddDatasetExamples' required member).
  - Even when reached, the handler answers HTTP 501 NotImplemented: services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/src/ops/update_dataset_examples.rs:4-6 (SCAFFOLDED, NOT IMPLEMENTED marker) and :187 `Err(crate::scaffolded::Scaffolded::not_implemented("UpdateDatasetExamples"))`. No 202 response shape, no ResourceNotFoundException batch refusal, no in-place DRAFT write.

## Steps to Reproduce
1. Boot the emulator and point a bedrock-agentcore-control client at it.
2. CreateDataset(datasetName=<name>, schemaType="AGENTCORE_EVALUATION_PREDEFINED_V1"); poll GetDataset until status == ACTIVE.
3. AddDatasetExamples(datasetId=<id>, source={"inlineExamples":{"examples":[{"scenario_id":"billing-question","turns":[{"input":"Why was I charged twice?"}]},{"scenario_id":"shipping-delay","turns":[{"input":"My parcel is three days late."}]}]}}); poll until ACTIVE.
4. UpdateDatasetExamples(datasetId=<id>, examples=[{"exampleId":"billing-question","scenario_id":"billing-question","turns":[{"input":"Please explain the duplicate charge."}]}]) — the SDK refuses with ParamValidationError 'Missing required parameter in input: "source"'; with parameter validation disabled the request is answered HTTP 501 NotImplemented instead of 202 with updatedCount == 1.
5. UpdateDatasetExamples with a two-element batch where the second element names an exampleId the dataset never held — expected HTTP 404 ResourceNotFoundException "The following example IDs were not found: <that id>" with the DRAFT working copy unchanged.
6. Re-send the batch without the unknown id — expected 202 with updatedCount == 1 and ListDatasetExamples(datasetVersion="DRAFT") showing the replaced turn input.
