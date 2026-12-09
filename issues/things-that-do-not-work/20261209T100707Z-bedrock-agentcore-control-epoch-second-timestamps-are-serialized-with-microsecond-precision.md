Issue-Source: trace-sweep-divergence
Issue-Trace: memory-timestamps-epoch-seconds-millisecond-precision
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: memory-timestamps-epoch-seconds-millisecond-precision api-key-credential-provider-update-validation bedrock-agentcore-control-dataset-description-update-and-listing bedrock-agentcore-control-dataset-draft-examples-add-list-delete bedrock-agentcore-control-dataset-examples-update-in-place bedrock-agentcore-control-dataset-published-versions-newest-first bedrock-agentcore-control-dataset-version-publish-freezes-examples bedrock-agentcore-control-evaluator-listing-membership bedrock-agentcore-control-evaluator-update-description-and-rubric
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|CreateMemory|2xx->2xx|$.memory.createdAt
Issue-Key: bedrock-agentcore-control|CreateMemory|2xx->2xx|$.memory.updatedAt
Issue-Key: bedrock-agentcore-control|ListMemories|2xx->2xx|$.memories[arn="arn:aws:bedrock-agentcore:us-west-2:000000000000:memory/sim2realprobetsmemd45d39d4-svhxt1212e"].createdAt
Issue-Key: bedrock-agentcore-control|ListMemories|2xx->2xx|$.memories[arn="arn:aws:bedrock-agentcore:us-west-2:000000000000:memory/sim2realprobetsmemd45d39d4-svhxt1212e"].updatedAt
Issue-Key: bedrock-agentcore-control|GetApiKeyCredentialProvider|2xx->2xx|$.createdTime
Issue-Key: bedrock-agentcore-control|GetApiKeyCredentialProvider|2xx->2xx|$.lastUpdatedTime
Issue-Key: bedrock-agentcore-control|CreateDataset|2xx->2xx|$.createdAt
Issue-Key: bedrock-agentcore-control|UpdateDataset|2xx->2xx|$.updatedAt
Issue-Key: bedrock-agentcore-control|DeleteDataset|2xx->2xx|$.updatedAt
Issue-Key: bedrock-agentcore-control|DeleteDatasetExamples|2xx->2xx|$.updatedAt
Issue-Key: bedrock-agentcore-control|CreateDatasetVersion|2xx->2xx|$.createdAt
Issue-Key: bedrock-agentcore-control|CreateEvaluator|2xx->2xx|$.createdAt
Issue-Key: bedrock-agentcore-control|GetEvaluator|2xx->2xx|$.createdAt
Issue-Key: bedrock-agentcore-control|GetEvaluator|2xx->2xx|$.updatedAt
Issue-Commit: 457cf64e1bf9bb740504a580680eecf9f9caff1d

# Epoch-second timestamps are serialized with microsecond precision instead of millisecond precision

> _Note: this issue was identified against the code base at commit `457cf64e1bf9bb740504a580680eecf9f9caff1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMemory

## Description
10 causes, one per operation whose plain `smithy.api#Timestamp` members are serialized with more precision than AWS emits. All ten share one root cause: the restJson1 epoch-seconds timestamp serializer writes the full sub-second float it holds instead of truncating to milliseconds, so every asserted timestamp fails its shape check.

Cause 1 of 10: CreateMemory.
AWS: Smithy: Memory.createdAt / Memory.updatedAt target the prelude shape smithy.api#Timestamp with no @timestampFormat, so restJson1 serializes them as epoch-seconds numbers; the recording shows AWS emitting at most millisecond precision (three fractional digits) — the fixture is named for exactly that contract (memory-timestamps-epoch-seconds-millisecond-precision). Recorded behavior only for the digit count.
Emulator: returns 202 with $.memory.createdAt and $.memory.updatedAt as epoch-seconds floats carrying seven fractional digits (e.g. a value of the form 1796810100.2265947), which fails the shape assertion.
Why: a client that round-trips or hashes the timestamp, or that parses it with a millisecond-precision date type, sees a value AWS would never emit; equality comparisons against a stored copy of the same timestamp fail.
Fix: the shared epoch-seconds timestamp serializer used by the bedrock-agentcore-control response encoders (truncate to millisecond precision before writing the number).
Traces: memory-timestamps-epoch-seconds-millisecond-precision#task#1.

Cause 2 of 10: ListMemories.
AWS: same modeled contract — MemorySummary createdAt/updatedAt are prelude Timestamp, epoch seconds at millisecond precision.
Emulator: 200 with $.memories[arn=...].createdAt and .updatedAt as microsecond-precision floats.
Why: as cause 1, for every member of a listing.
Fix: same serializer, reached through the ListMemories response encoder.
Traces: memory-timestamps-epoch-seconds-millisecond-precision#task#3.

Cause 3 of 10: GetApiKeyCredentialProvider.
AWS: Smithy: GetApiKeyCredentialProviderResponse.createdTime and .lastUpdatedTime are required, target prelude Timestamp.
Emulator: 200 with $.createdTime and $.lastUpdatedTime as microsecond-precision epoch floats.
Fix: the GetApiKeyCredentialProvider response serializer, via the shared timestamp encoder.
Traces: api-key-credential-provider-update-validation#task#6.

Cause 4 of 10: CreateDataset.
AWS: Smithy: CreateDataset output createdAt targets prelude Timestamp.
Emulator: 202 with $.createdAt at microsecond precision.
Fix: the CreateDataset response serializer, via the shared timestamp encoder.
Traces: bedrock-agentcore-control-dataset-description-update-and-listing#setup#1.

Cause 5 of 10: UpdateDataset.
AWS: Smithy: UpdateDataset output updatedAt targets prelude Timestamp.
Emulator: 200 with $.updatedAt at microsecond precision.
Fix: the UpdateDataset response serializer.
Traces: bedrock-agentcore-control-dataset-description-update-and-listing#task#3.

Cause 6 of 10: DeleteDataset.
AWS: Smithy: DeleteDataset output updatedAt targets prelude Timestamp.
Emulator: 202 with $.updatedAt at microsecond precision.
Fix: the DeleteDataset response serializer.
Traces: bedrock-agentcore-control-dataset-description-update-and-listing#task#7.

Cause 7 of 10: DeleteDatasetExamples.
AWS: Smithy: DeleteDatasetExamples output updatedAt targets prelude Timestamp.
Emulator: 202 with $.updatedAt at microsecond precision.
Fix: the DeleteDatasetExamples response serializer.
Traces: bedrock-agentcore-control-dataset-draft-examples-add-list-delete#task#6.

Cause 8 of 10: CreateDatasetVersion.
AWS: Smithy: CreateDatasetVersion output createdAt, and DatasetVersionSummary.createdAt, target prelude Timestamp.
Emulator: 202 with $.createdAt at microsecond precision.
Fix: the CreateDatasetVersion response serializer.
Traces: bedrock-agentcore-control-dataset-published-versions-newest-first#task#4.

Cause 9 of 10: CreateEvaluator.
AWS: Smithy: CreateEvaluator output createdAt targets prelude Timestamp (GetEvaluatorResponse.createdAt/updatedAt are required Timestamp).
Emulator: 202 with $.createdAt at microsecond precision.
Fix: the CreateEvaluator response serializer.
Traces: bedrock-agentcore-control-evaluator-listing-membership#setup#1.

Cause 10 of 10: GetEvaluator.
AWS: Smithy: GetEvaluatorResponse.createdAt and .updatedAt are required and target prelude Timestamp.
Emulator: 200 with $.createdAt and $.updatedAt at microsecond precision.
Fix: the GetEvaluator response serializer.
Traces: bedrock-agentcore-control-evaluator-listing-membership#task#2.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator. Each cluster reports the timestamp member as `value_mismatch (expected '<shaped-not-asserted>', got <epoch float>)`, i.e. the recorded response's timestamp SHAPE differs, not a per-run clock value. Examples: CreateMemory 202, $.memory.createdAt / $.memory.updatedAt got a 7-fractional-digit epoch float; GetApiKeyCredentialProvider 200, $.createdTime / $.lastUpdatedTime likewise; GetDataset/CreateDataset/UpdateDataset/DeleteDataset/DeleteDatasetExamples/CreateDatasetVersion/CreateEvaluator/GetEvaluator/ListMemories the same. Expected shape: epoch seconds with at most 3 fractional digits. Statuses themselves matched (200/202), so this is purely the serialized numeric form.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture memory-timestamps-epoch-seconds-millisecond-precision, step task#1 (CreateMemory) and inspect $.memory.createdAt: it carries 7 fractional digits.
3. Repeat for each fixture#step in trace_ids; each asserts the epoch-seconds timestamp shape on a different operation.
4. Compare against the recorded AWS response, which carries at most 3 fractional digits.
