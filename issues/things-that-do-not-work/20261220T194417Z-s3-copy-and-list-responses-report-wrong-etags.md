Issue-Source: trace-sweep-divergence
Issue-Trace: s3-batch-keys-tagging-digests-and-part-reads
Issue-Step: task#31
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-batch-keys-tagging-digests-and-part-reads s3-suspended-completions-and-copies s3-suspended-multipart-and-attribute-limits s3-object-attributes-sets-and-parts s3-object-header-values-stored-and-refused s3-put-object-sdk-checksum-algorithm-mismatch s3-sdk-checksum-algorithm-values-across-operations s3-customer-key-read-paths-and-missing-objects s3-sse-kms-zero-key-copies-and-parts
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|CopyObject|2xx->2xx|$.CopyObjectResult.ETag
Issue-Key: s3|GetObjectAttributes|2xx->2xx|$.GetObjectAttributesResponse.ETag
Issue-Key: s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.Contents[*].ETag
Issue-Key: s3|ListObjectVersions|2xx->2xx|$.ListVersionsResult.Version[*].ETag
Issue-Key: s3|ListObjectVersions|2xx->2xx|$.ListVersionsResult.Version.ETag
Issue-Key: s3|GetObjectAttributes|2xx->2xx|$.GetObjectAttributesResponse.ObjectParts.NextPartNumberMarker
Issue-Key: s3|PutObject|4xx->2xx|$.Error
Issue-Key: s3|PutObject|4xx->2xx|$headers.content-type
Issue-Key: s3|PutObject|4xx->2xx|status
Issue-Key: s3|PutObject|2xx->4xx|$headers.x-amz-server-side-encryption-customer-algorithm
Issue-Key: s3|PutObject|2xx->4xx|$headers.x-amz-server-side-encryption-customer-key-md5
Issue-Key: s3|CopyObject|4xx->4xx|$.Error.Code
Issue-Key: s3|CopyObject|4xx->4xx|$.Error.Message
Issue-Related: 20261128T022809Z-s3-rejects-signed-requests-whose-header-values-carry.md
Issue-Related: 20261217T210340Z-s3-read-responses-drop-headers-and-re-encode.md
Issue-Related: 20261220T015424Z-s3-object-write-and-copy-refusals-run-request.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 2ef69ce009448d7848b8b1120ff173ca34d69a31

# s3 copy and list responses report wrong ETags, part markers and statuses

> _Note: this issue was identified against the code base at commit `2ef69ce009448d7848b8b1120ff173ca34d69a31`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyObject

## Description
s3: 10 net-new causes, all in how object-level responses report stored values and statuses after a write or a copy. Each cause must be closed separately; the list is numbered.

Cause 1 of 10 — CopyObject returns a composite (multipart-form) ETag for a single-part destination.
AWS: Smithy: CopyObject output CopyObjectResult.ETag (target ETag, string); the destination of a copy from a single-part source is itself a single-part object, so its ETag is the quoted hex MD5 of the object bytes with NO '-<partcount>' suffix. Recorded response: 200 with a quoted 32-hex-digit ETag equal to the MD5 of the copied content (the recorded literal is one example; the requirement is the form 'MD5-hex, quoted, no part suffix').
Emulator: answers 200 but with a quoted ETag of the form '<32-hex>-1', i.e. it re-materialises every copy as a one-part multipart object, and the hex digest is not the MD5 of the content either.
Why: a client that compares the copy's ETag with the source's (or with a locally computed MD5) concludes the copy did not round-trip; SDK/CLI integrity checks and conditional If-Match flows on the copied key break.
Fix: the CopyObject handler / object-state writer — a copy must carry over single-part ETag computation rather than going through the multipart assembly path.
Traces: s3-batch-keys-tagging-digests-and-part-reads#task#31 (and task#33).

Cause 2 of 10 — GetObjectAttributes echoes the same composite ETag for a copied object.
AWS: Smithy: GetObjectAttributes output ETag (target ETag); the value is the object's ETag WITHOUT surrounding quotes. For a single-part copied object it is the 32-hex MD5.
Emulator: returns '<32-hex>-1' for the same object.
Why: attribute reads disagree with what AWS reports, so integrity tooling that reads ETag via GetObjectAttributes mis-detects a multipart object.
Fix: same ETag computation, read path of GetObjectAttributes.
Traces: s3-batch-keys-tagging-digests-and-part-reads#task#34.

Cause 3 of 10 — ListObjectsV2 echoes the composite ETag for copied keys.
AWS: ListObjectsV2 ListBucketResult.Contents[].ETag is the quoted single-part MD5 for a non-multipart object.
Emulator: every listed copy carries '"<32-hex>-1"'.
Why: listings disagree with HEAD/GET of the same key, so ETag-based change detection over a listing is wrong for every copied key.
Fix: the listing serializer reads the stored ETag, so it inherits cause 1's state defect; confirm it after the state fix.
Traces: s3-batch-keys-tagging-digests-and-part-reads#task#35.

Cause 4 of 10 — CopyObject in a versioning-suspended bucket returns a composite ETag and omits x-amz-version-id.
AWS: Smithy: CopyObject output VersionId is bound to header x-amz-version-id and is returned whenever the destination bucket has ever been versioned (suspended buckets write the 'null' version and still report it); ETag is the single-part MD5 as in cause 1. Recorded response: 200 with both the quoted MD5 ETag and an x-amz-version-id header.
Emulator: 200 with '<32-hex>-1' and NO x-amz-version-id header at all.
Why: a client cannot learn which version the copy produced, so subsequent version-scoped reads/deletes target the wrong object.
Fix: CopyObject handler — emit VersionId for suspended/versioned destinations; plus cause 1's ETag path.
Traces: s3-suspended-completions-and-copies#task#19 (and task#21, s3-suspended-multipart-and-attribute-limits#task#15).

Cause 5 of 10 — ListObjectVersions reports composite ETags for copied versions.
AWS: ListVersionsResult.Version[].ETag is the quoted single-part MD5 for each non-multipart version.
Emulator: the copied versions are listed with '"<32-hex>-1"'.
Why: version listings disagree with AWS for any version created by a copy.
Fix: version-listing serializer / stored ETag.
Traces: s3-suspended-completions-and-copies#task#25.

Cause 6 of 10 — ListObjectVersions reports a composite ETag for the single copied version of a suspended-bucket key.
AWS: as cause 5 (ListVersionsResult.Version.ETag, quoted MD5).
Emulator: '"<32-hex>-1"'.
Why: same as cause 5, on the single-version shape of the response.
Fix: same read path; listed separately because it is a distinct replay cluster.
Traces: s3-suspended-multipart-and-attribute-limits#task#16.

Cause 7 of 10 — GetObjectAttributes reports NextPartNumberMarker 0 instead of -1 on an untruncated part list.
AWS: Smithy: GetObjectAttributesParts.NextPartNumberMarker — 'When a list is truncated, this element specifies the last part in the list, as well as the value to use for the PartNumberMarker request parameter in a subsequent request.' Recorded response for a non-truncated part list: 200 with NextPartNumberMarker '-1'.
Emulator: serialises '0'.
Why: a paginator that loops while NextPartNumberMarker is a usable marker treats 0 as a real marker and re-requests from part 0, so part enumeration can loop or double-read.
Fix: the GetObjectAttributes serializer's ObjectParts marker defaulting.
Traces: s3-object-attributes-sets-and-parts#task#13.

Cause 8 of 10 — PutObject does not enforce the user-metadata size limit, so oversized x-amz-meta-* headers are accepted.
AWS: Smithy: PutObject input Metadata is httpPrefixHeaders 'x-amz-meta-'; S3 caps total user metadata at 2 KB for a PUT and refuses the request with 400 and Error.Code 'MetadataTooLarge', Message 'Your metadata headers exceed the maximum allowed metadata size', plus MaxSizeAllowed (the fixed 2048 limit) and Size (the request's actual metadata byte count — a per-request value, not a literal), and content-type 'application/xml'.
Emulator: answers 200 with no body and no content-type, storing the object.
Why: a client that relies on S3 rejecting oversized metadata sees the write succeed, then gets objects whose metadata no real S3 would hold; negative tests pass against the emulator and fail in AWS.
Fix: PutObject request validation (metadata size check) and its error serializer.
Traces: s3-object-header-values-stored-and-refused#task#21 (and s3-put-object-sdk-checksum-algorithm-mismatch#task#4, s3-sdk-checksum-algorithm-values-across-operations#task#7, #task#8).

Cause 9 of 10 — PutObject with SSE-C headers plus a precomputed checksum is refused 400 instead of storing the object.
AWS: Smithy: PutObject input SSECustomerAlgorithm/SSECustomerKey/SSECustomerKeyMD5 (x-amz-server-side-encryption-customer-*) are compatible with a precomputed additional checksum such as x-amz-checksum-crc32. Recorded response: 200, echoing x-amz-server-side-encryption-customer-algorithm 'AES256', the request's x-amz-server-side-encryption-customer-key-MD5, an ETag, x-amz-checksum-crc32 (the request's value) and x-amz-checksum-type 'FULL_OBJECT'.
Emulator: 400 with none of those response headers, so the object is never written.
Why: every SSE-C write that also sends a checksum fails, and the later reads in the same flow then 404; a client cannot use customer-provided keys with checksum validation at all.
Fix: PutObject header validation — the SSE-C/checksum header combination must be accepted, and the handler must echo the SSE-C and checksum headers it stored.
Traces: s3-customer-key-read-paths-and-missing-objects#task#25.

Cause 10 of 10 — CopyObject naming a non-existent KMS key answers 412 PreconditionFailed instead of 400 KMS.NotFoundException.
AWS: Smithy: CopyObject input SSEKMSKeyId (x-amz-server-side-encryption-aws-kms-key-id); when the named CMK does not exist S3 surfaces the KMS failure as 400 with Error.Code 'KMS.NotFoundException' and Message "Key '<key-arn>' does not exist" — the fixed text is "Key '...' does not exist" and the ARN is the one from the request.
Emulator: 412 with Error.Code 'PreconditionFailed' and Message 'At least one of the pre-conditions you specified did not hold', i.e. it fails the copy-source precondition check instead of resolving the key.
Why: the client is told its If-Match/If-None-Match precondition failed when the real fault is an unknown KMS key, and 412 is retried/handled quite differently from a 400 key error.
Fix: CopyObject handler — resolve/validate SSEKMSKeyId and map an unknown key to the KMS.NotFoundException error before (or independently of) precondition evaluation.
Traces: s3-sse-kms-zero-key-copies-and-parts#task#8 (and task#9).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (score 92.0%, 290 divergence clusters; these 10 carry neither stub_path nor owned_by).

Cause 1 — s3-batch-keys-tagging-digests-and-part-reads#task#31 CopyObject: expected 200 $.CopyObjectResult.ETag '"5eb63bbbe01eeed093cb22bb8f5acdc3"', actual 200 '"241d8a27c836427bd7f04461b60e7359-1"'.
Cause 2 — #task#34 GetObjectAttributes: expected ETag '5eb63bbbe01eeed093cb22bb8f5acdc3', actual '241d8a27c836427bd7f04461b60e7359-1'.
Cause 3 — #task#35 ListObjectsV2: Contents[0].ETag and Contents[1].ETag expected '"5eb63bbbe01eeed093cb22bb8f5acdc3"', actual '"241d8a27c836427bd7f04461b60e7359-1"'.
Cause 4 — s3-suspended-completions-and-copies#task#19 CopyObject: ETag expected '"5d41402abc4b2a76b9719d911017c592"', actual '"62109206880d38a4010a98e11243924a-1"'; $headers.x-amz-version-id missing (expected present, got None).
Cause 5 — s3-suspended-completions-and-copies#task#25 ListObjectVersions: Version[1].ETag expected '"5d41402abc4b2a76b9719d911017c592"' got '"62109206880d38a4010a98e11243924a-1"'; Version[2].ETag expected '"5eb63bbbe01eeed093cb22bb8f5acdc3"' got '"241d8a27c836427bd7f04461b60e7359-1"'.
Cause 6 — s3-suspended-multipart-and-attribute-limits#task#16 ListObjectVersions: Version.ETag expected '"5d41402abc4b2a76b9719d911017c592"', actual '"62109206880d38a4010a98e11243924a-1"'.
Cause 7 — s3-object-attributes-sets-and-parts#task#13 GetObjectAttributes: ObjectParts.NextPartNumberMarker expected '-1', actual '0'.
Cause 8 — s3-object-header-values-stored-and-refused#task#21 PutObject: expected status 400 with Error {Code 'MetadataTooLarge', Message 'Your metadata headers exceed the maximum allowed metadata size', MaxSizeAllowed '2048', Size '2159'} and content-type 'application/xml'; actual status 200, no Error element, no content-type.
Cause 9 — s3-customer-key-read-paths-and-missing-objects#task#25 PutObject: expected status 200 with x-amz-server-side-encryption-customer-algorithm 'AES256', x-amz-server-side-encryption-customer-key-md5 'mc/vc4V1oA9+tZydSc0+yQ==', an etag, x-amz-checksum-crc32 'KJtYWA==', x-amz-checksum-type 'FULL_OBJECT'; actual status 400 with none of those headers.
Cause 10 — s3-sse-kms-zero-key-copies-and-parts#task#8 CopyObject: expected status 400, Error.Code 'KMS.NotFoundException', Message "Key 'arn:aws:kms:us-west-2:000000000000:key/00000000-0000-0000-0000-000000000000' does not exist"; actual status 412, Error.Code 'PreconditionFailed', Message 'At least one of the pre-conditions you specified did not hold'.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Re-run the named fixtures and compare the cited steps:
   - s3-batch-keys-tagging-digests-and-part-reads steps task#31, task#33, task#34, task#35 (copy an object, then read its ETag via GetObjectAttributes and ListObjectsV2).
   - s3-suspended-completions-and-copies task#19, task#21, task#25 and s3-suspended-multipart-and-attribute-limits task#15, task#16 (copy into a versioning-suspended bucket, then list versions).
   - s3-object-attributes-sets-and-parts task#13 (GetObjectAttributes with ObjectParts on a non-truncated part list).
   - s3-object-header-values-stored-and-refused task#21 (PutObject with >2 KB of x-amz-meta-* headers).
   - s3-customer-key-read-paths-and-missing-objects task#25 (PutObject with SSE-C headers plus x-amz-checksum-crc32).
   - s3-sse-kms-zero-key-copies-and-parts task#8, task#9 (CopyObject with x-amz-server-side-encryption-aws-kms-key-id naming a key that does not exist).
