Issue-Source: trace-sweep-divergence
Issue-Trace: s3-lock-reads-context-and-bypass-without-lock
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-lock-reads-context-and-bypass-without-lock s3-put-object-aes256-with-kms-key-id s3-sse-kms-forms s3-sse-kms-forms-2 s3-sse-kms-key-forms s3-sse-kms-zero-key-combinations s3-write-header-refusal-order-adjacent-pairs s3-object-lock-mode-and-date-header-pairs s3-customer-key-header-sets-on-uploads-copies-and-reads s3-object-lock-governance-retention-and-legal-hold-documents s3-object-lock-governance-retention-and-legal-holds s3-retention-and-legal-hold-without-object-lock s3-sse-c-headers-2 s3-copy-and-multipart-header-refusals-2 s3-multipart-attributes-and-check-order s3-multipart-create-and-part-refused-header-pairs
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|PutObject|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|PutObject|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|PutObject|4xx->4xx|$.Error.Message
Issue-Key: s3|CopyObject|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|CopyObject|4xx->4xx|$.Error.ArgumentValue
Issue-Key: s3|PutObject|4xx->4xx|$.Error.Code
Issue-Key: s3|CreateMultipartUpload|4xx->4xx|$.Error.Message
Issue-Key: s3|CreateMultipartUpload|4xx->4xx|$.Error.Code
Issue-Related: 20261217T210340Z-s3-request-value-parse-failures-leak-validationexception-instead.md
Issue-Related: 20261217T210340Z-s3-sse-c-header-validation-returns-the-wrong.md
Issue-Related: 20261220T194417Z-s3-copy-and-list-responses-report-wrong-etags.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 2ef69ce009448d7848b8b1120ff173ca34d69a31

# s3 server-side-encryption header validation answers the wrong error and in the wrong order

> _Note: this issue was identified against the code base at commit `2ef69ce009448d7848b8b1120ff173ca34d69a31`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutObject

## Description
s3: 10 net-new causes in the validation of server-side-encryption headers on object writes. All ten return 400, as AWS does, but with the wrong message, the wrong Error.Code, missing Error.ArgumentName/ArgumentValue detail, or by refusing a different header than the one AWS refuses first. Each cause must be closed separately; the list is numbered.

Cause 1 of 10 — PutObject: an SSE-KMS-only header sent with x-amz-server-side-encryption: AES256 is refused for the wrong header.
AWS: Smithy: PutObject input ServerSideEncryption (x-amz-server-side-encryption, enum) and SSEKMSEncryptionContext (x-amz-server-side-encryption-context). When a KMS-only header accompanies AES256, S3 refuses with 400 InvalidArgument, Message 'Server Side Encryption with AWS KMS managed key requires HTTP header x-amz-server-side-encryption : aws:kms' (fixed text) and names the offending header in Error.ArgumentName 'x-amz-server-side-encryption' with Error.ArgumentValue = the value the request sent for it (here 'AES256').
Emulator: 400 but Message 'x-amz-server-side-encryption-context is only valid with a server-side encryption algorithm of aws:kms or aws:kms:dsse', and no ArgumentName/ArgumentValue elements at all.
Why: the InvalidArgument contract is that Argument{Name,Value} identify the rejected input; a client (or a human reading the error) is pointed at the wrong header and gets no machine-readable argument to correct.
Fix: PutObject SSE header validation + the InvalidArgument serializer (must emit ArgumentName/ArgumentValue).
Traces: s3-lock-reads-context-and-bypass-without-lock#task#12 (12 affected steps, incl. s3-sse-kms-forms#task#7, s3-sse-kms-key-forms#task#7-8, s3-write-header-refusal-order-adjacent-pairs#task#23, #task#47).

Cause 2 of 10 — CopyObject: same SSE-KMS-with-AES256 refusal carries the wrong message and no argument detail.
AWS: as cause 1, on CopyObject (same input members): 400 InvalidArgument, Message 'Server Side Encryption with AWS KMS managed key requires HTTP header x-amz-server-side-encryption : aws:kms', ArgumentName 'x-amz-server-side-encryption', ArgumentValue = the request's value.
Emulator: Message 'x-amz-server-side-encryption-context is only valid with a server-side encryption algorithm of aws:kms or aws:kms:dsse', ArgumentName/ArgumentValue absent.
Fix: CopyObject SSE header validation (shares the rule with PutObject but is a separate code path).
Traces: s3-lock-reads-context-and-bypass-without-lock#task#14 (6 affected steps).

Cause 3 of 10 — CopyObject: an otherwise correct SSE refusal omits Error.ArgumentName.
AWS: the InvalidArgument body carries ArgumentName 'x-amz-server-side-encryption' naming the refused header.
Emulator: status, code and message match but ArgumentName is missing.
Why: clients that parse ArgumentName to attribute the failure to a header see nothing.
Fix: the InvalidArgument error serializer for CopyObject.
Traces: s3-lock-reads-context-and-bypass-without-lock#task#13 (3 affected steps).

Cause 4 of 10 — PutObject: SSE refusals omit Error.ArgumentName across the lock/SSE write paths.
AWS: as cause 3, on PutObject: ArgumentName 'x-amz-server-side-encryption'.
Emulator: ArgumentName missing on an otherwise matching 400.
Fix: the InvalidArgument error serializer for PutObject.
Traces: s3-customer-key-header-sets-on-uploads-copies-and-reads#task#37 (10 affected steps, incl. s3-object-lock-* and s3-sse-kms-forms fixtures).

Cause 5 of 10 — PutObject: SSE-C headers without a usable secret key are refused with the SSE-KMS message.
AWS: Smithy: PutObject input SSECustomerAlgorithm/SSECustomerKey/SSECustomerKeyMD5. When the customer key is absent/unusable S3 answers 400 InvalidArgument, Message 'Requests specifying Server Side Encryption with Customer provided keys must provide an appropriate secret key.' with ArgumentName 'x-amz-server-side-encryption'.
Emulator: Message 'Server Side Encryption with AWS KMS managed key requires HTTP header x-amz-server-side-encryption : aws:kms' and no ArgumentName.
Why: the error describes a KMS misuse for an SSE-C request, so the client fixes the wrong header.
Fix: PutObject SSE-C validation branch.
Traces: s3-customer-key-header-sets-on-uploads-copies-and-reads#task#19.

Cause 6 of 10 — PutObject: a missing SSE-C key MD5 is reported as an invalid encryption algorithm.
AWS: when x-amz-server-side-encryption-customer-key-MD5 is absent, S3 answers 400 Error.Code 'InvalidArgument', Message 'Requests specifying Server Side Encryption with Customer provided keys must provide the client calculated MD5 of the secret key.'
Emulator: 400 Error.Code 'InvalidEncryptionAlgorithmError', Message 'The Encryption request you specified is not valid. Supported value: AES256.'
Why: the code is the one clients key off; InvalidEncryptionAlgorithmError says the algorithm is wrong when the algorithm was accepted and only the key MD5 is missing.
Fix: PutObject SSE-C validation order — check algorithm, key, then key-MD5, each with its own code/message.
Traces: s3-sse-c-headers-2#task#12.

Cause 7 of 10 — PutObject: an SSE-KMS-requires-aws:kms case is reported as an unsupported encryption method.
AWS: 400 InvalidArgument, Message 'Server Side Encryption with AWS KMS managed key requires HTTP header x-amz-server-side-encryption : aws:kms'.
Emulator: Message 'The encryption method specified is not supported'.
Why: the two messages describe different faults; the emulator's wording tells the client the algorithm value is unsupported rather than that the KMS headers require aws:kms.
Fix: PutObject SSE validation — the KMS-key-without-aws:kms branch.
Traces: s3-sse-kms-key-forms#task#10.

Cause 8 of 10 — CreateMultipartUpload: x-amz-tagging is refused before an invalid x-amz-server-side-encryption value.
AWS: Smithy: CreateMultipartUpload input ServerSideEncryption (enum ServerSideEncryption) and Tagging (x-amz-tagging). With both an out-of-enum SSE value and a duplicate-key tagging header present, S3 refuses the SSE header first: 400 InvalidArgument, Message 'The encryption method specified is not supported', ArgumentName 'x-amz-server-side-encryption', ArgumentValue = the rejected SSE value from the request.
Emulator: refuses the tagging header instead — Message "The header 'x-amz-tagging' shall be encoded as UTF-8 then URLEncoded URL query parameters without tag name duplicates.", ArgumentName 'x-amz-tagging', ArgumentValue = the tagging string.
Why: validation precedence is observable; a client fixing errors one at a time is sent to the wrong header and, after fixing tagging, hits a second 400.
Fix: CreateMultipartUpload request validation order (SSE before tagging).
Traces: s3-copy-and-multipart-header-refusals-2#task#14 (6 affected steps, incl. s3-multipart-attributes-and-check-order#task#30, s3-sse-kms-key-forms#task#18-19).

Cause 9 of 10 — CreateMultipartUpload: x-amz-checksum-type is refused before an invalid SSE value, with the wrong code.
AWS: as cause 8 — the unsupported SSE value wins: 400 Error.Code 'InvalidArgument', Message 'The encryption method specified is not supported', ArgumentName 'x-amz-server-side-encryption', ArgumentValue = the request's SSE value.
Emulator: 400 Error.Code 'InvalidRequest', Message 'Value for x-amz-checksum-type header is invalid.', no ArgumentName/ArgumentValue.
Why: wrong code class (InvalidRequest vs InvalidArgument) and the wrong header blamed.
Fix: CreateMultipartUpload validation order (SSE before checksum-type) and InvalidArgument serialization.
Traces: s3-multipart-create-and-part-refused-header-pairs#task#11 (3 affected steps).

Cause 10 of 10 — CreateMultipartUpload: x-amz-checksum-type is refused before a missing SSE-C secret key.
AWS: 400 Error.Code 'InvalidArgument', Message 'Requests specifying Server Side Encryption with Customer provided keys must provide an appropriate secret key.', ArgumentName 'x-amz-server-side-encryption'.
Emulator: 400 Error.Code 'InvalidRequest', Message 'Value for x-amz-checksum-type header is invalid.', no ArgumentName.
Why: same precedence inversion as cause 9, on the SSE-C branch.
Fix: CreateMultipartUpload validation order and the SSE-C branch's error.
Traces: s3-write-header-refusal-order-adjacent-pairs#task#75 (2 affected steps).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout; all ten clusters have empty stub_path and empty owned_by.

Cause 1 — s3-lock-reads-context-and-bypass-without-lock#task#12 PutObject (400->400): Message expected 'Server Side Encryption with AWS KMS managed key requires HTTP header x-amz-server-side-encryption : aws:kms', got 'x-amz-server-side-encryption-context is only valid with a server-side encryption algorithm of aws:kms or aws:kms:dsse'; ArgumentName expected 'x-amz-server-side-encryption' got None; ArgumentValue expected 'AES256' got None.
Cause 2 — s3-lock-reads-context-and-bypass-without-lock#task#14 CopyObject (400->400): identical three-key divergence.
Cause 3 — s3-lock-reads-context-and-bypass-without-lock#task#13 CopyObject (400->400): ArgumentName expected 'x-amz-server-side-encryption', got None.
Cause 4 — s3-customer-key-header-sets-on-uploads-copies-and-reads#task#37 PutObject (400->400): ArgumentName expected 'x-amz-server-side-encryption', got None.
Cause 5 — s3-customer-key-header-sets-on-uploads-copies-and-reads#task#19 PutObject (400->400): Message expected 'Requests specifying Server Side Encryption with Customer provided keys must provide an appropriate secret key.', got 'Server Side Encryption with AWS KMS managed key requires HTTP header x-amz-server-side-encryption : aws:kms'; ArgumentName expected 'x-amz-server-side-encryption', got None.
Cause 6 — s3-sse-c-headers-2#task#12 PutObject (400->400): Code expected 'InvalidArgument' got 'InvalidEncryptionAlgorithmError'; Message expected 'Requests specifying Server Side Encryption with Customer provided keys must provide the client calculated MD5 of the secret key.' got 'The Encryption request you specified is not valid. Supported value: AES256.'
Cause 7 — s3-sse-kms-key-forms#task#10 PutObject (400->400): Message expected 'Server Side Encryption with AWS KMS managed key requires HTTP header x-amz-server-side-encryption : aws:kms', got 'The encryption method specified is not supported'.
Cause 8 — s3-copy-and-multipart-header-refusals-2#task#14 CreateMultipartUpload (400->400): Message expected 'The encryption method specified is not supported' got "The header 'x-amz-tagging' shall be encoded as UTF-8 then URLEncoded URL query parameters without tag name duplicates."; ArgumentName expected 'x-amz-server-side-encryption' got 'x-amz-tagging'; ArgumentValue expected 'AES257' got 'a=1&a=2'.
Cause 9 — s3-multipart-create-and-part-refused-header-pairs#task#11 CreateMultipartUpload (400->400): Code expected 'InvalidArgument' got 'InvalidRequest'; Message expected 'The encryption method specified is not supported' got 'Value for x-amz-checksum-type header is invalid.'; ArgumentName expected 'x-amz-server-side-encryption' got None; ArgumentValue expected 'AES512' got None.
Cause 10 — s3-write-header-refusal-order-adjacent-pairs#task#75 CreateMultipartUpload (400->400): Code expected 'InvalidArgument' got 'InvalidRequest'; Message expected 'Requests specifying Server Side Encryption with Customer provided keys must provide an appropriate secret key.' got 'Value for x-amz-checksum-type header is invalid.'; ArgumentName expected 'x-amz-server-side-encryption' got None.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Re-run the cited steps:
   - PutObject/CopyObject with x-amz-server-side-encryption: AES256 plus a KMS-only header (x-amz-server-side-encryption-context or -aws-kms-key-id): s3-lock-reads-context-and-bypass-without-lock task#12/#13/#14, s3-sse-kms-forms task#7/#13, s3-sse-kms-key-forms task#7/#8/#10/#14/#15, s3-write-header-refusal-order-adjacent-pairs task#23/#47.
   - PutObject with SSE-C headers missing the secret key or the key MD5: s3-customer-key-header-sets-on-uploads-copies-and-reads task#19/#37, s3-sse-c-headers-2 task#12.
   - CreateMultipartUpload with an out-of-enum x-amz-server-side-encryption value alongside a duplicate-key x-amz-tagging header or an invalid x-amz-checksum-type: s3-copy-and-multipart-header-refusals-2 task#14, s3-multipart-create-and-part-refused-header-pairs task#11, s3-write-header-refusal-order-adjacent-pairs task#75/#94.
4. Compare status, Error.Code, Error.Message and the presence of Error.ArgumentName/ArgumentValue.
