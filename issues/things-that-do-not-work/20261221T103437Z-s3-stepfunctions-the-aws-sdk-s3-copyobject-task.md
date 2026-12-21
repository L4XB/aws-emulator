Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__stepfunctions.sdk-s3-copy-object-task-output-is-the-copy-object-response
Issue-Key: s3__stepfunctions.sdk-s3-copy-object-task-output-is-the-copy-object-response|run#19|AssertionError|assert set(out) == {"CopyObjectResult", "ServerSideEncryption"}, (
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 11e7c268cb64f37cad81608277edc88db9c70198

# s3__stepfunctions: the aws-sdk:s3 copyObject task output carries CopySourceVersionId for a source object that has no version

> _Note: this issue was identified against the code base at commit `11e7c268cb64f37cad81608277edc88db9c70198`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyObject

## Description
Cause 1 of 1: the CopyObject response projected as the output of an `arn:aws:states:::aws-sdk:s3:copyObject` Task contains a `CopySourceVersionId` member even when the source object has no version id (the source bucket has never had versioning enabled).

AWS: Smithy (com.amazonaws.s3#CopyObjectOutput$CopySourceVersionId): "Version ID of the source object that was copied." It is an optional member bound to the `x-amz-copy-source-version-id` header and is only present when the copied source object actually has a version id, i.e. when the source bucket's versioning is Enabled or Suspended. Recorded behavior for an unversioned source bucket: the Task's output object has exactly the members `CopyObjectResult` and `ServerSideEncryption` (and `CopyObjectResult` itself has exactly `ETag`, `LastModified`, `ChecksumCRC32`, `ChecksumType`). The fixed part of this requirement is the member SET; the ETag, checksum and timestamp values are per-run.

Emulator: the Task output object has the members `CopyObjectResult`, `CopySourceVersionId` and `ServerSideEncryption` — a `CopySourceVersionId` is synthesized and returned for a source object in a bucket with no versioning, so the response has a member AWS omits.

Why: a client (or a downstream state, ResultSelector or Choice) that reads the task output to decide whether the source was a versioned object sees a version id that does not exist; code that branches on the presence of `CopySourceVersionId`, or that asserts the exact response member set, takes the versioned-source path against the emulator and the unversioned path against AWS. The same member also appears on the plain S3 CopyObject response, so an SDK caller sees `x-amz-copy-source-version-id` where AWS sends no such header.

Fix: the aws-sdk:s3 integration's CopyObject response projection in the Step Functions SDK-integration task, and/or the S3 CopyObject handler's response serializer that feeds it — `CopySourceVersionId` / `x-amz-copy-source-version-id` must be emitted only when the source object carries a version id, and omitted entirely otherwise.

Related but not covering: open issue 20261217T035410Z-s3-stepfunctions-stepfunctions-the-aws-sdk-s3-copyobject-task-reports concerns the failure `cause` wording and the `CopyObjectResult.LastModified` sub-second rendering of the same task; it says nothing about the response member set, and this check now fails earlier, on the member-set assertion.

Traces: s3__stepfunctions.sdk-s3-copy-object-task-output-is-the-copy-object-response.

## Evidence
Failing check s3__stepfunctions.sdk-s3-copy-object-task-output-is-the-copy-object-response:

  AssertionError: copyObject output keys were ['CopyObjectResult', 'CopySourceVersionId', 'ServerSideEncryption'] (an unversioned bucket returns no VersionId)

Expected (AWS): set(output) == {"CopyObjectResult", "ServerSideEncryption"}.
Actual (emulator): set(output) == {"CopyObjectResult", "CopySourceVersionId", "ServerSideEncryption"}.
The execution itself SUCCEEDED and the TaskSucceeded event's output equals the execution output, so the extra member is in the response projection, not in the task's success/failure handling.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite check s3__stepfunctions.sdk-s3-copy-object-task-output-is-the-copy-object-response.
2. Manually: CreateBucket (no versioning configuration at any point), PutObject key `src.txt` with ChecksumAlgorithm=CRC32.
3. CreateStateMachine with a single Task `{"Type":"Task","Resource":"arn:aws:states:::aws-sdk:s3:copyObject","End":true,"Parameters":{"Bucket":<bucket>,"Key":"dst.txt","CopySource":"<bucket>/src.txt"}}` and a role granting s3:GetObject on the source and s3:PutObject on the destination.
4. StartExecution with input `{}`, wait for SUCCEEDED, and read DescribeExecution `output` (or the TaskSucceeded event output): it contains a `CopySourceVersionId` member; AWS returns only `CopyObjectResult` and `ServerSideEncryption`.
5. Equivalently, call S3 CopyObject directly against the unversioned bucket and inspect the response for `x-amz-copy-source-version-id`.
