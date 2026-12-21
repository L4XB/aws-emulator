Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.pipeline-integer-parameter-non-integer-value-rejected sagemaker.start-execution-with-unusable-parameters-rejected sagemaker.second-stop-of-a-stopping-execution-rejected sagemaker.selective-execution-from-still-executing-source-rejected sagemaker.selective-execution-without-source-for-dependent-step-rejected sagemaker.selective-execution-reruns-selected-step-and-reuses-source-outputs
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker.pipeline-integer-parameter-non-integer-value-rejected|_refused#11|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Key: sagemaker.start-execution-with-unusable-parameters-rejected|_refused#13|AssertionError|raise AssertionError(f"the call was expected to be refused but was accepted: {answer!r}")
Issue-Key: sagemaker.second-stop-of-a-stopping-execution-rejected|_refused#26|AssertionError|raise AssertionError(f"the call was expected to be refused but was accepted: {answer!r}")
Issue-Key: sagemaker.selective-execution-from-still-executing-source-rejected|_refusal#7|AssertionError|raise AssertionError(f"the request was expected to be refused but was accepted: {answer!r}")
Issue-Key: sagemaker.selective-execution-without-source-for-dependent-step-rejected|_refusal#4|AssertionError|raise AssertionError(f"the request was expected to be refused but was accepted: {answer!r}")
Issue-Key: sagemaker.selective-execution-reruns-selected-step-and-reuses-source-outputs|run#19|AssertionError|assert sorted(rows) == sorted([_FIRST, _SECOND]), f"the selective run lists steps {sorted(rows)!r}"
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 13c2401b214af345850673f5aff6c95fe05295cb

# SageMaker pipelines accept requests AWS refuses and under-report selective-execution steps (6 net-new causes)

> _Note: this issue was identified against the code base at commit `13c2401b214af345850673f5aff6c95fe05295cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartPipelineExecution

## Description
Six independent defects in the SageMaker Pipelines surface: five requests AWS refuses are accepted with HTTP 200, and one selective run reports the wrong set of steps. Each cause must be closed separately.

Cause 1 of 6: CreatePipeline accepts an Integer parameter whose DefaultValue is not an integer.
AWS: CreatePipeline type-checks every entry of PipelineDefinition.Parameters against its declared Type. A parameter declared {"Name": <P>, "Type": "Integer", "DefaultValue": "three"} is refused with HTTP 400, error code ValidationException and the message `Parameter Default Value for Parameter Name [<P>] is invalid.` — fixed text `Parameter Default Value for Parameter Name [` ... `] is invalid.` with the parameter name taken from the definition. Nothing is created: DescribePipeline on that name answers ResourceNotFound containing 'does not exist'. Smithy: CreatePipeline declares ConflictException / ResourceLimitExceeded / ResourceNotFound and constrains PipelineDefinition only by length; the parameter type rule is recorded behavior only.
Emulator: returns 200 with a PipelineArn, so the bad definition becomes a real pipeline.
Why: a client validating its definition through CreatePipeline gets no signal, and the mistyped default only explodes at run time (or silently coerces).
Fix: the CreatePipeline handler's validation of PipelineDefinition.Parameters (type vs DefaultValue), before any pipeline state is written.
Traces: sagemaker.pipeline-integer-parameter-non-integer-value-rejected.

Cause 2 of 6: StartPipelineExecution accepts a PipelineParameters value incompatible with the parameter's declared type.
AWS: the override values are type-checked against the definition. A value 'three' for a parameter declared Type Integer is refused with HTTP 400, ValidationException, message `Encountered errors when validating the provided pipeline parameters. Parameter '<name>' has type '<Type>' but was provided with an incompatible value of '<value>'. ` — fixed preamble `Encountered errors when validating the provided pipeline parameters. ` plus the fixed sentence `Parameter '` ... `' has type '` ... `' but was provided with an incompatible value of '` ... `'. `, with name, type and value taken from the request and the definition. No execution is created (ListPipelineExecutions stays empty).
Emulator: the sibling rule for an UNDECLARED parameter is already enforced correctly (the same check's first refusal passes), but the type-compatibility rule is missing: the mistyped start returns 200 with a PipelineExecutionArn and an execution is created.
Why: a caller cannot rely on StartPipelineExecution to reject bad parameter values, and the emulator leaves a spurious execution that real AWS never created.
Fix: the StartPipelineExecution handler's parameter validation — extend the existing 'not present in the pipeline definition' check with the per-parameter type check, and keep both inside the same refusal message template.
Traces: sagemaker.start-execution-with-unusable-parameters-rejected.

Cause 3 of 6: StopPipelineExecution accepts a fresh stop of an already-Stopping execution.
AWS: once an execution is in status Stopping, replaying the ACCEPTED stop's ClientRequestToken is idempotent and answers the same PipelineExecutionArn, but a stop with a NEW ClientRequestToken is refused with HTTP 400, ValidationException and a message whose fixed parts are `Pipeline execution with ARN ` ... ` status 'Stopping'. Only pipelines with 'Executing' status can be stopped.`, with the execution ARN from the request filling the middle. The execution stays Stopping. Smithy: StopPipelineExecution declares ConflictException and ResourceNotFound; the status-transition rule and its wording are recorded behavior only.
Emulator: answers HTTP 200 echoing the PipelineExecutionArn for the new-token stop as well, so it cannot distinguish the idempotent replay from an illegal second stop.
Why: a client's stop/again sequence reads as accepted, hiding that the execution is already winding down, and state-machine tests of the Stopping guard pass vacuously.
Fix: the StopPipelineExecution handler — gate on the execution's current PipelineExecutionStatus and on whether the ClientRequestToken matches the token that was accepted.
Traces: sagemaker.second-stop-of-a-stopping-execution-rejected.

Cause 4 of 6: a selective execution whose source run is still executing is accepted.
AWS: SelectiveExecutionConfig.SourcePipelineExecutionArn must name a run in a terminal state. While the source is still Executing, StartPipelineExecution is refused with HTTP 400, ValidationException and the message `Source pipeline execution '<sourceArn>' with status <Status> is not in a valid state for selective execution.` — fixed text `Source pipeline execution '` ... `' with status ` ... ` is not in a valid state for selective execution.`, with the source ARN from the request and the status from state. No run is started and the source run's steps are untouched; the identical request is accepted once the source has Succeeded.
Emulator: returns 200 with a PipelineExecutionArn, starting a run from a source that has not finished.
Why: selective re-runs can be launched against an in-flight source, so the reused step outputs a client gets are whatever the source happens to hold mid-run.
Fix: the StartPipelineExecution handler's SelectiveExecutionConfig validation — check the source run's status before creating the execution.
Traces: sagemaker.selective-execution-from-still-executing-source-rejected.

Cause 5 of 6: a sourceless selective execution of a step with unselected dependencies is accepted.
AWS: when SelectiveExecutionConfig carries SelectedSteps but no SourcePipelineExecutionArn, every selected step's upstream dependencies must also be selected. Otherwise the call is refused with HTTP 400, ValidationException and the message `Invalid SourcePipelineExecutionArn: null. The selected steps [<selected>] have dependencies on [<unselected upstream>].` — fixed text `Invalid SourcePipelineExecutionArn: null. The selected steps [` ... `] have dependencies on [` ... `].`, with the step-name lists taken from the request and the pipeline definition. Nothing is started. Selecting a step with no upstream IS accepted and its step row carries no SelectiveExecutionResult.
Emulator: returns 200 with a PipelineExecutionArn.
Why: the client gets a run whose selected step has no inputs, instead of the dependency error that tells it which upstream step to add.
Fix: the StartPipelineExecution handler's SelectiveExecutionConfig validation — resolve step dependencies from the definition when no source ARN is given.
Traces: sagemaker.selective-execution-without-source-for-dependent-step-rejected.

Cause 6 of 6: a selective run lists only the selected steps.
AWS: ListPipelineExecutionSteps for a selective run returns a row for EVERY step of the pipeline definition. An unselected upstream step reads StepStatus 'Succeeded', carries `SelectiveExecutionResult = {"SourcePipelineExecutionArn": <source run ARN>}` and repeats the source run's outputs for that step; the selected (re-run) step carries NO SelectiveExecutionResult and its own fresh outputs. Smithy: ListPipelineExecutionSteps.PipelineExecutionSteps -> PipelineExecutionStepList, whose member carries SelectiveExecutionResult; the reuse semantics are recorded behavior only.
Emulator: lists only the selected step — the recorded run of a two-step pipeline selecting the second step lists `['Publish']` instead of `['Collect', 'Publish']`, so the reused upstream row, its Succeeded status, its SelectiveExecutionResult and the source run's outputs are all absent.
Why: a client reading a selective run's steps cannot see which steps were reused or where their outputs came from, and any step-count or lineage logic over a selective run is wrong.
Fix: the selective-execution step projection behind ListPipelineExecutionSteps / DescribePipelineExecution — materialise reused step rows from the source run and tag them with SelectiveExecutionResult.
Traces: sagemaker.selective-execution-reruns-selected-step-and-reuses-source-outputs.

## Evidence
Cause 1 — sagemaker.pipeline-integer-parameter-non-integer-value-rejected:
  expected: ('ValidationException', 'Parameter Default Value for Parameter Name [ShardCount] is invalid.')
  actual:   AssertionError: the call was expected to be refused but returned {'PipelineArn': 'arn:aws:sagemaker:us-west-2:000000000000:pipeline/sim2real-pint-no-...', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}

Cause 2 — sagemaker.start-execution-with-unusable-parameters-rejected:
  expected: ValidationException, message starting 'Encountered errors when validating the provided pipeline parameters. ' and ending "Parameter 'Rounds' has type 'Integer' but was provided with an incompatible value of 'three'. "
  actual:   AssertionError: the call was expected to be refused but was accepted: {'PipelineExecutionArn': 'arn:aws:sagemaker:...:pipeline/sim2real-params-.../execution/owixpilm01qy', 'HTTPStatusCode': 200}
  (the undeclared-parameter refusal in the same check is already correct)

Cause 3 — sagemaker.second-stop-of-a-stopping-execution-rejected:
  expected: ValidationException, message 'Pipeline execution with ARN <arn> ... status \'Stopping\'. Only pipelines with \'Executing\' status can be stopped.'
  actual:   AssertionError: the call was expected to be refused but was accepted: {'PipelineExecutionArn': 'arn:aws:sagemaker:...:pipeline/sim2real-stopping-.../execution/4m5j63e80nyz', 'HTTPStatusCode': 200}

Cause 4 — sagemaker.selective-execution-from-still-executing-source-rejected:
  expected: ValidationException, "Source pipeline execution '<arn>' with status Executing is not in a valid state for selective execution."
  actual:   AssertionError: the request was expected to be refused but was accepted: {'PipelineExecutionArn': '.../execution/0u9j6zo4c7lv', 'HTTPStatusCode': 200}

Cause 5 — sagemaker.selective-execution-without-source-for-dependent-step-rejected:
  expected: ('ValidationException', 'Invalid SourcePipelineExecutionArn: null. The selected steps [Publish] have dependencies on [Collect].')
  actual:   AssertionError: the request was expected to be refused but was accepted: {'PipelineExecutionArn': '.../execution/ka91xardtkf7', 'HTTPStatusCode': 200}

Cause 6 — sagemaker.selective-execution-reruns-selected-step-and-reuses-source-outputs:
  expected: the selective run lists ['Collect', 'Publish']; 'Collect' Succeeded with SelectiveExecutionResult={'SourcePipelineExecutionArn': <source>} and the source run's outputs
  actual:   AssertionError: the selective run lists steps ['Publish']

(Pipeline names, execution ids and ARNs above are per-run values; the statuses, error codes and message templates are the requirement.)

## Steps to Reproduce
Shared setup: iam:CreateRole trusting sagemaker.amazonaws.com.

Cause 1: sagemaker:CreatePipeline with PipelineDefinition Parameters [{"Name":"ShardCount","Type":"Integer","DefaultValue":"three"}]. Expect ValidationException 'Parameter Default Value for Parameter Name [ShardCount] is invalid.' and DescribePipeline -> ResourceNotFound; the emulator answers 200 with a PipelineArn.

Cause 2: CreatePipeline with Parameters [{"Name":"Rounds","Type":"Integer","DefaultValue":2}], then StartPipelineExecution with PipelineParameters [{"Name":"Rounds","Value":"three"}]. Expect the 'incompatible value' ValidationException and ListPipelineExecutions == []; the emulator answers 200 and creates the execution. (StartPipelineExecution with [{"Name":"Epochs","Value":"3"}] is already refused correctly.)

Cause 3: start a pipeline whose first step is a Callback so the run holds in Executing; StopPipelineExecution with token T1 (accepted), wait for status Stopping, StopPipelineExecution with T1 again (accepted, idempotent), then StopPipelineExecution with a NEW token. Expect ValidationException 'Pipeline execution with ARN ... status \'Stopping\'. Only pipelines with \'Executing\' status can be stopped.'; the emulator answers 200.

Cause 4: two-step callback pipeline; start a run and leave step 1 waiting (Executing); StartPipelineExecution with SelectiveExecutionConfig={'SourcePipelineExecutionArn': <that run>, 'SelectedSteps':[{'StepName':'Publish'}]}. Expect the 'not in a valid state for selective execution' ValidationException and no new run; the emulator answers 200.

Cause 5: same pipeline; StartPipelineExecution with SelectiveExecutionConfig={'SelectedSteps':[{'StepName':'Publish'}]} and no SourcePipelineExecutionArn. Expect 'Invalid SourcePipelineExecutionArn: null. The selected steps [Publish] have dependencies on [Collect].'; the emulator answers 200.

Cause 6: run the two-step pipeline to Succeeded, then StartPipelineExecution selecting only 'Publish' with that run as SourcePipelineExecutionArn; answer the callback and let it succeed. ListPipelineExecutionSteps on the selective run must list both 'Collect' and 'Publish'; the emulator lists only 'Publish'.
