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
Issue-Commit: cdba6db6ff02efde3fdbe1345343f6d8cbdfd154

# ssm maintenance window executions are never recorded, so DescribeMaintenanceWindowExecutions stays empty

> _Note: this issue was identified against the code base at commit `cdba6db6ff02efde3fdbe1345343f6d8cbdfd154`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeMaintenanceWindowExecutions

## Description
One net-new wire divergence of the ssm emulator, replayed from the simparity-wire-aws-v1 corpus (divergence cluster ssm|DescribeMaintenanceWindowExecutions|status=200->200, affected_count 1, no owning issue and no stub).

Cause 1 of 1: a maintenance window whose schedule has come due never produces a window execution, so DescribeMaintenanceWindowExecutions answers with an empty list forever (fixture ssm-maintenance-window-daily-window-first-automation-execution, step task#6, HTTP 200 vs 200).

  AWS: DescribeMaintenanceWindowExecutions takes a required WindowId (MaintenanceWindowId, length 20..20, pattern ^mw-[0-9a-f]{17}$) and returns DescribeMaintenanceWindowExecutionsResult.WindowExecutions, a list of com.amazonaws.ssm#MaintenanceWindowExecution; it is paginated (inputToken/outputToken NextToken, items WindowExecutions, pageSize MaxResults range 10..100) and its only modelled error is InternalServerError (500). Smithy (shape MaintenanceWindowExecution): WindowId (same pattern as the request), WindowExecutionId (length 36..36, pattern ^[0-9a-fA-F]{8}\-[0-9a-fA-F]{4}\-[0-9a-fA-F]{4}\-[0-9a-fA-F]{4}\-[0-9a-fA-F]{12}$, "The ID of the maintenance window execution"), Status (enum MaintenanceWindowExecutionStatus, "The status of the execution"), StatusDetails (length 0..250), StartTime (DateTime, "The time the execution started"), EndTime (DateTime, "The time the execution finished"). When a registered window with a registered task reaches its scheduled time, AWS runs it and records exactly one MaintenanceWindowExecution per run: the row carries the requested WindowId, a freshly minted WindowExecutionId in the UUID form the pattern requires, StartTime and (once finished) EndTime, and Status advancing to a terminal value — SUCCESS for a task that succeeded. The window id, execution id and timestamps are per-run values; the requirement is that one row exists for the run and that its Status reaches the terminal value the run earned.

  Emulator: no row is ever produced. The replay polls DescribeMaintenanceWindowExecutions for the window and gets {"WindowExecutions": []} on every attempt; after 7 attempts the poll is capped at its 60 s budget with $.WindowExecutions[0] still missing and $.WindowExecutions[0].Status never in ['SUCCESS']. The window and its AUTOMATION task were registered successfully in the earlier steps of the same fixture (those steps pass), so the gap is that the window's schedule never fires an execution and nothing is written to the execution history — not that the registration was rejected.

  Why: the whole point of a maintenance window is deferred, scheduled work, and DescribeMaintenanceWindowExecutions is the only way a client learns that the scheduled run happened and how it ended. A client that registers a window and then waits for its first execution waits forever: it cannot distinguish 'not due yet' from 'ran and failed', every downstream call that needs a WindowExecutionId (DescribeMaintenanceWindowExecutionTasks, DescribeMaintenanceWindowExecutionTaskInvocations, GetMaintenanceWindowExecution) has no id to pass, and automation driven from a window silently never runs while the control-plane calls that set it up all report success.

  Fix: the ssm crate's maintenance-window scheduler and its execution-history state — whatever advances a registered window's schedule to a run and appends a MaintenanceWindowExecution record that DescribeMaintenanceWindowExecutions reads. The DescribeMaintenanceWindowExecutions handler itself is answering correctly for an empty history; the history is what is never written.

  Traces: ssm-maintenance-window-daily-window-first-automation-execution#task#6.

  Related but NOT covering this cause: open issue 20261201T164352Z-cloudformation-ec2-ssm-a-maintenance-window-automation-task.md concerns a window AUTOMATION task that reports SUCCESS without acting, i.e. a run that DOES get recorded, and 20261216T215252Z-ssm-8-net-new-divergences-run-command-invocations.md covers other maintenance-window symptoms; this replay reports this cluster as owned by no open issue, so no existing issue carries its replay key.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true ("/__admin/health answered 200 and the :43225 data listener accepts"), 493 fixtures replayed, 2874 steps total, 2829 passed, 29 mismatched, 1 errored, 15 blocked, score 98.4%, 23 divergence clusters, bootstrap_signal=false. This cluster carries neither a stub_path nor an owned_by.

service=ssm | DescribeMaintenanceWindowExecutions | status: expected 200, got 200 | fixture ssm-maintenance-window-daily-window-first-automation-execution, step task#6 (affected: ssm-maintenance-window-daily-window-first-automation-execution#task#6)

Reported divergences (expected = recorded AWS response, got = emulator):
  $: poll capped at 60s — expected {'WindowExecutions': [{'WindowId': 'mw-53d443b5ad5ff381a', 'WindowExecutionId': '<shaped-not-asserted>', 'Status': 'SUCCESS', 'StartTime': '<shaped-not-asserted>', 'EndTime': '<shaped-not-asserted>'}]}, got {'WindowExecutions': []}
  $.WindowExecutions[0]: missing (expected one MaintenanceWindowExecution row, got None)
  $.WindowExecutions[0].Status: poll: not in ['SUCCESS'] after 7 attempt(s) (expected 'SUCCESS', got None)

The recorded WindowExecutionId, StartTime and EndTime are shape-asserted only, so they are not value requirements; the window id 'mw-53d443b5ad5ff381a' is the id this run's CreateMaintenanceWindow minted. The requirement is that exactly one execution row exists for the window once its schedule has come due, carrying that window's own id, a UUID-form WindowExecutionId, StartTime/EndTime and a terminal Status of SUCCESS for a task that succeeded. The emulator serves an empty list indefinitely.

Model evidence (smithy_query against services/service-com-amazonaws-ssm-amazonssm/smithy-model/com-amazonaws-ssm-amazonssm.json): operation DescribeMaintenanceWindowExecutions — input WindowId (required, MaintenanceWindowId, length 20..20, pattern ^mw-[0-9a-f]{17}$), Filters (MaintenanceWindowFilterList, length 0..5), MaxResults (range 10..100), NextToken; output WindowExecutions (MaintenanceWindowExecutionList) + NextToken; paginated items=WindowExecutions; sole error InternalServerError (500). Shape MaintenanceWindowExecution — WindowId, WindowExecutionId (length 36..36, UUID pattern), Status (enum MaintenanceWindowExecutionStatus), StatusDetails (length 0..250), StartTime (DateTime), EndTime (DateTime).

## Steps to Reproduce
1. git_clone() the repository and build/boot the emulator from that checkout.
2. replay_wire_corpus() over trace set simparity-wire-aws-v1.
3. Walk fixture ssm-maintenance-window-daily-window-first-automation-execution: CreateMaintenanceWindow with a daily schedule, then RegisterTaskWithMaintenanceWindow with an AUTOMATION task (these earlier steps pass).
4. At step task#6, poll DescribeMaintenanceWindowExecutions with that WindowId until a row appears.
5. Observe that WindowExecutions stays [] for the whole 60 s / 7-attempt poll budget — no MaintenanceWindowExecution is ever recorded, so WindowExecutions[0].Status never reaches SUCCESS and no WindowExecutionId is available for the follow-on execution/task/invocation describes.
