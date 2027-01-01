Issue-Source: trace-sweep-divergence
Issue-Trace: maintenance-window-task-client-token-reuse-with-changed-priority
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: maintenance-window-task-client-token-reuse-with-changed-priority ssm-create-association-schedule-below-half-hour-and-unsupported-forms ssm-rate-control-start-parameter-refusals ssm-automation-lifecycle-describe-steps-and-stop ssm-maintenance-window-daily-window-first-automation-execution
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|RegisterTaskWithMaintenanceWindow|4xx->2xx|$.__type
Issue-Key: ssm|RegisterTaskWithMaintenanceWindow|4xx->2xx|status
Issue-Key: ssm|CreateAssociation|4xx->4xx|$.Message
Issue-Key: ssm|StartAutomationExecution|4xx->4xx|$.Message
Issue-Key: ssm|StartAutomationExecution|4xx->4xx|$.message
Issue-Key: ssm|DescribeAutomationStepExecutions|2xx->2xx|$.StepExecutions[*].StepStatus
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.ExecutedBy
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: 01288ea6c92b1ed8c19146cd2e85eb20801de251

# ssm automation and maintenance-window control plane: missing idempotency and stop propagation, wrong refusal messages

> _Note: this issue was identified against the code base at commit `01288ea6c92b1ed8c19146cd2e85eb20801de251`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterTaskWithMaintenanceWindow

## Description
Six net-new divergences in the Automation / Maintenance Windows / State Manager control plane: one idempotency guard is not enforced at all, a stop does not propagate to the execution's steps, one executor identity is reported in a shape the recording does not accept, and three refusals carry emulator-authored message text instead of AWS's.

Cause 1 of 6: RegisterTaskWithMaintenanceWindow does not detect ClientToken reuse with changed parameters (fixture maintenance-window-task-client-token-reuse-with-changed-priority, step task#5).
  AWS: Smithy: RegisterTaskWithMaintenanceWindow.ClientToken carries @idempotencyToken (length 1..64) and the operation models IdempotentParameterMismatch (client error, httpError 400). Replaying the same ClientToken with a different Priority must be refused 400 with __type IdempotentParameterMismatch; replaying it with identical parameters must return the original WindowTaskId.
  Emulator: HTTP 200 with a normal RegisterTaskWithMaintenanceWindowResult and no __type — the re-registration is accepted as if it were a fresh request.
  Why: idempotency tokens exist so a client can retry safely; accepting a token reuse that changes Priority means a retried-with-edits call silently diverges the window's task set instead of being refused, and the client never learns its retry was not idempotent.
  Fix: the RegisterTaskWithMaintenanceWindow handler's idempotency-token bookkeeping in maintenance-window state — record the token with the request fingerprint and raise IdempotentParameterMismatch when they disagree.
  Traces: maintenance-window-task-client-token-reuse-with-changed-priority#task#5.

Cause 2 of 6: StopAutomationExecution does not propagate Cancelled to the execution's steps (fixture ssm-automation-lifecycle-describe-steps-and-stop, step task#7).
  AWS: Smithy: DescribeAutomationStepExecutions returns StepExecutions: list<StepExecution>, whose StepStatus is an AutomationExecutionStatus enum including Cancelled. Recorded behavior: after the automation is stopped, the in-flight step is reported with StepStatus 'Cancelled'.
  Emulator: StepExecutions[0].StepStatus stays 'Success' — the step is allowed to complete and is reported as having succeeded.
  Why: a client that stops an automation and then reads back its steps to confirm the cancellation is told the work it cancelled actually succeeded, which is the opposite verdict and corrupts any audit or compensation logic built on step status. (The sibling GetAutomationExecution divergence on this fixture is already owned by 20261225T040131Z-ssm-automation-step-execution-filters-are-ignored-and.md; the DescribeAutomationStepExecutions cluster named here came back un-owned and is net-new.)
  Fix: the StopAutomationExecution handler / automation execution state — cancelling an execution must transition its non-terminal step executions to Cancelled, which DescribeAutomationStepExecutions then projects.
  Traces: ssm-automation-lifecycle-describe-steps-and-stop#task#7 (cluster also covers #task#8).

Cause 3 of 6: CreateAssociation's unsupported-schedule refusal truncates AWS's message (fixture ssm-create-association-schedule-below-half-hour-and-unsupported-forms, step task#3).
  AWS: Smithy: CreateAssociation.ScheduleExpression targets ScheduleExpression (length 1..256) and the operation models InvalidSchedule (client, httpError 400). Recorded behavior: the message is 'Schedule expression <expr> is currently not accepted. Supported expressions are every half, 1, 2, 4, 8 or 12 hour(s), every specified day and time of the week, or a specific day in a specific week of the month Supported examples are: cron(0 0/30 * 1/1 * ? *), cron(0 0 0/4 1/1 * ? *), cron(0 0 10 ? * SUN *), cron(0 0 10 ? * * *), cron(0 0 ? * TUE#2 *)' — only <expr> is taken from the request (the rejected ScheduleExpression, echoed verbatim); the rest, including the five cron examples, is fixed text.
  Emulator: the same prefix but the tail reads '... every specified day and time of the week, or a specific date.' — it ends the sentence differently and omits the Supported-examples clause entirely.
  Why: the examples clause is the actionable half of the message — it tells the caller which forms to use. A client or operator shown the truncated sentence has no guidance, and message assertions against AWS fail.
  Fix: the CreateAssociation schedule validator's message template.
  Traces: ssm-create-association-schedule-below-half-hour-and-unsupported-forms#task#3.

Cause 4 of 6: StartAutomationExecution's rate-control refusal uses non-AWS message text (fixture ssm-rate-control-start-parameter-refusals, step task#2).
  AWS: Smithy: StartAutomationExecution.TargetParameterName targets AutomationParameterKey (length 1..50) and Targets targets AutomationTargets (length 0..1); the operation models InvalidAutomationExecutionParametersException (client, httpError 400). Recorded behavior: the Message member reads exactly 'TargetParameterName must be specified for rate control. ' — all fixed text, including the trailing space.
  Emulator: 'TargetParameterName must be specified with Targets' — a different sentence (the status and error type match).
  Why: the sentence names the feature AWS refuses on ('rate control'), which is what an operator searches for; substituting a paraphrase breaks text matching and misnames the condition.
  Fix: the StartAutomationExecution rate-control validation message template.
  Traces: ssm-rate-control-start-parameter-refusals#task#2 (cluster also covers #task#3).

Cause 5 of 6: StartAutomationExecution's maxErrors constraint report emits the modeled pattern without its anchors (fixture ssm-rate-control-start-parameter-refusals, step task#4).
  AWS: Smithy: StartAutomationExecution.MaxErrors targets MaxErrors with @pattern ^([1-9][0-9]*|[0]|[1-9][0-9]%|[0-9]%|100%)$ (length 1..7). AWS's constraint report quotes that pattern verbatim, anchors included: "1 validation error detected: Value at 'maxErrors' failed to satisfy constraint: Member must satisfy regular expression pattern: ^([1-9][0-9]*|[0]|[1-9][0-9]%|[0-9]%|100%)$". The fixed text is the '1 validation error detected: Value at ... failed to satisfy constraint: Member must satisfy regular expression pattern: ' frame; the member path and the pattern come from the model.
  Emulator: the same frame but with the pattern rendered as '([1-9][0-9]*|[0]|[1-9][0-9]%|[0-9]%|100%)' — leading ^ and trailing $ stripped.
  Why: the quoted pattern is what a caller feeds back into its own validator or shows a user; without anchors it is a different regular expression (it matches any string containing a valid fragment), so a client that trusts the reported constraint accepts values AWS refuses.
  Fix: the shared constraint-violation serializer that renders @pattern into validation messages — it must emit the modeled pattern unmodified. The same stripping is likely to affect every @pattern-bearing member in this service.
  Traces: ssm-rate-control-start-parameter-refusals#task#4.

Cause 6 of 6: GetAutomationExecution reports an ExecutedBy for a maintenance-window-invoked automation in a form the recording does not accept (fixture ssm-maintenance-window-daily-window-first-automation-execution, step task#12).
  AWS: Smithy: AutomationExecution.ExecutedBy is the identity that started the execution; its concrete form for a maintenance-window-invoked automation is recorded behavior only, and the recording asserts it by shape rather than by value, which the emulator's value fails.
  Emulator: 'arn:aws:sts::000000000000:assumed-role/<window-service-role-name>/SSM-MaintenanceWindow'.
  Why: ExecutedBy is how a caller attributes an automation run to the window that triggered it; a form the service never emits breaks attribution and any ARN parsing built on it. Hypothesis: AWS reports the maintenance window's service role in IAM role-ARN form (arn:aws:iam::<account>:role/<role-name>) rather than as an STS assumed-role ARN with an SSM-MaintenanceWindow session name.
  Fix: the automation-execution record written when a maintenance-window task starts an automation — the ExecutedBy value it stores, projected by GetAutomationExecution.
  Traces: ssm-maintenance-window-daily-window-first-automation-execution#task#12.

## Evidence
Replay of trace set simparity-wire-aws-v1. All six clusters returned verdict=mismatch with owned_by=[] and stub_path="".

1. maintenance-window-task-client-token-reuse-with-changed-priority#task#5 — RegisterTaskWithMaintenanceWindow, expected_status 400, actual_status 200: 'status: expected 400, got 200'; '$.__type: missing (expected IdempotentParameterMismatch, got None)'.
2. ssm-automation-lifecycle-describe-steps-and-stop#task#7 — DescribeAutomationStepExecutions, 200 -> 200, affected_count 2 (also #task#8): '$.StepExecutions[0].StepStatus: value_mismatch (expected Cancelled, got Success)'.
3. ssm-create-association-schedule-below-half-hour-and-unsupported-forms#task#3 — CreateAssociation, 400 -> 400: '$.Message: value_mismatch (expected \'Schedule expression cron(0 0 ? * MON-FRI *) is currently not accepted. Supported expressions are every half, 1, 2, 4, 8 or 12 hour(s), every specified day and time of the week, or a specific day in a specific week of the month Supported examples are: cron(0 0/30 * 1/1 * ? *), cron(0 0 0/4 1/1 * ? *), cron(0 0 10 ? * SUN *), cron(0 0 10 ? * * *), cron(0 0 ? * TUE#2 *)\', got \'Schedule expression cron(0 0 ? * MON-FRI *) is currently not accepted. Supported expressions are every half, 1, 2, 4, 8 or 12 hour(s), every specified day and time of the week, or a specific date.\')'.
4. ssm-rate-control-start-parameter-refusals#task#2 — StartAutomationExecution, 400 -> 400, affected_count 2 (also #task#3): '$.Message: value_mismatch (expected \'TargetParameterName must be specified for rate control. \', got \'TargetParameterName must be specified with Targets\')'.
5. ssm-rate-control-start-parameter-refusals#task#4 — StartAutomationExecution, 400 -> 400: '$.message: value_mismatch (expected "1 validation error detected: Value at \'maxErrors\' failed to satisfy constraint: Member must satisfy regular expression pattern: ^([1-9][0-9]*|[0]|[1-9][0-9]%|[0-9]%|100%)$", got "1 validation error detected: Value at \'maxErrors\' failed to satisfy constraint: Member must satisfy regular expression pattern: ([1-9][0-9]*|[0]|[1-9][0-9]%|[0-9]%|100%)")'.
6. ssm-maintenance-window-daily-window-first-automation-execution#task#12 — GetAutomationExecution, 200 -> 200: '$.AutomationExecution.ExecutedBy: value_mismatch (expected <shaped-not-asserted>, got \'arn:aws:sts::000000000000:assumed-role/sim2real-probe-ssm-mwrole-6d1add3b/SSM-MaintenanceWindow\')'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay maintenance-window-task-client-token-reuse-with-changed-priority through step task#5 — register a maintenance-window task with a ClientToken, then re-register with the same ClientToken and a different Priority; the second call must be refused 400 IdempotentParameterMismatch.
3. Cause 2: replay ssm-automation-lifecycle-describe-steps-and-stop through step task#7 — start an automation, call StopAutomationExecution, then call DescribeAutomationStepExecutions and read StepExecutions[0].StepStatus.
4. Cause 3: replay ssm-create-association-schedule-below-half-hour-and-unsupported-forms step task#3 — CreateAssociation with ScheduleExpression 'cron(0 0 ? * MON-FRI *)' and compare $.Message.
5. Cause 4: replay ssm-rate-control-start-parameter-refusals step task#2 — StartAutomationExecution with Targets but no TargetParameterName and compare $.Message.
6. Cause 5: replay the same fixture step task#4 — StartAutomationExecution with a MaxErrors that violates the modeled pattern and compare the pattern quoted in $.message against the model's @pattern.
7. Cause 6: replay ssm-maintenance-window-daily-window-first-automation-execution through step task#12 — let the window's automation task run, then call GetAutomationExecution and inspect AutomationExecution.ExecutedBy.
