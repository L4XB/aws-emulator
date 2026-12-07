Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events.put-permission-same-statement-id-replaces-and-remove-all-clears-policy events.put-events-entries-over-ten-rejected-whole-and-exactly-ten-delivers events.disabled-rule-with-a-dead-letter-configured-target-drops-the-event-instead-of-dead-lettering-it
Issue-Shape-Id: com.amazonaws.eventbridge#AWSEvents
Issue-Key: events.put-permission-same-statement-id-replaces-and-remove-all-clears-policy|run#12|AssertionError|assert acct["Principal"] == {"AWS": _SECOND_PRINCIPAL}, (
Issue-Key: events.put-events-entries-over-ten-rejected-whole-and-exactly-ten-delivers|_drain#39|Timeout|resp = sqs.receive_message(QueueUrl=queue_url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Key: events.disabled-rule-with-a-dead-letter-configured-target-drops-the-event-instead-of-dead-lettering-it|_receive#21|Timeout|for m in sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=5,
Issue-Commit: 5993a0aeb5de2bdbf268ea97c7237e861e69e999

# events: 3 causes — DescribeEventBus renders an account-id Principal as the account-root ARN, and the >10-entry PutEvents refusal and the disabled-rule dead-letter differential reach no verdict

> _Note: this issue was identified against the code base at commit `5993a0aeb5de2bdbf268ea97c7237e861e69e999`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
Three net-new root causes in the EventBridge (events) surface, grounded in the three failing behavioral checks of this service that are not already filed/owned. Numbered so each is closed on its own.

Cause 1 of 3: PutPermission's account-id Principal is stored (and reported by DescribeEventBus) as the account-root ARN instead of the bare account id.
AWS: Smithy: PutPermission.Principal targets `Principal` @length min 1 max 12, @pattern ^(\d{12}|\*)$ — the value is either a bare 12-digit account id or "*"; PutPermission "permits the specified Amazon Web Services account ... to put events to the specified event bus" and the grant is a statement on the bus resource policy that DescribeEventBus reports in `Policy`. Recorded behavior: the statement's Principal is the value the request carried, verbatim — {"AWS": "<the 12-digit account id from the request>"} for an account grant and the string "*" for a wildcard grant; re-granting an existing StatementId replaces that one statement.
Emulator: the replacement itself is correct (the second account wins), but the stored/reported Principal is {"AWS": "arn:aws:iam::<account-id>:root"} — the account id is expanded into an account-root ARN AWS never writes here. Replay: `AssertionError: the replaced statement must carry the second principal, got {'AWS': 'arn:aws:iam::444455556666:root'}` (the 12-digit value is whatever the request passed; only the ARN wrapping is the defect).
Why: a client that reads DescribeEventBus `Policy` to diff, audit or re-submit the bus policy sees a principal form real EventBridge does not produce, so policy comparison and IaC drift detection report a difference that does not exist; and feeding the returned document back through PutPermission's `Policy`/Principal path cannot match the modeled ^(\d{12}|\*)$ principal form.
Fix: the bus-policy statement construction in the events state layer (the `permission_statement` helper used by the PutPermission handler) and the DescribeEventBus `Policy` rendering — store and report the Principal exactly as received, expanding nothing.
Traces: events.put-permission-same-statement-id-replaces-and-remove-all-clears-policy (handler file cited under Evidence).

Cause 2 of 3: the >10-entry PutEvents refusal and the exactly-10 delivery control reach no verdict — the check is cut off at the harness 60 s cap before its graded assertions run.
AWS: Smithy: PutEvents.Entries is required, targets PutEventsRequestEntryList with @length min 1 max 10, and PutEvents models no client error, so an 11-entry request is refused WHOLE with a 400 ValidationException and none of its entries is delivered. Recorded message form: fixed text `1 validation error detected: Value '[<rendered entries>]' at 'entries' failed to satisfy constraint: Member must have length less than or equal to 10`, where the variable part is every rejected entry rendered as `PutEventsRequestEntry(time=null, source=<Source>, resources=null, detailType=<DetailType>, eventGroupId=null, detail=<Detail>, eventBusName=<EventBusName>, traceHeader=null, kmsKeyIdentifier=null, internalMetadata=null)` from the values the request carried. A request of exactly 10 entries is accepted with FailedEntryCount 0, 10 result entries each with its own non-empty EventId, and all 10 reach the rule's SQS target.
Emulator: no verdict is produced at all — `Error: Check timed out after 60.0s`, with the run cut off before the 11-entry refusal and the 10-entry delivery control are graded, so neither the refusal wording nor the per-entry delivery of the accepted batch is observable. Hypothesis: the check blocks in its pre-grading liveness loop / post-put drains because the custom-bus rule's SQS target delivery does not complete inside the cap (the same non-delivery other open events issues describe).
Why: a client cannot distinguish "refused whole" from "partially accepted" here; if the emulator admits an 11-entry request it stores events real EventBridge rejects, and if it refuses with other wording a caller matching on the ValidationException text breaks.
Fix: the PutEvents handler's request validation (modeled @length max 10 on `entries`, refusing the whole request with the AWS ValidationException wording above) and the rule→SQS target delivery path that the check's liveness/drain windows depend on.
Traces: events.put-events-entries-over-ten-rejected-whole-and-exactly-ten-delivers.

Cause 3 of 3: the disabled-rule dead-letter differential reaches no verdict — the check is cut off at the harness 60 s cap.
AWS: recorded behavior only (EventBridge dead-letter message attributes). While a rule is DISABLED it evaluates nothing, so a matching event is neither delivered nor dead-lettered — and it is never evaluated late once the rule is ENABLED again. After EnableRule, the next matching event whose SQS target's queue policy does not authorize events.amazonaws.com is dead-lettered to the target's DeadLetterConfig queue carrying message attributes ERROR_CODE=`NO_PERMISSIONS`, RULE_ARN=the rule's ARN, and ERROR_MESSAGE = SQS's own refusal text: fixed text `User: events.amazonaws.com is not authorized to perform: sqs:sendmessage on resource: <target queue ARN> because no resource-based policy allows the sqs:sendmessage action (Service: AmazonSQS; Status Code: 403; Error Code: AccessDenied; Request ID: <per-run request id>; Proxy: null)`, with the queue ARN taken from the target and the request id being a per-run value.
Emulator: no verdict — `Error: Check timed out after 60.0s`; the run is killed inside its silence/dead-letter windows, so neither the DISABLED-period silence nor the post-enable NO_PERMISSIONS dead letter with its RULE_ARN and SQS AccessDenied message is observable. Hypothesis: no dead letter is produced for an unauthorized SQS target (cf. the open elbv2__events__sqs dead-letter issue 20261204T231231Z, which reports the dead-letter stamping missing for the same target class — that issue is filed under a different service heading and does not cover this events check).
Why: a client that relies on dead letters to detect permission misconfiguration gets nothing, and cannot tell a DISABLED rule (drop) from an ENABLED rule with a denied target (dead-letter), which are the two outcomes EventBridge distinguishes.
Fix: the rule-evaluation/target-delivery path of the events service — the DISABLED-rule short circuit and the target delivery failure classification that writes DeadLetterConfig messages with ERROR_CODE / ERROR_MESSAGE / RULE_ARN attributes.
Traces: events.disabled-rule-with-a-dead-letter-configured-target-drops-the-event-instead-of-dead-lettering-it.

Note on the bootstrap gate: get_bootstrap_status() reports NO pending services, and the events surface answers 253/270 of its behavioral checks, so these are fidelity findings on a stood-up service (the status tool reports crate tokens such as `service-com-amazonaws-eventbridge-awsevents` rather than the suite's `events` heading).

## Evidence
Cause 1 (mismatch, assertion reached):
  check: events.put-permission-same-statement-id-replaces-and-remove-all-clears-policy
  expected Principal for a grant made with Principal=<12-digit account id>: {"AWS": "<account id>"}
  actual:   {"AWS": "arn:aws:iam::<account id>:root"}
  replay line: `AssertionError: the replaced statement must carry the second principal, got {'AWS': 'arn:aws:iam::444455556666:root'}`
  code path: services/service-com-amazonaws-eventbridge-awsevents/src/ops/put_permission.rs:270 builds the statement via `crate::state::permission_statement(&sid, &action, &principal, &resource, condition)`; the account-root expansion is applied there / in the policy rendering, not in the request.
  Smithy (services/service-com-amazonaws-eventbridge-awsevents/smithy-model/com-amazonaws-eventbridge-awsevents.json): PutPermission.Principal -> Principal, length {min:1,max:12}, pattern ^(\d{12}|\*)$.

Cause 2 (mismatch, no assertion reached):
  check: events.put-events-entries-over-ten-rejected-whole-and-exactly-ten-delivers
  replay line: `Error: Check timed out after 60.0s`
  expected on 11 entries: ('ValidationException', "1 validation error detected: Value '[PutEventsRequestEntry(time=null, source=<Source>, resources=null, detailType=<DetailType>, eventGroupId=null, detail=<Detail>, eventBusName=<Bus>, traceHeader=null, kmsKeyIdentifier=null, internalMetadata=null), ...]' at 'entries' failed to satisfy constraint: Member must have length less than or equal to 10") with no entry delivered; expected on exactly 10 entries: FailedEntryCount 0, 10 distinct EventIds, all 10 markers arriving at the target queue.
  actual: no response graded — the run never reached the refusal or the delivery control.
  Smithy: PutEvents.Entries required, @length {min:1,max:10}; PutEvents models only InternalException (500), so the over-limit refusal is the protocol ValidationException.

Cause 3 (mismatch, no assertion reached):
  check: events.disabled-rule-with-a-dead-letter-configured-target-drops-the-event-instead-of-dead-lettering-it
  replay line: `Error: Check timed out after 60.0s`
  expected: zero DLQ messages while the rule is DISABLED; after EnableRule, one dead letter for the next matching event with ERROR_CODE=NO_PERMISSIONS, RULE_ARN=<rule ARN>, ERROR_MESSAGE="User: events.amazonaws.com is not authorized to perform: sqs:sendmessage on resource: <target queue ARN> because no resource-based policy allows the sqs:sendmessage action (Service: AmazonSQS; Status Code: 403; Error Code: AccessDenied; Request ID: <id>; Proxy: null)"; and the disabled-period event must never appear, even late.
  actual: no dead letter observed and no verdict reached inside the cap.

## Steps to Reproduce
Cause 1:
1. CreateEventBus Name=<bus>.
2. PutPermission EventBusName=<bus> Action=events:PutEvents Principal=111122223333 StatementId=sid-acct.
3. PutPermission again with the SAME StatementId=sid-acct and Principal=444455556666.
4. DescribeEventBus Name=<bus> and parse Policy: the statement with Sid=sid-acct carries Principal {"AWS": "arn:aws:iam::444455556666:root"}; AWS reports {"AWS": "444455556666"}.

Cause 2:
1. CreateEventBus <bus>; PutRule on it with EventPattern {"source": [<source>]}; PutTargets with an SQS queue whose policy allows events.amazonaws.com for that rule ARN; confirm a liveness PutEvents reaches the queue.
2. PutEvents with 11 entries on <bus>, each with Source=<source>, DetailType and Detail — expect a 400 ValidationException naming the 'entries' length constraint and no entry delivered.
3. PutEvents with exactly 10 entries — expect FailedEntryCount 0, 10 distinct EventIds and all 10 arriving at the queue.

Cause 3:
1. CreateEventBus <bus>; PutRule on it with EventPattern {"source": [<source>]}.
2. Create two queues: a 'bare' target queue with NO policy for events.amazonaws.com, and a DLQ whose policy allows events.amazonaws.com for the rule ARN.
3. PutTargets with the bare queue as target, RetryPolicy {MaximumRetryAttempts:185, MaximumEventAgeInSeconds:86400} and DeadLetterConfig {Arn:<DLQ ARN>}.
4. DisableRule; PutEvents a matching event; drain the DLQ — expect nothing.
5. EnableRule; PutEvents another matching event; drain the DLQ — expect exactly one dead letter with ERROR_CODE=NO_PERMISSIONS, the SQS AccessDenied ERROR_MESSAGE and RULE_ARN=<rule ARN>, and the disabled-period event never appearing.
