Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline__kms.alias-arn-encryption-key-encrypts-artifacts-under-its-target-key codepipeline__kms.default-artifact-store-encrypts-artifacts-under-the-aws-s3-managed-key codepipeline__kms.aws-managed-artifact-key-refuses-deletion-and-disable-rejected codepipeline__kms.job-artifact-credentials-read-the-cmk-encrypted-input-decrypted
Issue-Key: codepipeline__kms.alias-arn-encryption-key-encrypts-artifacts-under-its-target-key|run#41|AssertionError|assert status == "Succeeded", (
Issue-Key: codepipeline__kms.default-artifact-store-encrypts-artifacts-under-the-aws-s3-managed-key|run#33|AssertionError|assert status == "Succeeded", (
Issue-Key: codepipeline__kms.aws-managed-artifact-key-refuses-deletion-and-disable-rejected|run#26|AssertionError|assert head.get("ServerSideEncryption") == "aws:kms", (
Issue-Key: codepipeline__kms.job-artifact-credentials-read-the-cmk-encrypted-input-decrypted|_poll#41|AssertionError|raise AssertionError(f"{what} did not settle within {budget_s:.0f}s; last read {value!r}")
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.kms#TrentService
Issue-Commit: 4994a2068d92ca0f75317aaf1a75d01b67bbb2b3

# codepipeline__kms: 3 causes — GetJobDetails hands job workers no artifactCredentials so every artifact-reading action fails, artifact objects are written with SSE-S3 AES256 instead of aws:kms, and a CMK-encrypted run never settles

> _Note: this issue was identified against the code base at commit `4994a2068d92ca0f75317aaf1a75d01b67bbb2b3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetJobDetails

## Description
Three root causes in the CodePipeline artifact-store encryption path.

Cause 1 of 3 — GetJobDetails' JobData carries no artifactCredentials (nor inputArtifacts/outputArtifacts), so every job worker that touches an artifact fails.
AWS: Smithy: JobData has members actionTypeId, actionConfiguration, pipelineContext, inputArtifacts, outputArtifacts, artifactCredentials (AWSSessionCredentials, @sensitive), continuationToken and encryptionKey. A job worker reads data.artifactCredentials for the STS credentials scoped to the artifact store (and data.encryptionKey for the artifact key) and data.inputArtifacts for the bucket/object key, then reads the artifact and reports success, so the action ends Succeeded.
Emulator: data carries only actionConfiguration (plus actionTypeId and pipelineContext). The worker raises KeyError: 'artifactCredentials', so the action ends Failed with externalExecutionSummary "KeyError: 'artifactCredentials'" and errorDetails {'code': 'JobFailed', 'message': "KeyError: 'artifactCredentials'"}, and the whole execution ends 'Failed' — even though the S3 source action before it succeeded.
Why: no job worker can read or write artifacts, so neither a CMK- nor a default-key-encrypted artifact store can be exercised at all.
Fix: the GetJobDetails handler's JobData projection and the job-state store that must mint per-job artifact credentials and record the artifact locations and encryption key.
Traces: codepipeline__kms.alias-arn-encryption-key-encrypts-artifacts-under-its-target-key, codepipeline__kms.default-artifact-store-encrypts-artifacts-under-the-aws-s3-managed-key

Cause 2 of 3 — artifact objects in the default artifact store are written with SSE-S3, not SSE-KMS.
AWS: a pipeline whose artifactStore declares no encryptionKey still encrypts its artifacts under the AWS-managed aws/s3 KMS key, so HeadObject/GetObject on the artifact reports ServerSideEncryption 'aws:kms' (with the aws/s3 key as SSEKMSKeyId).
Emulator: the artifact object's ServerSideEncryption is 'AES256' — plain SSE-S3, with no KMS key involved.
Why: a client auditing that pipeline artifacts are KMS-encrypted (and that the AWS-managed key cannot be disabled or deleted) sees the wrong encryption class, and no KMS usage is recorded for the artifact write.
Fix: the artifact-store writer — the SSE parameters it puts artifacts with, defaulting to the account's aws/s3 AWS-managed key when the pipeline declares no encryptionKey.
Traces: codepipeline__kms.aws-managed-artifact-key-refuses-deletion-and-disable-rejected

Cause 3 of 3 — an execution over a CMK-encrypted artifact store never reaches a terminal status.
AWS: the execution runs the source action, hands the job worker credentials that can decrypt the CMK-encrypted input, and settles within seconds.
Emulator: recorded behavior only — the last status read is 'InProgress' and the execution never settles inside the budget.
Why: the CMK decryption path is never exercised; a client polling GetPipelineExecution never gets an answer.
Fix: the execution engine's advance loop for the job-handing action (see also cause 1, which this scenario depends on).
Traces: codepipeline__kms.job-artifact-credentials-read-the-cmk-encrypted-input-decrypted

## Evidence
Cause 1: AssertionError: expected the execution to succeed, got 'Failed'; actions: [('Inspect', 'Failed', {'externalExecutionId': '<fn>', 'externalExecutionSummary': "KeyError: 'artifactCredentials'", 'errorDetails': {'code': 'JobFailed', 'message': "KeyError: 'artifactCredentials'"}}), ('Fetch', 'Succeeded', {...})] — on both the alias-ARN CMK pipeline and the default artifact store pipeline.
Cause 2: AssertionError: artifact ServerSideEncryption was 'AES256', expected 'aws:kms'.
Cause 3: AssertionError: the pipeline execution did not settle; last read 'InProgress'.

## Steps to Reproduce
1. Create a pipeline whose artifactStore names a KMS CMK by alias ARN (and a second with no encryptionKey) and whose second stage invokes a job worker that reads jobDetails['data']['artifactCredentials'] — the action fails with KeyError: 'artifactCredentials' (cause 1).
2. For the pipeline with no declared encryptionKey, HeadObject the artifact the source action wrote — ServerSideEncryption is 'AES256' instead of 'aws:kms' (cause 2).
3. Run the CMK-encrypted pipeline and poll GetPipelineExecution — the status stays 'InProgress' (cause 3).
