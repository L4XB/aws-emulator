Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.pipeline-integer-parameter-non-integer-value-rejected
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker.pipeline-integer-parameter-non-integer-value-rejected|_wait_finished#27|AssertionError|raise AssertionError(f"execution still {status!r} after {budget_s:.0f}s")
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: cabc03419fa5fddee2addacf631b9fd34e71c94d

# sagemaker: a started pipeline execution whose only step is a literal Condition never leaves 'Executing' — no terminal status is ever reached

> _Note: this issue was identified against the code base at commit `cabc03419fa5fddee2addacf631b9fd34e71c94d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartPipelineExecution

## Description
Cause 1 of 1: a SageMaker pipeline execution started over a definition containing a single Condition step (both branches empty) is left in the non-terminal status 'Executing' forever; DescribePipelineExecution never reports a terminal status.

AWS: Smithy: StartPipelineExecution returns PipelineExecutionArn; DescribePipelineExecution.PipelineExecutionStatus is the enum PipelineExecutionStatus with values Executing | Stopping | Stopped | Failed | Succeeded | CompletedWithFailures (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json). 'Executing' is a transient status: real SageMaker evaluates the pipeline's step graph and settles the execution on one of the terminal values. For a definition whose only step is `{"Name":"LiteralGate","Type":"Condition","Arguments":{"Conditions":[{"Type":"Equals","LeftValue":4,"RightValue":5}],"IfSteps":[],"ElseSteps":[]}}` no job is launched and no IAM permission beyond the trust relationship is needed, so AWS evaluates the literal condition, runs the (empty) selected branch and settles the execution at PipelineExecutionStatus 'Succeeded' within seconds — recorded behavior: the check asserts the override execution ends 'Succeeded'.

Emulator: the execution is accepted (StartPipelineExecution returns an ARN, ListPipelineExecutions lists exactly that one execution, ListPipelineParametersForExecution returns the override correctly), but every DescribePipelineExecution on it answers PipelineExecutionStatus 'Executing'. The check polls until its budget is spent and fails with `AssertionError: execution still 'Executing' after -0s`. Nothing advances the execution: no step is evaluated and no terminal status is ever written.

Why: any client that starts a pipeline and waits for it (the SageMaker `PipelineExecution` waiters, SDK polling loops, Step Functions/EventBridge-driven orchestration, CI jobs that gate on a pipeline run) blocks until its own timeout and then reports a timeout rather than a success or a failure. Because the status never becomes terminal, downstream reads — ListPipelineExecutionSteps, step status, and the 'SageMaker Model Building Pipeline Execution Status Change' events — can never show a completed run either, so pipeline behavior is untestable against the emulator.

Fix: the pipeline-execution engine behind StartPipelineExecution / DescribePipelineExecution in the sagemaker service crate — whatever advances an execution's state must evaluate the definition's Steps (at minimum a Condition step over literal LeftValue/RightValue, selecting IfSteps or ElseSteps and completing when the selected branch is empty) and write a terminal PipelineExecutionStatus ('Succeeded' when every reachable step completed) instead of leaving the record at 'Executing'. Note the existing open issue 20261024T160943Z-sagemaker-runs-no-job-work-processing-pipeline-step.md, which covers executions that launch job work (processing / tuning / AutoML) ending Failed; it does not cover this case, where a step needs no job at all and the execution simply never settles — the suite does not mark this check as owned by it.

Traces: sagemaker.pipeline-integer-parameter-non-integer-value-rejected (all of the check's validation assertions pass — the non-integer default is refused with ValidationException 'Parameter Default Value for Parameter Name [ShardCount] is invalid.', the refused pipeline does not exist, the non-integer override is refused and leaves no execution behind — only the terminal-status wait fails).

## Evidence
Expected (AWS): after StartPipelineExecution(PipelineName=<pipeline>, PipelineParameters=[{Name: 'ShardCount', Value: '7'}]) on a definition whose only step is a literal Condition, DescribePipelineExecution(PipelineExecutionArn=<arn>).PipelineExecutionStatus settles at a terminal value — 'Succeeded' for this definition.

Actual (emulator): DescribePipelineExecution keeps answering PipelineExecutionStatus == 'Executing' on every poll; the check's wait helper raises `AssertionError: execution still 'Executing' after -0s` (check_sagemaker_pipeline_integer_parameter_non_integer_value_rejected.py line 88, reached from line 202). The same execution is correctly listed by ListPipelineExecutions and its parameter override is correctly reported by ListPipelineParametersForExecution, so the record exists and only its status never advances. ('-0s' is the check's remaining time budget, a per-run value, not part of the requirement; the requirement is that the status reaches a terminal PipelineExecutionStatus at all.)

## Steps to Reproduce
1. CreateRole with a trust policy allowing sagemaker.amazonaws.com to sts:AssumeRole (no permissions attached).
2. CreatePipeline with RoleArn = that role and PipelineDefinition = {"Version":"2020-12-01","Parameters":[{"Name":"ShardCount","Type":"Integer","DefaultValue":3}],"Steps":[{"Name":"LiteralGate","Type":"Condition","Arguments":{"Conditions":[{"Type":"Equals","LeftValue":4,"RightValue":5}],"IfSteps":[],"ElseSteps":[]}}]}.
3. StartPipelineExecution(PipelineName=<pipeline>, PipelineParameters=[{"Name":"ShardCount","Value":"7"}]) and keep the returned PipelineExecutionArn.
4. Poll DescribePipelineExecution(PipelineExecutionArn=<arn>) every 2 s.
Observed: PipelineExecutionStatus stays 'Executing' indefinitely. Expected: it reaches 'Succeeded'.
