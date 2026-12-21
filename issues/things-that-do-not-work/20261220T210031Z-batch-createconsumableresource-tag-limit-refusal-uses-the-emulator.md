Issue-Source: trace-sweep-divergence
Issue-Trace: consumable-resource-tag-count-bound
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: consumable-resource-tag-count-bound
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Key: batch|CreateConsumableResource|4xx->4xx|$.message
Issue-Key: batch|CreateConsumableResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810
Issue-Commit: b0b3db471c65e401e6b959bde30c14437c95c0c2

# batch: CreateConsumableResource tag-limit refusal uses the emulator's Batch request envelope instead of AWS's tag-set sentence

> _Note: this issue was identified against the code base at commit `b0b3db471c65e401e6b959bde30c14437c95c0c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConsumableResource

## Description
Cause 1 of 1: CreateConsumableResource refuses an over-the-limit `tags` map with the emulator's own generic Batch request envelope, so both the error message and the error-type header on the refusal diverge from what AWS serves for a consumable-resource tag-set violation. Fixture consumable-resource-tag-count-bound, step task#3.

AWS: Smithy (services/service-com-amazonaws-batch-awsbatchv20160810/smithy-model/com-amazonaws-batch-awsbatchv20160810.json) models CreateConsumableResourceRequest.tags as TagrisTagsMap with @length {min: 1, max: 50}; the operation binds ClientException (errorKind client, httpError 400) and ServerException (500), and the service's common_errors are the same two. The model does not state the refusal wording, so for the message this is recorded behavior only: the recording shows the over-the-limit tag map refused with HTTP 400 and the message `The resultant tag set must not have more than 50 user tags.` — that whole sentence is FIXED text except the limit `50`, which is the modelled @length max for TagrisTagsMap; no name, id, count or value from the request appears in it. The recording also asserts a shape on the response's `x-amzn-errortype` header that the emulator's value does not satisfy. Hypothesis: the consumable-resource tag surface is served by AWS's shared tagging (Tagris) validation layer, which words and types its tag-set refusal differently from Batch's own per-request exception envelope.

Emulator: the request IS refused with HTTP 400, but it carries the emulator's generic Batch envelope instead: `$.message` is `Error executing request, Exception : Number of tags exceeds 50., RequestId: <per-run request id>` (replay detail: value_mismatch against the expected `The resultant tag set must not have more than 50 user tags.`), and `$headers.x-amzn-errortype` is `ClientException`, which the fixture reports as a shape_mismatch against the shape it asserts for that header. Status 400 itself matches; nothing else about the refusal does.

Why: a client that keys off the refusal text to learn WHICH constraint it violated — the common pattern for tag-limit handling, where the caller trims the tag set and retries, or surfaces the limit to a user — sees a sentence AWS never emits, and a caller that dispatches on `x-amzn-errortype` is handed a type the recording does not show for this refusal, so the tag-set branch never runs and the failure escapes as an unclassified 400. The message is also noisier than AWS's: it embeds a per-run request id, so log-matching and message assertions written against AWS break on every call.

Fix: the CreateConsumableResource handler's input validation and the error it raises through — the TagrisTagsMap @length(max 50) check must produce the tag-set refusal wording `The resultant tag set must not have more than 50 user tags.` (fixed text; `50` from the modelled bound) under the error type the recording shows for this header, rather than being routed through the shared `Error executing request, Exception : ..., RequestId: ...` Batch envelope. Note the related but DISTINCT open issue 20261220T071055Z-batch-createcomputeenvironment-refuses-a-51-entry-tags-map.md, which covers CreateComputeEnvironment's tag-limit refusal and asserts that operation DOES use the `Error executing request, Exception : Number of tags exceeds 50.` envelope — that issue does not cover CreateConsumableResource, and fixing it by widening the envelope to all tag validation would entrench this divergence. The accept side of the boundary (exactly 50 entries) must still create the consumable resource and read all 50 entries back.

Traces: consumable-resource-tag-count-bound#task#3 (CreateConsumableResource, 51-entry tags map).

## Evidence
Expected (recorded AWS response, fixture consumable-resource-tag-count-bound step task#3): HTTP 400 with `$.message` == "The resultant tag set must not have more than 50 user tags." and an `x-amzn-errortype` header matching the shape the fixture asserts.
Actual (emulator): HTTP 400 with `$.message` == "Error executing request, Exception : Number of tags exceeds 50., RequestId: f4bbdcd7-aec5-4594-aa86-1c4db1f355a9" (the request id is per-run and not part of the requirement) and `$headers.x-amzn-errortype` == "ClientException".
Replay detail verbatim: `$.message: value_mismatch (expected 'The resultant tag set must not have more than 50 user tags.', got 'Error executing request, Exception : Number of tags exceeds 50., RequestId: f4bbdcd7-aec5-4594-aa86-1c4db1f355a9')` and `$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ClientException')`.
Model citation: CreateConsumableResource.tags -> TagrisTagsMap @length {min 1, max 50}; errors ClientException (400), ServerException (500); service common_errors ClientException, ServerException (restJson1, sdkId Batch, apiVersion 2016-08-10).

## Steps to Reproduce
1. Point an AWS SDK/CLI at the emulator's Batch endpoint.
2. Call batch.CreateConsumableResource(consumableResourceName=<name>, totalQuantity=<n>, resourceType="REPLENISHABLE", tags=<map with 51 entries>).
3. Observe the 400 refusal body: the emulator answers message "Error executing request, Exception : Number of tags exceeds 50., RequestId: <request id>" with x-amzn-errortype "ClientException"; AWS answers 400 with message "The resultant tag set must not have more than 50 user tags." and the error type the fixture asserts.
4. Repeat with exactly 50 entries: the create must succeed and all 50 entries must read back (DescribeConsumableResource / ListTagsForResource).
5. Replay fixture consumable-resource-tag-count-bound, step task#3, to confirm.
