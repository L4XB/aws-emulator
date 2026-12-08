Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__events__sqs.instance-state-change-notifications-are-delivered-per-state-to-their-own-rule
Issue-Key: ec2__events__sqs.instance-state-change-notifications-are-delivered-per-state-to-their-own-rule|_build#5|Timeout|time.sleep(_WIRING_SETTLE_S)
Issue-Commit: c930132b07862879c695d17df5576b4fdcac02a6

# ec2__events__sqs: no "EC2 Instance State-change Notification" is published to EventBridge for stop/start/terminate, so the per-state rule differential reaches no verdict (killed at the 60 s bound)

> _Note: this issue was identified against the code base at commit `c930132b07862879c695d17df5576b4fdcac02a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopInstances

## Description
One root cause.

Cause 1 of 1: an EC2 instance's lifecycle transitions driven through StopInstances / StartInstances / TerminateInstances publish no `aws.ec2` "EC2 Instance State-change Notification" event onto the default event bus, so an EventBridge rule whose pattern selects that source/detail-type (broad: `detail.instance-id`; narrow: `detail.instance-id` + `detail.state`) never delivers anything to its SQS target. The check therefore cannot even establish its positive control, and it is killed at the harness's 60 s bound with no requirement graded. Failing check: ec2__events__sqs.instance-state-change-notifications-are-delivered-per-state-to-their-own-rule.

AWS: the state transitions themselves are modeled — Smithy (services/service-com-amazonaws-ec2-amazonec2): StopInstances -> StopInstancesResult.StoppingInstances (InstanceStateChangeList), StartInstances -> StartInstancesResult.StartingInstances, TerminateInstances -> TerminateInstancesResult.TerminatingInstances, each entry carrying PreviousState/CurrentState of shape InstanceState whose Name is the enum InstanceStateName with exactly the values `pending`, `running`, `shutting-down`, `terminated`, `stopping`, `stopped`. The EventBridge envelope these transitions raise is not in the Smithy model — AWS-documented behavior only: every transition into one of those six states emits, on the account's default bus, an event with `source` = "aws.ec2", `detail-type` = "EC2 Instance State-change Notification", `account` = the caller's account id, `region` = the request's region, `resources` = exactly one element, the instance ARN `arn:aws:ec2:<region>:<account>:instance/<instance-id>`, `detail` = {"instance-id": <the instance id>, "state": <one of the six enum values>} and `time` an ISO-8601 UTC instant (trailing `Z`) at which the transition occurred. A rule that pins `detail.state` to one value receives only that state's event; a rule that omits `detail.state` receives one event per transition. Every concrete value here (instance id, account, region, the ARN, the timestamp) comes from the request and the emulator's own state; the fixed parts are the source string, the detail-type string, the member names and the six-value state vocabulary.

Emulator: after the check wires two ENABLED default-bus rules (DescribeRule and ListTargetsByRule read the pattern and the single SQS target back correctly, so the control-plane wiring is accepted) and drives stop -> stopped, no message ever appears on either queue. The check makes no progress and ends with "Error: Check timed out after 60.0s" — the verdict the suite reports is a timeout, not an assertion, so the states actually delivered are none. Nothing downstream is exercised: not the broad rule receiving `stopping`/`stopped`, `pending`/`running` and `shutting-down`/`terminated`, not the narrow rule staying empty (ApproximateNumberOfMessages == "0", ApproximateNumberOfMessagesNotVisible == "0") until the terminate, and not the envelope's account/region/resources/time fields.

Why: a client that builds instance-lifecycle automation on EventBridge (auto-remediation on `stopped`, cleanup on `shutting-down`, registration on `running`) observes a rule that is ENABLED, carries the right pattern and has a permitted SQS target, yet never fires — the automation silently never runs, and a genuine regression in pattern matching on `detail.state` is indistinguishable from today's total absence of events.

Fix: the EC2 instance lifecycle state machine must raise the EventBridge notification on each state transition — i.e. the event-publication hook in the StopInstances / StartInstances / TerminateInstances handlers and whatever advances an instance's state asynchronously — and the envelope builder that stamps source, detail-type, account, region, resources (the instance ARN) and the live `time`. The EventBridge side (rule matching on source/detail-type/detail.instance-id/detail.state and SQS target delivery) is only reachable once something publishes.

Traces: ec2__events__sqs.instance-state-change-notifications-are-delivered-per-state-to-their-own-rule. Related open issues, named for the fixer and NOT owning this check's replay key: 20261128T230008Z-ec2-events-sqs-the-ebs-volume-notification-attach.md and 20261205T022742Z-autoscaling-ec2-events-sqs-the-asg-launch-event.md describe the same silence for the EBS-volume and ASG-launch event families; this one is the instance state-change family.

## Evidence
Failing check: ec2__events__sqs.instance-state-change-notifications-are-delivered-per-state-to-their-own-rule — verdict `mismatch`, detail "Error: Check timed out after 60.0s".

Expected (AWS): with two ENABLED default-bus rules, one patterned {"source":["aws.ec2"],"detail-type":["EC2 Instance State-change Notification"],"detail":{"instance-id":[<id>]}} and one additionally pinning {"state":["shutting-down"]}, each with a permitted SQS target: StopInstances delivers `stopping` and `stopped` to the broad queue; StartInstances delivers `pending` and `running`; TerminateInstances delivers `shutting-down` and `terminated` to the broad queue and exactly one `shutting-down` message to the narrow queue, which until then reports ApproximateNumberOfMessages "0" and ApproximateNumberOfMessagesNotVisible "0". Every envelope carries source "aws.ec2", detail-type "EC2 Instance State-change Notification", the caller's account, the request region, resources == [the instance ARN], detail.instance-id == the instance id, detail.state in {pending, running, stopping, stopped, shutting-down, terminated} and a `time` inside the run's own window.

Actual (emulator): PutRule/PutTargets succeed (FailedEntryCount 0) and DescribeRule/ListTargetsByRule echo the pattern and target, but no message is ever delivered to either queue; the check never completes its first leg and is killed at the 60 s budget, so zero of the six states arrive. The instance id, account id, region, queue URLs and rule names are per-run generated values and are not part of the requirement; the requirement is that each transition publishes one such envelope and that a `detail.state`-pinned rule receives only its own state.

## Steps to Reproduce
1. CreateVpc / CreateSubnet / CreateSecurityGroup, then RunInstances (t3.micro, AL2023 AMI id from SSM parameter /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64) and wait until DescribeInstances reports State.Name == "running".
2. CreateQueue twice; SetQueueAttributes on each with a policy allowing events.amazonaws.com sqs:SendMessage conditioned on the rule ARN.
3. PutRule (State ENABLED) #1 with EventPattern {"source":["aws.ec2"],"detail-type":["EC2 Instance State-change Notification"],"detail":{"instance-id":[<instance-id>]}} and PutTargets with the first queue ARN.
4. PutRule (State ENABLED) #2 with the same pattern plus "state":["shutting-down"] and PutTargets with the second queue ARN.
5. StopInstances on the instance; poll DescribeInstances until State.Name == "stopped".
6. ReceiveMessage on the broad queue. Expected: envelopes with detail.state "stopping" and "stopped" (source "aws.ec2", detail-type "EC2 Instance State-change Notification", resources == [arn:aws:ec2:<region>:<account>:instance/<id>]). Observed: the queue stays empty and the check is killed at the 60 s bound.
7. (Never reached) GetQueueAttributes on the narrow queue must report ApproximateNumberOfMessages "0"; then StartInstances (pending, running on the broad queue) and TerminateInstances, after which the narrow queue must hold exactly one "shutting-down" message and the broad queue "shutting-down" and "terminated".
