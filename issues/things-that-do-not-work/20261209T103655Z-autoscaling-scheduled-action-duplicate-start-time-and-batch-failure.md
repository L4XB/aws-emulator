Issue-Source: trace-sweep-divergence
Issue-Trace: scheduled-action-start-time-taken-by-another-action-rejected
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: scheduled-action-start-time-taken-by-another-action-rejected autoscaling-batch-put-scheduled-action-duplicate-name-refused-per-entry
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling|PutScheduledUpdateGroupAction|4xx->2xx|$.ErrorResponse
Issue-Key: autoscaling|PutScheduledUpdateGroupAction|4xx->2xx|status
Issue-Key: autoscaling|BatchPutScheduledUpdateGroupAction|2xx->2xx|$.BatchPutScheduledUpdateGroupActionResponse.BatchPutScheduledUpdateGroupActionResult.FailedScheduledUpdateGroupActions.member[*]
Issue-Key: autoscaling|DescribeScheduledActions|2xx->2xx|$.DescribeScheduledActionsResponse.DescribeScheduledActionsResult.ScheduledUpdateGroupActions.member[*]
Issue-Key: autoscaling|DescribeScheduledActions|2xx->2xx|$.DescribeScheduledActionsResponse.DescribeScheduledActionsResult.ScheduledUpdateGroupActions.member
Issue-Commit: ae4cf013b972e56d09d6ce5d20f2d54091f00478

# Scheduled action duplicate start-time and batch failure entries wrong

> _Note: this issue was identified against the code base at commit `ae4cf013b972e56d09d6ce5d20f2d54091f00478`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutScheduledUpdateGroupAction

## Description
Four causes in the scheduled-action uniqueness rules: the emulator does not enforce 'one action per start time' at all, and its batch variant reports failures with the wrong entry, code and message.

Cause 1 of 4: PutScheduledUpdateGroupAction with a StartTime already taken by another action on the same group. AWS: HTTP 400 Type=Sender Code=AlreadyExists (Smithy: PutScheduledUpdateGroupAction models AlreadyExistsFault with awsQueryError code AlreadyExists, httpError 400), Message 'Scheduled action with this scheduled start time already exists' — entirely fixed text, no interpolation. Emulator: HTTP 200, no ErrorResponse: the second action is created. Why: a client relying on the service to serialise competing schedulers silently ends up with two conflicting actions firing at the same instant. Fix: PutScheduledUpdateGroupAction validation/state — reject a StartTime already held by a different ScheduledActionName in the same group with that error. Traces: scheduled-action-start-time-taken-by-another-action-rejected#task#4.

Cause 2 of 4: the read-back of cause 1 — DescribeScheduledActions returns BOTH actions for the group where AWS has exactly one (the first-created). Why: group state diverges permanently after the missing refusal, so every later schedule computation differs. Fix: same state rule (the second action must never be stored). Traces: scheduled-action-start-time-taken-by-another-action-rejected#task#5.

Cause 3 of 4: BatchPutScheduledUpdateGroupAction per-entry failures. AWS: HTTP 200 with FailedScheduledUpdateGroupActions listing ONE entry per failing request, each naming that entry's own ScheduledActionName, with ErrorCode 'ValidationError' and the short reason for that entry — 'Duplicate scheduled action name' for a name repeated inside the batch, and 'A future action already exists with the same scheduled start time' for the start-time collision. Emulator: every failed entry carries the SAME ScheduledActionName (the duplicated one), ErrorCode 'AlreadyExists' and Message 'ScheduledUpdateGroupAction by this name already exists - A scheduled action with the name <name> already exists' — wrong per-entry identity, wrong code, wrong text, and the start-time collision is reported as a name collision. Why: a batch client keys retries off FailedScheduledUpdateGroupActions[].ScheduledActionName; with every entry naming the same action it cannot tell which requests to resubmit, and it re-sends entries that actually succeeded. Fix: the BatchPutScheduledUpdateGroupAction handler's per-entry failure construction — evaluate each entry independently, attribute the failure to that entry's name, and emit the per-entry ErrorCode/ErrorMessage pair above. Traces: autoscaling-batch-put-scheduled-action-duplicate-name-refused-per-entry#task#7.

Cause 4 of 4: the read-back of cause 3 — DescribeScheduledActions is missing the action that AWS created from the batch's valid entry (expected member with ScheduledActionName 'sim2real-probe-sched-5c5db950', its StartTime/Time, DesiredCapacity and ScheduledActionARN). The emulator failed the whole entry set, so a legal entry was dropped. Why: partial-success semantics are the point of the batch API; dropping valid entries loses schedules the client was told nothing about. Fix: same handler — apply every non-failing entry. Traces: autoscaling-batch-put-scheduled-action-duplicate-name-refused-per-entry#task#8.

Traces: scheduled-action-start-time-taken-by-another-action-rejected#task#4, scheduled-action-start-time-taken-by-another-action-rejected#task#5, autoscaling-batch-put-scheduled-action-duplicate-name-refused-per-entry#task#7, autoscaling-batch-put-scheduled-action-duplicate-name-refused-per-entry#task#8

## Evidence
Cause 1: expected status 400 with ErrorResponse.Error {Type: Sender, Code: AlreadyExists, Message: 'Scheduled action with this scheduled start time already exists'}; actual 200 and $.ErrorResponse missing. Cause 2: expected ScheduledUpdateGroupActions.member = the single first action; actual a two-element list (sim2real-probe-sa-first-... and sim2real-probe-sa-second-...), both with StartTime 2031-06-01T00:00:00Z. Cause 3: expected FailedScheduledUpdateGroupActions members [{ScheduledActionName: <own name>, ErrorCode: 'ValidationError', ErrorMessage: 'Duplicate scheduled action name'}, ..., {ErrorMessage: 'A future action already exists with the same scheduled start time'}]; actual every member {ErrorCode: 'AlreadyExists', ErrorMessage: 'ScheduledUpdateGroupAction by this name already exists - A scheduled action with the name <same name> already exists'} with the same ScheduledActionName repeated. Cause 4: expected ScheduledUpdateGroupActions.member[1] (ScheduledActionName sim2real-probe-sched-5c5db950, DesiredCapacity 1), got None. Model: smithy_query operation=PutScheduledUpdateGroupAction,BatchPutScheduledUpdateGroupAction -> errors include AlreadyExistsFault {awsQueryError AlreadyExists, httpError 400}; BatchPut output FailedScheduledUpdateGroupActions.

## Steps to Reproduce
1. Replay scheduled-action-start-time-taken-by-another-action-rejected#task#4: a second PutScheduledUpdateGroupAction with the start time of an existing action returns 200 instead of 400 AlreadyExists. 2. Continue to task#5: DescribeScheduledActions lists both actions. 3. Replay autoscaling-batch-put-scheduled-action-duplicate-name-refused-per-entry#task#7: inspect FailedScheduledUpdateGroupActions — every entry repeats one ScheduledActionName with ErrorCode AlreadyExists. 4. Continue to task#8: the batch's valid entry is absent from DescribeScheduledActions.
