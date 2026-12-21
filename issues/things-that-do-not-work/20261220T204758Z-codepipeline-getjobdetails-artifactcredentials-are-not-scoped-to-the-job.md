Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline.get-job-details-artifact-credentials-read-only-the-input-artifact
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline.get-job-details-artifact-credentials-read-only-the-input-artifact|_refused#44|AssertionError|raise AssertionError(f"expected a refusal, the call returned {got!r}")
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: 80e4d6f2a56b66d9e04bd3310752b82eda61a636

# GetJobDetails artifactCredentials are not scoped to the job's input artifact — they read any object in the artifact bucket instead of being refused AccessDenied

> _Note: this issue was identified against the code base at commit `80e4d6f2a56b66d9e04bd3310752b82eda61a636`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetJobDetails

## Description
Cause 1 of 1: the session credentials GetJobDetails hands a job worker are unscoped, so they grant read access to objects in the artifact bucket that are not the job's input artifact.

Failing check ids: codepipeline.get-job-details-artifact-credentials-read-only-the-input-artifact

AWS: Smithy: GetJobDetails -> JobDetails.data : JobData, member artifactCredentials : AWSSessionCredentials (@sensitive; required members accessKeyId, secretAccessKey, sessionToken). The shape's own documentation states these are "temporary credentials that are issued by Amazon Web Services Secure Token Service (STS). They can be used to access input and output artifacts in the S3 bucket used to store artifacts" — i.e. the STS session is minted with a session policy that permits s3:GetObject/s3:PutObject only on the artifact objects of that job (data.inputArtifacts[*].location.s3Location and data.outputArtifacts[*].location.s3Location, per S3ArtifactLocation {bucketName, objectKey}). Any other object in the same artifact bucket is outside that session policy, so S3 refuses the read: HTTP 403, error code AccessDenied, with a session-policy refusal message whose fixed frame is "User: " ... " because no session policy allows the s3:GetObject action" and whose variable middle is the assumed-session principal ARN and the requested object's ARN, both taken from the signing session and the request. The recorded run confirms this: reading the pipeline's own S3 source object (the key named by the Source action's S3ObjectKey configuration, which is NOT the copied input-artifact key) with the job's credentials is refused with that code and that message frame.

Emulator: the same GetObject on the source key with the very same artifactCredentials returns HTTP 200 and the object's bytes (ResponseMetadata.HTTPStatusCode 200, ContentLength 160, a ChecksumCRC32/VersionId/ETag and a readable Body), so no refusal ever happens. The earlier steps of the check pass — artifactCredentials are present with all three members, and the input-artifact key reads correctly, including on a repeated GetJobDetails — so the defect is purely that the minted session carries no session policy: it behaves as the caller's full-access credentials over the whole artifact bucket.

Note: the open issue 20261216T210933Z-codepipeline-job-worker-plane-7-causes-getjobdetails-drops.md lists this check under its Cause 1 (artifactCredentials absent from JobData -> KeyError). That cause no longer reproduces — the credentials are now served and the artifact read succeeds — and the replay report does not mark this check as owned, because it now fails at a different point: the scoping assertion. Scoping is a distinct root cause from presence and needs its own fix.

Why: a job worker's credentials are supposed to be a least-privilege capability for exactly one artifact. A client (or a security control, or a test asserting least privilege) that relies on AWS refusing anything outside the artifact sees every such read succeed: the emulator cannot reproduce the containment boundary at all, and any scenario that proves a worker cannot reach other tenants' or other stages' objects in the shared artifact store passes vacuously while being false.

Fix: the credential-minting path behind the GetJobDetails handler's JobData.artifactCredentials projection (and the job-state store that records which artifact objects a job may touch) must attach a session policy restricting the issued session to that job's input/output artifact object keys, and the S3 request-authorization path must evaluate that session policy and render the AccessDenied session-policy refusal for an object outside it.

Traces: codepipeline.get-job-details-artifact-credentials-read-only-the-input-artifact

## Evidence
Expected (AWS, and the recording): s3:GetObject on the pipeline's source object (the Source action's S3ObjectKey, distinct from the copied input-artifact key) using jobDetails.data.artifactCredentials is refused — HTTP 403, Error.Code "AccessDenied", Error.Message matching the frame "User: <assumed session principal ARN> is not authorized to perform: s3:GetObject on resource: <object ARN> because no session policy allows the s3:GetObject action" (fixed text: the "User: " prefix and the " because no session policy allows the s3:GetObject action" suffix; variable: the session principal ARN from the signing session and the object ARN from the request).

Actual (emulator): the call succeeded. AssertionError: expected a refusal, the call returned {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'AcceptRanges': 'bytes', 'ContentLength': 160, 'ETag': '"..."', 'ChecksumCRC32': '...', 'VersionId': '...', 'ContentType': 'binary/octet-stream', 'ServerSideEncryption': 'AES256', 'Body': <StreamingChecksumBody>} (raised at check_codepipeline_get_job_details_artifact_credentials_read_only_the_input_artifact.py line 279 via _refused, line 45). The per-run values above (byte count, etag, version id, request id) are environment-specific; the requirement is the 403/AccessDenied refusal and its message frame.

The preceding assertions in the same check passed: artifactCredentials carried accessKeyId, secretAccessKey and sessionToken; GetObject on where['objectKey'] (the input artifact) returned the archive bytes; a repeated GetJobDetails returned the same s3Location and credentials that read it again. Only the scoping boundary diverges.

## Steps to Reproduce
1. Create a versioned S3 bucket and put a zip archive at a source key (e.g. "drop/payload.zip").
2. Create a Lambda job-worker function and the pipeline/function roles.
3. CreatePipeline for a V2 pipeline whose Source stage is an S3 source action (S3Bucket=<bucket>, S3ObjectKey="drop/payload.zip", PollForSourceChanges=false) producing output artifact "Payload", and whose second stage holds an Invoke/AWS/Lambda action consuming input artifact "Payload".
4. Wait for the Lambda action's job to be dispatched and capture its jobId.
5. Call GetJobDetails(jobId=<jobId>) and read jobDetails.data.artifactCredentials and jobDetails.data.inputArtifacts[0].location.s3Location.
6. Build an S3 client from those three credential fields and GetObject(Bucket=<bucket>, Key=<inputArtifacts[0].location.s3Location.objectKey>) — this succeeds on AWS and on the emulator.
7. With the SAME client, GetObject(Bucket=<bucket>, Key="drop/payload.zip") (the source object, outside the job's artifact). AWS refuses with HTTP 403 AccessDenied and the "...because no session policy allows the s3:GetObject action" message; the emulator returns HTTP 200 with the object's bytes.
