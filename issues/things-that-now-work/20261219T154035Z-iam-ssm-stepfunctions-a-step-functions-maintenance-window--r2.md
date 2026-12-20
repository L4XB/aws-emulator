Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__ssm__stepfunctions.maintenance-window-task-starts-ssm-prefixed-state-machine-under-managed-window-policy
Issue-Key: iam__ssm__stepfunctions.maintenance-window-task-starts-ssm-prefixed-state-machine-under-managed-window-policy|_poll#19|Timeout|time.sleep(pause)
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sfn#AWSStepFunctions com.amazonaws.ssm#AmazonSSM
Issue-Commit: a546089b00f430142a93e7c9c3909fa6df3a96e9

# iam__ssm__stepfunctions: a STEP_FUNCTIONS maintenance-window task never produces a terminal window execution — the check hangs until it is killed

> _Note: this issue was identified against the code base at commit `a546089b00f430142a93e7c9c3909fa6df3a96e9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeMaintenanceWindowExecutions

## Description
Cause 1 of 1: a one-time maintenance window that has a STEP_FUNCTIONS task registered with it never reports a run that reaches a terminal MaintenanceWindowExecutionStatus, so every client that waits for the window to finish waits forever. Failing check id: iam__ssm__stepfunctions.maintenance-window-task-starts-ssm-prefixed-state-machine-under-managed-window-policy.

AWS: Systems Manager opens one window execution per occurrence the window's Schedule names and runs every task registered with it. Smithy (services/service-com-amazonaws-ssm-amazonssm/smithy-model/com-amazonaws-ssm-amazonssm.json): RegisterTaskWithMaintenanceWindow takes TaskType (MaintenanceWindowTaskType enum, here STEP_FUNCTIONS), TaskArn (MaintenanceWindowTaskArn — "for STEP_FUNCTIONS tasks, the value is the state machine ARN"), ServiceRoleArn and TaskInvocationParameters.StepFunctions.Input; DescribeMaintenanceWindowExecutions returns WindowExecutions whose Status leaves PENDING/IN_PROGRESS for a terminal value (SUCCESS/FAILED/...), and DescribeMaintenanceWindowExecutionTasks then reports WindowExecutionTaskIdentities carrying (TaskArn, TaskType, Status). On AWS the registered state machine is started once with the task's Input, its execution SUCCEEDS, the window task execution reports SUCCESS and the run reports SUCCESS. Recorded behavior only for the exact timing: the recording of this check completed inside the budget the suite allots it (60 s).

Emulator: the check never gets that far — it is killed by the suite with `Error: Check timed out after 60.0s`, having produced no assertion at all. Nothing in the run reaches a terminal status in the time AWS needed: the window execution stays absent/non-terminal while the check polls DescribeMaintenanceWindowExecutions, so DescribeMaintenanceWindowExecutionTasks, StepFunctions ListExecutions and DescribeExecution are never reached. Hypothesis: services/service-com-amazonaws-ssm-amazonssm/src/state/maintenance_window_runs.rs states that the lead-in a Schedule names "is a wait the CLIENT asked for, so it is sat out rather than compressed" and that a dispatch whose work another component keeps — a state machine execution — "is left to the clock", so a window whose first occurrence is minutes out plus the per-level RUN_STEP spans cannot reach a terminal run inside the budget this operation is exercised under, and the STEP_FUNCTIONS dispatch in src/state/maintenance_window_dispatch.rs is never observed to finish.

Why: a client that registers a STEP_FUNCTIONS task and then waits for DescribeMaintenanceWindowExecutions to report a finished run — the documented way to learn whether a window's work succeeded — never sees one, and never sees the state machine execution the window should have started with the task's Input. Automation that gates on the window run (SSM-driven Step Functions pipelines) blocks indefinitely instead of completing.

Fix: the maintenance-window run/dispatch state of the SSM service — src/state/maintenance_window_runs.rs (when an occurrence's run is opened and how its levels settle) and src/state/maintenance_window_dispatch.rs (observing a STEP_FUNCTIONS dispatch's state machine execution through to a terminal outcome), with DescribeMaintenanceWindowExecutions / DescribeMaintenanceWindowExecutionTasks reporting the resulting statuses.

Traces: check iam__ssm__stepfunctions.maintenance-window-task-starts-ssm-prefixed-state-machine-under-managed-window-policy (the only failing check of this cause); see also the already-open, separate issue 20261201T164352Z-cloudformation-ec2-ssm-a-maintenance-window-automation-task.md, which covers an AUTOMATION task and does not cover this one.

## Evidence
Expected (AWS): after RegisterTaskWithMaintenanceWindow(TaskType=STEP_FUNCTIONS, TaskArn=<SSM-prefixed state machine ARN>, ServiceRoleArn=<window role>, TaskInvocationParameters={StepFunctions:{Input:<payload>}}), DescribeMaintenanceWindowExecutions(WindowId=mw-...) eventually reports a WindowExecution with Status=SUCCESS; DescribeMaintenanceWindowExecutionTasks for that WindowExecutionId reports exactly [(stateMachineArn, 'STEP_FUNCTIONS', 'SUCCESS')]; StepFunctions ListExecutions reports exactly one execution of that machine and DescribeExecution reports status=SUCCEEDED with input and output equal to the task's Input payload. The whole sequence completed inside the suite's 60 s budget when recorded.

Actual (emulator): no terminal window execution is ever reported; the check is terminated by the harness with `Error: Check timed out after 60.0s` while still polling DescribeMaintenanceWindowExecutions for a run whose Status is outside ('PENDING','IN_PROGRESS'). No window task execution and no state machine execution are observed.

## Steps to Reproduce
1. iam:CreateRole a role trusted by states.amazonaws.com (state machine execution role) and a role trusted by ssm.amazonaws.com with the statements of AmazonSSMMaintenanceWindowRole inline (states:StartExecution/DescribeExecution on arn:aws:states:*:*:stateMachine:SSM* and :execution:SSM*).
2. stepfunctions:CreateStateMachine name='SSM-<unique>', a single Pass state with End=true, roleArn=<execution role>, type=STANDARD.
3. ssm:CreateMaintenanceWindow with Schedule='at(<now+2min, %Y-%m-%dT%H:%M:00>)', Duration=1, Cutoff=0, AllowUnassociatedTargets=true.
4. ssm:RegisterTaskWithMaintenanceWindow(WindowId, TaskArn=<state machine ARN>, TaskType='STEP_FUNCTIONS', ServiceRoleArn=<window role>, Priority=1, TaskInvocationParameters={'StepFunctions': {'Input': '{"probe": "..."}'}}).
5. Poll ssm:DescribeMaintenanceWindowExecutions(WindowId) for a WindowExecution whose Status is not PENDING/IN_PROGRESS — none ever appears; the check is killed at 60 s. On AWS the run reports SUCCESS, the task identity reports (TaskArn, STEP_FUNCTIONS, SUCCESS) and the state machine has exactly one SUCCEEDED execution whose input and output are the task's Input.

## Resolution

What left the window non-terminal was WHEN its run opened. A window opened a run only once the
clock had reached an occurrence its `Schedule` named, so a window scheduled minutes ahead had run
nothing at all while its client was waiting — the lead-in was sat out rather than compressed, which
`services/service-com-amazonaws-ssm-amazonssm/src/state/maintenance_window_runs.rs` stated as the
rule. The gap between CREATING a window and the first instant its schedule names is now treated as
the provisioning span of the work the window was created for: an occurrence standing inside
`FIRST_RUN_LEAD` (five minutes) of the create opens its run from the instant the window first had
work to run (`first_run_owed_at`, the earliest task registration, never before the window's own
`StartDate` activation), and the clock carries it to a terminal status from there. A first
occurrence further ahead than the lead — hours or days out, as a daily or weekly body names — is
still waited out, and so is every occurrence after the first. Each run is still recorded against
the occurrence it was opened for (`MaintenanceWindowExecutionRecord::occurrence`), so that
occurrence opens exactly one run however often the window is read and the window's reported
upcoming executions start past it.

Driven by the unit table over the lead's bounds in
`maintenance_window_runs.rs`, by
`services/service-com-amazonaws-ssm-amazonssm/tests/all/maintenance_window_first_run_inside_the_lead.rs`
(occurrences a minute, two minutes, four minutes and the whole lead ahead opening one run whose
`StartTime` stands between the create and the read; a minute past the lead, an hour, a day and
thirty days ahead opening none; a brought-forward run settling SUCCESS and consuming its
occurrence) and by the rows of `all/maintenance_window_first_run.rs` that stand beyond the lead.
