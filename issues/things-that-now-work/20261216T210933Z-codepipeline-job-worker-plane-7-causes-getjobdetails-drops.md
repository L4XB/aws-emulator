Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline.get-job-details-artifact-credentials-read-only-the-input-artifact codepipeline.lambda-job-event-omits-the-action-type-and-pipeline-context-job-details-return codepipeline.put-job-success-continuation-token-with-output-variables-rejected codepipeline.put-job-success-result-continuation-token-with-output-variables-rejected codepipeline.abandoned-lambda-job-takes-a-late-success-result-without-resuming codepipeline.put-job-failure-result-allowed-only-on-a-pipeline-arn-denied codepipeline.put-job-success-result-pipeline-arn-resource-denied codepipeline.tag-resource-policy-scoped-to-another-pipeline-denied codepipeline.put-job-failure-result-surfaces-details-and-retry-dispatches-a-new-job codepipeline.unreported-lambda-job-holds-until-a-put-job-failure-result-settles-it codepipeline.get-job-details-artifact-credentials-read-the-input-artifact codepipeline.lambda-continuation-token-reaches-the-reinvoked-function codepipeline.lambda-output-variables-resolve-in-the-downstream-action codepipeline.put-job-success-output-variables-with-continuation-token-rejected codepipeline.list-action-executions-default-page-is-100
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline.get-job-details-artifact-credentials-read-only-the-input-artifact|_job_client#37|KeyError|creds = details["data"]["artifactCredentials"]
Issue-Key: codepipeline.lambda-job-event-omits-the-action-type-and-pipeline-context-job-details-return|run#24|AssertionError|assert set(event["dataKeys"]) == shared, (
Issue-Key: codepipeline.put-job-success-continuation-token-with-output-variables-rejected|run#31|AssertionError|assert got == ("ValidationException",
Issue-Key: codepipeline.put-job-success-result-continuation-token-with-output-variables-rejected|run#36|AssertionError|assert got == ("ValidationException", "A job can not contain both a continuation token and output variables."), f"the combined report was refused with {got!r}"
Issue-Key: codepipeline|PutJobSuccessResult|JobNotFoundException
Issue-Key: codepipeline.put-job-failure-result-allowed-only-on-a-pipeline-arn-denied|_error#21|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: codepipeline.put-job-success-result-pipeline-arn-resource-denied|run#23|AssertionError|assert final == "Failed", f"an execution with one refused success report ended {final!r}"
Issue-Key: codepipeline.tag-resource-policy-scoped-to-another-pipeline-denied|_refusal#34|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: codepipeline.put-job-failure-result-surfaces-details-and-retry-dispatches-a-new-job|run#35|AssertionError|assert latest["externalExecutionId"] == fn_name, (
Issue-Key: codepipeline.unreported-lambda-job-holds-until-a-put-job-failure-result-settles-it|run#25|AssertionError|assert result.get("externalExecutionId") == fn, (
Issue-Key: codepipeline.get-job-details-artifact-credentials-read-the-input-artifact|_settled_execution#31|AssertionError|raise AssertionError(f"no execution of {name} settled in {budget_s:.0f}s; last {seen!r}")
Issue-Key: codepipeline.lambda-continuation-token-reaches-the-reinvoked-function|_settled_execution#31|AssertionError|raise AssertionError(f"no execution of {name} settled in {budget_s:.0f}s; last {seen!r}")
Issue-Key: codepipeline.lambda-output-variables-resolve-in-the-downstream-action|_settled_execution#31|AssertionError|raise AssertionError(f"no execution of {name} settled in {budget_s:.0f}s; last {seen!r}")
Issue-Key: codepipeline.put-job-success-output-variables-with-continuation-token-rejected|_settled_execution#30|AssertionError|raise AssertionError(f"no execution of {name} settled in {budget_s:.0f}s; last {seen!r}")
Issue-Key: codepipeline.list-action-executions-default-page-is-100|_wait#19|AssertionError|raise AssertionError(f"timed out waiting for {what}; last read {value!r}")
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: 4994a2068d92ca0f75317aaf1a75d01b67bbb2b3

# codepipeline job-worker plane: 7 causes — GetJobDetails drops artifacts and credentials, the continuation-token/outputVariables refusal is reworded, abandoned jobs are forgotten, job-result and tagging calls are never authorized, Lambda externalExecutionId is a minted id, and Lambda-invoke executions never settle

> _Note: this issue was identified against the code base at commit `4994a2068d92ca0f75317aaf1a75d01b67bbb2b3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetJobDetails

## Description
Seven distinct root causes in CodePipeline's job-worker (third-party/Lambda job) plane and its authorization. None is covered by an open issue; the closest open ones (20261210T030139Z-codepipeline-client-error-messages-are-reworded..., 20261215T110052Z-codepipeline-execution-read-paths-reopen...) name other operations.

Cause 1 of 7 — GetJobDetails' JobData omits inputArtifacts, outputArtifacts and artifactCredentials.
AWS: Smithy: GetJobDetails -> JobDetails.data : JobData with members actionTypeId, actionConfiguration, pipelineContext, inputArtifacts (ArtifactList), outputArtifacts (ArtifactList), artifactCredentials (AWSSessionCredentials, @sensitive), continuationToken, encryptionKey. A job worker reads data.artifactCredentials to obtain the STS credentials it uses to get its input artifact and put its output artifact, and data.inputArtifacts/outputArtifacts to learn the bucket and object key. The event CodePipeline hands a Lambda invoke action carries the same job data minus actionTypeId and pipelineContext.
Emulator: data carries only actionConfiguration (plus actionTypeId and pipelineContext). A worker indexing data['artifactCredentials'] raises KeyError, and the Lambda event's data keys ['actionConfiguration','inputArtifacts','outputArtifacts'] are a strict superset of what GetJobDetails returns ['actionConfiguration'].
Why: no job worker can read or write artifacts; every artifact-handling custom/Lambda action fails with KeyError: 'artifactCredentials' instead of running.
Fix: the GetJobDetails handler's JobData projection and the job-state store that must mint and hold per-job artifact credentials and artifact locations.
Traces: codepipeline.get-job-details-artifact-credentials-read-only-the-input-artifact, codepipeline.lambda-job-event-omits-the-action-type-and-pipeline-context-job-details-return

Cause 2 of 7 — PutJobSuccessResult's continuationToken+outputVariables refusal is reworded.
AWS: Smithy: PutJobSuccessResult takes continuationToken and outputVariables and models ValidationException. The two together are refused HTTP 400, code ValidationException, message (entirely fixed text, no variable part): "A job can not contain both a continuation token and output variables."
Emulator: HTTP 400 ValidationException with 'outputVariables can be included only when there is no continuationToken on the request'.
Why: a client matching on the message (or a log scraper) cannot recognise the error; the wording is emulator-authored.
Fix: the PutJobSuccessResult handler's input validation message.
Traces: codepipeline.put-job-success-continuation-token-with-output-variables-rejected, codepipeline.put-job-success-result-continuation-token-with-output-variables-rejected

Cause 3 of 7 — a job whose action was abandoned is forgotten, so a late result is refused.
AWS: after StopPipelineExecution(abandon=true) leaves the action Abandoned and the execution Stopped, the worker's late PutJobSuccessResult for that job id is still accepted: HTTP 200 with an empty body (Smithy: PutJobSuccessResult output is Unit), and it moves nothing — the action stays Abandoned, the execution stays Stopped, no later stage runs.
Emulator: PutJobSuccessResult answers HTTP 400 JobNotFoundException "Job with id '<jobId>' does not exist" (fixed text "Job with id '" + the jobId from the request + "' does not exist").
Why: a worker that reports after an abandon sees a hard failure and will retry forever; the recorded flow cannot proceed past the late report.
Fix: the job store's retention of terminated/abandoned jobs and the PutJobSuccessResult handler's lookup (accept-and-ignore for an abandoned job).
Traces: codepipeline.abandoned-lambda-job-takes-a-late-success-result-without-resuming

Cause 4 of 7 — PutJobFailureResult, PutJobSuccessResult and TagResource are not authorized at all.
AWS: PutJobSuccessResult and PutJobFailureResult support no resource-level permission, so an identity policy allowing them only on a pipeline ARN does not allow them: HTTP 400 AccessDeniedException with message "User: <caller arn> is not authorized to perform: codepipeline:PutJobFailureResult because no identity-based policy allows the codepipeline:PutJobFailureResult action" (fixed text apart from the caller ARN taken from the signing session and the action name). TagResource does take a resource, so an allow scoped to another pipeline's ARN gives "User: <caller arn> is not authorized to perform: codepipeline:TagResource on resource: <pipelineArn> because no identity-based policy allows the codepipeline:TagResource action". In every case the call has no effect (the job stays InProgress, the tag is not written), and the twin call under Resource "*" succeeds.
Emulator: all three return HTTP 200 (PutJob*Result with an empty body, TagResource with an empty body) and take effect, so the scoped-vs-wildcard differential is unobservable. A denied PutJobSuccessResult never happens, so the execution that should end Failed ends 'Succeeded'.
Why: IAM is not enforced for these operations — a caller with a narrowly scoped policy can settle any job and tag any pipeline. Any test or control relying on least privilege passes vacuously.
Fix: the authorization layer for the codepipeline job-result and tagging handlers (resource-level permission table + AccessDeniedException rendering).
Traces: codepipeline.put-job-failure-result-allowed-only-on-a-pipeline-arn-denied, codepipeline.put-job-success-result-pipeline-arn-resource-denied, codepipeline.tag-resource-policy-scoped-to-another-pipeline-denied

Cause 5 of 7 — a Lambda invoke action's externalExecutionId is not the function name.
AWS: for an Invoke/AWS/Lambda action the action-execution record names the invoked function in externalExecutionId, both in GetPipelineState's latestExecution and in ListActionExecutions' output.executionResult.externalExecutionId. The externalExecutionId a worker reports in PutJobFailureResult.failureDetails is NOT what the state shows for a Lambda action — the function name is.
Emulator: externalExecutionId is whatever the worker reported ('ext-<8 hex>' in one trace, 'attempt-7' in the other) — i.e. the reported value is echoed and the function name is never substituted.
Why: a client reading the action record cannot tell which function ran the action.
Fix: the Lambda-invoke action runner / action-execution record projection.
Traces: codepipeline.put-job-failure-result-surfaces-details-and-retry-dispatches-a-new-job, codepipeline.unreported-lambda-job-holds-until-a-put-job-failure-result-settles-it

Cause 6 of 7 — an execution of an S3-source + Lambda-invoke pipeline never reaches a terminal status.
AWS: the execution StartPipelineExecution/CreatePipeline begins runs its source action, records sourceRevisions for the S3 source, hands the Lambda stage its job and reaches Succeeded/Failed well inside the check budget.
Emulator: recorded behavior only — the single execution stays status 'InProgress' with sourceRevisions [] for the whole budget; every read of ListPipelineExecutions shows the same startTime == lastUpdateTime, so no action ever advances.
Why: every scenario built on a Lambda job (continuation tokens, output-variable resolution, artifact credentials) is unreachable; a client polling GetPipelineExecution never gets an answer.
Fix: the execution engine's action scheduling/advance loop for Invoke/Lambda actions, and the source-revision recording on the S3 source action.
Traces: codepipeline.get-job-details-artifact-credentials-read-the-input-artifact, codepipeline.lambda-continuation-token-reaches-the-reinvoked-function, codepipeline.lambda-output-variables-resolve-in-the-downstream-action, codepipeline.put-job-success-output-variables-with-continuation-token-rejected

Cause 7 of 7 — an execution started after the previous one was abandoned never starts its actions.
AWS: after the first execution of a 51-action pipeline (one S3 source + 50 manual approvals in one stage) is stopped with abandon=true and reaches a terminal status, a second StartPipelineExecution runs the source action and opens all 50 approvals, so ListActionExecutions lists 51 entries for it.
Emulator: recorded behavior only — the second execution's source action ('Fetch'/'Bundle') is listed status 'InProgress' and nothing else is ever listed; only 1 of the expected 51 entries appears before the budget runs out.
Why: the stage never re-opens after an abandon, so pagination over a real action history (and the 100-entry default page) can never be exercised.
Fix: the execution engine's stage-unlock path after an abandoning stop, and the source-action completion for a re-started execution.
Traces: codepipeline.list-action-executions-default-page-is-100

## Evidence
Cause 1: KeyError: 'artifactCredentials' raised at check line 267 reading jobDetails['data']; and AssertionError: event data keys ['actionConfiguration', 'inputArtifacts', 'outputArtifacts'] differ from GetJobDetails' others ['actionConfiguration'].
Cause 2: expected ('ValidationException', 'A job can not contain both a continuation token and output variables.'); got ('ValidationException', 'outputVariables can be included only when there is no continuationToken on the request').
Cause 3: botocore.errorfactory.JobNotFoundException: An error occurred (JobNotFoundException) when calling the PutJobSuccessResult operation: Job with id '<uuid>' does not exist — where AWS answers HTTP 200 with an empty body.
Cause 4: AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {... 'HTTPStatusCode': 200 ...}} for PutJobFailureResult under an allow scoped to the pipeline ARN; the same for TagResource ('expected the call to be refused, but it succeeded', HTTP 200); and 'an execution with one refused success report ended Succeeded' where AWS ends it Failed. Expected AccessDeniedException with "... is not authorized to perform: codepipeline:PutJobFailureResult because no identity-based policy allows the codepipeline:PutJobFailureResult action" / "... codepipeline:TagResource on resource: <pipelineArn> because no identity-based policy allows the codepipeline:TagResource action".
Cause 5: AssertionError: the action's external id reads 'ext-a6b26d71', expected the function name; and {'externalExecutionId': 'attempt-7', 'externalExecutionSummary': 'declined by <fn>'} where AWS reports the function name.
Cause 6: AssertionError: no execution of <pipeline> settled; last {'status': 'InProgress', 'sourceRevisions': [], 'trigger': {'triggerType': 'CreatePipeline'}, ...} with startTime == lastUpdateTime.
Cause 7: AssertionError: timed out waiting for the second execution to start every approval; last read one entry, stageName 'Fetch', actionName 'Bundle', status 'InProgress' (expected 51 entries).

## Steps to Reproduce
1. Create a V2 pipeline with an S3 source action and a second stage holding an Invoke/AWS/Lambda action whose function is a job worker.
2. Poll ListPipelineExecutions — the execution stays InProgress with sourceRevisions [] (cause 6).
3. For a job that is handed out, call GetJobDetails(jobId) and read jobDetails.data — inputArtifacts, outputArtifacts and artifactCredentials are absent (cause 1).
4. Call PutJobSuccessResult(jobId, continuationToken='t', outputVariables={'k':'v'}) — the ValidationException message is reworded (cause 2).
5. StopPipelineExecution(abandon=true), then PutJobSuccessResult(jobId) for the abandoned job — JobNotFoundException instead of HTTP 200 (cause 3).
6. Assume a role whose policy allows only codepipeline:PutJobFailureResult (or PutJobSuccessResult) on the pipeline ARN, or codepipeline:TagResource on another pipeline's ARN, and make the call — it succeeds with HTTP 200 instead of AccessDeniedException (cause 4).
7. PutJobFailureResult with failureDetails.externalExecutionId='ext-x' and read GetPipelineState/ListActionExecutions — the reported id is echoed instead of the function name (cause 5).
8. Build a pipeline with one S3 source and 50 manual approvals in one stage, abandon the first execution, start a second — only the source action is ever listed (cause 7).
