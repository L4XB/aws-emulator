Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-maintenance-window-daily-window-first-automation-execution
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-maintenance-window-daily-window-first-automation-execution
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|DescribeMaintenanceWindowExecutions|2xx->2xx|$
Issue-Key: ssm|DescribeMaintenanceWindowExecutions|2xx->2xx|$.WindowExecutions[*]
Issue-Key: ssm|DescribeMaintenanceWindowExecutions|2xx->2xx|$.WindowExecutions[*].Status
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: c459fd16864614df9324609e7535c4043f7acd80

# SSM scheduled maintenance window never produces its first window execution

> _Note: this issue was identified against the code base at commit `c459fd16864614df9324609e7535c4043f7acd80`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeMaintenanceWindowExecutions

## Description
One net-new cause: a maintenance window that has a schedule and a registered AUTOMATION task never materializes a window execution, so DescribeMaintenanceWindowExecutions keeps serving an empty list for that window forever.

Cause 1 of 1: DescribeMaintenanceWindowExecutions returns WindowExecutions: [] for a window whose scheduled occurrence has become due.
AWS: Smithy (com.amazonaws.ssm#AmazonSSM) models DescribeMaintenanceWindowExecutions with required input WindowId (MaintenanceWindowId, @length 20, @pattern ^mw-[0-9a-f]{17}$) and output WindowExecutions: MaintenanceWindowExecutionList of MaintenanceWindowExecution {WindowId, WindowExecutionId (36-char UUID), Status: MaintenanceWindowExecutionStatus enum PENDING|IN_PROGRESS|SUCCESS|FAILED|TIMED_OUT|CANCELLING|CANCELLED|SKIPPED_OVERLAPPING, StatusDetails, StartTime, EndTime}; the model says nothing about when an execution is created, so the scheduling rule is recorded behavior only. The recording shows that once an enabled window with a (daily) schedule reaches its due time and carries a registered AUTOMATION task, AWS creates exactly one window execution for that occurrence and drives it to a terminal Status 'SUCCESS' with StartTime and EndTime set, and DescribeMaintenanceWindowExecutions for that WindowId then lists that execution (WindowId echoing the requested window id, WindowExecutionId generated).
Emulator: the response is a 200 carrying WindowExecutions: [] and stays that way — the fixture polled for WindowExecutions[0].Status in ['SUCCESS'] 7 times until the 60 s cap and the list never gained an element, so no window execution is ever created and none ever reaches a terminal status.
Why: a client that creates a maintenance window, registers a task and then waits for the window's first occurrence to run hangs indefinitely and concludes the window is broken. Because no WindowExecutionId is ever issued, every downstream read keyed off one (GetMaintenanceWindowExecution, DescribeMaintenanceWindowExecutionTasks, GetMaintenanceWindowExecutionTaskInvocation) is unreachable, and any workflow that relies on windows to drive automation/patching on a schedule silently never fires while the control-plane calls all report success.
Fix: maintenance-window execution state and the scheduler that advances it — a due window occurrence must materialize a window execution (new WindowExecutionId, StartTime, Status progressing PENDING/IN_PROGRESS to a terminal SUCCESS with EndTime) and run its registered tasks; the DescribeMaintenanceWindowExecutions handler must then read those executions for the requested WindowId. This is distinct from the open issue 20261209T123728Z-ssm-association-and-maintenance-window-execution-state-is.md, which covers executions that DO exist but omit StatusDetails/Parameters; here no execution is created at all, so that issue does not cover it.
Traces: ssm-maintenance-window-daily-window-first-automation-execution#task#6

## Evidence
Replay of simparity-wire-aws-v1, fixture ssm-maintenance-window-daily-window-first-automation-execution, step task#6, operation DescribeMaintenanceWindowExecutions, status matched at 200 on both sides:
- Expected body: {"WindowExecutions": [{"WindowId": "<the window's mw- id>", "WindowExecutionId": <generated>, "Status": "SUCCESS", "StartTime": <timestamp>, "EndTime": <timestamp>}]} (the id, times and execution id are per-run values; the requirement is one execution for the due occurrence reaching Status 'SUCCESS').
- Actual body: {"WindowExecutions": []}.
- $.WindowExecutions[0]: missing. $.WindowExecutions[0].Status: poll 'not in [SUCCESS] after 7 attempt(s)', poll capped at 60 s.

## Steps to Reproduce
1. Replay the simparity-wire-aws-v1 wire corpus against the emulator.
2. Fixture ssm-maintenance-window-daily-window-first-automation-execution creates a maintenance window with a daily schedule, registers an AUTOMATION task on it and waits for the window's first occurrence.
3. At step task#6 it calls DescribeMaintenanceWindowExecutions with that WindowId and polls for WindowExecutions[0].Status == 'SUCCESS'.
4. Observe the emulator returns 200 with WindowExecutions: [] on every poll until the cap, instead of the single SUCCESS window execution AWS records.
