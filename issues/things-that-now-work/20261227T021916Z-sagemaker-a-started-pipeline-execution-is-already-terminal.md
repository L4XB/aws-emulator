Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.stop-finished-pipeline-execution-rejected
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|StopPipelineExecution|ValidationException
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 244caeca3c3b1c9ba41ea427ac540aa685d22295

# sagemaker: a started pipeline execution is already terminal on the next read, so StopPipelineExecution can never accept an in-flight execution

> _Note: this issue was identified against the code base at commit `244caeca3c3b1c9ba41ea427ac540aa685d22295`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopPipelineExecution

## Description
Cause 1 of 1: StartPipelineExecution records an execution whose terminal status is already due at the instant it is stored, so the very next call on that execution sees 'Succeeded' and StopPipelineExecution is refused as an invalid transition. No execution is ever observably stoppable.

AWS: Smithy: StartPipelineExecution returns PipelineExecutionArn (errors ConflictException/ResourceLimitExceeded/ResourceNotFound, 400); PipelineExecutionStatus is an enum whose values include Executing, Stopping and Stopped; StopPipelineExecution takes the execution ARN plus an @idempotencyToken ClientRequestToken, answers 200 with PipelineExecutionArn and models only ConflictException/ResourceNotFound. Recorded AWS: a pipeline whose definition is a chain of nested Condition steps is accepted, reported PipelineExecutionStatus 'Executing' on the read that immediately follows the start, and a StopPipelineExecution issued right after the start is ACCEPTED (200, echoing the started execution's ARN) and drives the execution to 'Stopped'. Only once the execution has reached a terminal status does AWS refuse a stop; the refusal the check pins for that terminal case is 400 ValidationException with the message 'Pipeline execution with ARN <execution-arn> status '<current-status>'. Only pipelines with 'Executing' status can be stopped.' — fixed text 'Pipeline execution with ARN ' ... ' status ' ... '. Only pipelines with 'Executing' status can be stopped.', with the execution ARN and the current status taken from the addressed execution's state.

Emulator: the stop issued immediately after StartPipelineExecution is refused instead of accepted: 400 ValidationException 'Pipeline execution with ARN arn:aws:sagemaker:<region>:<account>:pipeline/<pipeline>/execution/<id> status 'Succeeded'. Only pipelines with 'Executing' status can be stopped.' The wording and code of that refusal are right; what diverges is the STATE it is computed against — the execution the emulator just created is already 'Succeeded' on the first read after the start. services/service-com-amazonaws-sagemaker-sagemaker/src/ops/start_pipeline_execution.rs stores the run with status PIPELINE_EXECUTION_STATUS_EXECUTING and an `ends_at` from `crate::state::pipeline_execution_ends_at(now, &steps, dispatch.undispatched)`; for a definition made only of Condition steps that span is zero, so `settle_status(now)` on the next read promotes the run straight to the terminal status and the Executing window has zero width.

Why: a client that starts a pipeline and then stops it — the documented control-plane lifecycle — always gets a 400 instead of a 200, so StopPipelineExecution is unusable and the 'Stopping' and 'Stopped' statuses are unreachable from the API. A client cannot distinguish 'my stop was too late' from 'this service never lets a stop land', and any code that polls for Executing before acting sees a run that was never in flight.

Fix: the pipeline-execution clock in SageMaker state — `pipeline_execution_ends_at` / `PipelineExecution::settle_status` in services/service-com-amazonaws-sagemaker-sagemaker/src/state.rs, as populated by .../src/ops/start_pipeline_execution.rs — must leave a started run in a non-terminal Executing window that at least one subsequent read observes, so that .../src/ops/stop_pipeline_execution.rs can accept a stop of a freshly started execution and drive it through Stopping to Stopped. This is NOT the cause carried by the open issue 20261024T160943Z-sagemaker-runs-no-job-work-processing-pipeline-step.md (cause 2 there: an execution ends 'Failed' with the 'no step of it ran' reason); here a Condition-step execution does reach 'Succeeded' — the defect is that it does so with no observable Executing phase.

Traces: sagemaker.stop-finished-pipeline-execution-rejected (the positive control, a stop of a just-started execution, is the failing call).

## Evidence
Failing check sagemaker.stop-finished-pipeline-execution-rejected, at its positive control `accepted = sm.stop_pipeline_execution(PipelineExecutionArn=stopped)` immediately after `sm.start_pipeline_execution(PipelineName=pipeline)`:

  botocore.exceptions.ClientError: An error occurred (ValidationException) when calling the StopPipelineExecution operation: Pipeline execution with ARN arn:aws:sagemaker:us-west-2:<account>:pipeline/sim2real-behav-smstop-<id>/execution/<exec-id> status 'Succeeded'. Only pipelines with 'Executing' status can be stopped.

Expected: HTTP 200 with {'PipelineExecutionArn': <the started execution's ARN>}, then DescribePipelineExecution reporting PipelineExecutionStatus 'Stopped'. Got: HTTP 400 ValidationException because the execution had already settled to 'Succeeded' before the stop was issued. The check's own later assertion shows the terminal-case refusal text is correct, so the divergence is the absent Executing phase, not the message.

## Steps to Reproduce
1. CreateRole with a sagemaker.amazonaws.com trust policy.
2. CreatePipeline with a definition of version 2020-12-01 whose Steps are a chain of ~12 nested Condition steps (each step's only IfStep is the next), plus one Integer parameter the conditions compare against.
3. StartPipelineExecution(PipelineName=<pipeline>) and, without waiting, call StopPipelineExecution(PipelineExecutionArn=<the returned ARN>).
   Expect: 200 answering that ARN, and DescribePipelineExecution subsequently reporting 'Stopped'.
   Observe: 400 ValidationException "Pipeline execution with ARN <arn> status 'Succeeded'. Only pipelines with 'Executing' status can be stopped."
4. Equivalently, DescribePipelineExecution on the ARN right after the start: expect PipelineExecutionStatus 'Executing'; observe 'Succeeded'.
