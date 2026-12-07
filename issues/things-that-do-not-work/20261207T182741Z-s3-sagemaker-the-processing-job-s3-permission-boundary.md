Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__sagemaker.sagemaker-processing-job-missing-s3-list-permission-negative
Issue-Key: s3__sagemaker.sagemaker-processing-job-missing-s3-list-permission-negative|_create_processing_job_with_retry#11|Timeout|time.sleep(5)
Issue-Commit: 4ad51879d023d409424dc997cc31f008049677ee

# s3__sagemaker: the processing-job S3 permission-boundary check reaches no verdict — CreateProcessingJob's missing-s3:ListBucket refusal and the positive-control job are both unobserved at the 60 s cap

> _Note: this issue was identified against the code base at commit `4ad51879d023d409424dc997cc31f008049677ee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProcessingJob

## Description
This issue carries 1 root cause.

Cause 1 of 1: the processing-job permission-boundary flow never settles, so neither the synchronous refusal of a role without s3:ListBucket nor the completion of the otherwise identical authorized job is ever produced. Failing check id for this cause: s3__sagemaker.sagemaker-processing-job-missing-s3-list-permission-negative. The open issues 20261024T160943Z-sagemaker-runs-no-job-work-processing-pipeline-step.md and 20261126T213548Z-s3-sagemaker-2-net-new-causes-a-bin.md describe neighbouring processing-job execution gaps but do not carry this check's replay key, so this check is uncovered; close it together with them.

AWS: Smithy com.amazonaws.sagemaker#CreateProcessingJob models ValidationException among its errors. Recorded behavior: when an S3Prefix input channel's prefix cannot be enumerated with the supplied RoleArn, CreateProcessingJob is refused SYNCHRONOUSLY with error code ValidationException and the message 'No S3 objects found under S3 URL "s3://<input bucket>/<prefix>/" given in input data source. Please ensure that the bucket exists in the selected region (<region>), that objects exist under that S3 prefix, and that the role "<RoleArn>" has "s3:ListBucket" permissions on bucket "<input bucket>". Error message from S3: User: <assumed-role arn> is not authorized to perform: s3:ListBucket on resource: "arn:aws:s3:::<input bucket>" because no identity-based policy allows the s3:ListBucket action' — the sentences are fixed text and the bucket, prefix, region, role ARN and assumed-role ARN are taken from the request and the caller's identity, never from one recording — and no output object is written. An otherwise identical role that also grants s3:ListBucket on the input bucket is accepted and the job reaches ProcessingJobStatus 'Completed', with the declared output object present in the output bucket holding the input bytes.

Emulator: the check is cut off with "Check timed out after 60.0s" and reaches no assertion. It launches the positive-control job first and then the negative one, so the budget is consumed waiting for a processing job to reach a terminal ProcessingJobStatus (the check's own poll allows up to 900 s, with the harness capping it at 60 s); the emulator's status, error code and message for the unauthorized-role CreateProcessingJob, the terminal status of the authorized job, and whether the output object is written are all unknown.

Why: the S3Prefix enumeration check is how SageMaker tells a caller its processing role is mis-scoped, before any compute is charged. A client gets neither that ValidationException nor a Completed job, so it cannot distinguish 'role lacks s3:ListBucket' from 'job is still running' from 'job failed', and nothing proves the refused job leaves the output prefix empty.

Fix: the SageMaker processing-job plane — CreateProcessingJob's synchronous validation of each S3Prefix input channel against the supplied RoleArn (returning the modeled ValidationException with AWS's wording when the prefix cannot be listed) and the job executor/state that must drive an accepted job to a terminal ProcessingJobStatus promptly and deliver its declared output object, so that DescribeProcessingJob settles instead of staying InProgress.

Traces: s3__sagemaker.sagemaker-processing-job-missing-s3-list-permission-negative (killed at the 60 s per-check cap before its first assertion).

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service heading s3__sagemaker — this check is not marked ALREADY FILED and not marked OWNED by any open issue.

[mismatch] s3__sagemaker.sagemaker-processing-job-missing-s3-list-permission-negative
  Error: Check timed out after 60.0s
  Check intent: "CreateProcessingJob refuses a role with s3:GetObject but no s3:ListBucket on its S3Prefix input and produces no output, while an otherwise identical role with s3:ListBucket succeeds."
  Expected (AWS):
    - negative: CreateProcessingJob with a role granting only s3:GetObject on the input bucket -> ('ValidationException', 'No S3 objects found under S3 URL "s3://<bucket_in_neg>/input/" given in input data source. Please ensure that the bucket exists in the selected region (<region>), that objects exist under that S3 prefix, and that the role "<role_neg>" has "s3:ListBucket" permissions on bucket "<bucket_in_neg>". Error message from S3: User: ... is not authorized to perform: s3:ListBucket on resource: "arn:aws:s3:::<bucket_in_neg>" because no identity-based policy allows the s3:ListBucket action'), and no object under 'output/' in the negative output bucket.
    - positive control: the same job with a role that also grants s3:ListBucket -> DescribeProcessingJob reports ProcessingJobStatus 'Completed' and 'output/data.txt' in the output bucket holds the input bytes.
  Actual (emulator): no verdict — killed at the 60 s per-check cap while polling for a terminal ProcessingJobStatus, so no status/code/message was observed for either job.

Related open issues on neighbouring processing-job gaps (they do not carry this check's replay key): 20261024T160943Z-sagemaker-runs-no-job-work-processing-pipeline-step.md, 20261126T213548Z-s3-sagemaker-2-net-new-causes-a-bin.md.

## Steps to Reproduce
1. git clone the mockforge-aws-emulator repo and boot the emulator built from that checkout.
2. Create an input and an output S3 bucket, PutObject 'input/data.txt', and create two processing roles: one granting s3:GetObject + s3:ListBucket + s3:PutObject, one granting s3:GetObject + s3:PutObject but NOT s3:ListBucket on the input bucket.
3. Call sagemaker CreateProcessingJob with the ListBucket-less role and an S3Prefix input channel on 's3://<input bucket>/input/'. AWS refuses it synchronously with ValidationException and the 'No S3 objects found under S3 URL ... "s3:ListBucket" permissions on bucket ...' message, and writes nothing under 'output/'.
4. Call CreateProcessingJob with the ListBucket-granting role: AWS runs it to ProcessingJobStatus 'Completed' and writes 'output/data.txt' holding the input bytes.
5. Against the emulator, the check never reaches either assertion and is killed at 60 s.
6. Re-replay s3__sagemaker.sagemaker-processing-job-missing-s3-list-permission-negative; it must pass before closing.
