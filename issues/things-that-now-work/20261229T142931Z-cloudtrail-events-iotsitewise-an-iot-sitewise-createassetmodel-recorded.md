Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__events__iotsitewise.create-asset-model-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
Issue-Key: cloudtrail__events__iotsitewise.create-asset-model-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event|_drain#2|Timeout|msgs = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.eventbridge#AWSEvents com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Commit: 6f4e9afb957c8f1c207157f482517be2c43373b7

# cloudtrail__events__iotsitewise: an IoT SiteWise CreateAssetModel recorded by the account's trail never reaches a default-bus rule as an 'AWS API Call via CloudTrail' event

> _Note: this issue was identified against the code base at commit `6f4e9afb957c8f1c207157f482517be2c43373b7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAssetModel

## Description
Cause 1 of 1: CloudTrail management events for iotsitewise.amazonaws.com are never handed to the EventBridge default event bus, so a default-bus rule matching them matches nothing and the whole CloudTrail→EventBridge delivery path for IoT SiteWise is unobservable.
Failing check ids: cloudtrail__events__iotsitewise.create-asset-model-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event

AWS: a successful write recorded by the account's trail is additionally published, best-effort, to the default event bus of the account and Region in which the call was made, as an event whose envelope carries source "aws.<service>" (here "aws.iotsitewise"), detail-type "AWS API Call via CloudTrail", version "0", the caller's account and region, a non-empty id and an RFC3339 'Z' time, and resources []. Its `detail` is the CloudTrail record itself: eventSource "iotsitewise.amazonaws.com", eventName "CreateAssetModel", awsRegion and recipientAccountId of the caller, eventType "AwsApiCall", eventCategory "Management", managementEvent true, readOnly false, a dotted eventVersion, non-empty eventID and eventTime, userIdentity (type derived from the caller's STS ARN resource kind — IAMUser / AssumedRole / Root — plus the caller's accountId), a non-empty sourceIPAddress, requestParameters echoing the request (assetModelName, assetModelDescription) and responseElements echoing what the API returned. Smithy (iotsitewise): CreateAssetModel POST /asset-models, HTTP 202, output members assetModelId, assetModelArn, assetModelStatus all @required — so the record's responseElements are exactly {assetModelId, assetModelArn, assetModelStatus:{state}} with state "CREATING" for a freshly created model. For the EventBridge side the recorded behavior is only that PutRule/PutTargets accept the pattern and the SQS target, and that matching events then arrive on the queue. References cited by the check: iot-sitewise logging-using-cloudtrail, eventbridge eb-service-event-cloudtrail, awscloudtrail cloudtrail-event-reference-record-contents.

Emulator: the check stands up a standard SQS queue with a policy allowing events.amazonaws.com to sqs:SendMessage for the rule ARN, puts a default-bus rule whose pattern is {source:["aws.iotsitewise"], detail-type:["AWS API Call via CloudTrail"], detail:{eventSource:["iotsitewise.amazonaws.com"], eventName:["CreateAssetModel"], requestParameters:{assetModelName:[{prefix:<run prefix>}]}}} with the queue as its only target (FailedEntryCount 0), then calls CreateAssetModel and drains the queue. No message of any source/detail-type ever arrives; the check is killed by the runner at its 60 s cap ("Check timed out after 60.0s") in the `trigger` phase, before any envelope or detail assertion is reached. The wiring phase succeeds, so the emulator accepts the rule and the target and then publishes nothing: CloudTrail-recorded SiteWise calls are not converted into default-bus events at all.

Why: a client that reacts to AWS API Call via CloudTrail events — asset-model governance, audit-driven automation, tagging or compliance hooks keyed on eventName CreateAssetModel — silently never fires against the emulator. Nothing is refused and no error is returned, so the rule and target look healthy while the integration is dead; a test suite that waits for the event hangs until its own timeout instead of failing fast, and any downstream behavior gated on the event is untestable.

Fix: the CloudTrail recording-to-EventBridge delivery path — the component that turns a recorded management event into a default-bus publication (the CloudTrail event sink / its EventBridge fan-out) must emit the record for iotsitewise.amazonaws.com calls onto the default bus of the caller's account and Region with the envelope and `detail` described above, and the iotsitewise CreateAssetModel handler must contribute its requestParameters and the assetModelId/assetModelArn/assetModelStatus.state=CREATING responseElements to that record.

Related already-open issues report the same missing delivery for other event sources and do NOT cover iotsitewise: 20261207T160746Z-cloudtrail-dynamodb-events-sqs-no-cloudtrail-management-event.md, 20261229T112424Z-cloudtrail-events-personalize-no-aws-api-call-via-cloudtrail-event-for.md, 20261229T120216Z-cloudtrail-events-sns-a-createtopic-api-call-recorded.md, 20261229T131152Z-cloudtrail-events-kafkaconnect-an-msk-connect-createworkerconfiguration-call.md, 20261229T131840Z-cloudtrail-events-keyspaces-a-createkeyspace-recorded-by-the.md, 20261229T132503Z-cloudtrail-elasticache-events-a-createcacheparametergroup-call-recorded-by.md, 20261229T135431Z-cloudtrail-events-mq-an-amazon-mq-createconfiguration-recorded.md.

## Evidence
Expected: within seconds-to-minutes of a successful CreateAssetModel, one message on the rule's SQS queue whose body is an event with source "aws.iotsitewise", detail-type "AWS API Call via CloudTrail", version "0", the caller's account/region, resources [], and detail.eventSource "iotsitewise.amazonaws.com", detail.eventName "CreateAssetModel", detail.eventType "AwsApiCall", detail.eventCategory "Management", detail.managementEvent true, detail.readOnly false, detail.requestParameters.assetModelName = the created model's name, detail.responseElements = {assetModelId, assetModelArn, assetModelStatus:{state:"CREATING"}} matching the CreateAssetModel response.

Actual: the queue stays empty across the whole polling window (the check retries the trigger under a new model name up to 5 times, 45 s per attempt) and no message of ANY source/detail-type is received. The runner kills the check at its 60 s budget: "Check timed out after 60.0s", verdict mismatch, stopped in phase 2/3 "trigger". No HTTP call is refused: PutRule returns the expected rule ARN, PutTargets returns FailedEntryCount 0, CreateAssetModel returns 202 with the model id/arn and status CREATING — only the event publication is absent.

## Steps to Reproduce
1. sqs.create_queue(QueueName=<q>) and set its Policy to allow Principal {"Service":"events.amazonaws.com"} Action sqs:SendMessage on the queue ARN with Condition ArnEquals aws:SourceArn = arn:aws:events:<region>:<account>:rule/<r>.
2. events.put_rule(Name=<r>, EventPattern=json of {"source":["aws.iotsitewise"],"detail-type":["AWS API Call via CloudTrail"],"detail":{"eventSource":["iotsitewise.amazonaws.com"],"eventName":["CreateAssetModel"],"requestParameters":{"assetModelName":[{"prefix":"<prefix>"}]}}}) on the default bus.
3. events.put_targets(Rule=<r>, Targets=[{"Id":"queue","Arn":<queue arn>}]) — observe FailedEntryCount 0.
4. iotsitewise.create_asset_model(assetModelName="<prefix>-0", assetModelDescription="...") — observe 202 with assetModelStatus.state "CREATING".
5. Poll sqs.receive_message(QueueUrl=<q>, MaxNumberOfMessages=10, WaitTimeSeconds=1) repeatedly. Observe: no message ever arrives, instead of one AWS API Call via CloudTrail event naming the model.

## Resolution

The IoT SiteWise side of this report is closed. The service served NONE of its calls through the
shared management-event recorder, so no record of `iotsitewise.amazonaws.com` existed for event
history to report, for a trail to deliver or for the default-bus fan-out to publish. All 151 of its
modelled operations but `InvokeAssistant` — which answers an event-stream body and so has no typed
operation seam to wrap — are now served through that recorder
(`services/service-com-amazonaws-iotsitewise-awsiotsitewise/src/service/management_events.rs`), each
call recorded under `iotsitewise.amazonaws.com` with the Region it was signed for, the account it
was served for, the operation's own `readOnly`, its parameters and what a mutating call answered.
The record is pinned over a table of served and refused calls by that crate's own
`tests/all/management_event_recording.rs`, and the event published from it is driven end to end —
logging trail, default-bus rule, SQS target, envelope and CloudTrail record, `responseElements`
carrying `assetModelStatus.state` `CREATING` included — by
`core/router/tests/all/cloudtrail_iotsitewise_api_call_events.rs`.

The replayed check for this trace is still cut at its 60 s cap. The delivery it waits for is
CloudTrail's, which AWS makes only while a trail of the account is logging management events, and
the check's own steps (above) create no trail: the account it was recorded against already had one.
That residual is the SHARED delivery leg rather than anything of this service — the same check times
out for services whose recorder has been in place for some time, which
`issues/things-that-do-not-work/20261231T172952Z-cloudtrail-events-mq-an-amazon-mq-createconfiguration-call.md`
(Amazon MQ) and
`issues/things-that-do-not-work/20270101T073514Z-cloudtrail-events-keyspaces-a-createkeyspace-is-still-never.md`
(Amazon Keyspaces) report. A fixer reaching that leg should read those rather than re-file this
service.
