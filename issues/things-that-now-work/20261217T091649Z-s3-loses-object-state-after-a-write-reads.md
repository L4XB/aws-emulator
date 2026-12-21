Issue-Source: trace-sweep-divergence
Issue-Trace: s3-batch-keys-tagging-digests-and-part-reads
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-batch-keys-tagging-digests-and-part-reads s3-conditional-deletes-versions-and-batches s3-copy-source-conditions-directives-and-part-ranges s3-wire-mutations
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|GetObject|2xx->4xx|$headers.cache-control
Issue-Key: s3|GetObject|2xx->4xx|$headers.content-encoding
Issue-Key: s3|GetObject|2xx->4xx|$headers.content-language
Issue-Key: s3|PutObjectTagging|2xx->4xx|$
Issue-Key: s3|PutObjectTagging|2xx->4xx|status
Issue-Key: s3|GetObject|2xx->4xx|$headers.content-range
Issue-Key: s3|GetObject|2xx->4xx|$headers.x-amz-tagging-count
Issue-Key: s3|HeadObject|2xx->4xx|$headers.x-amz-version-id
Issue-Key: s3|ListObjectVersions|2xx->2xx|$.ListVersionsResult.Version
Issue-Key: s3|DeleteObjects|2xx->2xx|$.DeleteResult
Issue-Key: s3|CopyObject|2xx->2xx|$headers.x-amz-copy-source-version-id
Issue-Key: s3|GetObjectAttributes|2xx->4xx|$.GetObjectAttributesResponse
Issue-Key: s3|GetObjectAttributes|2xx->4xx|$headers.last-modified
Issue-Key: s3|GetObjectAttributes|2xx->4xx|status
Issue-Related: 20261128T022809Z-s3-rejects-every-signed-request-that-carries-an.md
Issue-Related: 20261128T022809Z-s3-rejects-signed-requests-whose-header-values-carry.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 7335d759b0cd7c46e60a488b9da5cbefdc40143e

# s3 loses object state after a write: reads and listings do not see it

> _Note: this issue was identified against the code base at commit `7335d759b0cd7c46e60a488b9da5cbefdc40143e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
Eight net-new causes with one shared root: after a successful write the object (or its version) is not visible to the operations that should see it, so reads answer 404 NoSuchKey and listings omit it. S3 is read-after-write consistent for new-object PUTs and for the version a write mints; the Smithy model carries the response members each read must return. S3 models no errors, so the AWS sides below are recorded behavior only, with the status/Code/Message taken from the recorded response.

Cause 1 of 8: GetObject of a key just written. AWS: 200 with the body, plus accept-ranges, last-modified, etag, x-amz-checksum-crc32, x-amz-checksum-type, cache-control, content-encoding, content-language, x-amz-server-side-encryption and the object's own content-type. Emulator: 404 'NoSuchKey', 'The specified key does not exist.', <Key> the requested key, content-type application/xml. Fix: object state / key lookup for the write path that precedes the read. Traces: s3-batch-keys-tagging-digests-and-part-reads#task#8.

Cause 2 of 8: PutObjectTagging on that same key. AWS: 200 with an empty body. Emulator: 404 NoSuchKey. Fix: same state. Traces: ...#task#12 (+1 step).

Cause 3 of 8: GetObject with a Range over that key. AWS: 206 with the range body, content-range 'bytes <first>-<last>/<size>', accept-ranges, etag, checksum headers and x-amz-tagging-count. Emulator: 404 NoSuchKey. Fix: same state. Traces: ...#task#26.

Cause 4 of 8: HeadObject of a version just written to a versioned bucket. AWS: 200 with last-modified, etag, x-amz-version-id (the version the write minted), x-amz-server-side-encryption, accept-ranges and the object's content-type. Emulator: 404. Fix: version state. Traces: s3-conditional-deletes-versions-and-batches#task#29.

Cause 5 of 8: ListObjectVersions over that bucket. AWS: a <Version> row for the key with VersionId, IsLatest 'true', ETag, ChecksumAlgorithm/ChecksumType, Size, Owner and StorageClass. Emulator: the row is absent. Fix: version listing from state. Traces: ...#task#31.

Cause 6 of 8: DeleteObjects over keys whose delete is refused per key. AWS returns a <DeleteResult> carrying the per-key <Error> (Key, VersionId, Code, Message). Emulator returns an empty DeleteResult. Fix: DeleteObjects result assembly against state. Traces: ...#task#28.

Cause 7 of 8: CopyObject from a source in a versioning-suspended bucket. AWS returns x-amz-copy-source-version-id 'null' — the literal 'null' AWS uses for a pre-versioning object version. Emulator omits the header. Fix: CopyObject response builder. Traces: s3-copy-source-conditions-directives-and-part-ranges#task#10.

Cause 8 of 8: GetObjectAttributes of a written object. AWS: 200 with GetObjectAttributesResponse (ETag, ObjectSize) and last-modified. Emulator: 400. Fix: GetObjectAttributes handler. Traces: s3-wire-mutations#task#15 (+1 step).

Why: a client that writes and then reads its own object gets NoSuchKey, which is indistinguishable from a write that silently failed; tagging and attribute reads on a live object fail; and a versioned listing shows no version for an object that exists, so lifecycle and sync tooling deletes or re-uploads it. Two further steps in this family (s3-batch-keys-tagging-digests-and-part-reads#task#16, #task#24) are already owned by open issues and are excluded here.

## Evidence
Eight mismatch clusters (expected -> actual):
1. s3-batch-keys-tagging-digests-and-part-reads#task#8 GetObject: 200 'hello' + object headers -> 404 NoSuchKey/'The specified key does not exist.'
2. ...#task#12 PutObjectTagging: 200 {} -> 404 NoSuchKey (2 steps).
3. ...#task#26 GetObject: 206 + content-range 'bytes 0-4/5' -> 404 NoSuchKey.
4. s3-conditional-deletes-versions-and-batches#task#29 HeadObject: 200 + x-amz-version-id -> 404.
5. ...#task#31 ListObjectVersions: $.ListVersionsResult.Version present -> missing.
6. ...#task#28 DeleteObjects: DeleteResult with per-key Error -> ''.
7. s3-copy-source-conditions-directives-and-part-ranges#task#10 CopyObject: x-amz-copy-source-version-id 'null' -> absent.
8. s3-wire-mutations#task#15 GetObjectAttributes: 200 GetObjectAttributesResponse + last-modified -> 400 (2 steps).

## Steps to Reproduce
Replay the listed fixture steps in order (the write precedes the read inside each fixture). Equivalently: PUT an object, then GET it, HEAD it, tag it and list versions — the emulator answers 404 NoSuchKey / omits the version where AWS answers 200 and lists it.
