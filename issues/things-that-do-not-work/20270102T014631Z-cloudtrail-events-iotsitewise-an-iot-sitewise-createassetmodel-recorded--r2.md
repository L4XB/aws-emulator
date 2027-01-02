Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__events__iotsitewise.create-asset-model-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
Issue-Key: cloudtrail__events__iotsitewise.create-asset-model-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event|_drain#2|Timeout|msgs = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.eventbridge#AWSEvents com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Commit: 653839e724ae5f40e3ed1395dc4cf40f03f81638

# cloudtrail__events__iotsitewise: an IoT SiteWise CreateAssetModel recorded by CloudTrail never reaches a default-bus rule as an 'AWS API Call via CloudTrail' event, so the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `653839e724ae5f40e3ed1395dc4cf40f03f81638`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAssetModel

## Description
Cause 1 of 1: a CloudTrail-recorded IoT SiteWise management write is never published to the EventBridge default bus, so a rule matching it never fires and its SQS target receives nothing.

AWS: recorded behavior only for the timing (CloudTrail hands management events to EventBridge on a best-effort basis, seconds to minutes); the documented contract the check encodes is that every CloudTrail-recorded management API call is delivered to the account's default event bus as an event with source 'aws.iotsitewise', detail-type 'AWS API Call via CloudTrail', version '0', the caller's account and region, a non-empty id and a Z-suffixed time, and a `detail` that is the CloudTrail record itself: eventSource 'iotsitewise.amazonaws.com', eventName 'CreateAssetModel', awsRegion, recipientAccountId, eventType 'AwsApiCall', eventCategory 'Management', managementEvent true, readOnly false, a <major>.<minor> eventVersion, eventID/eventTime, no errorCode/errorMessage on a served write, userIdentity of the caller's type, a non-empty sourceIPAddress, requestParameters echoing the request (assetModelName/assetModelDescription) and responseElements carrying the created model's ARN/id with assetModelStatus.state 'CREATING'. References the check cites: the IoT SiteWise CloudTrail logging guide and the EventBridge 'events delivered via CloudTrail' guide.

Emulator: the check is stopped by the runner after 60.0 s with no assertion verdict. Its bounded setup (CreateQueue, SetQueueAttributes, PutRule — PutRule's returned ARN is asserted — PutTargets with FailedEntryCount 0) completes quickly; the only long wait is the deliver loop, which fires CreateAssetModel up to 5 times and drains the queue for up to 45 s per attempt. No matching message ever arrives, so the loop runs to the runner's budget.

Why: a customer cannot build any CloudTrail-driven automation for IoT SiteWise — rules that react to asset-model creation (compliance reactions, tagging, downstream provisioning) never fire, and the failure is silent: the rule and target are accepted, so nothing reports that delivery is not happening.

The closest open issue is 20261230T233003Z-cloudtrail-events-iotsitewise-a-cloudtrail-recorded-iot-sitewise.md, which reports the same missing default-bus publication for this exact operation. The replay report does NOT mark this check as owned by it, so it is filed here with that issue named; one fix may close both, but each must be re-replayed.

Fix: the CloudTrail→EventBridge bridge — the component that, after a management event is recorded, publishes it to the account's default bus as an 'AWS API Call via CloudTrail' event (source aws.<service>), plus the default-bus rule matching of `detail.eventSource`/`detail.eventName`/`detail.requestParameters` prefix patterns in the events service crate.

Traces: cloudtrail__events__iotsitewise.create-asset-model-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event.

## Evidence
Failing check cloudtrail__events__iotsitewise.create-asset-model-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event [mismatch]:

  Error: Check timed out after 60.0s

The check runs three phases — wire, trigger, far_end — and prints the phase it stopped in. It was killed with no assertion message, i.e. inside the 'trigger' phase's deliver loop, which would otherwise have raised "no 'AWS API Call via CloudTrail' event for this run reached the queue after 5 trigger(s)".

Wiring that the emulator accepted (so the absence is not a setup failure): a standard SQS queue with a policy admitting events.amazonaws.com for the rule ARN, PutRule returning exactly arn:<partition>:events:<region>:<account>:rule/<name> for the event pattern {source: [aws.iotsitewise], detail-type: ['AWS API Call via CloudTrail'], detail: {eventSource: [iotsitewise.amazonaws.com], eventName: [CreateAssetModel], requestParameters: {assetModelName: [{prefix: <run prefix>}]}}}, and PutTargets with FailedEntryCount 0.

Expected afterwards: each CreateAssetModel triggers one queue message whose envelope is source 'aws.iotsitewise', detail-type 'AWS API Call via CloudTrail', version '0', the caller's account/region, and whose detail carries eventSource 'iotsitewise.amazonaws.com', eventName 'CreateAssetModel', eventType 'AwsApiCall', eventCategory 'Management', managementEvent true, readOnly false, no errorCode, and requestParameters/responseElements naming the created model (assetModelStatus.state 'CREATING').
Actual: the queue receives no matching message for the whole budget.

## Steps to Reproduce
1. git_clone(); run_behavioral_suite() and observe cloudtrail__events__iotsitewise.create-asset-model-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event time out at 60 s.
2. Or directly: create a standard SQS queue and grant events.amazonaws.com sqs:SendMessage on it for the rule ARN; PutRule on the default bus with pattern {"source":["aws.iotsitewise"],"detail-type":["AWS API Call via CloudTrail"],"detail":{"eventSource":["iotsitewise.amazonaws.com"],"eventName":["CreateAssetModel"]}}; PutTargets the queue.
3. Call iotsitewise CreateAssetModel and poll ReceiveMessage on the queue.
4. No message arrives. A fixed emulator delivers one 'AWS API Call via CloudTrail' event per recorded CreateAssetModel; re-replay the check so its far_end assertions (envelope members, detail.eventCategory/managementEvent/readOnly, requestParameters and responseElements) are exercised for the first time.
