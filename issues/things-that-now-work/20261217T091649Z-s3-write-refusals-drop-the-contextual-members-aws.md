Issue-Source: trace-sweep-divergence
Issue-Trace: s3-annotations-and-abac
Issue-Step: task#11
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-annotations-and-abac s3-annotations-and-abac-2 s3-object-annotation-empty-bodies-and-etag-conditions s3-object-annotation-refusals-and-metadata-configuration-documents s3-object-annotations-2 s3-batch-keys-tagging-digests-and-part-reads s3-content-md5-check-order-and-other-writes s3-content-md5-against-the-body s3-content-md5-and-checksums s3-content-md5-and-checksums-2 s3-multipart-attributes-and-check-order s3-upload-part-content-md5-mismatch s3-customer-key-part-copy-ranges-and-source-keys s3-multipart-create-and-part-refused-header-pairs s3-conditional-header-parsing s3-put-object-content-md5-mismatch s3-object-lock-date-forms-and-default-retention-values s3-put-object-empty-content-md5 s3-put-object-refused-header-pairs-and-order s3-write-header-refusal-order-adjacent-pairs s3-bucket-settings-2 s3-bucket-settings-defaults-and-closed-enums s3-logging-and-location s3-copy-check-order-and-replaced-attributes s3-copy-source-conditions-directives-and-part-ranges s3-multipart-parts-1 s3-multipart-parts-2 s3-part-copy-ranges-and-source-conditions
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|PutObjectAnnotation|4xx->4xx|$.Error.MinSizeAllowed
Issue-Key: s3|PutObjectAnnotation|4xx->4xx|$.Error.ProposedSize
Issue-Key: s3|PutObjectTagging|4xx->4xx|$.Error.CalculatedDigest
Issue-Key: s3|PutObjectTagging|4xx->4xx|$.Error.ExpectedDigest
Issue-Key: s3|PutObjectTagging|4xx->4xx|$.Error.Content-MD5
Issue-Key: s3|PutBucketTagging|4xx->4xx|$.Error.CalculatedDigest
Issue-Key: s3|PutBucketTagging|4xx->4xx|$.Error.ExpectedDigest
Issue-Key: s3|UploadPart|4xx->4xx|$.Error.CalculatedDigest
Issue-Key: s3|UploadPart|4xx->4xx|$.Error.ExpectedDigest
Issue-Key: s3|UploadPart|4xx->4xx|$.Error.Content-MD5
Issue-Key: s3|PutObject|4xx->4xx|$.Error.CalculatedDigest
Issue-Key: s3|PutObject|4xx->4xx|$.Error.ExpectedDigest
Issue-Key: s3|PutObject|4xx->4xx|$.Error.Content-MD5
Issue-Key: s3|PutBucketLogging|4xx->4xx|$.Error.TargetBucket
Issue-Key: s3|UploadPartCopy|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|UploadPartCopy|4xx->4xx|$.Error.ArgumentValue
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 7335d759b0cd7c46e60a488b9da5cbefdc40143e

# s3 write refusals drop the contextual members AWS puts in the Error element

> _Note: this issue was identified against the code base at commit `7335d759b0cd7c46e60a488b9da5cbefdc40143e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutObjectAnnotation

## Description
Ten net-new causes with one shared fault: the emulator's REST-XML error writer emits only Code/Message/RequestId/HostId, so every extra member AWS puts inside <Error> for these refusals is absent. The status and the Code/Message text match in all ten; only the contextual members are missing. S3's error shapes are not in the Smithy model (query: no modeled errors on these operations), so each cause below is recorded behavior only, taken from the recorded AWS response. The member names are fixed text; their values come from the request (the rejected header name, the rejected value, the digest the client sent) or from the emulator's own computation (the digest it computed over the received body) and must never be a recording's literal. An open issue, 20261102T111455Z-s3-refusal-envelopes-omit-aws-contextual-error-members.md, reports this family for ListBuckets' continuation-token refusal and owns that step; the ten below are other operations it does not carry.

Cause 1 of 10: PutObjectAnnotation under-size refusal. AWS: 400 with <ProposedSize> carrying the annotation size the request sent and <MinSizeAllowed> carrying the minimum (recorded: '0' and '1'). Emulator: both members absent. Why: a client that reports which bound was violated has nothing to read. Fix: PutObjectAnnotation's validation/refusal construction. Traces: s3-annotations-and-abac#task#11 (+6 steps).

Cause 2 of 10: PutObjectTagging Content-MD5 mismatch. AWS: 400 BadDigest with <CalculatedDigest> (the digest S3 computed over the received body) and <ExpectedDigest> (the one the client sent). Emulator: both absent. Fix: PutObjectTagging digest check. Traces: s3-batch-keys-tagging-digests-and-part-reads#task#10 (+3 steps).

Cause 3 of 10: PutObjectTagging unparsable Content-MD5. AWS: 400 with the offending header echoed in a <Content-MD5> member holding the request's verbatim header value. Emulator: absent. Fix: same validator. Traces: s3-batch-keys-tagging-digests-and-part-reads#task#14.

Cause 4 of 10: PutBucketTagging Content-MD5 mismatch — same missing <CalculatedDigest>/<ExpectedDigest> pair. Fix: PutBucketTagging digest check. Traces: s3-batch-keys-tagging-digests-and-part-reads#task#17 (+1 step).

Cause 5 of 10: UploadPart Content-MD5 mismatch — same missing digest pair. Fix: UploadPart digest check. Traces: s3-batch-keys-tagging-digests-and-part-reads#task#21 (+7 steps).

Cause 6 of 10: UploadPart unparsable Content-MD5 — missing <Content-MD5> member. Fix: UploadPart header validation. Traces: s3-batch-keys-tagging-digests-and-part-reads#task#22 (+7 steps).

Cause 7 of 10: PutObject Content-MD5 mismatch — missing digest pair. Fix: PutObject digest check. Traces: s3-conditional-header-parsing#task#42 (+16 steps).

Cause 8 of 10: PutObject unparsable Content-MD5 — missing <Content-MD5> member. Fix: PutObject header validation. Traces: s3-content-md5-against-the-body#task#6 (+23 steps).

Cause 9 of 10: PutBucketLogging refusal omits <TargetBucket>, which AWS fills with the TargetBucket element from the submitted BucketLoggingStatus document. Fix: PutBucketLogging validation. Traces: s3-bucket-settings-2#task#15 (+2 steps).

Cause 10 of 10: UploadPartCopy range refusal omits <ArgumentName>'x-amz-copy-source-range' (fixed text, the header name) and <ArgumentValue> (the request's range string). Fix: UploadPartCopy range validation. Traces: s3-copy-check-order-and-replaced-attributes#task#34 (+6 steps).

Why, for all ten: SDKs and tools surface these members (AWS CLI prints them, retry logic keys on CalculatedDigest vs ExpectedDigest), so a client cannot tell which header or which digest was wrong and a digest-repair retry loop has nothing to compare.

Fix, for all ten: the shared s3 XML error serializer must be able to carry per-refusal members, and each operation's refusal site must populate them.

## Evidence
Replay of the s3 wire corpus, 10 clusters, status and Code match in every one — only body members diverge.
1. s3-annotations-and-abac#task#11 PutObjectAnnotation 400/400: expected $.Error.ProposedSize '0', $.Error.MinSizeAllowed '1'; got None/None.
2. s3-batch-keys-tagging-digests-and-part-reads#task#10 PutObjectTagging 400/400: expected $.Error.CalculatedDigest, $.Error.ExpectedDigest; got None.
3. ...#task#14 PutObjectTagging: expected $.Error.Content-MD5 (request's header value); got None.
4. ...#task#17 PutBucketTagging: expected CalculatedDigest/ExpectedDigest; got None.
5. ...#task#21 UploadPart: expected CalculatedDigest/ExpectedDigest; got None.
6. ...#task#22 UploadPart: expected Content-MD5; got None.
7. s3-conditional-header-parsing#task#42 PutObject: expected CalculatedDigest/ExpectedDigest; got None.
8. s3-content-md5-against-the-body#task#6 PutObject: expected Content-MD5; got None.
9. s3-bucket-settings-2#task#15 PutBucketLogging: expected $.Error.TargetBucket; got None.
10. s3-copy-check-order-and-replaced-attributes#task#34 UploadPartCopy: expected $.Error.ArgumentName 'x-amz-copy-source-range' and $.Error.ArgumentValue; got None.

## Steps to Reproduce
Replay the listed fixture steps against the emulator (replay_wire_corpus) and compare the <Error> element of each 400 response with the recorded AWS response: in each case the status and Code/Message agree while the operation-specific members are absent. Equivalently: PUT an object tagging/part/object write with a Content-MD5 that does not match the body and read the XML error body.
