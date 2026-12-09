Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.cancelled-automation-runs-its-on-cancel-step-and-the-default-does-not ssm.on-cancel-naming-an-absent-step-rejected ssm.target-map-value-outside-allowed-pattern-rejected ssm.target-maps-automation-starts-one-child-per-map-with-its-parameters ssm.tag-target-on-parameter-typed-runbook-rejected-as-invalid-target ssm.maintenance-window-automation-step-timeout-ends-the-window-execution-failed
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.cancelled-automation-runs-its-on-cancel-step-and-the-default-does-not|run#15|AssertionError|assert handler.get("StepStatus") == "Success", (
Issue-Key: ssm.on-cancel-naming-an-absent-step-rejected|_refusal#5|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: ssm.target-map-value-outside-allowed-pattern-rejected|run#11|AssertionError|assert got == expected, f"a target map holding {bad!r} answered {got!r}, expected {expected!r}"
Issue-Key: ssm.target-maps-automation-starts-one-child-per-map-with-its-parameters|run#15|KeyError|summary = done["TargetsSummary"]
Issue-Key: ssm.tag-target-on-parameter-typed-runbook-rejected-as-invalid-target|run#14|AssertionError|assert got == ("InvalidTarget", f"Unsupported service=/AWS in ResourceTypeFilter - {_TYPE}"), (
Issue-Key: ssm.maintenance-window-automation-step-timeout-ends-the-window-execution-failed|run#29|AssertionError|assert [(t["TaskType"], t["TaskArn"], t["Status"]) for t in tasks] == [("AUTOMATION", doc, "FAILED")], (
Issue-Commit: 9753d1f86d9d6f9f0fcc7455b6bcaf7617a07490

# ssm: 6 causes — Automation never runs onCancel handlers, accepts an onCancel naming an absent step, omits TargetsSummary, and three target/timeout refusals and statuses diverge

> _Note: this issue was identified against the code base at commit `9753d1f86d9d6f9f0fcc7455b6bcaf7617a07490`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartAutomationExecution

## Description
Six net-new causes in the SSM Automation engine and its maintenance-window integration. Fixed issues 20261127T125407Z-ssm-7-causes-the-automation-engine-does-not.md and 20261204T092615Z-ssm-6-causes-an-automation-step-with-timeoutseconds.md cover other engine gaps (aws:assert/aws:waitFor, onFailure/isCritical, a step with timeoutSeconds never starting); none of them covers the onCancel path, the TargetsSummary projection, or the three refusal/status divergences below.

Cause 1 of 6: a cancelled execution never runs its onCancel step.
AWS: when StopAutomationExecution(Type='Cancel') cancels a run inside a step that declares `onCancel: step:<handler>`, the engine runs that handler step. The cancelled step ends StepStatus 'Cancelled', the onCancel handler runs to StepStatus 'Success' with its Outputs populated, the step the cancelled step would otherwise have flowed to (nextStep) stays 'Pending', and the execution ends AutomationExecutionStatus 'Cancelled'. Reference: AWS Systems Manager Automation actions — onCancel.
Emulator: the onCancel handler is left 'Pending' and never executes. Observed step map after the run ended: {'hold': 'Cancelled', 'afterHold': 'Pending', 'onCancelled': 'Pending'}.
Why: the documented cancellation-cleanup contract does not hold — a runbook that releases a lock, tears down a resource or records a cancellation in its onCancel step performs none of that, so a cancelled automation leaves the estate dirty with no signal to the caller.
Fix: the Automation step scheduler in the SSM crate — the cancellation path must dispatch the cancelled step's onCancel target instead of ending the run.
Traces: ssm.cancelled-automation-runs-its-on-cancel-step-and-the-default-does-not.

Cause 2 of 6: CreateDocument accepts an Automation runbook whose onCancel names a step the runbook lacks.
AWS: the onCancel target is resolved at document-create time. A runbook whose onCancel names an absent step is refused HTTP 400 with code InvalidDocumentContent and message `Unknown step name: "<stepName>" in onCancel` — fixed text `Unknown step name: "`, `" in onCancel`; the variable part is the step name taken from the submitted content. No document is created: DescribeDocument on that name is then refused InvalidDocument with `Document with name <name> does not exist.`
Emulator: answers HTTP 200 and creates the document (DocumentDescription with Status 'Creating', SchemaVersion '0.3', DocumentType 'Automation').
Why: an unrunnable runbook is accepted and only fails — if at all — at execution time, so the author never learns the step name is wrong; a CI gate that relies on CreateDocument validating onCancel passes a broken runbook.
Fix: CreateDocument's Automation content validation (the CreateDocument op handler in the SSM crate) must resolve onCancel (and the same step-reference check it already owes nextStep/onFailure) against the runbook's declared steps.
Traces: ssm.on-cancel-naming-an-absent-step-rejected.

Cause 3 of 6: a target-map value outside a parameter's allowedPattern is refused with a generic message.
AWS: StartAutomationExecution with a TargetMaps value that violates the runbook parameter's allowedPattern is refused with code InvalidAutomationExecutionParametersException and message `Parameter "<parameterName>" has value "<value>" not matching "<allowedPattern>".` — fixed text `Parameter "`, `" has value "`, `" not matching "`, `".`; the three variable parts are the parameter name, the submitted value and the pattern declared in the runbook.
Emulator: correct code, but message `Document <name> doesn't support the values supplied for parameter <parameterName>` — it names the document instead of the pattern and does not quote the offending value.
Why: the caller cannot tell WHICH value failed or WHAT pattern it had to match, so the request cannot be corrected from the refusal; the wording also differs from AWS's.
Fix: the Automation parameter validator used by StartAutomationExecution in the SSM crate must report the per-value pattern failure.
Traces: ssm.target-map-value-outside-allowed-pattern-rejected.

Cause 4 of 6: GetAutomationExecution omits TargetsSummary for a rate-control execution.
AWS: Smithy AutomationExecution$TargetsSummary (target shape TargetsSummary) — `A summary of the child executions that a rate control execution started for its targets. This field is returned only for rate control executions.` A target-maps / rate-control execution is therefore returned WITH TargetsSummary.
Emulator: the AutomationExecution structure has no TargetsSummary key at all for a rate-control run started from TargetMaps, so reading it raises KeyError in the client.
Why: a client cannot learn how many child executions the rate-control run started or their aggregate state; any dashboard or waiter keyed on TargetsSummary breaks on a modelled member.
Fix: the GetAutomationExecution response projection in the SSM crate must populate TargetsSummary from the rate-control execution's child records.
Traces: ssm.target-maps-automation-starts-one-child-per-map-with-its-parameters.

Cause 5 of 6: a tag target on a runbook typed for a non-node resource is refused with the wrong message.
AWS: when a runbook's TargetParameterName is typed for a resource type outside the supported ResourceTypeFilter set (here /AWS::SSM::Parameter), a tag-key target is refused with code InvalidTarget and message `Unsupported service=/AWS in ResourceTypeFilter - <resourceType>` — fixed text `Unsupported service=/AWS in ResourceTypeFilter - `; the variable part is the runbook's declared resource type. The refusal is about the TYPE being unsupported, not about resolution finding nothing.
Emulator: correct code, but message `Targets resolved no resource in this Region to run the automation for` — a resolution-empty message for a type-support refusal.
Why: the caller is told its tag matched nothing and will retry with different tags, when the runbook's target type can never be resolved by tag at all; the request is never corrected.
Fix: StartAutomationExecution's target-resolution path in the SSM crate must check the runbook's declared resource type against the supported ResourceTypeFilter set before (and distinctly from) the empty-resolution case.
Traces: ssm.tag-target-on-parameter-typed-runbook-rejected-as-invalid-target.

Cause 6 of 6: a maintenance-window AUTOMATION task whose step timed out is reported TIMED_OUT instead of FAILED.
AWS: Automation itself reports the run as timed out (AutomationExecutionStatus 'TimedOut' with the step 'TimedOut'), but the maintenance window records that run as FAILED at all three levels — the WindowExecutionTaskIdentity Status, the WindowExecutionTaskInvocationIdentity Status, and the WindowExecution Status are all `FAILED`, not `TIMED_OUT`. Reference: AWS Systems Manager Automation timeout handling and the MaintenanceWindowExecution API reference.
Emulator: the window execution task is reported with Status 'TIMED_OUT', so the window-level status mapping carries Automation's own terminal status through unchanged.
Why: a client or alarm that keys maintenance-window health on FAILED misses a timed-out task entirely, and TIMED_OUT is not the status AWS reports at the window level for this case.
Fix: the maintenance-window task-status mapping in the SSM crate (the window execution/task/invocation status projection) must map a timed-out AUTOMATION run to FAILED.
Traces: ssm.maintenance-window-automation-step-timeout-ends-the-window-execution-failed.

## Evidence
Cause 1: after StopAutomationExecution(Type='Cancel') on a run paused in an aws:sleep step declaring onCancel 'step:onCancelled', the ended execution's steps read {'hold': 'Cancelled', 'afterHold': 'Pending', 'onCancelled': 'Pending'}; expected the onCancelled step at StepStatus 'Success' with Outputs.reached == ['cancel-path'] and the execution 'Cancelled'.
Cause 2: CreateDocument of an Automation runbook with onCancel 'step:onCancelledLater' (no such step) answered 200 with {'DocumentDescription': {'Status': 'Creating', 'DocumentType': 'Automation', 'SchemaVersion': '0.3', ...}}; expected ('InvalidDocumentContent', 'Unknown step name: "onCancelledLater" in onCancel') and DescribeDocument then InvalidDocument.
Cause 3: expected ('InvalidAutomationExecutionParametersException', 'Parameter "Hold" has value "PT10S" not matching "^PT[0-9]S$".'); got ('InvalidAutomationExecutionParametersException', "Document <name> doesn't support the values supplied for parameter Hold").
Cause 4: GetAutomationExecution on a TargetMaps rate-control execution returned an AutomationExecution with no 'TargetsSummary' key (KeyError: 'TargetsSummary').
Cause 5: expected ('InvalidTarget', 'Unsupported service=/AWS in ResourceTypeFilter - /AWS::SSM::Parameter'); got ('InvalidTarget', 'Targets resolved no resource in this Region to run the automation for').
Cause 6: DescribeMaintenanceWindowExecutionTasks returned [('AUTOMATION', 'TIMED_OUT')] for the window's only task; expected one AUTOMATION task of the registered document with Status 'FAILED' (and its invocation and the WindowExecution likewise 'FAILED'), while GetAutomationExecution reports 'TimedOut' with its one step 'TimedOut'.

## Steps to Reproduce
1. CreateDocument an Automation runbook (schemaVersion 0.3) whose first step is aws:sleep Duration PT10M with nextStep 'afterHold' and onCancel 'step:onCancelled', plus aws:executeScript marker steps 'afterHold' and 'onCancelled'. StartAutomationExecution, wait for the hold step to leave Pending, StopAutomationExecution(Type='Cancel'), then GetAutomationExecution and read StepExecutions (Cause 1).
2. CreateDocument the same runbook with onCancel 'step:onCancelledLater' (a step the runbook lacks) — expect InvalidDocumentContent and no document (Cause 2).
3. CreateDocument an Automation runbook with a parameter 'Hold' carrying allowedPattern '^PT[0-9]S$'; StartAutomationExecution with TargetMaps supplying Hold='PT10S' — compare the InvalidAutomationExecutionParametersException message (Cause 3).
4. StartAutomationExecution with TargetMaps producing one child per map, wait for it to end, then GetAutomationExecution and read AutomationExecution.TargetsSummary (Cause 4).
5. CreateDocument an Automation runbook whose TargetParameterName is typed /AWS::SSM::Parameter; StartAutomationExecution with Targets=[{Key:'tag:<k>', Values:['<v>']}] — compare the InvalidTarget message (Cause 5).
6. CreateMaintenanceWindow, RegisterTaskWithMaintenanceWindow(TaskType='AUTOMATION', TaskArn=<runbook whose only step pauses PT90S under timeoutSeconds 15>), let the window fire, then DescribeMaintenanceWindowExecutionTasks / ...TaskInvocations / DescribeMaintenanceWindowExecutions and compare each Status against FAILED (Cause 6).
