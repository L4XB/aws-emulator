Issue-Source: trace-sweep-divergence
Issue-Trace: omics-run-cache-create-update-delete-lifecycle
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-run-cache-create-update-delete-lifecycle omics-run-cache-settings-read-back-and-removal omics-run-cache-update-changes-behavior-and-name omics-run-cache-update-visible-in-get-and-list omics-reference-import-from-s3-serves-metadata omics-reference-import-read-and-delete
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics|GetRunCache|4xx->2xx|$
Issue-Key: omics|GetRunCache|4xx->2xx|$.message
Issue-Key: omics|GetRunCache|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: omics|GetRunCache|4xx->2xx|status
Issue-Key: omics|GetReferenceMetadata|4xx->2xx|$
Issue-Key: omics|GetReferenceMetadata|4xx->2xx|$.message
Issue-Key: omics|GetReferenceMetadata|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: omics|GetReferenceMetadata|4xx->2xx|status
Issue-Key: omics|GetReference|4xx->2xx|$
Issue-Key: omics|GetReference|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: omics|GetReference|4xx->2xx|status
Issue-Commit: 2e7e466d433060585e16a01326de041d1f31e661

# Deleted omics resources stay readable: Get answers 200 instead of 404 ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `2e7e466d433060585e16a01326de041d1f31e661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRunCache

## Description
After a successful Delete* call the emulator keeps serving the resource: the reads that AWS answers with 404 ResourceNotFoundException keep answering 200 with the full resource body, and the fixtures' delete-then-poll-for-404 loops run to their cap. Four causes.

Cause 1 of 4: GetRunCache keeps returning the run cache after DeleteRunCache.
AWS: Smithy: GetRunCache (GET /runCache/{id}) models ResourceNotFoundException with httpError 404. Recorded response for a deleted cache: HTTP 404, body {"message": "Run Cache <runCacheId> was not found"} with an x-amzn-errortype header. Message template: fixed text "Run Cache " + the run-cache id from the request path + " was not found".
Emulator: GetRunCache answers 200 with the complete cache body (arn, cacheBehavior, cacheS3Uri, status 'ACTIVE', tags) for 30 consecutive polls after the delete; no error body, no x-amzn-errortype.
Why: a client cannot confirm deletion; a delete-then-recreate flow sees a phantom ACTIVE cache and waiters never terminate.
Fix: DeleteRunCache must remove the record from run-cache state, and the GetRunCache handler must map a missing id to 404 ResourceNotFoundException. Related open issue 20261204T012308Z-omics-deleteruncache-stub.md covers implementing the DeleteRunCache stub but carries no replay key for this read path.
Traces: omics-run-cache-create-update-delete-lifecycle#task#8 (also omics-run-cache-settings-read-back-and-removal#task#6, omics-run-cache-update-changes-behavior-and-name#task#8, omics-run-cache-update-visible-in-get-and-list#task#9).

Cause 2 of 4: the same survival is visible in a teardown delete of a run cache.
AWS: as cause 1 - GetRunCache for the deleted id answers 404 ResourceNotFoundException.
Emulator: GetRunCache answers 200 with the cache body for 37 polls (poll capped at 180s).
Why: teardown cannot verify deletion; leaked state pollutes subsequent scenarios.
Fix: as cause 1.
Traces: omics-run-cache-update-changes-behavior-and-name#teardown#10.

Cause 3 of 4: GetReferenceMetadata keeps returning metadata for a deleted reference.
AWS: Smithy: GetReferenceMetadata (GET /referencestore/{referenceStoreId}/reference/{id}/metadata) models ResourceNotFoundException httpError 404. Recorded response after DeleteReference: HTTP 404, body {"message": "The specified reference does not exist."} - the whole message is fixed text.
Emulator: answers 200 with the full reference metadata (id, arn, md5, status 'ACTIVE', files, creationType, creationJobId) for 37 polls; no ResourceNotFoundException is ever returned.
Why: a deleted reference still looks importable/usable, and delete waiters never complete.
Fix: DeleteReference must remove the reference from reference-store state; GetReferenceMetadata must answer 404 ResourceNotFoundException for an unknown reference id. Related open issue 20261208T142210Z-omics-deletereference-stub.md covers the DeleteReference stub but carries no replay key for this read path.
Traces: omics-reference-import-from-s3-serves-metadata#task#12 (also omics-reference-import-read-and-delete#task#12).

Cause 4 of 4: GetReference still streams the FASTA payload of a deleted reference.
AWS: Smithy: GetReference models ResourceNotFoundException httpError 404. Recorded response after delete: HTTP 404 JSON body {"message": "The specified reference does not exist."} with an x-amzn-errortype header.
Emulator: answers 200 and streams the reference file content (the contig FASTA text) instead of the error document.
Why: callers can read the bytes of a reference they deleted, and a client branching on 404 to detect absence mis-detects it as present.
Fix: the GetReference handler must resolve the reference against state after deletion and emit 404 ResourceNotFoundException instead of the stored payload.
Traces: omics-reference-import-read-and-delete#task#13.

## Evidence
Cause 1: expected 404 with {"message": "Run Cache <id> was not found"}; got 200 with the cache body - 'poll: status 200 not in [404] after 30 attempt(s)'.
Cause 2: expected 404; got 200 with the cache body - 'poll: status 200 not in [404] after 37 attempt(s)', poll capped at 180s.
Cause 3: expected 404 {"message": "The specified reference does not exist."}; got 200 with full reference metadata - 'poll: error code None not in ['ResourceNotFoundException'] after 37 attempt(s)'.
Cause 4: expected 404 {"message": "The specified reference does not exist."}; got 200 with the FASTA body (type_mismatch), x-amzn-errortype header missing.

## Steps to Reproduce
1. Replay fixture omics-run-cache-create-update-delete-lifecycle: after DeleteRunCache, step task#8 polls GetRunCache for 404 and keeps getting 200.
2. Replay omics-run-cache-update-changes-behavior-and-name step teardown#10 - same.
3. Replay omics-reference-import-from-s3-serves-metadata step task#12 (GetReferenceMetadata) and omics-reference-import-read-and-delete step task#13 (GetReference) after DeleteReference - both answer 200 instead of 404 ResourceNotFoundException.
