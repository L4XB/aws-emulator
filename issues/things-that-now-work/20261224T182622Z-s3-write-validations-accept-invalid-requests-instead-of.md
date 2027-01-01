Issue-Source: trace-sweep-divergence
Issue-Trace: s3-complete-multipart-whole-object-checksum-values
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-complete-multipart-whole-object-checksum-values s3-create-bucket-tags-and-configuration-errors s3-directory-bucket-zone-and-configuration-elements s3-default-encryption-rule-elements s3-lifecycle-transition-pairs-and-filter-descriptions s3-lock-reads-context-and-bypass-without-lock s3-subresource-deletes-torrents-and-delete-markers s3-upload-part-checksum-algorithm-against-the-declared-one
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|CompleteMultipartUpload|4xx->2xx|$.Error
Issue-Key: s3|CompleteMultipartUpload|4xx->2xx|status
Issue-Key: s3|CreateBucket|4xx->2xx|$
Issue-Key: s3|CreateBucket|4xx->2xx|$headers.content-type
Issue-Key: s3|CreateBucket|4xx->2xx|status
Issue-Key: s3|PutBucketEncryption|4xx->2xx|$
Issue-Key: s3|PutBucketEncryption|4xx->2xx|$headers.content-type
Issue-Key: s3|PutBucketEncryption|4xx->2xx|status
Issue-Key: s3|PutBucketLifecycleConfiguration|4xx->2xx|$
Issue-Key: s3|PutBucketLifecycleConfiguration|4xx->2xx|$headers.content-type
Issue-Key: s3|PutBucketLifecycleConfiguration|4xx->2xx|status
Issue-Key: s3|DeleteObject|4xx->2xx|$
Issue-Key: s3|DeleteObject|4xx->2xx|$headers.content-type
Issue-Key: s3|DeleteObject|4xx->2xx|status
Issue-Key: s3|UploadPart|4xx->2xx|$.Error
Issue-Key: s3|UploadPart|4xx->2xx|$headers.content-type
Issue-Key: s3|UploadPart|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 4a0dc0883880b7057d1074c45df6c370f9fc6606

# s3 write validations accept invalid requests instead of refusing them (7 causes)

> _Note: this issue was identified against the code base at commit `4a0dc0883880b7057d1074c45df6c370f9fc6606`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteMultipartUpload

## Description
Seven distinct S3 write paths perform no validation at all for a class of invalid request that AWS refuses. In each case the emulator answers the operation's success status with an empty body, instead of an HTTP 4xx carrying an `application/xml` `<Error>` document. This is a family of MISSING checks (the request is admitted), distinct from the sibling bundle where a refusal happens but carries the wrong code.

All seven share one shape of defect: the handler never runs the check, so the client is told its invalid request succeeded. Each cause below is a separate check that must be added.

Cause 1 of 7: CompleteMultipartUpload does not verify the whole-object checksum the caller declares.
  AWS: when the request carries a whole-object checksum header (Smithy: CompleteMultipartUpload.ChecksumCRC32C -> `x-amz-checksum-crc32c`, and the sibling ChecksumCRC32/CRC64NVME/SHA1/SHA256/SHA512/MD5/XXHASH* members) that does not match the checksum computed over the assembled object, AWS refuses with HTTP 400 and `<Code>BadDigest</Code>`. Message (fixed text, with the algorithm name as its only variable part, taken from the request's checksum header): "The <algorithm> you specified did not match the calculated checksum." — for the crc32c header, "The crc32c you specified did not match the calculated checksum."
  Emulator: HTTP 200, a normal CompleteMultipartUploadResult, no `<Error>` at all.
  Why: a client that relies on the checksum header as an end-to-end integrity guard gets a silent accept for corrupted data — the single thing the header exists to prevent.
  Fix: CompleteMultipartUpload's handler — compute the whole-object checksum over the assembled parts and compare it to the declared header before committing.
  Traces: s3-complete-multipart-whole-object-checksum-values#task#11.

Cause 2 of 7: CreateBucket accepts a malformed CreateBucketConfiguration document.
  AWS: CreateBucketConfiguration is an `httpPayload` XML document (Smithy: CreateBucket.CreateBucketConfiguration, xmlName CreateBucketConfiguration). A body that does not validate against the published schema is refused with HTTP 400, `<Code>MalformedXML</Code>` and the fixed message "The XML you provided was not well-formed or did not validate against our published schema" (no variable parts).
  Emulator: HTTP 200 with an empty body and no `content-type: application/xml`; the bucket is created.
  Why: a client sending a configuration the real service would reject believes the bucket was created with that configuration, and only discovers otherwise when later reads disagree.
  Fix: CreateBucket's request-document validation, before the bucket is inserted into state.
  Traces: s3-create-bucket-tags-and-configuration-errors#task#10, s3-directory-bucket-zone-and-configuration-elements#task#6.

Cause 3 of 7: PutBucketEncryption accepts a rule whose BlockedEncryptionTypes element is present but empty.
  AWS: ServerSideEncryptionConfiguration is a required `httpPayload` (Smithy: PutBucketEncryption.ServerSideEncryptionConfiguration, required). When a rule carries BlockedEncryptionTypes with no encryption type inside it, AWS refuses with HTTP 400 and `<Code>InvalidArgument</Code>`. Recorded message (fixed text, no variable parts): "if BlockedEncryptionTypes is specified, it must contain at least one encryption type", with `<ArgumentName>` naming the offending constraint.
  Emulator: HTTP 200, empty body, no error.
  Why: the caller believes it has blocked a set of encryption types when it has blocked nothing, so subsequent writes it expects to be refused are accepted.
  Fix: PutBucketEncryption's validation of the parsed ServerSideEncryptionConfiguration rules.
  Traces: s3-default-encryption-rule-elements#task#14.

Cause 4 of 7: PutBucketLifecycleConfiguration accepts an out-of-enum TransitionDefaultMinimumObjectSize.
  AWS: Smithy models TransitionDefaultMinimumObjectSize as an enum bound to the header `x-amz-transition-default-minimum-object-size`. A value outside the enum is refused with HTTP 400 and `<Code>InvalidRequest</Code>`; the message's fixed text is "Invalid TransitionDefaultMinimumObjectSize found:" followed by the rejected header value taken from the request.
  Emulator: HTTP 200, empty body, no `content-type: application/xml`; the configuration is stored.
  Why: the bucket's lifecycle transitions silently run under a default the caller never selected.
  Fix: PutBucketLifecycleConfiguration's header validation — enforce the modeled enum on that header.
  Traces: s3-lifecycle-transition-pairs-and-filter-descriptions#task#24.

Cause 5 of 7: DeleteObject accepts x-amz-bypass-governance-retention on a bucket that is not Object Lock enabled.
  AWS: Smithy: DeleteObject.BypassGovernanceRetention -> header `x-amz-bypass-governance-retention`. On a bucket without Object Lock, AWS refuses with HTTP 400, `<Code>InvalidArgument</Code>`, fixed message "x-amz-bypass-governance-retention is only applicable to Object Lock enabled buckets." and `<ArgumentName>x-amz-bypass-governance-retention</ArgumentName>` (the header name is fixed text here, not a per-run value).
  Emulator: HTTP 204 (the operation's modeled success code), empty body — the delete just happens.
  Why: a client probing whether a bucket is lock-enabled by sending the bypass header gets a success and concludes the bucket is governed when it is not.
  Fix: DeleteObject's validation — gate the bypass header on the bucket's Object Lock state.
  Traces: s3-lock-reads-context-and-bypass-without-lock#task#24, s3-subresource-deletes-torrents-and-delete-markers#task#23.

Cause 6 of 7: DELETE against an object subresource is served as an object delete instead of being refused.
  AWS: subresources such as `?acl` and `?torrent` do not support the DELETE method. AWS answers HTTP 405 with `<Code>MethodNotAllowed</Code>`, the fixed message "The specified method is not allowed against this resource.", plus `<Method>` carrying the request's HTTP method and `<ResourceType>` carrying the subresource (e.g. Method DELETE, ResourceType ACL) — both taken from the request.
  Emulator: HTTP 204 with an empty body, i.e. it ignores the subresource query string and routes the request to DeleteObject, destroying the object.
  Why: worse than a wrong status — a client attempting to clear a subresource silently deletes the object itself. Data loss.
  Fix: the DELETE route's dispatch for `/{Bucket}/{Key+}` — recognise subresource query strings and refuse them rather than falling through to DeleteObject's handler.
  Traces: s3-subresource-deletes-torrents-and-delete-markers#task#20, #task#21, #task#22, #task#24.

Cause 7 of 7: UploadPart accepts an out-of-enum x-amz-sdk-checksum-algorithm.
  AWS: Smithy: UploadPart.ChecksumAlgorithm -> header `x-amz-sdk-checksum-algorithm`, typed as the ChecksumAlgorithm enum and named as the operation's httpChecksum requestAlgorithmMember. A value outside the enum is refused with HTTP 400 and `<Code>InvalidRequest</Code>`, fixed message "Value for x-amz-sdk-checksum-algorithm header is invalid." (the header name is fixed text).
  Emulator: HTTP 200, part stored, no `<Error>` and no `content-type: application/xml`.
  Why: the part is persisted with no checksum coverage while the caller believes the named algorithm was applied; the mismatch only surfaces later, at completion.
  Fix: UploadPart's header validation — enforce the modeled ChecksumAlgorithm enum on the sdk-checksum-algorithm header.
  Traces: s3-upload-part-checksum-algorithm-against-the-declared-one#task#29.

Related open issues that do NOT cover these: "S3 object mutations check object existence before validating request arguments" and "s3 object write and copy refusals run request checks in the wrong order" are about ORDERING between checks that do run; the seven above are checks that never run at all.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator, expected (recorded AWS) vs actual:

1. CompleteMultipartUpload (s3-complete-multipart-whole-object-checksum-values#task#11): expected 400 with {'Error': {'Code': 'BadDigest', 'Message': 'The crc32c you specified did not match the calculated checksum.'}}; actual 200, $.Error missing.
2. CreateBucket (s3-create-bucket-tags-and-configuration-errors#task#10, 2 steps in cluster): expected 400 with {'Error': {'Code': 'MalformedXML', 'Message': 'The XML you provided was not well-formed or did not validate against our published schema'}} and $headers.content-type 'application/xml'; actual 200, empty body, no content-type.
3. PutBucketEncryption (s3-default-encryption-rule-elements#task#14): expected 400 with Code 'InvalidArgument', Message 'if BlockedEncryptionTypes is specified, it must contain at least one encryption type'; actual 200, empty body.
4. PutBucketLifecycleConfiguration (s3-lifecycle-transition-pairs-and-filter-descriptions#task#24): expected 400 with Code 'InvalidRequest', Message 'Invalid TransitionDefaultMinimumObjectSize found:'; actual 200, empty body.
5. DeleteObject (s3-lock-reads-context-and-bypass-without-lock#task#24, 2 steps in cluster): expected 400 with Code 'InvalidArgument', Message 'x-amz-bypass-governance-retention is only applicable to Object Lock enabled buckets.', ArgumentName 'x-amz-bypass-governance-retention'; actual 204, empty body.
6. DeleteObject on subresource (s3-subresource-deletes-torrents-and-delete-markers#task#20, 4 steps in cluster): expected 405 with Code 'MethodNotAllowed', Message 'The specified method is not allowed against this resource.', Method 'DELETE', ResourceType 'ACL'; actual 204, empty body.
7. UploadPart (s3-upload-part-checksum-algorithm-against-the-declared-one#task#29): expected 400 with Code 'InvalidRequest', Message 'Value for x-amz-sdk-checksum-algorithm header is invalid.'; actual 200, $.Error missing.

Model citations: Smithy CompleteMultipartUpload.ChecksumCRC32C (header x-amz-checksum-crc32c); CreateBucket.CreateBucketConfiguration (httpPayload, xmlName CreateBucketConfiguration); PutBucketEncryption.ServerSideEncryptionConfiguration (required httpPayload); PutBucketLifecycleConfiguration.TransitionDefaultMinimumObjectSize (enum, header x-amz-transition-default-minimum-object-size); DeleteObject.BypassGovernanceRetention (header x-amz-bypass-governance-retention), DeleteObject http code 204; UploadPart.ChecksumAlgorithm (enum, header x-amz-sdk-checksum-algorithm, httpChecksum requestAlgorithmMember).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1.
3. Replay fixture s3-complete-multipart-whole-object-checksum-values and inspect step task#11: CompleteMultipartUpload with a deliberately wrong x-amz-checksum-crc32c returns 200 instead of 400 BadDigest.
4. Repeat for each bundled cause: s3-create-bucket-tags-and-configuration-errors#task#10 (CreateBucket, malformed CreateBucketConfiguration), s3-default-encryption-rule-elements#task#14 (PutBucketEncryption, empty BlockedEncryptionTypes), s3-lifecycle-transition-pairs-and-filter-descriptions#task#24 (PutBucketLifecycleConfiguration, out-of-enum x-amz-transition-default-minimum-object-size), s3-lock-reads-context-and-bypass-without-lock#task#24 (DeleteObject with x-amz-bypass-governance-retention on a non-lock bucket), s3-subresource-deletes-torrents-and-delete-markers#task#20 (DELETE against ?acl), s3-upload-part-checksum-algorithm-against-the-declared-one#task#29 (UploadPart with an out-of-enum x-amz-sdk-checksum-algorithm).
5. Each returns the operation's success status with an empty body where AWS returns a 4xx application/xml <Error>.
