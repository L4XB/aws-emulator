Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-runtime.async-invoke-output-retention-window
Issue-Shape-Id: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Key: bedrock-runtime.async-invoke-output-retention-window|run#10|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Trace-Services: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Commit: 8badeaf7b5499c746d6c5b8d104305bc1fa11266

# bedrock-runtime async invoke never settles Completed: the retention-window check burns its whole budget polling GetAsyncInvoke

> _Note: this issue was identified against the code base at commit `8badeaf7b5499c746d6c5b8d104305bc1fa11266`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAsyncInvoke

## Description
Cause 1 of 1: an accepted async invoke never becomes observable in a terminal state, so a client that polls GetAsyncInvoke the way AWS documents can never leave its loop and no post-completion behaviour (a stable s3Uri, a persisting S3 artifact) is ever reachable. Failing check id: bedrock-runtime.async-invoke-output-retention-window.

AWS: Smithy (com-amazonaws-bedrockruntime-amazonbedrockfrontendservice) models StartAsyncInvoke POST /async-invoke -> 200 with a required invocationArn, and GetAsyncInvoke GET /async-invoke/{invocationArn} -> 200 with required members invocationArn, modelArn, status (enum AsyncInvokeStatus: InProgress | Completed | Failed), submitTime and outputDataConfig, plus optional lastModifiedTime/endTime/failureMessage. A job that AWS accepts therefore leaves InProgress for a terminal status in bounded time; for a short video generation (luma.ray-v2:0, 5s/540p) that terminal status is Completed, GetAsyncInvoke keeps answering 200 with status=Completed and the SAME outputDataConfig.s3OutputDataConfig.s3Uri, and the generated artifact stays listable under that prefix in the caller's bucket. Retention past completion is not documented, so the check asserts only a lower bound: the record and its artifact must still be there while it is re-read. Recorded behavior only for the duration of a real run.

Emulator: the check never gets a verdict — it is killed with 'Check timed out after 60.0s' while still inside the poll/observe loop. StartAsyncInvoke is accepted (no ClientError is raised, unlike the sibling async-invoke checks that error out on request validation), but GetAsyncInvoke keeps answering a non-terminal status, so _poll_async_invoke (15 s interval, 900 s budget) never returns a record whose status is Completed and the whole observation window, the s3Uri stability assertion and the artifact-presence assertion are never reached. Nothing in the emulator ever advances the job past acceptance.

Why: every client of asynchronous Bedrock inference is a poller. A job that is accepted with an invocationArn and then never reaches Completed or Failed makes the entire async-invoke surface a trap: the caller loops until its own timeout, never learns an outcome, and never finds the output object its outputDataConfig named. There is no error to handle and no terminal status to branch on, so a correct client hangs rather than fails.

Fix: the async-invoke job state in the bedrock-runtime crate and the GetAsyncInvoke handler that reads it — the accepted job must progress to a terminal AsyncInvokeStatus (Completed for a servable model) with endTime/lastModifiedTime set, keeping outputDataConfig.s3OutputDataConfig.s3Uri byte-identical to what GetAsyncInvoke first reported, and the model-output artifact must be written under that s3Uri prefix in the caller's bucket and stay there while the record resolves.

Related, not covering this: the open issue 20261024T094806Z-bedrock-runtime-async-invoke-startasyncinvoke-over-validates-modelinput.md owns the sibling async-invoke checks (its failures are request-validation refusals on StartAsyncInvoke) and the suite does not list this check as owned by it. The fixed issues 20261117T152204Z-bedrock-runtime-async-invoke-an-accepted-job-never.md and 20261210T174143Z-bedrock-runtime-an-accepted-async-invoke-is-never.md describe the same shape of defect; this check still does not reach a terminal status, so whatever they changed does not make an accepted job settle.

Traces: bedrock-runtime.async-invoke-output-retention-window (mismatch, 'Check timed out after 60.0s').

## Evidence
Expected (AWS): StartAsyncInvoke(modelId='luma.ray-v2:0', modelInput={prompt, aspect_ratio, loop, duration, resolution}, outputDataConfig={s3OutputDataConfig:{s3Uri:'s3://<bucket>/'}}) returns 200 + invocationArn; GetAsyncInvoke(invocationArn) then returns 200 with status transitioning InProgress -> Completed, outputDataConfig.s3OutputDataConfig.s3Uri unchanged on every subsequent read, and ListObjectsV2 under that prefix returning at least one object with Size > 0 for the whole observation window.

Actual (emulator): the check is terminated by its budget — 'Check timed out after 60.0s' — inside _poll_async_invoke / the re-read loop, i.e. GetAsyncInvoke keeps reporting a non-terminal status and no record ever satisfies final['status'] == 'Completed'. Consequently neither the s3Uri-stability assertion nor _object_exists_under_prefix is ever evaluated: no output artifact is observed in the output bucket at all.

## Steps to Reproduce
1. Create an S3 bucket in the emulator's region (CreateBucketConfiguration.LocationConstraint when region != us-east-1).
2. StartAsyncInvoke(modelId='luma.ray-v2:0', modelInput={'prompt': 'Closeup of a cute old steampunk robot. Camera zoom in.', 'aspect_ratio': '16:9', 'loop': False, 'duration': '5s', 'resolution': '540p'}, outputDataConfig={'s3OutputDataConfig': {'s3Uri': 's3://<bucket>/'}}) and keep the returned invocationArn.
3. Poll GetAsyncInvoke(invocationArn=<arn>) every 15 s: observe that status never leaves its non-terminal value, so no Completed record is ever returned.
4. Expected: the status reaches Completed, every later GetAsyncInvoke returns the same s3Uri, and ListObjectsV2(Bucket=<bucket>, Prefix=<s3Uri suffix>) lists a non-empty object for the whole re-read window.
5. Replay: bedrock-runtime.async-invoke-output-retention-window.
