Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__codepipeline.deploy-codepipeline-pipeline-rename-to-taken-name-rejected cloudformation__codepipeline.deploy-stack-pipeline-repeated-stop-and-wait-rejected-until-abandoned
Issue-Key: cloudformation__codepipeline.deploy-codepipeline-pipeline-rename-to-taken-name-rejected|run#18|AssertionError|assert status == "UPDATE_ROLLBACK_COMPLETE", (
Issue-Key: cloudformation__codepipeline.deploy-stack-pipeline-repeated-stop-and-wait-rejected-until-abandoned|until#35|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: 4994a2068d92ca0f75317aaf1a75d01b67bbb2b3

# cloudformation__codepipeline: renaming a stack's AWS::CodePipeline::Pipeline onto a name another pipeline holds succeeds and takes the holder over instead of rolling the stack back, and the stack-driven repeated stop-and-wait scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `4994a2068d92ca0f75317aaf1a75d01b67bbb2b3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Two root causes where CloudFormation drives CodePipeline.

Cause 1 of 2 — a rename onto a held pipeline name is applied instead of refused.
AWS: changing the Name of an AWS::CodePipeline::Pipeline is a replacement, so CloudFormation calls CreatePipeline for the new name. If another pipeline in the account already holds that name, CreatePipeline is refused HTTP 400 PipelineNameInUseException "A pipeline with the name '<name>' already exists in account '<accountId>'" — fixed text with the pipeline name from the request and the caller's account id. The resource therefore records one UPDATE_FAILED event whose ResourceStatusReason names the collision ("Pipeline '<name>' already exists") and carries "HandlerErrorCode: AlreadyExists", the stack ends UPDATE_ROLLBACK_COMPLETE, the stack's Pipeline keeps its original physical id, and the unrelated holder pipeline is untouched (same version, stages and tags).
Emulator: the update ends UPDATE_COMPLETE. The event rows show the stack's own Pipeline reaching UPDATE_COMPLETE and then DELETE_COMPLETE while the holder pipeline receives an UPDATE_COMPLETE row — i.e. the handler adopted and rewrote the pipeline another stack/caller owns instead of refusing the name.
Why: a template typo silently destroys the stack's pipeline and overwrites an unrelated pipeline's definition, where AWS would refuse and roll back. A client reading the stack status believes the rename succeeded.
Fix: the AWS::CodePipeline::Pipeline resource handler's create path (it must call CreatePipeline and surface PipelineNameInUseException as an AlreadyExists handler error) and the stack engine's rollback on a failed replacement.
Traces: cloudformation__codepipeline.deploy-codepipeline-pipeline-rename-to-taken-name-rejected

Cause 2 of 2 — the stack-deployed repeated stop-and-wait scenario reaches no verdict.
AWS: the scenario deploys a pipeline through CloudFormation, parks an execution on a held stage, sends StopPipelineExecution(abandon=false), observes the run Stopping with its gate action still InProgress across three reads, has the repeat stop-and-wait refused with DuplicatedStopRequestException (message opening "The execution with ID <pipelineExecutionId> in <pipelineName> is already in a stopping state."), and then accepts a stop-and-abandon.
Emulator: recorded behavior only — the check is killed at its 60 s budget with nothing asserted, so none of that sequence is reached. The same repeat-stop refusal taken directly on the CodePipeline API answers PipelineExecutionNotStoppableException (filed separately under the codepipeline service), which suggests the same classification gap, but here the scenario does not even get that far.
Why: a stack-deployed pipeline cannot be stopped-and-waited at all within a normal client timeout.
Fix: whichever step of the CFN-deployed pipeline flow stalls — the pipeline resource handler's create/stabilise path and the execution engine's progress to a held stage.
Traces: cloudformation__codepipeline.deploy-stack-pipeline-repeated-stop-and-wait-rejected-until-abandoned

## Evidence
Cause 1: AssertionError: a rename onto a held name ended 'UPDATE_COMPLETE': [('Pipeline', 'CREATE_COMPLETE'), ('<holder>', 'CREATE_COMPLETE'), ('Pipeline', 'UPDATE_COMPLETE'), ('Pipeline', 'DELETE_COMPLETE'), ('<holder>', 'UPDATE_COMPLETE')]. Expected UPDATE_ROLLBACK_COMPLETE with exactly one 'Pipeline' UPDATE_FAILED row whose reason contains "Pipeline '<name>' already exists" and "HandlerErrorCode: AlreadyExists", and a direct CreatePipeline of the held name answering ('PipelineNameInUseException', "A pipeline with the name '<name>' already exists in account '<accountId>'").
Cause 2: Error: Check timed out after 60.0s — no assertion was reached.

## Steps to Reproduce
1. Deploy a stack with one AWS::CodePipeline::Pipeline named A; separately CreatePipeline a pipeline named H.
2. UpdateStack with the same template but Name: H, then poll DescribeStacks — the stack ends UPDATE_COMPLETE, the stack's pipeline is deleted and H is rewritten, instead of one UPDATE_FAILED row and UPDATE_ROLLBACK_COMPLETE (cause 1).
3. Deploy a stack-defined pipeline, park an execution on a held stage, call StopPipelineExecution(abandon=false) twice and then with abandon=true — the scenario never completes inside 60 s (cause 2).
