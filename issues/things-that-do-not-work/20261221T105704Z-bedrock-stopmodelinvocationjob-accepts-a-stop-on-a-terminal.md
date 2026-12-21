Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.stop-completed-batch-inference-job-rejected
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock.stop-completed-batch-inference-job-rejected|_refusal#16|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: a59b6a9b6aaf2ed838ea7b7c4726d10195f110da

# bedrock StopModelInvocationJob accepts a stop on a terminal (Completed) batch inference job instead of refusing it with ValidationException

> _Note: this issue was identified against the code base at commit `a59b6a9b6aaf2ed838ea7b7c4726d10195f110da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopModelInvocationJob

## Description
Cause 1 of 1: StopModelInvocationJob is unguarded against the job's terminal status — the emulator accepts a stop on a batch inference job that already reached a final state (Completed, and by the same code path PartiallyCompleted / Failed / Stopped / Expired) and answers 200 with an empty body, where AWS refuses the call.

AWS: Smithy (services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json) models StopModelInvocationJob as POST /model-invocation-job/{jobIdentifier}/stop with an empty output and the client errors AccessDeniedException(403), ConflictException(400), ResourceNotFoundException(404), ThrottlingException(429) and ValidationException(400). Stopping a job that is no longer running is a precondition failure, and the recorded behavior shows AWS refuses it with HTTP 400, error code `ValidationException`, and a message of the fixed form:

    Job with ARN <jobArn> is not in a stoppable state. State was: <status>

In that message `Job with ARN ` and ` is not in a stoppable state. State was: ` are the fixed text; `<jobArn>` is the model-invocation-job ARN the caller passed (it contains the 12-character job id) and `<status>` is the job's current status read from the emulator's own state (`Completed` for this check). Neither value is part of the template — do not hard-code the id or the status from any one run.

Emulator: the stop is accepted. The replay records `{'ResponseMetadata': {... 'HTTPStatusCode': 200, 'content-length': '2' ...}}`, i.e. HTTP 200 with the empty JSON body `{}`, with no error code and no message at all, for a job that GetModelInvocationJob had just reported as `Completed` and whose output object `out/<jobId>/records.jsonl.out` was already written.

Why: a client cannot tell a stoppable job from a finished one. Code that calls StopModelInvocationJob to cancel work and branches on the ValidationException ("already finished, nothing to cancel") versus a successful stop will take the wrong branch everywhere: it reports a completed job as newly stopped, suppresses its own completion handling, and never surfaces the precondition failure that AWS reports. Retry/cleanup helpers that stop-then-wait-for-terminal also lose the only signal that distinguishes a no-op from a real cancellation.

Fix: the StopModelInvocationJob handler in the bedrock control-plane service (services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/src/ops/stop_model_invocation_job.rs) must read the stored job's status before mutating it and, when that status is one of the terminal statuses (Completed, PartiallyCompleted, Failed, Stopped, Expired), return ValidationException (HTTP 400) with the message template above rather than falling through to the success path; the job and its written output must stay unchanged. The terminal-status set belongs with the job state that GetModelInvocationJob already reports.

Traces: bedrock.stop-completed-batch-inference-job-rejected — the check creates a 100-record batch job, waits for it to reach Completed, confirms the output object was written, then calls stop_model_invocation_job(jobIdentifier=<jobArn>) and asserts a ValidationException with that message; the call returned 200/{} instead. No open issue covers this: the neighbouring stop checks in this suite are owned elsewhere (bedrock.stop-model-invocation-job-bare-job-id-rejected and bedrock.stop-already-stopped-prompt-optimization-job-rejected are both OWNED by 20261216T195316Z-bedrock-client-token-idempotency-duplicate-name-conflicts-and.md), and neither carries this terminal-state guard for StopModelInvocationJob.

## Evidence
Check: bedrock.stop-completed-batch-inference-job-rejected (verdict: mismatch)

Expected (AWS): HTTP 400, Error.Code = "ValidationException", Error.Message = "Job with ARN <jobArn> is not in a stoppable state. State was: Completed" (fixed text as shown; <jobArn> from the request, the status from the job's state). Afterwards GetModelInvocationJob still reports status "Completed" and the S3 output listing is unchanged.

Actual (emulator): HTTP 200 with an empty body and no error:
  AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'RequestId': '...', 'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '2', ...}, 'RetryAttempts': 0}}
  at check_bedrock_stop_completed_batch_inference_job_rejected.py line 181:
    code, message = _refusal(lambda: bedrock.stop_model_invocation_job(jobIdentifier=job_arn))

The preceding assertions in the same check passed, so the job genuinely reached Completed and wrote out/<jobId>/records.jsonl.out before the stop was issued — the divergence is confined to the stop's precondition check.

Smithy: StopModelInvocationJob input jobIdentifier @required @length(max 1011) @pattern ^((arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:model-invocation-job/)?[a-z0-9]{12})$; output empty; errors AccessDeniedException(403), ConflictException(400), InternalServerException(500), ResourceNotFoundException(404), ThrottlingException(429), ValidationException(400).

## Steps to Reproduce
1. Create an S3 bucket and upload a 100-line JSONL input at in/records.jsonl with records of the form {"recordId": "R00000", "modelInput": {"inputText": "...", "dimensions": 256}}.
2. Create an IAM role trusted by bedrock.amazonaws.com with read/write on that bucket.
3. bedrock.create_model_invocation_job(jobName=<name>, roleArn=<role>, modelId="amazon.titan-embed-text-v2:0", inputDataConfig={"s3InputDataConfig": {"s3Uri": "s3://<bucket>/in/records.jsonl"}}, outputDataConfig={"s3OutputDataConfig": {"s3Uri": "s3://<bucket>/out/"}}) and note jobArn.
4. Poll bedrock.get_model_invocation_job(jobIdentifier=jobArn) until status == "Completed".
5. bedrock.stop_model_invocation_job(jobIdentifier=jobArn).
   Expected: ClientError with HTTP 400, code ValidationException, message "Job with ARN <jobArn> is not in a stoppable state. State was: Completed".
   Actual: HTTP 200 with an empty body; no exception is raised.
6. Repeat step 5 with a job left in Failed / Stopped / Expired — the same unguarded accept is expected from the same code path.
