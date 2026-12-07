Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift__sqs.cfn-deploy-redshift-sqs-queue-policy-negative redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive
Issue-Key: redshift__sqs.cfn-deploy-redshift-sqs-queue-policy-negative|run#13|AssertionError|assert error_code == "NO_PERMISSIONS", f"unexpected DLQ error code: {error_code!r}"
Issue-Key: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive|run#17|AssertionError|assert error_code == "NO_PERMISSIONS", (
Issue-Commit: 23dc2beacf401bd1a002d5649082bf3a91e773fc

# redshift__sqs: the dead letter for an EventBridge SQS target the queue policy does not authorize is stamped ERROR_CODE=NO_RESOURCE / SQS NonExistentQueue instead of NO_PERMISSIONS

> _Note: this issue was identified against the code base at commit `23dc2beacf401bd1a002d5649082bf3a91e773fc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
One net-new root cause, grounded in two failing checks the suite lists under `redshift__sqs`. Neither check is marked ALREADY FILED or OWNED in the replay report.

Cause 1 of 1: when an EventBridge rule has an SQS target whose resource policy does not authorize events.amazonaws.com to send to it (either no policy at all, or a policy whose aws:SourceArn condition names a DIFFERENT rule), the dead letter EventBridge writes to that target's DeadLetterConfig queue is classified as a MISSING RESOURCE instead of a PERMISSION failure. Failing checks: redshift__sqs.cfn-deploy-redshift-sqs-queue-policy-negative, redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive.

AWS: EventBridge assumes no role for an SQS target — the send is authorized solely by the destination queue's resource policy — and the dead letter it writes records WHY the delivery failed. Smithy (eventbridge): `Target$DeadLetterConfig` -> `DeadLetterConfig` ("Configuration details of the Amazon SQS queue for EventBridge to use as a dead-letter queue (DLQ)", doc points at eb-rule-event-delivery.html#eb-rule-dlq) and `DeadLetterConfig$Arn` ("The ARN of the SQS queue specified as the target for the dead-letter queue"); `Target$RetryPolicy` ("The retry policy configuration to use for the dead-letter queue"). The dead-letter MESSAGE ATTRIBUTES are not modelled, so their values are recorded behavior only. Both recordings require, for a target queue that EXISTS but whose policy authorizes this rule nothing: ERROR_CODE = the fixed token `NO_PERMISSIONS` (the permission class; `NO_RESOURCE` is the class AWS uses for a target that does not exist), ERROR_MESSAGE = the refusal the target service returned for the unauthorized send, and RULE_ARN / TARGET_ARN naming the failing delivery's rule and target (per-run ARNs taken from state, not part of the requirement). Each check proves the queue existed and was addressed correctly throughout: one grants the queue the rule's sqs:SendMessage afterwards and the identical event is then delivered to the very same queue; the other has a correctly-scoped sibling rule/queue pair in the same stack that delivers. Smithy (sqs) SendMessage models `QueueDoesNotExist` with awsQueryError code `AWS.SimpleQueueService.NonExistentQueue` and httpError 400 — the NOT-FOUND class — so attributing an authorization failure to that error reports an existing, correctly-named queue as missing.

Emulator: the dead letter does arrive on the DeadLetterConfig queue with the right body and RULE_ARN, but its ERROR_CODE message attribute is the literal `NO_RESOURCE`, accompanied by the SQS not-found refusal text (`The specified queue does not exist or you do not have access to it.` plus the SDK's parenthesised `(Service: AmazonSQS; Status Code: 400; Error Code: AWS.SimpleQueueService.NonExistentQueue; Request ID: <id>; Proxy: null)` — all of that is fixed text except the per-run request id). Both checks assert ERROR_CODE == 'NO_PERMISSIONS' and read 'NO_RESOURCE'.

Why: ERROR_CODE/ERROR_MESSAGE are the only fields that tell an operator or an automated redrive tool why an EventBridge delivery failed. A consumer that branches on `NO_PERMISSIONS` — the signal meaning "grant the target queue's resource policy" — never fires, and one that branches on `NO_RESOURCE` is sent to re-create a queue that exists, so triage, alarming and redrive all take the wrong branch for the single commonest EventBridge→SQS misconfiguration.

Note for the fixer: an open issue reports the same classification from a different check and is NOT a duplicate of this one (it does not carry either of these two replay keys): 20261204T231231Z-elbv2-events-sqs-the-dead-letter-for-an.md. It also records a CONFLICT a fixer must resolve rather than flipping the classifier globally — 20261127T024328Z-events-an-sqs-target-whose-queue-policy-does.md and 20261115T165311Z-events-the-eventbridge-sqs-target-dead-letter-error.md require NO_RESOURCE + the NonExistentQueue sentence for other recordings of a denied send. Hypothesis (neither the model nor these recordings state it): the classification must track which refusal the send path actually produced (an authorization denial vs. a missing queue), so the fix is a discriminator in the failure classifier, not a global swap of one token for the other.

Fix: EventBridge's rule-target delivery failure path — the component that classifies a failed send and fills the dead-letter ERROR_CODE / ERROR_MESSAGE message attributes, together with the SQS SendMessage authorization refusal it records. The DLQ transport itself, the body, RULE_ARN and TARGET_ARN are already correct.

Traces: redshift__sqs.cfn-deploy-redshift-sqs-queue-policy-negative (assertion at check line 55/76), redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive (assertion at check line 61).

## Evidence
Failing check redshift__sqs.cfn-deploy-redshift-sqs-queue-policy-negative:
  File "check_redshift__sqs_cfn_deploy_redshift_sqs_queue_policy_negative.py", line 55, in run
    assert error_code == "NO_PERMISSIONS", f"unexpected DLQ error code: {error_code!r}"
  AssertionError: unexpected DLQ error code: 'NO_RESOURCE'
(The stack deploys two rules and two queues; QueueBad's policy allows sqs:SendMessage only under ArnEquals aws:SourceArn = the OTHER rule's ARN, so the bad rule's delivery is denied and must dead-letter with ERROR_CODE=NO_PERMISSIONS. The correctly-scoped sibling pair in the SAME stack delivers, proving the wiring and the queues exist.)

Failing check redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive:
  File "check_redshift__sqs_sqs_dead_letter_queue_captures_failed_eventbridge_delivery_positive.py", line 61, in run
    assert error_code == "NO_PERMISSIONS", (...)
  AssertionError: expected ERROR_CODE=NO_PERMISSIONS (missing SQS resource policy), got 'NO_RESOURCE'
(The target queue is created with NO policy and the target carries DeadLetterConfig {Arn: <dlq>} and RetryPolicy {MaximumRetryAttempts: 0, MaximumEventAgeInSeconds: 60}. The DLQ message's body token and RULE_ARN assertions PASSED — only the classification is wrong. The check then grants the target the rule's sqs:SendMessage and an identical event is delivered to that same queue, so the queue was never missing.)

Expected dead-letter message attributes, for a rule target queue that exists and whose policy authorizes the rule nothing:
  ERROR_CODE    = 'NO_PERMISSIONS'   (fixed token)
  ERROR_MESSAGE = the refusal the unauthorized sqs:SendMessage produced
  RULE_ARN / TARGET_ARN = the failing rule's and target's ARNs from state (per-run values)
Actual:
  ERROR_CODE    = 'NO_RESOURCE'
  ERROR_MESSAGE = the SQS not-found sentence 'The specified queue does not exist or you do not have access to it. (Service: AmazonSQS; Status Code: 400; Error Code: AWS.SimpleQueueService.NonExistentQueue; Request ID: <id>; Proxy: null)' — every word and every parenthesised field is fixed text; only <id> is per-run
  RULE_ARN / TARGET_ARN = correct

Smithy (sqs) SendMessage errors: InvalidAddress(404), InvalidMessageContents(400), InvalidSecurity(403), the KMS.* family, QueueDoesNotExist(400, awsQueryError 'AWS.SimpleQueueService.NonExistentQueue'), RequestThrottled(403), UnsupportedOperation(400) — i.e. the code the emulator reports is the not-found class.
Smithy (eventbridge) Target$DeadLetterConfig / DeadLetterConfig$Arn as quoted above; the DLQ message attributes are unmodelled (recorded behavior only).

## Steps to Reproduce
1. CreateQueue twice: `target` (left with NO resource policy) and `dlq`; set `dlq`'s Policy to allow Principal {Service: events.amazonaws.com} sqs:SendMessage under ArnEquals aws:SourceArn = the rule ARN created in step 2.
2. PutRule on the default bus with EventPattern {"source": ["sim2real.dlqtest"], "detail-type": ["DLQ Capture Test"]} State=ENABLED.
3. PutTargets with {Id: "1", Arn: <target queue arn>, DeadLetterConfig: {Arn: <dlq arn>}, RetryPolicy: {MaximumRetryAttempts: 0, MaximumEventAgeInSeconds: 60}}.
4. PutEvents one entry matching the pattern.
5. ReceiveMessage on the DLQ with MessageAttributeNames=['All'].
   Expected: ERROR_CODE='NO_PERMISSIONS' and ERROR_MESSAGE = the unauthorized-send refusal, with RULE_ARN/TARGET_ARN naming the rule and the unauthorized target.
   Emulator: ERROR_CODE='NO_RESOURCE' with 'The specified queue does not exist or you do not have access to it. (Service: AmazonSQS; Status Code: 400; Error Code: AWS.SimpleQueueService.NonExistentQueue; Request ID: <id>; Proxy: null)'.
6. Confirm `target` itself received nothing, then SetQueueAttributes granting it the rule's sqs:SendMessage and PutEvents the same kind of entry again — it is now delivered to `target`, proving the queue existed and was correctly addressed all along.
7. Variant covering the second check: deploy one stack with two rules and two queues where the WRONG queue's policy conditions aws:SourceArn on the other rule's ARN; the denied delivery must dead-letter with NO_PERMISSIONS while the correctly-scoped pair delivers.
