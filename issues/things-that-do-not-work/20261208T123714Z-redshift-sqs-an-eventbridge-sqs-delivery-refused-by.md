Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive redshift__sqs.cfn-deploy-redshift-sqs-queue-policy-negative
Issue-Key: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive|run#17|AssertionError|assert error_code == "NO_PERMISSIONS", (
Issue-Key: redshift__sqs.cfn-deploy-redshift-sqs-queue-policy-negative|run#13|AssertionError|assert error_code == "NO_PERMISSIONS", f"unexpected DLQ error code: {error_code!r}"
Issue-Commit: 190aa6e90f5dfe021970def942df13257749e96e

# redshift__sqs: an EventBridge→SQS delivery refused by the target queue's resource policy is dead-lettered with ERROR_CODE=NO_RESOURCE instead of NO_PERMISSIONS

> _Note: this issue was identified against the code base at commit `190aa6e90f5dfe021970def942df13257749e96e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
One net-new root cause, grounded in the two failing checks the suite lists under `redshift__sqs` that are not already owned by an open issue.

Cause 1 of 1: when an EventBridge rule target is an SQS queue that EXISTS but whose resource policy does not authorize the sending rule to sqs:SendMessage, the dead letter EventBridge writes to the target's DeadLetterConfig queue classifies the failure as a MISSING RESOURCE rather than a PERMISSION failure. The emulator answers the same way for both shapes of that misconfiguration: a target queue with NO policy at all (failing check redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive) and a target queue WITH a policy whose `ArnEquals aws:SourceArn` condition names a different rule than the one actually sending (failing check redshift__sqs.cfn-deploy-redshift-sqs-queue-policy-negative, where the CloudFormation template deliberately scopes QueueBadPolicy to RuleGood's ARN).

AWS: EventBridge assumes no role for an SQS target — the send is authorized solely by the destination queue's resource policy — and the dead letter records WHY the delivery failed. Smithy (eventbridge): `Target$DeadLetterConfig` / `DeadLetterConfig` — "Configuration details of the Amazon SQS queue for EventBridge to use as a dead-letter queue (DLQ)", documented under eb-rule-event-delivery.html#eb-rule-dlq. The dead-letter message attributes themselves are NOT modelled, so their values are recorded behavior only. These recordings require, for a target queue that exists but does not authorize the sending rule: ERROR_CODE = the fixed token `NO_PERMISSIONS` (the permission class; `NO_RESOURCE` is the class AWS uses for a target that does not exist), ERROR_MESSAGE = the refusal the target service returned for the unauthorized send, and RULE_ARN / TARGET_ARN = the failing delivery's rule and target ARNs taken from state (per-run values, never part of the requirement). Both checks prove the queue existed and was addressed correctly throughout: the positive check's repair leg grants the target queue a policy naming that rule and the identical event is then delivered to that same queue, and the CloudFormation check's correctly-scoped sibling rule/queue pair in the SAME stack delivers. Smithy (sqs) SendMessage models QueueDoesNotExist with awsQueryError `AWS.SimpleQueueService.NonExistentQueue` and httpError 400 — the not-found class — so attributing an authorization refusal to that code reports a queue that is not missing as missing.

Emulator: the dead letter does arrive on the DLQ with the original event as its body and the correct RULE_ARN, but its ERROR_CODE attribute is the fixed token `NO_RESOURCE` in both shapes. Only the ERROR_CODE/ERROR_MESSAGE classification diverges; the DLQ transport, body and ARN attributes are already right.

Why: ERROR_CODE and ERROR_MESSAGE are the only fields that tell an operator or an automated redrive tool why a delivery failed. A consumer branching on `NO_PERMISSIONS` — the signal meaning "fix the queue resource policy / its aws:SourceArn condition" — never fires, and one branching on `NO_RESOURCE` is sent to recreate or re-address a queue that exists and is correctly targeted. Triage, alarming and redrive therefore all take the wrong branch for the commonest EventBridge→SQS misconfiguration, and a negative-delivery test cannot distinguish "denied" from "queue gone".

Related open issue, which does NOT cover these checks (neither carries their replay key, and the suite did not mark them OWNED): `20261204T231231Z-elbv2-events-sqs-the-dead-letter-for-an.md` reports the same classifier for a queue with no policy under the `elbv2__events__sqs` heading. That issue also records a CONFLICT a fixer must resolve before changing anything: two further open issues (`20261127T024328Z-events-an-sqs-target-whose-queue-policy-does.md`, `20261115T165311Z-events-the-eventbridge-sqs-target-dead-letter-error.md`) state that AWS answers `NO_RESOURCE` with the NonExistentQueue sentence for other checks of this misconfiguration. Do not flip the single global classifier — that only moves the failure. Hypothesis (neither the model nor these recordings state it): the classification tracks which refusal the send path actually produced, so a discriminator is needed; what is new here is the WRONG-SourceArn shape, where a policy does exist and only its ArnEquals condition fails to match the sending rule, and both of these checks carry a target RetryPolicy of MaximumRetryAttempts 0 with DeadLetterConfig.

Fix: EventBridge's rule-target delivery failure path — the component that classifies a failed send and fills the dead-letter ERROR_CODE / ERROR_MESSAGE attributes — together with the SQS SendMessage authorization check whose refusal it records (including evaluation of a queue policy's `ArnEquals aws:SourceArn` condition against the sending rule's ARN). Not the DLQ transport.

Traces: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive (assertion at check line 61) and redshift__sqs.cfn-deploy-redshift-sqs-queue-policy-negative (assertion at check line 55).

## Evidence
Failing check redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive, line 61:
  assert error_code == "NO_PERMISSIONS", (f"expected ERROR_CODE=NO_PERMISSIONS (missing SQS resource policy), got {error_code!r}")
  AssertionError: expected ERROR_CODE=NO_PERMISSIONS (missing SQS resource policy), got 'NO_RESOURCE'
The earlier assertions in the same check passed: the dead letter arrived on the DLQ, its body carried the published event's `detail.token`, and its RULE_ARN attribute equalled the rule ARN PutRule returned. Only ERROR_CODE diverges. The target queue was never missing — the check's final leg calls SetQueueAttributes granting that rule sqs:SendMessage on the SAME queue URL and the next identical PutEvents is delivered there.

Failing check redshift__sqs.cfn-deploy-redshift-sqs-queue-policy-negative, line 55:
  assert error_code == "NO_PERMISSIONS", f"unexpected DLQ error code: {error_code!r}"
  AssertionError: unexpected DLQ error code: 'NO_RESOURCE'
Here the target queue (QueueBad) DOES have an AWS::SQS::QueuePolicy allowing Principal {Service: events.amazonaws.com} sqs:SendMessage, but its Condition is ArnEquals aws:SourceArn = RuleGood's ARN while the sender is RuleBad — so the send is denied, not addressed to a nonexistent queue. Exactly one dead letter was received, as expected, and it was stamped NO_RESOURCE.

Expected dead-letter message attributes for a rule target queue that exists and does not authorize the sending rule:
  ERROR_CODE    = 'NO_PERMISSIONS'   (fixed token)
  ERROR_MESSAGE = the refusal the unauthorized sqs:SendMessage produced
  RULE_ARN / TARGET_ARN = the failing rule's and target's ARNs from state (per-run values)
Actual:
  ERROR_CODE    = 'NO_RESOURCE'      (fixed token, both shapes)
  RULE_ARN / TARGET_ARN = correct

Smithy (eventbridge) DeadLetterConfig: "Configuration details of the Amazon SQS queue for EventBridge to use as a dead-letter queue (DLQ)." The dead-letter message attributes are unmodelled — recorded behavior only.
Smithy (sqs) SendMessage models QueueDoesNotExist with awsQueryError 'AWS.SimpleQueueService.NonExistentQueue', httpError 400 — the not-found class, not the authorization class.

## Steps to Reproduce
Shape A — target queue with no policy at all (redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive):
1. CreateQueue twice: a DLQ and a target queue; leave the target queue with NO resource policy.
2. PutRule on the default bus with pattern {"source": ["sim2real.dlqtest"], "detail-type": ["DLQ Capture Test"]}, State=ENABLED.
3. SetQueueAttributes on the DLQ with a Policy allowing Principal {Service: events.amazonaws.com} sqs:SendMessage, Condition ArnEquals aws:SourceArn = the rule's ARN.
4. PutTargets on that rule with {Id: "1", Arn: <target queue arn>, DeadLetterConfig: {Arn: <dlq arn>}, RetryPolicy: {MaximumRetryAttempts: 0, MaximumEventAgeInSeconds: 60}}.
5. PutEvents one entry with Source "sim2real.dlqtest", DetailType "DLQ Capture Test", Detail {"token": <token>}.
6. ReceiveMessage the DLQ with MessageAttributeNames=['All'] and read the dead letter's attributes.
   Expected: ERROR_CODE='NO_PERMISSIONS' with the unauthorized-send refusal in ERROR_MESSAGE; RULE_ARN/TARGET_ARN naming the rule and the unpermitted target.
   Emulator: ERROR_CODE='NO_RESOURCE'.
7. Confirm the target queue itself received nothing, then SetQueueAttributes granting that rule sqs:SendMessage on the target and PutEvents the same kind of event again — it is now delivered to that very queue, proving it existed and was addressed correctly all along.

Shape B — target queue WITH a policy scoped to the wrong rule's SourceArn (redshift__sqs.cfn-deploy-redshift-sqs-queue-policy-negative):
1. CreateStack with three AWS::SQS::Queue resources (QueueGood, QueueBad, Dlq) and two ENABLED AWS::Events::Rule resources whose patterns match {"source": ["sim2real.redshift"], "detail-type": ["AWS API Call via CloudTrail"], "detail": {"eventSource": ["redshift.amazonaws.com"], "eventName": ["PauseCluster"], "requestParameters": {"clusterIdentifier": [<good id>]}}} and the same with <bad id>; RuleBad's single target is QueueBad with DeadLetterConfig pointing at Dlq.
2. Add AWS::SQS::QueuePolicy resources: QueueGood allows events.amazonaws.com sqs:SendMessage with ArnEquals aws:SourceArn = RuleGood's ARN; QueueBad allows the same action but with ArnEquals aws:SourceArn = RuleGood's ARN (deliberately the wrong rule); Dlq allows it with ArnEquals aws:SourceArn = RuleBad's ARN. Wait for CREATE_COMPLETE and read the stack Outputs for the queue URLs.
3. PutEvents one entry with Source "sim2real.redshift", DetailType "AWS API Call via CloudTrail", Detail naming clusterIdentifier = <bad id>; assert FailedEntryCount == 0.
4. ReceiveMessage the Dlq URL with MessageAttributeNames=['All']: exactly one dead letter carrying that event.
   Expected: ERROR_CODE='NO_PERMISSIONS' (the queue exists; only the policy's SourceArn condition fails).
   Emulator: ERROR_CODE='NO_RESOURCE'.
5. Confirm QueueBad received nothing, then PutEvents the same envelope with clusterIdentifier = <good id> and confirm QueueGood receives it — the correctly-scoped pair in the same stack delivers, so the classifier, not the plumbing, is wrong.
