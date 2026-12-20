Issue-Source: trace-sweep-divergence
Issue-Trace: s3-customer-key-get-on-missing-key-after-short-key-write
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-customer-key-get-on-missing-key-after-short-key-write s3-customer-key-header-errors-against-the-blocked-refusal s3-customer-key-header-sets-on-uploads-copies-and-reads s3-customer-key-write-with-short-key s3-sse-c-headers-1 s3-sse-c-headers-2 s3-sse-kms-key-forms s3-customer-key-write-with-aes128-algorithm s3-customer-key-part-headers-and-copy-algorithm s3-sse-c-copy-and-multipart-3 s3-sse-c-copy-and-multipart-4
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|PutObject|4xx->4xx|$.Error.Message
Issue-Key: s3|PutObject|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|PutObject|4xx->4xx|$.Error.Code
Issue-Key: s3|CreateMultipartUpload|4xx->4xx|$.Error.Code
Issue-Key: s3|CreateMultipartUpload|4xx->4xx|$.Error.Message
Issue-Key: s3|CopyObject|4xx->4xx|$.Error.Code
Issue-Key: s3|CopyObject|4xx->4xx|$.Error.Message
Issue-Key: s3|UploadPart|4xx->4xx|$.Error.Code
Issue-Key: s3|UploadPart|4xx->4xx|$.Error.Message
Issue-Key: s3|CopyObject|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|CopyObject|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|PutObject|4xx->4xx|$.Error.ArgumentName
Issue-Related: 20261217T210340Z-s3-request-value-parse-failures-leak-validationexception-instead.md
Issue-Related: 20261217T210340Z-s3-sse-c-header-validation-returns-the-wrong.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: dd8afc760a86fcd31fb13a8f3fd080a8a6ec985c

# s3 SSE-C and encryption-header write refusals carry the wrong error code and message (10 causes)

> _Note: this issue was identified against the code base at commit `dd8afc760a86fcd31fb13a8f3fd080a8a6ec985c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutObject

## Description
SHARED FAULT (10 causes, all net-new — none is covered by the open issue 20261217T210340Z-s3-sse-c-header-validation-returns-the-wrong.md, which carries different replay keys): the server-side-encryption header validator shared by PutObject, CopyObject, UploadPart and CreateMultipartUpload runs a fixed sequence of SSE-C presence checks (algorithm present -> key present -> key-MD5 present) and emits one generic message per step. It therefore answers the message for a MISSING header whenever any encryption-header combination it does not model is present, and collapses every distinct AWS error code (InvalidEncryptionAlgorithmError, InvalidRequest, InvalidDigest-adjacent cases) into InvalidArgument or vice versa. Smithy: all four operations bind SSECustomerAlgorithm -> x-amz-server-side-encryption-customer-algorithm, SSECustomerKey -> x-amz-server-side-encryption-customer-key (sensitive), SSECustomerKeyMD5 -> x-amz-server-side-encryption-customer-key-MD5, ServerSideEncryption -> x-amz-server-side-encryption (enum ServerSideEncryption); S3 does not model these refusals as error shapes, so each code/message below is recorded behavior taken from the recorded response.

Cause 1 of 10 — PutObject, SSE-C secret key of the wrong length for the stated algorithm.
AWS: 400 with Error/Code InvalidArgument and Error/Message 'The secret key was invalid for the specified algorithm.' (recorded behavior only; the whole message is fixed text, no variable part).
Emulator: 400 with Error/Message 'Requests specifying Server Side Encryption with Customer provided keys must provide an appropriate secret key.' — the MISSING-key message, used for a key that is present but invalid.
Why: a client that distinguishes 'you sent no key' from 'your key is the wrong length' cannot; retry logic that re-sends the key loops.
Fix: the SSE-C header validation in the PutObject handler (shared encryption-header validator) must test key validity for the stated algorithm separately from key presence.
Traces: s3-customer-key-get-on-missing-key-after-short-key-write#task#5 (+6 more, incl. s3-sse-c-headers-1#task#11, s3-sse-kms-key-forms#task#10).

Cause 2 of 10 — PutObject with x-amz-server-side-encryption-customer-algorithm set to an algorithm other than AES256.
AWS: 400 with Error/Code InvalidEncryptionAlgorithmError, Error/Message 'The Encryption request you specified is not valid. Supported value: AES256.' (fixed text), plus Error/ArgumentValue carrying the rejected algorithm value taken from the request header.
Emulator: 400 with Code InvalidArgument, Message 'Requests specifying Server Side Encryption with Customer provided keys must provide a valid encryption algorithm.' and no ArgumentValue element.
Why: the error code is the contract clients switch on; InvalidArgument is a different class and the rejected value is not reported back.
Fix: the SSE-C algorithm check in the shared encryption-header validator / the S3 error serializer (must emit the InvalidEncryptionAlgorithmError code and the ArgumentValue member).
Traces: s3-customer-key-header-errors-against-the-blocked-refusal#task#9 (+2 more).

Cause 3 of 10 — CreateMultipartUpload, same unsupported SSE-C algorithm.
AWS: 400 InvalidEncryptionAlgorithmError, Message 'The Encryption request you specified is not valid. Supported value: AES256.', ArgumentValue = the request's algorithm value.
Emulator: 400 InvalidArgument with the generic 'must provide a valid encryption algorithm.' message and no ArgumentValue.
Why: multipart initiation fails with an unrecognisable error class, so SDK retry/branch logic diverges from live S3.
Fix: the CreateMultipartUpload handler's encryption-header validation.
Traces: s3-customer-key-header-sets-on-uploads-copies-and-reads#task#8.

Cause 4 of 10 — UploadPart, same unsupported SSE-C algorithm.
AWS: 400 InvalidEncryptionAlgorithmError, Message 'The Encryption request you specified is not valid. Supported value: AES256.', ArgumentValue = the request's algorithm value.
Emulator: 400 InvalidArgument with the generic valid-algorithm message and no ArgumentValue.
Why: same as cause 3 for part uploads.
Fix: the UploadPart handler's encryption-header validation.
Traces: s3-customer-key-header-sets-on-uploads-copies-and-reads#task#23.

Cause 5 of 10 — CopyObject, same unsupported SSE-C algorithm on the destination.
AWS: 400 InvalidEncryptionAlgorithmError, Message 'The Encryption request you specified is not valid. Supported value: AES256.', ArgumentValue = the request's algorithm value.
Emulator: 400 InvalidArgument with the generic valid-algorithm message and no ArgumentValue.
Why: same as cause 3 for copies.
Fix: the CopyObject handler's encryption-header validation.
Traces: s3-customer-key-header-sets-on-uploads-copies-and-reads#task#25 (+1 more: s3-customer-key-part-headers-and-copy-algorithm#task#23).

Cause 6 of 10 — CopyObject asking for SSE-C parameters that do not apply to the target object.
AWS: 400 with Error/Code InvalidRequest and Error/Message 'The encryption parameters are not applicable to this object.' (fixed text).
Emulator: 400 with Code InvalidArgument and Message 'Requests specifying Server Side Encryption with Customer provided keys must provide the client calculated MD5 of the secret key.' — it demands a key-MD5 instead of refusing the parameter combination.
Why: the client is told to add a header that would not help; the real refusal (parameters inapplicable) is never surfaced.
Fix: the CopyObject handler's encryption-header validation — the applicability check must run instead of (not after) the key-MD5 presence check.
Traces: s3-customer-key-header-sets-on-uploads-copies-and-reads#task#9.

Cause 7 of 10 — PutObject carrying more than one server-side-encryption method at once.
AWS: 400 with Error/Message 'Multiple server side encryption methods are specified, only one method is allowed' (fixed text) and an Error/ArgumentValue element (empty in the recording, reflecting the offending header value).
Emulator: 400 with the key-MD5 message 'Requests specifying Server Side Encryption with Customer provided keys must provide the client calculated MD5 of the secret key.' and no ArgumentValue element.
Why: a client that sent SSE-C plus another SSE method is told the wrong thing to fix.
Fix: the PutObject handler's encryption-header validation must detect mutually exclusive SSE methods before the per-header presence checks.
Traces: s3-customer-key-header-sets-on-uploads-copies-and-reads#task#18.

Cause 8 of 10 — CreateMultipartUpload combining SSE-C with another SSE method.
AWS: 400 with Error/Message 'Server Side Encryption with Customer provided key is incompatible with the encryption method specified' (fixed text) and Error/ArgumentValue carrying the x-amz-server-side-encryption value from the request.
Emulator: 400 with the key-MD5 message and no ArgumentValue.
Why: the incompatibility is never reported, so clients cannot tell which of the two methods to drop.
Fix: the CreateMultipartUpload handler's encryption-header validation.
Traces: s3-customer-key-header-sets-on-uploads-copies-and-reads#task#24.

Cause 9 of 10 — CopyObject whose SSE-C headers are rejected for a missing/invalid x-amz-server-side-encryption pairing.
AWS: 400 with Error/Code InvalidArgument and Error/ArgumentName 'x-amz-server-side-encryption' (the header name is the fixed part; the value comes from the request).
Emulator: 400 with Code InvalidDigest and no ArgumentName element — it reports a digest failure for an encryption-header problem.
Why: InvalidDigest tells a client its payload checksum was wrong, which it was not; the header at fault is not named.
Fix: the CopyObject handler's encryption-header validation and the S3 error serializer (ArgumentName/ArgumentValue members).
Traces: s3-sse-c-copy-and-multipart-3#task#10 (+1 more: s3-sse-c-copy-and-multipart-4#task#11).

Cause 10 of 10 — PutObject with the same header pairing.
AWS: 400 InvalidArgument with Error/ArgumentName 'x-amz-server-side-encryption'.
Emulator: 400 InvalidDigest with no ArgumentName.
Why: as cause 9, on the write path.
Fix: the PutObject handler's encryption-header validation and the S3 error serializer.
Traces: s3-sse-c-headers-1#task#8.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator, 10 divergence clusters (29 affected steps):
- s3-customer-key-get-on-missing-key-after-short-key-write#task#5 PutObject: $.Error.Message expected 'The secret key was invalid for the specified algorithm.', got 'Requests specifying Server Side Encryption with Customer provided keys must provide an appropriate secret key.' (7 steps)
- s3-customer-key-header-errors-against-the-blocked-refusal#task#9 PutObject: Code expected 'InvalidEncryptionAlgorithmError', got 'InvalidArgument'; Message expected 'The Encryption request you specified is not valid. Supported value: AES256.', got 'Requests specifying Server Side Encryption with Customer provided keys must provide a valid encryption algorithm.'; ArgumentValue expected 'AES128', got None (3 steps)
- s3-customer-key-header-sets-on-uploads-copies-and-reads#task#8 CreateMultipartUpload: same three mismatches
- s3-customer-key-header-sets-on-uploads-copies-and-reads#task#23 UploadPart: same three mismatches
- s3-customer-key-header-sets-on-uploads-copies-and-reads#task#25 CopyObject: same three mismatches (2 steps)
- s3-customer-key-header-sets-on-uploads-copies-and-reads#task#9 CopyObject: Code expected 'InvalidRequest', got 'InvalidArgument'; Message expected 'The encryption parameters are not applicable to this object.', got 'Requests specifying Server Side Encryption with Customer provided keys must provide the client calculated MD5 of the secret key.'
- s3-customer-key-header-sets-on-uploads-copies-and-reads#task#18 PutObject: Message expected 'Multiple server side encryption methods are specified, only one method is allowed', got the key-MD5 message; ArgumentValue expected '', got None
- s3-customer-key-header-sets-on-uploads-copies-and-reads#task#24 CreateMultipartUpload: Message expected 'Server Side Encryption with Customer provided key is incompatible with the encryption method specified', got the key-MD5 message; ArgumentValue expected 'aws:kms', got None
- s3-sse-c-copy-and-multipart-3#task#10 CopyObject: Code expected 'InvalidArgument', got 'InvalidDigest'; ArgumentName expected 'x-amz-server-side-encryption', got None (2 steps)
- s3-sse-c-headers-1#task#8 PutObject: Code expected 'InvalidArgument', got 'InvalidDigest'; ArgumentName expected 'x-amz-server-side-encryption', got None
All clusters: expected_status 400, actual_status 400 — the status is right, the code/message/argument members are not.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Replay fixture s3-customer-key-get-on-missing-key-after-short-key-write step task#5 (a PutObject carrying x-amz-server-side-encryption-customer-algorithm: AES256 with a secret key of the wrong length) and compare Error/Code, Error/Message, Error/ArgumentName and Error/ArgumentValue against the recorded response.
3. Repeat for each fixture#step in trace_ids — the SSE-C algorithm cases (AES128) on PutObject, CopyObject, UploadPart and CreateMultipartUpload, the multiple-SSE-method cases, and the SSE-C-vs-InvalidDigest cases.
