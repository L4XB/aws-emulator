Issue-Source: trace-sweep-divergence
Issue-Trace: s3-empty-token-annotation-role-and-encryption-root
Issue-Step: task#20
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-empty-token-annotation-role-and-encryption-root s3-update-object-encryption-flags-order-and-missing-objects s3-update-object-encryption-key-arns-and-documents s3-update-object-encryption-sse-s3 s3-object-encryption-update-3 s3-restore-request-elements-on-a-standard-object
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|UpdateObjectEncryption|4xx->4xx|$.Error.Key
Issue-Key: s3|UpdateObjectEncryption|4xx->4xx|$.Error.Code
Issue-Key: s3|UpdateObjectEncryption|4xx->4xx|$.Error.Message
Issue-Key: s3|UpdateObjectEncryption|4xx->4xx|status
Issue-Key: s3|RestoreObject|4xx->4xx|$.Error.Code
Issue-Key: s3|RestoreObject|4xx->4xx|$.Error.Message
Issue-Key: s3|RestoreObject|4xx->4xx|status
Issue-Related: 20261217T210340Z-s3-version-id-and-subresource-addressing-answer-the.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: d873b0503ba9ed9f667c2ff567bf5e336bf7cef6

# S3 object mutations check object existence before validating request arguments

> _Note: this issue was identified against the code base at commit `d873b0503ba9ed9f667c2ff567bf5e336bf7cef6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateObjectEncryption

## Description
Six causes in the object-mutation operations that take a key, an optional versionId and an XML body (UpdateObjectEncryption, RestoreObject). The emulator resolves the target object first and validates the request's arguments afterwards, so argument faults are reported as 404 existence failures, and when it does report an argument fault it drops or mangles S3's error detail. All six are service s3; a fixer must close all six.

Cause 1 of 6: UpdateObjectEncryption's NoSuchKey error carries a bare key instead of the bucket-qualified key.
AWS: Smithy: UpdateObjectEncryption http PUT /{Bucket}/{Key+}?encryption, errors AccessDenied(403), InvalidRequest(400), NoSuchKey(404); the S3 Error container's Key member is documented as 'The error key.' For a missing object S3 answers 404 'NoSuchKey' / 'The specified key does not exist.' with Error.Key naming the object as '<bucket>/<key>' for this operation. Recorded behavior for the qualified form.
Emulator: sets Error.Key to the object key alone, omitting the '<bucket>/' prefix.
Why: a client correlating the error back to a request it issued across several buckets cannot tell which bucket the failure belongs to.
Fix: the UpdateObjectEncryption handler's NoSuchKey serializer, which must render Error.Key as bucket-qualified.
Traces: s3-empty-token-annotation-role-and-encryption-root#task#20 (+5 more, incl. s3-update-object-encryption-flags-order-and-missing-objects#task#11, s3-update-object-encryption-sse-s3#task#12).

Cause 2 of 6: UpdateObjectEncryption reports an unsupported target encryption type as a semantic InvalidRequest.
AWS: Smithy: UpdateObjectEncryption input ObjectEncryption (required, httpPayload). An ObjectEncryption document naming a target encryption type outside the schema's accepted values is refused as 400 Error.Code 'MalformedXML' with the fixed message 'The XML you provided was not well-formed or did not validate against our published schema' (no variable parts).
Emulator: answers 400 Error.Code 'InvalidRequest' with "Target encryption type '<type>' is not supported." — a message S3 does not produce for this class.
Why: the client cannot distinguish a document that failed schema validation from a request S3 understood and rejected; SDK matching on MalformedXML never fires.
Fix: UpdateObjectEncryption's request-document validation, which must validate ObjectEncryption against the published schema (closed value set) before the handler interprets the target type.
Traces: s3-empty-token-annotation-role-and-encryption-root#task#21 (+15 more, incl. s3-update-object-encryption-sse-s3#task#7, s3-update-object-encryption-key-arns-and-documents#task#10).

Cause 3 of 6: UpdateObjectEncryption reports a malformed KMS key ARN as NoSuchKey.
AWS: the modeled InvalidRequest(400) covers a target KMS key ARN that is not a well-formed ARN; S3 answers 400 'InvalidRequest' with the fixed text "Requests modifying object encryption configuration to SSE-KMS require a valid target kms key arn: " followed by the ARN parser's reason (e.g. that the value does not start with 'arn:'). The variable part is the parser reason for the supplied value.
Emulator: answers 404 'NoSuchKey' / 'The specified key does not exist.' — it resolved the object before looking at the body, and the object does not exist in that step.
Why: the client is told its object is missing when the actual fault is the ARN it supplied, so it retries against an object it believes was deleted instead of correcting the request.
Fix: UpdateObjectEncryption's handler ordering — validate the ObjectEncryption body (ARN well-formedness) before resolving the object.
Traces: s3-update-object-encryption-flags-order-and-missing-objects#task#12.

Cause 4 of 6: UpdateObjectEncryption reports an invalid versionId as NoSuchKey and drops the Argument* detail.
AWS: Smithy: VersionId is an httpQuery member (ObjectVersionId). A versionId that is not a valid version identifier is an argument fault: 400 Error.Code 'InvalidArgument' with the fixed message 'Invalid version id specified', Error.ArgumentName 'versionId' and Error.ArgumentValue set to the versionId from the query string.
Emulator: answers 404 'NoSuchKey' / 'The specified key does not exist.' with no ArgumentName/ArgumentValue.
Why: the same wrong-branch problem as cause 3, plus the loss of the machine-readable pair that tells the client which argument to fix.
Fix: UpdateObjectEncryption's input validation for the versionId query member, run before object resolution, and the Argument* members in its error serializer.
Traces: s3-update-object-encryption-flags-order-and-missing-objects#task#16 (+4 more, incl. s3-update-object-encryption-sse-s3#task#10, s3-update-object-encryption-key-arns-and-documents#task#14).

Cause 5 of 6: UpdateObjectEncryption's invalid-keyId message quotes the whole ARN instead of the key id.
AWS: when the target KMS key ARN parses but its key-id component is not a valid key id, S3 answers 400 with the fixed text 'Invalid keyId ' followed by the key-id component alone, unquoted — the variable part is just the key id taken from the request's ARN.
Emulator: emits 'Invalid keyId ' followed by the full ARN wrapped in single quotes, so both the fixed shape (added quotes) and the variable part (whole ARN rather than its key-id component) differ.
Why: a client parsing or displaying the message gets a value it did not name as the key id, and comparison against S3's wording fails.
Fix: the message construction in UpdateObjectEncryption's KMS key validation — substitute the parsed key-id component, unquoted.
Traces: s3-update-object-encryption-flags-order-and-missing-objects#task#20, s3-update-object-encryption-key-arns-and-documents#task#8.

Cause 6 of 6: RestoreObject reports an invalid versionId as NoSuchVersion.
AWS: Smithy: RestoreObject http POST /{Bucket}/{Key+}?restore, VersionId an httpQuery member; the only modeled operation error is ObjectAlreadyInActiveTierError(403). A malformed versionId is an argument fault: 400 Error.Code 'InvalidArgument' / 'Invalid version id specified' with Error.ArgumentName 'versionId' and Error.ArgumentValue carrying the supplied versionId.
Emulator: answers 404 Error.Code 'NoSuchVersion' / 'The specified version does not exist.' with no Argument* members — again resolving the version before validating the argument.
Why: a client cannot distinguish 'you sent a malformed versionId' (fix the request) from 'that version is gone' (the object changed), so retry logic keyed on 404 loops.
Fix: RestoreObject's input validation for the versionId query member, ahead of version resolution in the handler.
Traces: s3-restore-request-elements-on-a-standard-object#task#19.

## Evidence
Cause 1 - expected Error.Key '<bucket>/<key>'; got '<key>'.
Cause 2 - expected 400 Error.Code 'MalformedXML' / 'The XML you provided was not well-formed or did not validate against our published schema'; got 400 'InvalidRequest' / "Target encryption type 'SSE-S3' is not supported.".
Cause 3 - expected 400 'InvalidRequest' / "Requests modifying object encryption configuration to SSE-KMS require a valid target kms key arn: Malformed ARN - doesn't start with 'arn:'"; got 404 'NoSuchKey' / 'The specified key does not exist.'.
Cause 4 - expected 400 'InvalidArgument' / 'Invalid version id specified' + ArgumentName 'versionId' + ArgumentValue <supplied versionId>; got 404 'NoSuchKey' / 'The specified key does not exist.' with no Argument* members.
Cause 5 - expected Error.Message 'Invalid keyId <key-id>'; got "Invalid keyId 'arn:aws:kms:<region>:<account>:key/<key-id>'".
Cause 6 - expected 400 'InvalidArgument' / 'Invalid version id specified' + ArgumentName 'versionId' + ArgumentValue <supplied versionId>; got 404 'NoSuchVersion' / 'The specified version does not exist.'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: fixture s3-empty-token-annotation-role-and-encryption-root step task#20 - PUT /{Bucket}/{Key}?encryption against a missing key; inspect Error.Key.
3. Cause 2: same fixture step task#21 - PUT ?encryption with an ObjectEncryption document naming an unsupported target type; compare Error.Code.
4. Cause 3: fixture s3-update-object-encryption-flags-order-and-missing-objects step task#12 - PUT ?encryption with a KMS ARN that does not start with 'arn:'; expect 400 InvalidRequest, observe 404 NoSuchKey.
5. Cause 4: same fixture step task#16 - PUT ?encryption?versionId=<malformed>; expect 400 InvalidArgument with Argument* members.
6. Cause 5: same fixture step task#20 - PUT ?encryption with an ARN whose key-id component is invalid; compare Error.Message.
7. Cause 6: fixture s3-restore-request-elements-on-a-standard-object step task#19 - POST /{Bucket}/{Key}?restore&versionId=<malformed>; expect 400 InvalidArgument, observe 404 NoSuchVersion.
