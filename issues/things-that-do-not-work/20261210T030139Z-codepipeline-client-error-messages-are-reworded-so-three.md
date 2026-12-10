Issue-Source: trace-sweep-divergence
Issue-Trace: codepipeline-list-pipelines-forged-next-token
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codepipeline-list-pipelines-forged-next-token manual-stage-rollback-to-earlier-run put-action-revision-starts-run-on-new-object-version
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline|ListPipelines|4xx->4xx|$.message
Issue-Key: codepipeline|RollbackStage|4xx->4xx|$.message
Issue-Key: codepipeline|PutActionRevision|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: 8c5b13a1ce6d65bc2a31d7f7eeaca2d7b996758f

# codepipeline client-error messages are reworded, so three modeled exceptions diverge from AWS text

> _Note: this issue was identified against the code base at commit `8c5b13a1ce6d65bc2a31d7f7eeaca2d7b996758f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPipelines

## Description
Three CodePipeline client errors return the correct HTTP status and error code but a message the emulator words itself instead of the way AWS words that error class. The message is part of the contract, so each is a divergence. 3 causes.

Cause 1 of 3 - ListPipelines, invalid nextToken.
AWS: Smithy: ListPipelines errors include InvalidNextTokenException (client error, HTTP 400); ListPipelinesInput.nextToken targets NextToken @length 1..2048. A nextToken that is not a token this service issued is rejected with HTTP 400 and message "The next token '<nextToken>' is not valid." - fixed text "The next token '" and "' is not valid.", with the single variable part being the nextToken value copied from the request.
Emulator: HTTP 400 with the message "The nextToken value '<nextToken>' is not valid. Specify a valid nextToken value, and then try again." - different fixed text, and an extra remediation sentence AWS does not emit for this error.
Why: a client or test that matches on the error text to distinguish an expired page token from other validation failures does not match, and user-facing surfaces show wording that never appears on AWS.
Fix: the ListPipelines handler's nextToken validation path (the message it builds for InvalidNextTokenException).
Traces: codepipeline-list-pipelines-forged-next-token#task#1.

Cause 2 of 3 - RollbackStage, unknown target execution.
AWS: Smithy: RollbackStage takes a required targetPipelineExecutionId and models PipelineExecutionNotFoundException (client error, HTTP 400). When the target execution id does not belong to the named pipeline, AWS returns HTTP 400 with message "Target Pipeline Execution with id '<targetPipelineExecutionId>' does not exist in pipeline with name '<pipelineName>'" - the fixed text begins with "Target Pipeline Execution with id '", and the variable parts are the targetPipelineExecutionId and pipelineName from the request. The leading "Target " is what distinguishes this error from the generic execution-not-found message, because RollbackStage names a *target* execution.
Emulator: HTTP 400 with "Pipeline Execution with id '<id>' does not exist in pipeline with name '<name>'" - the "Target " qualifier is dropped, so the message is the generic one.
Why: the operation-specific wording is how a client knows which of the two execution ids in a rollback flow was rejected; collapsing it to the generic text loses that distinction.
Fix: the RollbackStage handler's target-execution lookup error path.
Traces: manual-stage-rollback-to-earlier-run#task#19.

Cause 3 of 3 - PutActionRevision, unknown action name.
AWS: Smithy: PutActionRevision takes required pipelineName/stageName/actionName and models ActionNotFoundException (client error, HTTP 400). For an action name that is not declared in the named stage, AWS returns HTTP 400 with message "Pipeline '<pipelineName>' does not have an action with name '<actionName>' in stage '<stageName>'" - fixed text "Pipeline '", "' does not have an action with name '", "' in stage '", "'", pipeline-first, with all three variable parts taken from the request.
Emulator: HTTP 400 with "Stage '<stageName>' of pipeline '<pipelineName>' does not have an action with name '<actionName>'" - the same facts reordered into different fixed text.
Why: same as above - a client matching AWS's ActionNotFound text, or displaying it, sees wording that is not AWS's.
Fix: the PutActionRevision handler's action lookup error path.
Traces: put-action-revision-starts-run-on-new-object-version#task#13.

Note: no open issue covers these three messages; the nearest open codepipeline issues (20261209T003754Z-codepipeline-getpipelinestate-action-entityurl-fails-the-shaped-console.md and 20261119T210011Z-codepipeline-createpipeline-refuses-a-well-formed-v2-codecommit.md) are about GetPipelineState entityUrl and CreatePipeline respectively.

## Evidence
Cause 1 - codepipeline-list-pipelines-forged-next-token#task#1, ListPipelines, status 400 vs 400: $.message expected "The next token 'bm90LWEtcmVhbC1wYWdlLXRva2Vu' is not valid.", got "The nextToken value 'bm90LWEtcmVhbC1wYWdlLXRva2Vu' is not valid. Specify a valid nextToken value, and then try again."
Cause 2 - manual-stage-rollback-to-earlier-run#task#19, RollbackStage, status 400 vs 400: $.message expected "Target Pipeline Execution with id '0f0f0f0f-0000-4000-8000-00000000abcd' does not exist in pipeline with name 'sim2real-probe-cpl-ae22d636'", got "Pipeline Execution with id '0f0f0f0f-0000-4000-8000-00000000abcd' does not exist in pipeline with name 'sim2real-probe-cpl-ae22d636'".
Cause 3 - put-action-revision-starts-run-on-new-object-version#task#13, PutActionRevision, status 400 vs 400: $.message expected "Pipeline 'sim2real-probe-cpl-e9066f10' does not have an action with name 'Missing' in stage 'Fetch'", got "Stage 'Fetch' of pipeline 'sim2real-probe-cpl-e9066f10' does not have an action with name 'Missing'".
In all three the token, execution id, pipeline/stage/action names are this recording's values substituted into the template; only the fixed text and the placement of the request-derived values are the requirement.

## Steps to Reproduce
1. ListPipelines with a nextToken the service never issued (fixture codepipeline-list-pipelines-forged-next-token, step task#1); compare $.message against AWS's InvalidNextTokenException text.
2. RollbackStage on an existing pipeline/stage with a targetPipelineExecutionId that is a well-formed UUID but not an execution of that pipeline (fixture manual-stage-rollback-to-earlier-run, step task#19); compare $.message.
3. PutActionRevision with pipelineName/stageName that exist and an actionName that is not declared in that stage (fixture put-action-revision-starts-run-on-new-object-version, step task#13); compare $.message.
