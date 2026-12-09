Issue-Source: trace-sweep-divergence
Issue-Trace: personalize-dataset-export-job-of-imported-users
Issue-Step: teardown#24
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: personalize-dataset-export-job-of-imported-users
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: s3|DeleteBucket|2xx->4xx|status
Issue-Commit: 0d02d1c2cdf633b6ee5741c448a9885279123feb

# S3 DeleteBucket answers 409 for a bucket whose only remaining key is hidden from listings

> _Note: this issue was identified against the code base at commit `0d02d1c2cdf633b6ee5741c448a9885279123feb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteBucket

## Description
1 cause.

Cause 1 of 1: DeleteBucket on a bucket the caller has emptied as far as any listing shows.
AWS: Smithy s3 DeleteBucket -> HTTP 204 with an empty body (http {method DELETE, uri /{Bucket}, code 204}, output Unit, no modeled errors); AWS answers 409 BucketNotEmpty only while the bucket still holds objects, delete markers or in-progress uploads — and every such blocker is enumerable through ListObjectsV2/ListObjectVersions/ListMultipartUploads, so the refusal is actionable.
Emulator: after the fixture's teardown deleted every key ListObjectsV2 reported for the bucket, DeleteBucket answers HTTP 409 instead of 204, and the bucket can never be deleted.
Hypothesis: the bucket still holds the zero-byte 'export/_CHECK' key the Personalize export path wrote; the emulator's listing omits zero-byte keys (the same fixture's earlier ListObjectsV2 step reports KeyCount 1 where AWS reports 2, a listing defect owned by open issue 20261208T172557Z-s3-listobjectsv2-reports-keycount-0-and-no-contents--r3.md), so the teardown cannot delete a blocker it cannot see. That open issue covers only the listing response; the 409 DeleteBucket answer is this issue.
Why: a client that empties a bucket by listing-and-deleting — the documented and SDK-provided way — can never delete the bucket, and the 409 names no key it could remove, so the bucket leaks for the lifetime of the emulator and every teardown that depends on it fails.
Fix: the DeleteBucket emptiness predicate and the object index it consults must agree with what ListObjectsV2 enumerates (a key that blocks the delete must be listable, and a zero-byte key must be both listed and deletable).
Traces: personalize-dataset-export-job-of-imported-users#teardown#24 (same fixture, task#17 for the hidden key).

## Evidence
personalize-dataset-export-job-of-imported-users#teardown#24 DeleteBucket: expected status 204, actual 409. Earlier in the same fixture, task#17 ListObjectsV2 reports $.ListBucketResult.KeyCount '1' with a single Contents entry where the recording reports KeyCount '2' including the zero-byte 'export/_CHECK' key.

## Steps to Reproduce
1. Replay personalize-dataset-export-job-of-imported-users: it creates a bucket, runs a Personalize dataset export into it (which writes a zero-byte 'export/_CHECK' key plus the export part file).
2. At task#17 observe ListObjectsV2 returning KeyCount 1 — the zero-byte key is not listed.
3. Let the teardown delete every listed key, then call DeleteBucket (teardown#24): it answers 409 instead of 204, with no listable object to remove.
