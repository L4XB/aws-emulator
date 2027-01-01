Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: gamelift__s3.request-upload-credentials-after-upload-ready-rejected
Issue-Key: gamelift__s3.request-upload-credentials-after-upload-ready-rejected|run#21|AssertionError|assert got == want, f"credentials for a READY build: expected {want!r}, got {got!r}"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.gamelift#GameLift com.amazonaws.s3#AmazonS3
Issue-Commit: 5b3f3c3268bc68ff6b2f661fcfe51a370bdef907

# gamelift__s3: the RequestUploadCredentials refusal for a build already in READY status collapses the double space before 'Please create a new Build.'

> _Note: this issue was identified against the code base at commit `5b3f3c3268bc68ff6b2f661fcfe51a370bdef907`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RequestUploadCredentials

## Description
Cause 1 of 1: RequestUploadCredentials on a build whose status is already READY is refused with the right status and error code but with the wrong message text.
AWS: Smithy: RequestUploadCredentials input BuildId -> BuildIdOrArn (@length 1..512, pattern ^(build-\S+|arn:.*:build\/build-\S+)$); modeled errors InternalServiceException (500), InvalidRequestException (400), NotFoundException (400), UnauthorizedException (400). The model does not state the message text, so: recorded behavior only — AWS refuses the call with HTTP 400, Error.Code 'InvalidRequestException' and Error.Message 'Cannot replace binary for <build-id> since it is already in READY status.  Please create a new Build.' In that message the only variable part is <build-id>, taken from the request's BuildId; everything else is fixed text, including the TWO spaces that separate the sentence 'Cannot replace binary for <build-id> since it is already in READY status.' from the sentence 'Please create a new Build.'
Emulator: answers the same status and the same code, but emits a single space between the two sentences: 'Cannot replace binary for <build-id> since it is already in READY status. Please create a new Build.'
Why: the message is a requirement of the error class, not decoration. A client, test or log-assertion that matches the refusal sentence — the normal way to distinguish 'this build is already READY, mint a new one' from the other InvalidRequestException causes of this operation, since the code alone does not separate them — does not match, so the build-replacement path is never recognised and the caller surfaces an unclassified failure.
Fix: the RequestUploadCredentials handler's build-status gate (the branch that refuses a build in READY status) — the refusal message literal must carry the two-space sentence separator AWS words it with, with only the build id interpolated from the request.
Traces: gamelift__s3.request-upload-credentials-after-upload-ready-rejected.

## Evidence
Check gamelift__s3.request-upload-credentials-after-upload-ready-rejected: after the build reached READY, RequestUploadCredentials(BuildId=<build id>) was expected to answer ('InvalidRequestException', 'Cannot replace binary for <build id> since it is already in READY status.  Please create a new Build.') — two spaces after the first full stop — and the emulator answered ('InvalidRequestException', 'Cannot replace binary for <build id> since it is already in READY status. Please create a new Build.') — one space. Status and error code match; only the message differs. The build id in the recorded run ('build-300bfb44-679b-1d03-b50b-6bfe5b32bc20') is that run's value and fills the template; the fixed text and the two-space separator are the requirement.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1).
2. Run check gamelift__s3.request-upload-credentials-after-upload-ready-rejected. Manually: CreateBuild, upload the build binary to the returned S3 StorageLocation and wait until DescribeBuild reports Status 'READY'; then call RequestUploadCredentials(BuildId=<that build id>).
3. Inspect Error.Code and Error.Message of the 400: expect 'InvalidRequestException' with '...already in READY status.<two spaces>Please create a new Build.'; observe the single-space form.
