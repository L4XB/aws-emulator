Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers
Issue-Key: scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers|_receive_body#20|AssertionError|raise AssertionError(
Issue-Commit: e6a43bfa9b41f498c52f78685bb944c362d3589b

# scheduler__sqs: a one-time schedule re-created under a Name that a refused CreateSchedule used never delivers its Input to the SQS queue target

> _Note: this issue was identified against the code base at commit `e6a43bfa9b41f498c52f78685bb944c362d3589b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
Cause 1 of 1: the occurrence of an accepted one-time schedule with a plain (non-templated-parameter) SQS queue target never issues sqs:SendMessage, in the specific shape where the schedule Name was first used by a CreateSchedule that the service refused. Failing check: scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers.

AWS: Smithy (com.amazonaws.scheduler) models CreateSchedule POST /schedules/{Name} -> 200 with required Target (structure Target), required FlexibleTimeWindow and required ScheduleExpression (@length 1..256); Target.Arn is REQUIRED (target TargetArn, @length 1..1600, doc "The Amazon Resource Name (ARN) of the target."), Target.RoleArn is REQUIRED (@pattern ^arn:aws[a-z-]*:iam::\\d{12}:role\\/[\\w+=,.@\\/-]+$, doc "the IAM role that EventBridge Scheduler will use for this target when the schedule is invoked"), Target.Input is optional (@length min 1, "The text, or well-formed JSON, passed to the target"); modeled errors include ValidationException (400). Target.SqsParameters is documented as "The templated target type for the Amazon SQS SendMessage API operation" and is only needed for FIFO message grouping, so a standard queue ARN with no SqsParameters is a complete SQS target. So AWS behaves in two steps here: (1) a Target that carries RoleArn and Input but NO Arn is refused 400 ValidationException with the standard Smithy constraint message "1 validation error detected: Value null at 'target.arn' failed to satisfy constraint: Member must not be null" — fixed text apart from the member path 'target.arn', which is the missing required member — and nothing is created, so GetSchedule on that Name answers 404 ResourceNotFoundException "Schedule <name> does not exist." (fixed text; <name> is the requested schedule name); (2) the identical request with Target.Arn set to the queue ARN is accepted, returns ScheduleArn arn:aws:scheduler:<region>:<account>:schedule/default/<name>, and at the at(<instant>) occurrence Scheduler assumes Target.RoleArn and issues exactly one sqs:SendMessage to Target.Arn whose MessageBody is Target.Input verbatim (delivery is at-least-once, so a duplicate of the same body is allowed; any other body is not).

Emulator: every leg up to the delivery is correct — the Arn-less Target is refused with exactly the expected (code, message) pair, GetSchedule on the refused Name answers ResourceNotFoundException with the expected wording, the twin with Target.Arn is accepted, its ScheduleArn equals arn:aws:scheduler:<region>:<account>:schedule/default/<name>, and GetSchedule reads Target.Arn back as the queue ARN. The occurrence then produces nothing: ReceiveMessage (MaxNumberOfMessages=10, WaitTimeSeconds=10) polled for the whole receive budget returns no messages at all — `AssertionError: the scheduled message 'scheduled-<id>' never reached the queue in 30s; bodies seen []`. No refusal, no dead-letter delivery and no failed-invocation signal accompanies the silence.

Relationship to what is already open, and the caveat, stated plainly: 20261206T102929Z-scheduler-sqs-a-one-time-schedule-whose-target.md reports the same missing SendMessage for a FIFO target with SqsParameters.MessageGroupId and for a plain standard-queue target inside a schedule GROUP, and does NOT carry this check's replay key, so this check is not covered by it; this one adds the ungrouped (default group) path and, distinctly, the path where the Name was previously REFUSED. Hypothesis (neither the model nor the recording states it): 20261207T002426Z-batch-scheduler-neither-of-two-same-named-schedules.md attributes non-firing to an occurrence registry keyed on schedule Name alone — if the refused CreateSchedule leaves a tombstone or a dead entry under that Name, the later accepted twin's occurrence is shadowed and never dispatched, which would make "a Name reused after a refusal never fires" a defect on its own, independent of the SQS target path. Observation caveat: the check's receive budget is adaptive (max(30, min(240, ctx.time_left()-60))) and collapsed to its 30 s floor on this run while the schedule's lead time is at(now+70s), so the firm observation is that nothing was delivered inside the observed window; a fixer re-replaying this check should also re-run the same wiring with a lead time comfortably inside the harness cap to separate a missing SendMessage from a lead-time-bound observation.

Why: a client gets a 200 from CreateSchedule, a faithful GetSchedule read-back and an ENABLED schedule, and then no message ever appears on the queue. Scheduled fan-out work silently never happens, there is no refusal or dead-letter event to alert on, and the retry-after-refusal pattern this check exercises (fix the invalid Target, re-send under the same Name) is exactly how clients recover from a ValidationException — so the recovery path produces a schedule that looks healthy and does nothing.

Fix: the occurrence-dispatch component of the scheduler crate — the invocation path must, at the occurrence instant, assume Target.RoleArn and call sqs:SendMessage on Target.Arn with MessageBody = Target.Input for a schedule in the default group with no SqsParameters; and the registry that path consults must not retain anything for a Name whose CreateSchedule was refused, so a subsequently accepted schedule of that Name is dispatched normally. The CreateSchedule-side validation and read-back in front of it already match AWS and should not be changed.

Traces: scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers.

## Evidence
Check: scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers
Setup: one standard SQS queue (ARN read via GetQueueAttributes AttributeNames=[QueueArn]); an IAM role whose trust policy allows sts:AssumeRole to Principal {Service: scheduler.amazonaws.com} with Condition StringEquals aws:SourceAccount = <account>, plus an inline policy allowing sqs:SendMessage on that queue ARN only; both CreateSchedule attempts use the SAME schedule Name, no GroupName (default group), ScheduleExpression at(<now+70s>), ScheduleExpressionTimezone UTC, FlexibleTimeWindow {Mode: OFF} and Input <payload>.

PASSED legs (emulator == AWS):
  CreateSchedule(Target={RoleArn:<role arn>, Input:<payload>})  (botocore parameter validation disabled so the request reaches the service)
    -> 400 ValidationException, message "1 validation error detected: Value null at 'target.arn' failed to satisfy constraint: Member must not be null"
       (all fixed text except the member path 'target.arn', which names the omitted required member)
  GetSchedule(Name=<name>) -> 404 ResourceNotFoundException "Schedule <name> does not exist." (fixed text; <name> is the requested name)
  CreateSchedule(Target={Arn:<queue arn>, RoleArn:<role arn>, Input:<payload>}) -> 200
  CreateSchedule.ScheduleArn == arn:aws:scheduler:<region>:<account>:schedule/default/<name>
  GetSchedule(Name=<name>).Target.Arn == <queue arn>

FAILING leg: sqs:ReceiveMessage(QueueUrl=<queue>, MaxNumberOfMessages=10, WaitTimeSeconds=10) polled for the whole receive budget.
  Expected: at least one message whose Body equals Target.Input verbatim, and no body other than that one (delivery is at-least-once, so a repeat of the same Input is allowed).
  Actual: no messages whatsoever —
    File "check_scheduler__sqs_target_without_arn_refused_while_queue_arn_twin_delivers.py", line 171, in run
      seen = _receive_body(sqs, url, payload, budget_s=max(30.0, min(240.0, ctx.time_left() - 60)))
    File "check_scheduler__sqs_target_without_arn_refused_while_queue_arn_twin_delivers.py", line 116, in _receive_body
      AssertionError: the scheduled message 'scheduled-<id>' never reached the queue in 30s; bodies seen []

The queue name, role name, schedule name, the generated payload string, the account id, the region and the fire instant are per-run values and are not part of the requirement; the existence of exactly one sqs:SendMessage at the occurrence, MessageBody == Target.Input, and the two refusal messages quoted above (with their variable parts taken from the request) are.

## Steps to Reproduce
1. Boot the emulator.
2. sqs:CreateQueue(QueueName=<q>); sqs:GetQueueAttributes(QueueUrl=<url>, AttributeNames=["QueueArn"]) -> <queue arn>.
3. iam:CreateRole(RoleName=<r>, AssumeRolePolicyDocument allowing sts:AssumeRole to Principal {Service: "scheduler.amazonaws.com"} with Condition StringEquals aws:SourceAccount=<account>); iam:PutRolePolicy(RoleName=<r>, PolicyName="send-one-queue", PolicyDocument allowing sqs:SendMessage on <queue arn>) -> <role arn>.
4. With client-side parameter validation disabled, scheduler:CreateSchedule(Name=<n>, ScheduleExpression="at(<now+90s>)", ScheduleExpressionTimezone="UTC", FlexibleTimeWindow={Mode:"OFF"}, Target={RoleArn:<role arn>, Input:"scheduled-<id>"}).
   Expect 400 ValidationException "1 validation error detected: Value null at 'target.arn' failed to satisfy constraint: Member must not be null".
5. scheduler:GetSchedule(Name=<n>) -> expect 404 ResourceNotFoundException "Schedule <n> does not exist." (nothing was created).
6. scheduler:CreateSchedule(Name=<n> — the SAME name — ScheduleExpression="at(<now+90s>)", ScheduleExpressionTimezone="UTC", FlexibleTimeWindow={Mode:"OFF"}, Target={Arn:<queue arn>, RoleArn:<role arn>, Input:"scheduled-<id>"}) -> expect 200 with ScheduleArn arn:aws:scheduler:<region>:<account>:schedule/default/<n>; scheduler:GetSchedule(Name=<n>) -> Target.Arn == <queue arn>.
7. After the fire instant, poll sqs:ReceiveMessage(QueueUrl=<url>, MaxNumberOfMessages=10, WaitTimeSeconds=10).
   Expect one message whose Body is exactly "scheduled-<id>" and no other body. Observe: the queue stays empty for the whole window.
8. Control for the Name-reuse hypothesis: repeat steps 2-3 and 6-7 with a FRESH schedule Name that no refused request ever used, and compare — if that one delivers, the defect is the refused Name poisoning the occurrence registry; if it also stays empty, the SQS dispatch path itself never sends.
9. While reproducing, use a lead time well inside the per-check harness cap (the recorded check uses at(now+70s) against a 30 s receive-budget floor), so a missing SendMessage is not confused with a lead-time-bound observation.
