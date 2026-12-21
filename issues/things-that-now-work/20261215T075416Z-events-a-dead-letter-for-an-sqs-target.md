Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events.queue-policy-deny-and-missing-allow-both-dead-letter-as-no-resource-without-retries events.deploy-cfn-target-dead-letter-config-captures-undeliverable-events-until-a-stack-update-adds-the-queue-policy
Issue-Shape-Id: com.amazonaws.eventbridge#AWSEvents
Issue-Key: events.queue-policy-deny-and-missing-allow-both-dead-letter-as-no-resource-without-retries|run#35|AssertionError|assert attrs["ERROR_CODE"] == "NO_RESOURCE", f"a queue with no policy dead-lettered as {attrs['ERROR_CODE']!r}"
Issue-Key: events.deploy-cfn-target-dead-letter-config-captures-undeliverable-events-until-a-stack-update-adds-the-queue-policy|run#19|AssertionError|assert attrs.get("ERROR_CODE") == "NO_RESOURCE", f"dead-letter ERROR_CODE was {attrs.get('ERROR_CODE')!r}"
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents
Issue-Commit: aa2eccf705b86361bdeb94c2f2e35059750b710b

# events: a dead letter for an SQS target whose queue policy does not authorize events.amazonaws.com is stamped NO_PERMISSIONS/403 AccessDenied instead of NO_RESOURCE/400 NonExistentQueue

> _Note: this issue was identified against the code base at commit `aa2eccf705b86361bdeb94c2f2e35059750b710b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
One net-new root cause, grounded in two failing checks the suite lists under `events`.

Cause 1 of 1: EventBridge's rule-target delivery-failure classifier labels an SQS send that the destination queue's resource policy does not authorize as a PERMISSION failure, where AWS labels it a MISSING-RESOURCE failure, and records SQS's refusal as a 403 AccessDenied that SQS cannot emit. Failing checks: events.queue-policy-deny-and-missing-allow-both-dead-letter-as-no-resource-without-retries (assertion at check line 76) and events.deploy-cfn-target-dead-letter-config-captures-undeliverable-events-until-a-stack-update-adds-the-queue-policy (assertion at check line 47).

AWS: EventBridge assumes no role for an SQS rule target — the send is authorized solely by the destination queue's resource policy — and when the delivery fails it stamps the dead letter written to the target's DeadLetterConfig queue with the message attributes ERROR_CODE, ERROR_MESSAGE, RULE_ARN and TARGET_ARN. Smithy (eventbridge): Target$DeadLetterConfig -> DeadLetterConfig — "Configuration details of the Amazon SQS queue for EventBridge to use as a dead-letter queue (DLQ)" (doc points at eb-rule-event-delivery.html#eb-rule-dlq); DeadLetterConfig$Arn — "The ARN of the SQS queue specified as the target for the dead-letter queue."; Target$RetryPolicy -> RetryPolicy{MaximumRetryAttempts @range 0..185, MaximumEventAgeInSeconds @range 60..86400}. The dead-letter message attributes themselves are NOT modelled, so their values are recorded behavior only. Smithy (sqs): SendMessage's modeled errors are InvalidAddress(404), InvalidMessageContents(400), InvalidSecurity(403), the KMS.* family, QueueDoesNotExist (httpError 400, awsQueryError `AWS.SimpleQueueService.NonExistentQueue`), RequestThrottled(403) and UnsupportedOperation(400) — there is NO AccessDenied modeled on SendMessage, so a 403/AccessDenied in SQS's name is not a refusal SQS can return; SQS hides a queue the caller may not write to behind the not-found class. The recording requires, for a target queue that EXISTS but whose policy does not authorize events.amazonaws.com — identically whether the queue has no policy at all or a policy that explicitly Denies the service, and identically whether rule/target/queue-policy came from the EventBridge API or from a CloudFormation stack:
  ERROR_CODE    = the fixed token `NO_RESOURCE`
  ERROR_MESSAGE = the fixed sentence `The specified queue does not exist or you do not have access to it. (Service: AmazonSQS; Status Code: 400; Error Code: AWS.SimpleQueueService.NonExistentQueue; Request ID: <id>; Proxy: null)` — every word of it, plus the parenthesised Service / Status Code / Error Code / Proxy fields, is fixed text; only `<id>` is the per-call request id of the failed send, a per-run value and not part of the requirement
  RULE_ARN / TARGET_ARN = the failing delivery's rule and target ARNs taken from state (per-run template slots)
The queue is not missing: both checks prove it by repairing the policy (SetQueueAttributes in one, an UpdateStack that adds the AWS::SQS::QueuePolicy in the other) and then seeing the same kind of event delivered to that very queue.

Emulator: the event IS dead-lettered, the DLQ copy carries the right body and RULE_ARN/TARGET_ARN are correct, but ERROR_CODE is `NO_PERMISSIONS` and ERROR_MESSAGE is the emulator-authored sentence `User: events.amazonaws.com is not authorized to perform: sqs:sendmessage on resource: <target queue ARN> because no resource-based policy allows the sqs:sendmessage action (Service: AmazonSQS; Status Code: 403; Error Code: AccessDenied; Request ID: <id>; Proxy: null)`. Both the status/code pair (403/AccessDenied where AWS has 400/AWS.SimpleQueueService.NonExistentQueue) and the interpolated queue ARN have no place in this message class.

Why: ERROR_CODE and ERROR_MESSAGE are the only fields that tell an operator or an automated redrive tool why a delivery failed. A consumer that branches on `NO_RESOURCE` — the documented symptom of the commonest EventBridge->SQS misconfiguration — never fires, and one that parses the status/error-code pair out of the message reads 403/AccessDenied where AWS reports 400/AWS.SimpleQueueService.NonExistentQueue, so triage, alarming and redrive all take the wrong branch.

Fix: the EventBridge rule-target delivery failure path — the classifier that turns a failed target send into the dead letter's ERROR_CODE/ERROR_MESSAGE attributes — together with the SQS SendMessage authorization refusal it records. The DLQ transport, the body, RULE_ARN and TARGET_ARN are already right.

CONFLICT a fixer MUST resolve before changing anything — do NOT flip the classifier globally. Two checks that currently PASS require the OPPOSITE pair for the same misconfiguration shape: elbv2__events__sqs.xsvc-elbv2-1-unpermitted-queue-target-routes-event-to-dead-letter-queue and redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive both assert ERROR_CODE='NO_PERMISSIONS' for a target queue created with no resource policy at all, and open issues 20261204T231231Z-elbv2-events-sqs-the-dead-letter-for-an.md and 20261213T210549Z-redshift-sqs-a-custom-putevents-dead-lettered-for.md were filed when the emulator answered NO_RESOURCE/NonExistentQueue unconditionally. The emulator now answers NO_PERMISSIONS/AccessDenied unconditionally, which is why these two checks fail. A discriminator is required so that all four shapes hold at once; a second global flip only moves the failure back. Related open issues that describe this same classification for OTHER checks but do not carry these checks' replay keys: 20261127T024328Z-events-an-sqs-target-whose-queue-policy-does.md, 20261115T165311Z-events-the-eventbridge-sqs-target-dead-letter-error.md, 20261123T070333Z-events-3-net-new-causes-an-unauthorized-sqs.md.

Traces: events.queue-policy-deny-and-missing-allow-both-dead-letter-as-no-resource-without-retries (line 76), events.deploy-cfn-target-dead-letter-config-captures-undeliverable-events-until-a-stack-update-adds-the-queue-policy (line 47).

## Evidence
Failing check events.queue-policy-deny-and-missing-allow-both-dead-letter-as-no-resource-without-retries, line 76:
  assert attrs["ERROR_CODE"] == "NO_RESOURCE", f"a queue with no policy dead-lettered as {attrs['ERROR_CODE']!r}"
  AssertionError: a queue with no policy dead-lettered as 'NO_PERMISSIONS'

Failing check events.deploy-cfn-target-dead-letter-config-captures-undeliverable-events-until-a-stack-update-adds-the-queue-policy, line 47:
  assert attrs.get("ERROR_CODE") == "NO_RESOURCE", f"dead-letter ERROR_CODE was {attrs.get('ERROR_CODE')!r}"
  AssertionError: dead-letter ERROR_CODE was 'NO_PERMISSIONS'

Expected dead-letter message attributes for an SQS rule target that exists and whose policy does not authorize events.amazonaws.com (no policy, or an explicit Deny):
  ERROR_CODE    = 'NO_RESOURCE'  (fixed token)
  ERROR_MESSAGE = 'The specified queue does not exist or you do not have access to it. (Service: AmazonSQS; Status Code: 400; Error Code: AWS.SimpleQueueService.NonExistentQueue; Request ID: <id>; Proxy: null)'  (all fixed text except the per-run Request ID)
  RULE_ARN / TARGET_ARN = the failing rule's and target's ARNs from state
Actual:
  ERROR_CODE    = 'NO_PERMISSIONS'
  ERROR_MESSAGE = 'User: events.amazonaws.com is not authorized to perform: sqs:sendmessage on resource: <target queue ARN> because no resource-based policy allows the sqs:sendmessage action (Service: AmazonSQS; Status Code: 403; Error Code: AccessDenied; Request ID: <id>; Proxy: null)'
  RULE_ARN / TARGET_ARN = correct

Smithy (sqs) SendMessage errors: InvalidAddress(404), InvalidMessageContents(400), InvalidSecurity(403), KMS.*(400/403), QueueDoesNotExist(400, awsQueryError 'AWS.SimpleQueueService.NonExistentQueue'), RequestThrottled(403), UnsupportedOperation(400). No AccessDenied is modeled on SendMessage, so the emulator's 403/AccessDenied pair cannot come from SQS.
Smithy (eventbridge) DeadLetterConfig$Arn: "The ARN of the SQS queue specified as the target for the dead-letter queue." The dead-letter message attributes are unmodelled — recorded behavior only.

## Steps to Reproduce
API arm (events.queue-policy-deny-and-missing-allow-both-dead-letter-as-no-resource-without-retries):
1. CreateEventBus; CreateQueue for a DLQ and grant it a Policy allowing Principal {"Service":"events.amazonaws.com"} sqs:SendMessage conditioned on aws:SourceArn = the rule ARN.
2. CreateQueue twice more: one target queue left with NO policy, one target queue whose Policy explicitly Denies events.amazonaws.com; plus a healthy sibling queue that allows the rule.
3. PutRule on the bus with a custom-source pattern; PutTargets with each of those targets carrying DeadLetterConfig {Arn: <dlq arn>} and RetryPolicy {MaximumRetryAttempts: 185, MaximumEventAgeInSeconds: 86400}.
4. PutEvents one matching entry; confirm the healthy sibling receives it.
5. ReceiveMessage the DLQ with MessageAttributeNames=['All'] and read the dead letters' attributes.
   Expected: ERROR_CODE='NO_RESOURCE' and ERROR_MESSAGE = SQS's NonExistentQueue sentence (Status Code 400 / AWS.SimpleQueueService.NonExistentQueue) for BOTH the no-policy and the Deny queue, with RULE_ARN/TARGET_ARN naming the rule and the failing target.
   Emulator: ERROR_CODE='NO_PERMISSIONS' with the 403 AccessDenied sentence naming sqs:sendmessage on the target queue ARN.
6. Replace the Deny with an Allow and PutEvents again — the next event is delivered to that queue, proving it existed all along.

CloudFormation arm (events.deploy-cfn-target-dead-letter-config-captures-undeliverable-events-until-a-stack-update-adds-the-queue-policy):
1. CreateStack with an AWS::SQS::Queue used as the DLQ (policy allowing events.amazonaws.com), a second AWS::SQS::Queue as the rule target with NO queue policy, and an AWS::Events::Rule whose target carries RetryPolicy and DeadLetterConfig.Arn = the DLQ; wait for CREATE_COMPLETE.
2. PutEvents one entry matching the rule's pattern.
3. ReceiveMessage the DLQ with MessageAttributeNames=['All'] — same expected vs actual as above.
4. UpdateStack adding the AWS::SQS::QueuePolicy and PutEvents again — delivery must succeed to the same queue.
