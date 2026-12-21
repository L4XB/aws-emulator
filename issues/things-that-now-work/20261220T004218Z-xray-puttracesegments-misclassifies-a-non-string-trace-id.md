Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: xray.put-trace-segments-batch-of-only-malformed-trace-ids-rejected-entry-by-entry
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray.put-trace-segments-batch-of-only-malformed-trace-ids-rejected-entry-by-entry|run#15|AssertionError|assert by_id == expected, f"refusals by segment id were {by_id!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.xray#AWSXRay
Issue-Commit: de27eb118421b956fc82e094d23d155c7068ffca

# xray PutTraceSegments misclassifies a non-string trace_id as InvalidTraceId instead of MissingTraceId

> _Note: this issue was identified against the code base at commit `de27eb118421b956fc82e094d23d155c7068ffca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTraceSegments

## Description
One net-new root cause in the X-Ray trace-ingest partial-batch path.

Cause 1 of 1: a segment document whose `trace_id` member is present but is NOT a JSON string (e.g. a JSON number) is classified by the emulator as a malformed trace id (`InvalidTraceId`) rather than as an absent trace id (`MissingTraceId`).

AWS: Smithy: PutTraceSegments (POST /TraceSegments, http code 200) takes TraceSegmentDocuments (TraceSegmentDocumentList, required) and returns UnprocessedTraceSegments (UnprocessedTraceSegmentList of {Id, ErrorCode, Message}); a batch that is refused in full is still answered HTTP 200 with one UnprocessedTraceSegments entry per refused segment, keyed by the segment's own `id`. Recorded behavior: AWS distinguishes two trace-id rejection classes for a segment document it could otherwise parse — a trace id present as a string but of a form X-Ray does not accept (upper-cased hex, no dashes, a non-`1` version prefix) is reported with ErrorCode `InvalidTraceId`, while a `trace_id` whose JSON value is not a string at all (here a number) is reported as if the member were absent, with ErrorCode `MissingTraceId`. In both classes the Message is the fixed template "Invalid segment. ErrorCode: " + that ErrorCode — the only variable part is the ErrorCode itself; Id is the segment document's own `id` value.

Emulator: for all four malformed-trace-id segments in the batch it answers HTTP 200 with four entries (correct count and correct per-segment Id), but the entry for the segment whose `trace_id` is a JSON number carries ErrorCode `InvalidTraceId` and Message "Invalid segment. ErrorCode: InvalidTraceId", where AWS carries ErrorCode `MissingTraceId` and Message "Invalid segment. ErrorCode: MissingTraceId". The three string-but-malformed forms are classified correctly, so only the non-string case diverges.

Why: an agent or collector batching segments uses the per-segment ErrorCode to decide what to do with a refused segment. `MissingTraceId` tells it the segment carried no usable trace id and must have one attached (the document is structurally incomplete); `InvalidTraceId` tells it a trace id was supplied in a form X-Ray rejects (re-format it). Collapsing the two makes the absent/wrong-type case indistinguishable from a formatting mistake, so remediation and metrics keyed on the ErrorCode are wrong, and the Message — which is derived from the ErrorCode — is wrong with it.

Fix: the PutTraceSegments handler's per-segment trace-id validation/classification (the step that maps a parsed segment document to an UnprocessedTraceSegment entry): a `trace_id` whose JSON value is not a string must be classified as MissingTraceId, not InvalidTraceId, and the Message must be rendered from the resulting ErrorCode.

Note: open issue 20261217T092056Z-xray-x-ray-segment-and-telemetry-ingestion-wrong-deserializer.md covers neighbouring PutTraceSegments ingestion causes (the MissingContent classification and deserializer type-mismatch messages) but does NOT cover the MissingTraceId-vs-InvalidTraceId classification of a non-string trace_id; this is a separate cause.

Traces: xray.put-trace-segments-batch-of-only-malformed-trace-ids-rejected-entry-by-entry.

## Evidence
Check xray.put-trace-segments-batch-of-only-malformed-trace-ids-rejected-entry-by-entry sends a batch of four segment documents, three with string-but-malformed trace ids (upper-cased, dash-less, version `2-`) and one whose `trace_id` is a JSON number. Response status is 200 and four UnprocessedTraceSegments entries are returned, one per segment id (both correct).

Refusals by segment id were:
  {'4e5b0006f0578cbc': ('InvalidTraceId', 'Invalid segment. ErrorCode: InvalidTraceId'),
   'ed6557002f9cfebd': ('InvalidTraceId', 'Invalid segment. ErrorCode: InvalidTraceId'),
   '8a4b1e79bef10cf2': ('InvalidTraceId', 'Invalid segment. ErrorCode: InvalidTraceId'),
   '4dcef23fb740fb50': ('InvalidTraceId', 'Invalid segment. ErrorCode: InvalidTraceId')}
expected:
  {... first three identical ...,
   '4dcef23fb740fb50': ('MissingTraceId', 'Invalid segment. ErrorCode: MissingTraceId')}

The segment ids above are per-run values (randomly generated by the check); the requirement is that the entry for the segment whose `trace_id` is a non-string value carries ErrorCode 'MissingTraceId' and Message 'Invalid segment. ErrorCode: MissingTraceId' ('Invalid segment. ErrorCode: ' is fixed text, the trailing code is the entry's own ErrorCode, and Id is the segment document's own id).

## Steps to Reproduce
1. Call PutTraceSegments with four segment documents sharing the same name/id/start_time/end_time shape, differing only in trace_id:
   a. a well-formed trace id upper-cased, e.g. "1-<8 hex>-<24 hex>".upper()
   b. the same trace id with the dashes removed
   c. the same trace id with version prefix "2-" instead of "1-"
   d. trace_id given as a JSON NUMBER rather than a string
2. Observe HTTP 200 and four UnprocessedTraceSegments entries keyed by each segment's own id.
3. Entries (a), (b), (c) must report ErrorCode 'InvalidTraceId'; entry (d) must report ErrorCode 'MissingTraceId' with Message 'Invalid segment. ErrorCode: MissingTraceId'. The emulator reports 'InvalidTraceId' for (d).
