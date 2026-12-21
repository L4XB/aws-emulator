Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline__lambda.lambda-job-failure-reaches-the-action-and-cannot-be-reversed-rejected
Issue-Key: codepipeline__lambda.lambda-job-failure-reaches-the-action-and-cannot-be-reversed-rejected|_finished#24|AssertionError|raise AssertionError(f"no finished execution of {pipeline} within {budget_s:.0f} s: "
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: e3b9b254ef613686d82454b4adaba7ea4546cf09

# codepipeline__lambda: an S3-source + Lambda-invoke pipeline execution never leaves InProgress, so a reported job failure never reaches the action and the terminated job's success refusal is unreachable

> _Note: this issue was identified against the code base at commit `e3b9b254ef613686d82454b4adaba7ea4546cf09`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPipelineExecutions

## Description
One root cause, grounded in the single failing check of this service heading.

Cause 1 of 1 — a pipeline whose stage holds Invoke/AWS/Lambda actions never advances to a terminal execution status, so nothing downstream of the Lambda job can be observed.

AWS: Smithy: ListPipelineExecutions -> PipelineExecutionSummaryList, whose status member targets PipelineExecutionStatus with values [Cancelled, InProgress, Stopped, Stopping, Succeeded, Superseded, Failed]. A pipeline created with CreatePipeline starts an execution immediately (trigger.triggerType CreatePipeline); it runs the S3 source action, records sourceRevisions for the source, hands each Invoke/AWS/Lambda action its job to the configured function, and leaves InProgress for a terminal status. When one Lambda action's worker reports PutJobFailureResult with failureDetails {type: JobFailed, message: <note>}, the execution ends Failed, GetPipelineState's stageStates[].actionStates[].latestExecution for that action reads status Failed with errorDetails.code == the reported failure type ("JobFailed") and errorDetails.message == the message the worker reported verbatim (Smithy: ErrorDetails {code, message}; ActionExecution.errorDetails). The sibling action that reported PutJobSuccessResult(outputVariables=...) is listed Succeeded by ListActionExecutions with output.outputVariables holding exactly the reported map. A later PutJobSuccessResult for the already-terminated job is refused HTTP 400 InvalidJobStateException (Smithy: PutJobSuccessResult errors InvalidJobStateException, JobNotFoundException, OutputVariablesSizeExceededException, ValidationException; httpError 400) with the message "Job with id <jobId> has already terminated" — fixed text "Job with id " ... " has already terminated" around the jobId taken from the request — and the refused report moves nothing (the action stays Failed).

Emulator: recorded behavior only — the execution created with the pipeline stays status 'InProgress' for the whole budget; every read of ListPipelineExecutions returns the same single summary and nothing advances. The check's first assertion never passes: "no finished execution of <pipeline> within <budget> s: ['InProgress']". Because the execution never settles, none of the behavior that follows is reachable: the reported JobFailed errorDetails never appear on the action, the succeeding action's outputVariables are never recorded, and the InvalidJobStateException refusal for a terminated job is never exercised.

Why: a client that creates a pipeline with a Lambda invoke action and polls ListPipelineExecutions / GetPipelineExecution for completion hangs forever. A Lambda job worker's reported failure or success is invisible to the pipeline, so no CI/CD flow built on an Invoke/AWS/Lambda action can be driven to a verdict, and least-privilege/terminal-job behavior around PutJobSuccessResult cannot be observed at all.

Fix: the execution engine's action scheduling/advance loop for Invoke/AWS/Lambda actions (job dispatch to the function and settlement of the execution on the worker's PutJobFailureResult / PutJobSuccessResult), plus the source-revision recording on the S3 source action; and, once executions settle, the action-state projection of errorDetails and the PutJobSuccessResult handler's terminated-job refusal.

Related (does NOT cover this): open issue 20261216T210933Z-codepipeline-job-worker-plane-7-causes-getjobdetails-drops.md describes the same stuck-execution symptom as its cause 6, but it is filed under the 'codepipeline' service heading and its replay key set does not carry this check, so this check is not covered by it.

Traces: codepipeline__lambda.lambda-job-failure-reaches-the-action-and-cannot-be-reversed-rejected

## Evidence
Expected: ListPipelineExecutions' newest summary for the pipeline leaves 'InProgress' and reads 'Failed' (one Lambda action reported PutJobFailureResult); GetPipelineState's 'Trip' action latestExecution.status == 'Failed' with errorDetails.code == 'JobFailed' and errorDetails.message == the JSON note the worker reported; ListActionExecutions lists 'Echo' as 'Succeeded' with output.outputVariables == the reported map; PutJobSuccessResult on the terminated job is refused HTTP 400 InvalidJobStateException "Job with id <jobId> has already terminated".

Actual (replay): AssertionError at check line 263 -> _finished() line 195: "no finished execution of sim2real-xsvc-cpjob-4e03b16ae479 within -32 s: ['InProgress']". The only execution summary ever returned is status 'InProgress'; no action advances, so every later assertion in the check is unreachable. (The pipeline name, the -32 s residual budget and the bucket/function names are per-run values, not requirements.)

## Steps to Reproduce
1. Create a versioned S3 bucket and put a zip at key 'feed/input.zip'.
2. Create an IAM role for lambda.amazonaws.com allowing codepipeline:PutJobSuccessResult and codepipeline:PutJobFailureResult, and a python3.12 function that reads event['CodePipeline.job'], and calls PutJobFailureResult(jobId, failureDetails={'type':'JobFailed','message':<json note>}) when UserParameters starts with 'fail:' or PutJobSuccessResult(jobId, outputVariables={...}) otherwise.
3. Create an IAM role for codepipeline.amazonaws.com allowing the bucket's s3 reads/writes and lambda:InvokeFunction.
4. CreatePipeline with stage 'Ingest' = one Source/AWS/S3 action (PollForSourceChanges false) producing artifact 'Feed', and stage 'Work' = two Invoke/AWS/Lambda actions on that function, one with UserParameters 'pass-<n>' and one with 'fail:halted-<n>', both taking inputArtifacts [{'name':'Feed'}].
5. Poll ListPipelineExecutions(pipelineName=<pipeline>) — the newest summary stays status 'InProgress' indefinitely instead of reaching 'Failed'.
6. Consequently GetPipelineState shows no terminal action state for 'Trip'/'Echo', and PutJobSuccessResult(jobId=<the failed job's id>) can never be exercised against a terminated job.
