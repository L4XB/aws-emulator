Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline__lambda.lambda-invoke-action-without-function-name-rejected codepipeline__lambda.variable-reference-to-an-undeclared-namespace-rejected-and-a-lambda-variable-resolves-downstream codepipeline__lambda.invoke-action-without-job-result-stays-in-progress-until-abandoned codepipeline__lambda.lambda-job-failure-reaches-the-action-and-cannot-be-reversed-rejected
Issue-Key: codepipeline__lambda.lambda-invoke-action-without-function-name-rejected|_refusal#34|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: codepipeline__lambda.variable-reference-to-an-undeclared-namespace-rejected-and-a-lambda-variable-resolves-downstream|_refusal#19|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: codepipeline__lambda.lambda-job-failure-reaches-the-action-and-cannot-be-reversed-rejected|_finished#24|AssertionError|raise AssertionError(f"no finished execution of {pipeline} within {budget_s:.0f} s: "
Issue-Related: 20261216T210933Z-codepipeline-job-worker-plane-7-causes-getjobdetails-drops.md
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 4994a2068d92ca0f75317aaf1a75d01b67bbb2b3

# codepipeline__lambda: 4 causes — a Lambda invoke action without FunctionName and a reference to an undeclared variable namespace are both created, an abandoned job's late result is refused, and a Lambda-invoke execution never settles

> _Note: this issue was identified against the code base at commit `4994a2068d92ca0f75317aaf1a75d01b67bbb2b3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipeline

## Description
Four root causes on the CodePipeline/Lambda boundary.

Cause 1 of 4 — an Invoke/AWS/Lambda action without FunctionName is created.
AWS: FunctionName is a required configuration property of Invoke/AWS/Lambda. Omitting it is refused HTTP 400, code InvalidActionDeclarationException, message "Action configuration for action '<actionName>' is missing required configuration 'FunctionName'" — fixed text with the action name taken from the declaration and the property name from the action type's configuration properties. Nothing is created, so the name does not appear in ListPipelines.
Emulator: CreatePipeline returns HTTP 200 and stores an Invoke/Lambda action whose configuration is only {UserParameters: ...}.
Why: the pipeline names no function to invoke; the client discovers the hole only when the action runs.
Fix: the CreatePipeline/UpdatePipeline action-declaration validator — required-configuration-property check for Invoke/AWS/Lambda.
Traces: codepipeline__lambda.lambda-invoke-action-without-function-name-rejected

Cause 2 of 4 — a variable reference to a namespace no action declares is created.
AWS: a configuration value of the form #{<namespace>.<key>} must name a namespace some action in an earlier stage declares. A reference to an undeclared namespace is refused HTTP 400 InvalidActionDeclarationException with: "Valid format for a pipeline execution variable reference is a namespace and a key separated by a period (.). The following pipeline execution variables are referencing a namespace that does not exist.\nStageName=[<stage>], ActionName=[<action>], ActionConfigurationKey=[<key>], VariableReferenceText=[<namespace>.<key>]" — the two sentences and the StageName=/ActionName=/ActionConfigurationKey=/VariableReferenceText= labels are fixed text; the bracketed values come from the offending declaration. Nothing is created (GetPipeline answers PipelineNotFoundException "Account '<accountId>' does not have a pipeline with name '<name>'").
Emulator: CreatePipeline returns HTTP 200 for a declaration whose downstream action references #{MintVar.seen} while the only declared namespace is MintVars.
Why: a one-character typo in a variable reference becomes a pipeline that runs with the reference unresolved instead of a create-time error.
Fix: the declaration validator's variable-reference resolution pass (collect declared namespaces, then check every #{...} in every action configuration).
Traces: codepipeline__lambda.variable-reference-to-an-undeclared-namespace-rejected-and-a-lambda-variable-resolves-downstream

Cause 3 of 4 — the job of an abandoned Lambda action is forgotten, so its late result is refused.
AWS: after an abandoning StopPipelineExecution leaves the action Abandoned and the execution Stopped, PutJobSuccessResult for that job id is still accepted — HTTP 200 with an empty body (Smithy: PutJobSuccessResult output is Unit) — and moves nothing: the action stays Abandoned and the execution stays Stopped on every subsequent read.
Emulator: HTTP 400 JobNotFoundException "Job with id '<jobId>' does not exist" (fixed text around the jobId from the request).
Why: a worker reporting after an abandon sees a hard error and retries forever instead of a no-op acknowledgement.
Fix: the job store's retention of terminated jobs and the PutJobSuccessResult handler's lookup.
Traces: codepipeline__lambda.invoke-action-without-job-result-stays-in-progress-until-abandoned

Cause 4 of 4 — an execution whose stage invokes Lambda never reaches a terminal status.
AWS: the execution runs its source action, hands the Lambda stage its job, and reaches a terminal status (here Failed, after the function's PutJobFailureResult) well inside the budget; the failed action then refuses a success report with InvalidJobStateException "Job with id <jobId> has already terminated".
Emulator: recorded behavior only — the only status ever observed for the execution is 'InProgress' for the whole budget, so the terminal state and the follow-on refusal are never reached.
Why: every Lambda-action scenario is unobservable; a client polling GetPipelineExecution never gets an answer.
Fix: the execution engine's action scheduling/advance loop for Invoke/Lambda actions.
Traces: codepipeline__lambda.lambda-job-failure-reaches-the-action-and-cannot-be-reversed-rejected

## Evidence
Cause 1: AssertionError: expected a refusal, but the call succeeded: {'pipeline': {... 'Invoke' stage action configuration {'UserParameters': 'u-00ad72b91c5e'} ...}, 'ResponseMetadata': {'HTTPStatusCode': 200}}; expected ('InvalidActionDeclarationException', "Action configuration for action 'Call' is missing required configuration 'FunctionName'").
Cause 2: AssertionError: expected the call to be refused, but it succeeded: {'pipeline': {... 'UserParameters': 'relay:#{MintVar.seen}' ... namespace 'MintVars' ...}}; expected ('InvalidActionDeclarationException', 'Valid format for a pipeline execution variable reference is a namespace and a key separated by a period (.). The following pipeline execution variables are referencing a namespace that does not exist.\nStageName=[Use], ActionName=[Relay], ActionConfigurationKey=[UserParameters], VariableReferenceText=[MintVar.seen]').
Cause 3: botocore.errorfactory.JobNotFoundException: An error occurred (JobNotFoundException) when calling the PutJobSuccessResult operation: Job with id '<uuid>' does not exist — where AWS answers HTTP 200 with an empty body and leaves the action Abandoned / the execution Stopped.
Cause 4: AssertionError: no finished execution of <pipeline>: ['InProgress'].

## Steps to Reproduce
1. CreatePipeline with an Invoke/AWS/Lambda action whose configuration omits FunctionName — accepted with HTTP 200 (cause 1).
2. CreatePipeline where one action declares namespace 'MintVars' and a later action's UserParameters reads '#{MintVar.seen}' — accepted with HTTP 200 (cause 2).
3. Let a Lambda invoke action's function return without reporting, StopPipelineExecution(abandon=true), then PutJobSuccessResult for that job id — JobNotFoundException instead of HTTP 200 (cause 3).
4. Create a pipeline whose second stage invokes a Lambda function that calls PutJobFailureResult and poll GetPipelineExecution — the status stays 'InProgress' (cause 4).
