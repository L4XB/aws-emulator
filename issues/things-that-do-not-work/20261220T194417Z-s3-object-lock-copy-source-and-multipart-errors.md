Issue-Source: trace-sweep-divergence
Issue-Trace: s3-random-sequence-8202
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-random-sequence-8202 s3-random-sequence-8301 s3-sse-c-headers-1 s3-multipart-attributes-and-check-order s3-complete-multipart-part-checksum-and-missing-elements s3-list-multipart-uploads-delimiter s3-object-lock-date-forms-and-default-retention-values s3-object-lock-governance-retention-and-legal-holds s3-object-lock-mode-and-date-header-pairs s3-tagging-limits-and-characters
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|UploadPart|4xx->4xx|$.Error.Code
Issue-Key: s3|UploadPart|4xx->4xx|$.Error.Message
Issue-Related: 20261217T210340Z-s3-object-reads-replication-and-acl-refusals-answer.md
Issue-Related: 20261217T210340Z-s3-sse-c-header-validation-returns-the-wrong.md
Issue-Related: 20261220T015424Z-s3-object-write-and-copy-refusals-run-request.md
Issue-Related: 20261220T194417Z-s3-copy-and-list-responses-report-wrong-etags.md
Issue-Related: 20261220T194417Z-s3-server-side-encryption-header-validation-answers-the.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 2ef69ce009448d7848b8b1120ff173ca34d69a31

# s3 object-lock, copy-source and multipart errors use the wrong code and status

> _Note: this issue was identified against the code base at commit `2ef69ce009448d7848b8b1120ff173ca34d69a31`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyObject

## Description
s3: 10 net-new causes where a write is refused with the wrong HTTP status, the wrong Error.Code or a message that is not AWS's wording for that error class. Each cause must be closed separately; the list is numbered.

Cause 1 of 10 — CopyObject with a missing source key answers 400 self-copy instead of 404 NoSuchKey.
AWS: Smithy: CopyObject input CopySource (x-amz-copy-source, pattern ^\/?.+\/.+$) must name an existing object; when it does not, S3 answers 404 with Error.Code 'NoSuchKey', Message 'The specified key does not exist.' and an Error.Key element carrying the requested key from the request (the recorded value is just this run's key).
Emulator: 400 Error.Code 'InvalidRequest', Message "This copy request is illegal because it is trying to copy an object to itself without changing the object's metadata, storage class, website redirect location or encryption attributes.", and no Error.Key — it compares source and destination names before checking that the source exists.
Why: the client is told its copy is a no-op self-copy when the real fault is a missing source; 400 is not retried/branched the way a 404 NoSuchKey is, and the Key element that identifies the missing object is absent.
Fix: CopyObject handler — resolve the copy source (and answer NoSuchKey) before the self-copy check.
Traces: s3-random-sequence-8202#task#8.

Cause 2 of 10 — same self-copy-before-existence inversion where the source key is a delete marker.
AWS: 404 NoSuchKey, Message 'The specified key does not exist.', with Error.Key = the requested key and the delete-marker response headers x-amz-delete-marker: true and x-amz-version-id = the delete marker's version id.
Emulator: 400 InvalidRequest self-copy message, no Error.Key and neither delete-marker header.
Why: a client cannot tell that the source is a delete marker, which is the signal it needs to pick a prior version.
Fix: CopyObject source resolution must surface delete markers (status, Key, x-amz-delete-marker, x-amz-version-id).
Traces: s3-random-sequence-8301#task#23.

Cause 3 of 10 — CopyObject with copy-source SSE-C headers on a plaintext source answers 404 NoSuchKey instead of 400 InvalidArgument.
AWS: Smithy: CopyObject input CopySourceSSECustomerAlgorithm (x-amz-copy-source-server-side-encryption-customer-algorithm). When these headers are illegal for the request S3 answers 400 Error.Code 'InvalidArgument', Message 'Illegal copy header', ArgumentName 'x-amz-copy-source-x-amz-server-side-encryption-customer-algorithm' and ArgumentValue = the header's value from the request.
Emulator: 404 Error.Code 'NoSuchKey', Message 'The specified key does not exist.'
Why: the inverse of causes 1-2 — here the header check must come first; the client is told the object is missing when the object exists and only the header set is illegal.
Fix: CopyObject header validation ordering and the Illegal-copy-header InvalidArgument branch.
Traces: s3-sse-c-headers-1#task#12.

Cause 4 of 10 — UploadPart against an unknown upload id answers 400 InvalidDigest instead of 404 NoSuchUpload.
AWS: Smithy: error NoSuchUpload, httpError 404, doc 'The specified multipart upload does not exist. The upload ID might be invalid, or the multipart upload might have been aborted or completed.' The wire message is 'The specified upload does not exist. The upload ID may be invalid, or the upload may have been aborted or completed.' with Error.UploadId = the uploadId query value from the request.
Emulator: 400 Error.Code 'InvalidDigest', Message 'The Content-MD5 you specified was invalid.' and no UploadId element — it validates Content-MD5 before looking the upload up.
Why: a client uploading to a completed/aborted upload is told its payload digest is wrong and retries the body instead of re-initiating the upload.
Fix: UploadPart handler — resolve the upload id first; emit NoSuchUpload with Error.UploadId.
Traces: s3-multipart-attributes-and-check-order#task#37.

Cause 5 of 10 — UploadPart reports a checksum-TYPE mismatch as a BadDigest content mismatch.
AWS: Smithy: the upload's ChecksumType (enum COMPOSITE|FULL_OBJECT) fixes which per-part checksum header is legal; a part sent with a different checksum algorithm than the upload's type is refused 400 with Error.Code 'InvalidRequest' and Message 'Checksum Type mismatch occurred, expected checksum Type: <upload type>, actual checksum Type: <header sent>' — the fixed text is 'Checksum Type mismatch occurred, expected checksum Type: ..., actual checksum Type: ...' and the two algorithm names come from the upload's state and the request header.
Emulator: 400 Error.Code 'BadDigest', Message 'The CRC32 you specified did not match the calculated checksum.'
Why: BadDigest means the bytes did not match their checksum, so the client retransmits the part forever instead of correcting the checksum algorithm it sends.
Fix: UploadPart checksum validation — compare the algorithm against the upload's checksum type before comparing digests.
Traces: s3-complete-multipart-part-checksum-and-missing-elements#task#24.

Cause 6 of 10 — CreateMultipartUpload rejects a FULL_OBJECT/sha1 combination with a generic 'header is invalid' message.
AWS: Smithy: CreateMultipartUpload input ChecksumType (x-amz-checksum-type, enum COMPOSITE|FULL_OBJECT) and ChecksumAlgorithm; FULL_OBJECT is only valid with the CRC algorithms, so a FULL_OBJECT+sha1 request is refused 400 with Message 'The FULL_OBJECT checksum type cannot be used with the sha1 checksum algorithm.' — fixed text with the checksum type and algorithm taken from the request headers.
Emulator: 400 with Message 'Value for x-amz-checksum-type header is invalid.', which says the type value itself is unrecognised.
Why: the client is told a valid enum value is invalid rather than that the type/algorithm pairing is unsupported, so it cannot know to change the algorithm.
Fix: CreateMultipartUpload checksum validation — validate the type/algorithm combination and emit the combination message.
Traces: s3-list-multipart-uploads-delimiter#task#4.

Cause 7 of 10 — PutObject leaks a Smithy timestamp parse error for an unparseable x-amz-object-lock-retain-until-date.
AWS: Smithy: PutObject input ObjectLockRetainUntilDate (x-amz-object-lock-retain-until-date, timestamp, timestampFormat date-time). An unparseable value is refused 400 with Error.Code 'InvalidArgument', Message 'The retain until date must be provided in ISO 8601 format', ArgumentName 'x-amz-object-lock-retain-until-date' and ArgumentValue = the value the request sent.
Emulator: 400 with Error.Code 'ValidationException' and Message 'invalid timestamp `<value>`: invalid date-time: Smithy does not support timezone offsets in RFC-3339 date times', and no ArgumentName/ArgumentValue — an internal deserializer error is surfaced as the API error.
Why: 'ValidationException' is not an S3 error code at all, so S3 clients fall through their error handling; the message also exposes emulator internals instead of the documented ISO-8601 requirement.
Fix: PutObject object-lock header parsing — map a timestamp parse failure to InvalidArgument with the ISO-8601 message and argument detail.
Traces: s3-object-lock-date-forms-and-default-retention-values#task#18.

Cause 8 of 10 — PutObject echoes the retain-until-date back in Java Date format instead of the value the request sent.
AWS: in the InvalidArgument body, Error.ArgumentValue is the request's header value verbatim, i.e. the ISO-8601 instant as sent (e.g. '<YYYY-MM-DDThh:mm:ssZ>').
Emulator: re-renders it through a locale/zone-dependent formatter ('EEE MMM dd HH:mm:ss zzz yyyy', e.g. 'Sun Dec 20 10:35:01 PST 2026'), so the value differs from the input and varies with the host time zone.
Why: the argument value is what a client echoes to its user or matches against its own input; a reformatted, zone-shifted value does not correspond to anything the client sent.
Fix: the InvalidArgument serializer for the object-lock header path — carry the raw header string.
Traces: s3-object-lock-governance-retention-and-legal-holds#task#26 (2 affected steps).

Cause 9 of 10 — CopyObject echoes the retain-until-date in the same Java Date format.
AWS: as cause 8, on CopyObject's ObjectLockRetainUntilDate header: ArgumentValue is the raw ISO-8601 header value.
Emulator: 'EEE MMM dd HH:mm:ss zzz yyyy' rendering.
Fix: same serializer, CopyObject path.
Traces: s3-object-lock-mode-and-date-header-pairs#task#12.

Cause 10 of 10 — CopyObject reports a malformed x-amz-tagging header as InvalidTag instead of InvalidArgument.
AWS: Smithy: CopyObject input Tagging (x-amz-tagging, TaggingHeader). A tagging header that is not a well-formed URL-encoded query string is refused 400 with Error.Code 'InvalidArgument', Message "The header 'x-amz-tagging' shall be encoded as UTF-8 then URLEncoded URL query parameters without tag name duplicates.", ArgumentName 'x-amz-tagging' and ArgumentValue = the header value sent.
Emulator: 400 Error.Code 'InvalidTag', Message 'The TagKey you have provided is invalid', with no ArgumentName/ArgumentValue — it parses the header into tags and then validates a key, instead of rejecting the header encoding.
Why: InvalidTag directs the client at a tag key when the whole header is unparseable, and the argument detail that names the header is missing.
Fix: CopyObject tagging-header parsing/validation and its InvalidArgument serialization.
Traces: s3-tagging-limits-and-characters#task#38.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout; all ten clusters have empty stub_path and empty owned_by.

Cause 1 — s3-random-sequence-8202#task#8 CopyObject: expected status 404, Error.Code 'NoSuchKey', Message 'The specified key does not exist.', Error.Key 'r c.txt'; actual status 400, Code 'InvalidRequest', Message "This copy request is illegal because it is trying to copy an object to itself without changing the object's metadata, storage class, website redirect location or encryption attributes.", Error.Key absent.
Cause 2 — s3-random-sequence-8301#task#23 CopyObject: same code/message inversion, plus $headers.x-amz-delete-marker expected 'true' got None and $headers.x-amz-version-id expected present got None; Error.Key expected 'q c.txt'.
Cause 3 — s3-sse-c-headers-1#task#12 CopyObject: expected status 400, Code 'InvalidArgument', Message 'Illegal copy header', ArgumentName 'x-amz-copy-source-x-amz-server-side-encryption-customer-algorithm', ArgumentValue 'AES256'; actual status 404, Code 'NoSuchKey', Message 'The specified key does not exist.'
Cause 4 — s3-multipart-attributes-and-check-order#task#37 UploadPart: expected status 404, Code 'NoSuchUpload', Message 'The specified upload does not exist. The upload ID may be invalid, or the upload may have been aborted or completed.', Error.UploadId 'nope'; actual status 400, Code 'InvalidDigest', Message 'The Content-MD5 you specified was invalid.'
Cause 5 — s3-complete-multipart-part-checksum-and-missing-elements#task#24 UploadPart (400->400): Code expected 'InvalidRequest' got 'BadDigest'; Message expected 'Checksum Type mismatch occurred, expected checksum Type: crc64nvme, actual checksum Type: crc32' got 'The CRC32 you specified did not match the calculated checksum.'
Cause 6 — s3-list-multipart-uploads-delimiter#task#4 CreateMultipartUpload (400->400): Message expected 'The FULL_OBJECT checksum type cannot be used with the sha1 checksum algorithm.' got 'Value for x-amz-checksum-type header is invalid.'
Cause 7 — s3-object-lock-date-forms-and-default-retention-values#task#18 PutObject (400->400): Code expected 'InvalidArgument' got 'ValidationException'; Message expected 'The retain until date must be provided in ISO 8601 format' got 'invalid timestamp `not-a-date`: invalid date-time: Smithy does not support timezone offsets in RFC-3339 date times'; ArgumentName expected 'x-amz-object-lock-retain-until-date' got None; ArgumentValue expected 'not-a-date' got None.
Cause 8 — s3-object-lock-governance-retention-and-legal-holds#task#26 PutObject (400->400): ArgumentValue expected '2026-12-20T18:35:01Z' got 'Sun Dec 20 10:35:01 PST 2026'.
Cause 9 — s3-object-lock-mode-and-date-header-pairs#task#12 CopyObject (400->400): ArgumentValue expected the request's ISO-8601 instant, got 'Sun Dec 20 10:35:57 PST 2026'.
Cause 10 — s3-tagging-limits-and-characters#task#38 CopyObject (400->400): Code expected 'InvalidArgument' got 'InvalidTag'; Message expected "The header 'x-amz-tagging' shall be encoded as UTF-8 then URLEncoded URL query parameters without tag name duplicates." got 'The TagKey you have provided is invalid'; ArgumentName expected 'x-amz-tagging' got None; ArgumentValue expected '=' got None.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Re-run the cited steps:
   - CopyObject whose x-amz-copy-source names a key that does not exist (or whose current version is a delete marker) while source and destination names coincide: s3-random-sequence-8202 task#8, s3-random-sequence-8301 task#23.
   - CopyObject with x-amz-copy-source-server-side-encryption-customer-* headers on a plaintext source: s3-sse-c-headers-1 task#12.
   - UploadPart with uploadId=nope: s3-multipart-attributes-and-check-order task#37; UploadPart sending a crc32 checksum on a crc64nvme FULL_OBJECT upload: s3-complete-multipart-part-checksum-and-missing-elements task#24.
   - CreateMultipartUpload with x-amz-checksum-type: FULL_OBJECT and x-amz-checksum-algorithm: sha1: s3-list-multipart-uploads-delimiter task#4.
   - PutObject/CopyObject with x-amz-object-lock-retain-until-date set to an unparseable value and to a valid instant that is refused for another reason: s3-object-lock-date-forms-and-default-retention-values task#18, s3-object-lock-governance-retention-and-legal-holds task#26, s3-object-lock-mode-and-date-header-pairs task#8/#12.
   - CopyObject with a malformed x-amz-tagging header: s3-tagging-limits-and-characters task#38.
4. Compare status, Error.Code, Error.Message, Error.Key/UploadId and Error.ArgumentName/ArgumentValue.
