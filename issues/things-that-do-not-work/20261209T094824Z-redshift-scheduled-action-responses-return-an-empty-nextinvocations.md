Issue-Source: trace-sweep-divergence
Issue-Trace: redshift-scheduled-action-pause-schedule-lifecycle
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: redshift-scheduled-action-pause-schedule-lifecycle redshift-modify-scheduled-action-resize-target-unknown-cluster
Issue-Shape-Id: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Key: redshift|CreateScheduledAction|2xx->2xx|$.CreateScheduledActionResponse.CreateScheduledActionResult.NextInvocations
Issue-Key: redshift|ModifyScheduledAction|2xx->2xx|$.ModifyScheduledActionResponse.ModifyScheduledActionResult.NextInvocations
Issue-Key: redshift|DescribeScheduledActions|2xx->2xx|$.DescribeScheduledActionsResponse.DescribeScheduledActionsResult.ScheduledActions.ScheduledAction.NextInvocations
Issue-Commit: d6f3b8e29e297cfec5604a0b816ffdda9584a2cf

# redshift: scheduled-action responses return an empty NextInvocations instead of the schedule's computed invocation times

> _Note: this issue was identified against the code base at commit `d6f3b8e29e297cfec5604a0b816ffdda9584a2cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateScheduledAction

## Description
Three net-new causes, one per scheduled-action operation, all the same missing computation: the emulator never derives NextInvocations from the action's Schedule.

Cause 1 of 3: CreateScheduledAction returns an empty NextInvocations. AWS: Smithy redshift ScheduledAction models NextInvocations (ScheduledActionTimeList, "List of times when the scheduled action will run"), and Schedule accepts a one-time 'at(...)' expression or a recurring 'cron(...)' expression. AWS evaluates the Schedule at response time and returns the upcoming invocation timestamps — for a recurring cron schedule the recording shows a list of several ScheduledActionTime entries. Emulator: NextInvocations is serialized as an empty value (a type mismatch against the expected list of ScheduledActionTime elements) — the schedule is stored but never evaluated. Why: a client that confirms a schedule by reading back when it will next fire gets no times, so it cannot tell a correctly parsed schedule from one that will never run, and a strict consumer sees a scalar where a list is modeled. Fix: CreateScheduledAction's handler must evaluate the stored Schedule expression and its serializer must emit the resulting ScheduledActionTime list. Traces: redshift-scheduled-action-pause-schedule-lifecycle#task#3.

Cause 2 of 3: ModifyScheduledAction returns an empty NextInvocations. AWS: ModifyScheduledActionResult carries the same ScheduledAction members; after a schedule change AWS returns the recomputed invocation times (a single future ScheduledActionTime for the one-time 'at' schedule in the recording). Emulator: empty. Why: the same, and worse after a modify — a client cannot verify that the NEW schedule took effect. Fix: as cause 1, in ModifyScheduledAction's handler/serializer. Traces: redshift-modify-scheduled-action-resize-target-unknown-cluster#task#4 (also redshift-scheduled-action-pause-schedule-lifecycle#task#6).

Cause 3 of 3: DescribeScheduledActions returns an empty NextInvocations. AWS: ScheduledActionsMessage.ScheduledActions carries the same ScheduledAction shape with NextInvocations populated from the stored Schedule. Emulator: empty for every listed action. Why/Fix: as cause 1, in the shared ScheduledAction serializer reached from DescribeScheduledActions. Traces: redshift-modify-scheduled-action-resize-target-unknown-cluster#task#5 (also redshift-scheduled-action-pause-schedule-lifecycle#task#4, task#7).

## Evidence
Cause 1 — redshift-scheduled-action-pause-schedule-lifecycle#task#3 (CreateScheduledAction), status 200 both sides: $.CreateScheduledActionResponse.CreateScheduledActionResult.NextInvocations type_mismatch — expected a ScheduledActionTime list (five entries for the recurring schedule), got '' (empty).
Cause 2 — redshift-modify-scheduled-action-resize-target-unknown-cluster#task#4 (ModifyScheduledAction), 200: $.ModifyScheduledActionResponse.ModifyScheduledActionResult.NextInvocations type_mismatch — expected a ScheduledActionTime element, got '' (cluster also affected: redshift-scheduled-action-pause-schedule-lifecycle#task#6).
Cause 3 — redshift-modify-scheduled-action-resize-target-unknown-cluster#task#5 (DescribeScheduledActions), 200: $.DescribeScheduledActionsResponse.DescribeScheduledActionsResult.ScheduledActions.ScheduledAction.NextInvocations type_mismatch — expected a ScheduledActionTime element, got '' (cluster also affected: redshift-scheduled-action-pause-schedule-lifecycle#task#4, task#7).
The specific timestamps in the recording are the dates its schedule expressions resolve to; the requirement is that NextInvocations be the list of times the submitted Schedule resolves to, not those literals.

## Steps to Reproduce
1. Replay fixture redshift-scheduled-action-pause-schedule-lifecycle step task#3: create a scheduled action with a recurring cron Schedule. The CreateScheduledActionResult has NextInvocations serialized as empty instead of a list of ScheduledActionTime entries.
2. Replay fixture redshift-modify-scheduled-action-resize-target-unknown-cluster step task#4: ModifyScheduledAction with a one-time at(...) Schedule returns an empty NextInvocations instead of the recomputed invocation time.
3. Step task#5 of the same fixture calls DescribeScheduledActions: every listed ScheduledAction has an empty NextInvocations.
