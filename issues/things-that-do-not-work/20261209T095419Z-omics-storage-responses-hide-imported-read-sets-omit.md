Issue-Source: trace-sweep-divergence
Issue-Trace: omics-read-set-import-from-own-bucket-completes
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-read-set-import-from-own-bucket-completes omics-reference-import-from-s3-serves-metadata omics-reference-import-read-and-delete omics-run-batch-processed-then-deleted omics-run-cache-create-update-delete-lifecycle omics-run-cache-settings-read-back-and-removal omics-run-cache-update-changes-behavior-and-name omics-run-cache-update-visible-in-get-and-list
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics|ListReadSets|2xx->2xx|$.readSets[*]
Issue-Key: omics|GetReferenceMetadata|2xx->2xx|$.files.index.md5
Issue-Key: omics|GetReferenceMetadata|2xx->2xx|$.files.source.md5
Issue-Key: omics|GetReferenceImportJob|2xx->2xx|$.sources[*].statusMessage
Issue-Key: omics|GetReferenceImportJob|2xx->2xx|$.statusMessage
Issue-Key: omics|CreateWorkflow|2xx->2xx|$.tags
Issue-Related: 20261209T095419Z-omics-update-operations-do-not-persist-changes-to.md
Issue-Commit: 2e7e466d433060585e16a01326de041d1f31e661

# omics storage responses hide imported read sets, omit status messages and tags, add unmodeled md5

> _Note: this issue was identified against the code base at commit `2e7e466d433060585e16a01326de041d1f31e661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListReadSets

## Description
Five independent body-content divergences in the omics storage and workflow read models: a completed import produces no listable read set, a reference's file metadata carries a member the model does not define, job status messages and the tags map are omitted, and a run cache's S3 URI is missing its per-cache path segment.

Cause 1 of 5: ListReadSets returns an empty readSets list after a successful read-set import.
AWS: Smithy: ListReadSets (POST /sequencestore/{sequenceStoreId}/readsets) output readSets is required (ReadSetList); after a read-set import job completes, the imported read set is listed with status 'ACTIVE', creationType 'IMPORT', its etag structure (algorithm + per-source checksums), fileType, sampleId/subjectId from the import source, and sequenceInformation (alignment, totalReadCount, totalBaseCount) derived from the imported files.
Emulator: the 200 body's readSets list has no entry for the imported read set at all.
Why: a client cannot discover the read set it just imported; anything that lists before activating or exporting finds nothing.
Fix: the read-set import job completion path / sequence-store state - register the imported read set so the ListReadSets (and Get/activation/export) read path sees it.
Traces: omics-read-set-import-from-own-bucket-completes#task#9.

Cause 2 of 5: GetReferenceMetadata emits an md5 member inside files.source and files.index.
AWS: Smithy: ReferenceFiles.source/index target FileInformation, whose members are totalParts, partSize, contentLength and s3Access only - there is no md5 member; the reference-level md5 (Md5, required) is the one AWS returns. The recording shows files.source and files.index without md5.
Emulator: adds files.source.md5 and files.index.md5 to the 200 body.
Why: strict client deserializers reject unmodeled members, and consumers can come to depend on per-file checksums AWS does not publish.
Fix: the GetReferenceMetadata serializer - emit FileInformation's modeled members only.
Traces: omics-reference-import-from-s3-serves-metadata#task#9 (also omics-reference-import-read-and-delete#task#8).

Cause 3 of 5: GetReferenceImportJob omits statusMessage at job and source level.
AWS: Smithy: GetReferenceImportJobResponse.statusMessage (JobStatusMessage) and sources[].statusMessage are modeled; for a job that finished successfully AWS returns the fixed texts 'The job completed successfully.' at job level and 'The source job has completed successfully.' on each source.
Emulator: both members are absent from the 200 body.
Why: a client that surfaces or logs the job's status message gets null, and a failure message would be equally invisible.
Fix: the reference-import job state/serializer - set the status message on each terminal transition.
Traces: omics-reference-import-read-and-delete#task#7.

Cause 4 of 5: CreateWorkflow omits the tags map.
AWS: Smithy: CreateWorkflowResponse models tags (TagMap); AWS returns an empty object when the request carried no tags.
Emulator: the 201 body has no tags member.
Why: SDK callers reading response.tags get null instead of an empty map.
Fix: the CreateWorkflow serializer - always emit the tags map.
Traces: omics-run-batch-processed-then-deleted#task#4.

Cause 5 of 5: GetRunCache returns cacheS3Uri without the per-cache path segment the service appends.
AWS: Smithy: GetRunCache.cacheS3Uri targets S3UriForBucketOrObject (pattern '^s3://([a-z0-9][a-z0-9-.]{1,61}[a-z0-9])(/(.{0,1024}))?$'). Recorded behavior: the service stores cache data under a per-cache subdirectory of the requested URI and returns the requested prefix with a generated, cache-specific path segment appended and a trailing slash (recording: 's3://<bucket>/cache/<generated-uuid>/' for a request of 's3://<bucket>/cache/'). The segment's value is generated per cache and is not itself a requirement; its presence is.
Emulator: returns the request's URI unchanged, with no appended segment.
Why: two caches created against the same prefix are reported as sharing one location, so a client that keys cached outputs by cacheS3Uri cannot separate them.
Fix: the CreateRunCache handler / run-cache state - derive and store the cache's own S3 location and serve it from GetRunCache and ListRunCaches.
Traces: omics-run-cache-create-update-delete-lifecycle#task#3 (also omics-run-cache-settings-read-back-and-removal#task#3, omics-run-cache-update-changes-behavior-and-name#task#3, omics-run-cache-update-visible-in-get-and-list#task#3).

## Evidence
Cause 1: ListReadSets 200 - readSets[0] expected the imported read set (status 'ACTIVE', creationType 'IMPORT', etag, fileType 'FASTQ', sequenceInformation), got None (empty list).
Cause 2: GetReferenceMetadata 200 - files.index.md5 and files.source.md5 expected absent, got hex md5 values (type_mismatch).
Cause 3: GetReferenceImportJob 200 - statusMessage expected 'The job completed successfully.' and sources[0].statusMessage expected 'The source job has completed successfully.', both got None.
Cause 4: CreateWorkflow 201 - tags expected {}, got None.
Cause 5: GetRunCache 200 - cacheS3Uri expected 's3://<bucket>/cache/<generated-segment>/', got 's3://<bucket>/cache/'.

## Steps to Reproduce
1. Replay omics-read-set-import-from-own-bucket-completes step task#9 - ListReadSets returns no imported read set.
2. Replay omics-reference-import-from-s3-serves-metadata step task#9 - files.source/index carry an md5 member.
3. Replay omics-reference-import-read-and-delete step task#7 - job and source statusMessage absent.
4. Replay omics-run-batch-processed-then-deleted step task#4 - CreateWorkflow omits tags.
5. Replay omics-run-cache-create-update-delete-lifecycle step task#3 - cacheS3Uri has no per-cache segment.
