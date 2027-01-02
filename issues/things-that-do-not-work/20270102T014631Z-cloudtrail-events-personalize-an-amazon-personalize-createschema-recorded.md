Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__events__personalize.create-schema-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
Issue-Key: cloudtrail__events__personalize.create-schema-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event|_drain#2|Timeout|msgs = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.eventbridge#AWSEvents com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: 653839e724ae5f40e3ed1395dc4cf40f03f81638

# cloudtrail__events__personalize: an Amazon Personalize CreateSchema recorded by CloudTrail never reaches a default-bus rule as an 'AWS API Call via CloudTrail' event, so the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `653839e724ae5f40e3ed1395dc4cf40f03f81638`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchema

## Description
Cause 1 of 1: a CloudTrail-recorded Amazon Personalize management write is never published to the EventBridge default bus, so a rule matching it never fires and its SQS target receives nothing.

AWS: recorded behavior only for the timing (CloudTrail hands management events to EventBridge best-effort, seconds to minutes); the documented contract the check encodes is that a recorded management API call is delivered to the account's default bus as an event with source 'aws.personalize', detail-type 'AWS API Call via CloudTrail', version '0', the caller's account and region, a non-empty id, a Z-suffixed time and an empty resources list, whose `detail` is the CloudTrail record: eventSource 'personalize.amazonaws.com', eventName 'CreateSchema', awsRegion, recipientAccountId, eventType 'AwsApiCall', eventCategory 'Management', managementEvent true, readOnly false, a <major>.<minor> eventVersion, eventID/eventTime, no errorCode/errorMessage on a served write, userIdentity of the caller's type with the caller's accountId, a non-empty sourceIPAddress, requestParameters carrying `name` and `schema` exactly as sent, and responseElements == {"schemaArn": "arn:<partition>:personalize:<region>:<account>:schema/<name>"}. References the check cites: the Personalize CloudTrail logging guide and the EventBridge 'events delivered via CloudTrail' guide.

Emulator: the check is stopped by the runner after 60.0 s with no assertion verdict. Its bounded setup (CreateQueue, SetQueueAttributes, PutRule with its returned-ARN assertion, PutTargets with FailedEntryCount 0) completes; the only long wait is the deliver loop, which fires CreateSchema up to 5 times and drains the queue up to 45 s per attempt. No matching message ever arrives, so the loop runs to the runner's budget. (CreateSchema itself is served — the check asserts its returned schemaArn inside the trigger and no assertion was raised.)

Why: a customer cannot build CloudTrail-driven automation around Personalize — rules reacting to schema/dataset creation never fire — and the failure is silent, because the rule and the target are both accepted.

No open issue covers CloudTrail→EventBridge delivery for personalize; the sibling failures for other services (e.g. 20261230T233003Z-cloudtrail-events-iotsitewise-…, 20261229T131152Z-cloudtrail-events-kafkaconnect-…) report the same bridge for their own service pairs and may share a root cause, but this pair is not owned by any of them.

Fix: the CloudTrail→EventBridge bridge — the component that publishes a recorded management event to the account's default bus as an 'AWS API Call via CloudTrail' event with source aws.<service>, plus the default-bus rule matching of detail.eventSource / detail.eventName / detail.requestParameters prefix patterns in the events service crate.

Traces: cloudtrail__events__personalize.create-schema-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event.

## Evidence
Failing check cloudtrail__events__personalize.create-schema-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event [mismatch]:

  Error: Check timed out after 60.0s

The check has three phases (wire, trigger, far_end) and tags its failures with the phase. It was killed with no assertion message, i.e. inside the 'trigger' phase's deliver loop, which would otherwise have raised "no 'AWS API Call via CloudTrail' event for this run reached the queue after 5 trigger(s); it held 0 message(s)".

Wiring the emulator accepted (so the absence is not a setup failure): a standard SQS queue whose policy admits events.amazonaws.com for the rule ARN; PutRule returning exactly arn:<partition>:events:<region>:<account>:rule/<name> for the pattern {source: [aws.personalize], detail-type: ['AWS API Call via CloudTrail'], detail: {eventSource: [personalize.amazonaws.com], eventName: [CreateSchema], requestParameters: {name: [{prefix: <run prefix>}]}}}; PutTargets with FailedEntryCount 0. CreateSchema also returned the expected schema ARN.

Expected afterwards: one queue message per recorded CreateSchema, envelope source 'aws.personalize' / detail-type 'AWS API Call via CloudTrail' / version '0' / resources [] , detail with eventSource 'personalize.amazonaws.com', eventName 'CreateSchema', eventType 'AwsApiCall', eventCategory 'Management', managementEvent true, readOnly false, no errorCode, requestParameters.schema equal to the submitted Avro schema and responseElements {"schemaArn": <the created schema's ARN>}.
Actual: nothing matching ever reaches the queue.

## Steps to Reproduce
1. git_clone(); run_behavioral_suite() and observe cloudtrail__events__personalize.create-schema-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event time out at 60 s.
2. Or directly: create a standard SQS queue and grant events.amazonaws.com sqs:SendMessage on it scoped to the rule ARN; PutRule on the default bus with pattern {"source":["aws.personalize"],"detail-type":["AWS API Call via CloudTrail"],"detail":{"eventSource":["personalize.amazonaws.com"],"eventName":["CreateSchema"]}}; PutTargets the queue.
3. Call personalize CreateSchema with a minimal Interactions Avro schema, then poll ReceiveMessage on the queue.
4. No message arrives. After the bridge publishes the event, re-replay the check so its far_end assertions (envelope members, detail.eventCategory/managementEvent/readOnly, requestParameters.schema, responseElements.schemaArn) are exercised for the first time.
