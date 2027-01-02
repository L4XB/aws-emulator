Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: personalize__s3.batch-segment-job-output-path-over-256-chars-rejected
Issue-Key: personalize__s3.batch-segment-job-output-path-over-256-chars-rejected|run#34|AssertionError|assert refused == (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize com.amazonaws.s3#AmazonS3
Issue-Commit: 5ccd4fcfcd3ee58c4e64a98d7b940ad659ab5434

# Personalize CreateBatchSegmentJob length refusal quotes the rejected path instead of naming only the member

> _Note: this issue was identified against the code base at commit `5ccd4fcfcd3ee58c4e64a98d7b940ad659ab5434`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBatchSegmentJob

## Description
Cause 1 of 1: the ValidationException raised for an over-long jobOutput.s3DataDestination.path renders the offending value inside the message, where AWS names only the member path.

AWS: Smithy: com.amazonaws.personalize#S3DataConfig member `path` is @required with @length {min:0, max:256} and @pattern "^(s3|http|https)://.+$"; BatchSegmentJobOutput.s3DataDestination targets S3DataConfig. A CreateBatchSegmentJob whose jobOutput.s3DataDestination.path is 257 characters is refused with HTTP 400, error code ValidationException and the message `1 validation error detected: Value at 'jobOutput.s3DataDestination.path' failed to satisfy constraint: Member must have length less than or equal to 256`. Fixed text: "1 validation error detected: Value at '", "' failed to satisfy constraint: Member must have length less than or equal to ". Variable parts: the member path taken from the request's shape location (here jobOutput.s3DataDestination.path) and the limit taken from the member's @length max (256). The rejected value itself is NOT part of the message for this member. The 256-character control path passes validation and stops at the solution-version lookup with ResourceNotFoundException "The given solution does not exist: <solutionVersionArn>", which the emulator already gets right.

Emulator: the same request is refused with the right status and the right code (ValidationException), but the message is `1 validation error detected: Value 's3://<bucket>/segments/output/ppppp…' at 'jobOutput.s3DataDestination.path' failed to satisfy constraint: Member must have length less than or equal to 256` — it interpolates the rejected value after "Value" (and appends its own "... [257 bytes]" elision marker), so the sentence never matches AWS's.

Why: a client or test that matches on the refusal sentence (and any log scrape or error-classification rule keyed on it) sees a message AWS never emits; the emulator additionally echoes a caller-supplied path of unbounded length back into an error body, which AWS deliberately does not do for this member.

Fix: the constraint-violation message renderer used by CreateBatchSegmentJob's input validation in the personalize service (the @length check on S3DataConfig.path) — it must emit "Value at '<member path>'" for this member rather than "Value '<value>' at '<member path>'", with the limit taken from the member's modeled @length max.

Traces: personalize__s3.batch-segment-job-output-path-over-256-chars-rejected.

## Evidence
Check personalize__s3.batch-segment-job-output-path-over-256-chars-rejected asserts the refusal tuple for a 257-character path.
Expected (code, message): ('ValidationException', "1 validation error detected: Value at 'jobOutput.s3DataDestination.path' failed to satisfy constraint: Member must have length less than or equal to 256")
Actual (code, message): ('ValidationException', "1 validation error detected: Value 's3://sim2real-xsvc-pzseg-len-<suffix>/segments/output/pppp…ppp... [257 bytes]' at 'jobOutput.s3DataDestination.path' failed to satisfy constraint: Member must have length less than or equal to 256")
The bucket name and the 'p' padding are per-run values; the divergence is the structural insertion of "'<value>' " between "Value" and "at", plus the synthetic "... [257 bytes]" elision marker.
Status code and error code match AWS (400 / ValidationException); only the message text diverges.

## Steps to Reproduce
1. Create a bucket and an IAM role Personalize can assume, as the check does (the role and bucket policy only need to exist; no solution is trained).
2. Build an output path of exactly 257 characters of the form s3://<bucket>/segments/output/<padding>/ .
3. Call personalize CreateBatchSegmentJob with jobName, a solutionVersionArn that does not exist, roleArn, jobInput={"s3DataSource":{"path":"s3://<bucket>/segments/input/items.json"}} and jobOutput={"s3DataDestination":{"path":<the 257-character path>}}.
4. Observe the ValidationException message: it contains "Value '<the path>' at 'jobOutput.s3DataDestination.path'" instead of AWS's "Value at 'jobOutput.s3DataDestination.path'".
5. Control: repeat with a 256-character path and observe ResourceNotFoundException "The given solution does not exist: <arn>" (this already matches AWS).
