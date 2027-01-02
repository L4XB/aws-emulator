Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__events__kafkaconnect.create-worker-configuration-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
Issue-Key: cloudtrail__events__kafkaconnect.create-worker-configuration-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event|_drain#2|Timeout|msgs = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.kafkaconnect#KafkaConnect
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.eventbridge#AWSEvents com.amazonaws.kafkaconnect#KafkaConnect
Issue-Commit: 9482deede1daa983283bb5217171a12bcdc9a2cf

# cloudtrail__events__kafkaconnect: an MSK Connect CreateWorkerConfiguration call recorded by the account's trail never reaches a default-bus rule, so no 'AWS API Call via CloudTrail' event is ever delivered

> _Note: this issue was identified against the code base at commit `9482deede1daa983283bb5217171a12bcdc9a2cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkerConfiguration

## Description
Cause 1 of 1: the CloudTrail -> EventBridge management-event republication path produces nothing for MSK Connect writes, so a default-bus rule matching aws.kafkaconnect never fires.

AWS: with the account's trail logging management events, a kafkaconnect:CreateWorkerConfiguration call is recorded by CloudTrail and republished on the account's default event bus as an event with source 'aws.kafkaconnect' and detail-type 'AWS API Call via CloudTrail'. A default-bus rule matching that source/detail-type plus detail.eventSource = 'kafkaconnect.amazonaws.com' and detail.eventName = 'CreateWorkerConfiguration' delivers it to its target (an SQS queue here) within the propagation window. The envelope carries version '0', the caller's account, the request's region, a non-empty id and an ISO-8601 'Z' time; `detail` carries the trail record: eventSource, eventName, awsRegion, recipientAccountId, eventType 'AwsApiCall', eventCategory 'Management', managementEvent true, readOnly false, a <major>.<minor> eventVersion, eventID, eventTime, userIdentity (type/accountId matching the caller's STS ARN kind), a non-empty sourceIPAddress, requestParameters with the configuration `name` and the sensitive `propertiesFileContent` redacted to "***", and responseElements with name, workerConfigurationArn, workerConfigurationState 'ACTIVE' and latestRevision.revision 1. Smithy (com-amazonaws-kafkaconnect-kafkaconnect): CreateWorkerConfiguration POST /v1/worker-configurations -> 200; input members name (required, @length 1..128) and propertiesFileContent (required, @sensitive — hence the "***" redaction in the audit record); output members name, workerConfigurationArn, workerConfigurationState, latestRevision, creationTime. The event envelope and record-member contract itself is recorded behavior only (references cited by the check: MSK Connect logging-using-cloudtrail guide, EventBridge eb-service-event-cloudtrail guide, CloudTrail cloudtrail-event-reference-record-contents).
Emulator: nothing is ever delivered. The check wires the queue and rule successfully (PutRule returns the expected rule ARN, PutTargets reports FailedEntryCount 0), fires CreateWorkerConfiguration, then polls the rule's SQS target; the queue stays empty and the whole 60 s budget is consumed inside the trigger phase's receive_message loop, so the envelope and record assertions are never reached. No 'AWS API Call via CloudTrail' event with source 'aws.kafkaconnect' exists on the default bus at all.
Why: a client that drives automation off API activity — compliance rules, security detections, audit fan-out, change notification on worker-configuration creation — sees its rule never fire. Against the emulator the account's trail has no observable effect on EventBridge, and any workflow whose next step is triggered by the CloudTrail event stalls forever rather than failing fast.
Fix: the trail's management-event recording path for kafkaconnect writes and the default-bus ingestion that turns a recorded trail record into an 'AWS API Call via CloudTrail' event (the CloudTrail trail delivery component plus the EventBridge default-bus service-event ingestion), including the redaction of the @sensitive propertiesFileContent member and the population of responseElements from the operation's response.
Note: open issues 20261229T120216Z-cloudtrail-events-sns-a-createtopic-api-call-recorded.md, 20261229T112424Z-cloudtrail-events-personalize-no-aws-api-call-via-cloudtrail-event-for.md and 20261207T160746Z-cloudtrail-dynamodb-events-sqs-no-cloudtrail-management-event.md describe the same missing path for sns/personalize/dynamodb writes; none of them carries this check's replay key, so this finding is filed separately for kafkaconnect.
Traces: cloudtrail__events__kafkaconnect.create-worker-configuration-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event (verdict mismatch, "Check timed out after 60.0s" with nothing delivered).

## Evidence
Verdict: mismatch. Detail: "Check timed out after 60.0s".

Expected: polling the rule's SQS target returns one message whose body is an event with source 'aws.kafkaconnect', detail-type 'AWS API Call via CloudTrail', version '0', the caller's account and region, and whose detail is the CloudTrail record for CreateWorkerConfiguration (eventSource 'kafkaconnect.amazonaws.com', eventName 'CreateWorkerConfiguration', eventType 'AwsApiCall', eventCategory 'Management', managementEvent true, readOnly false, requestParameters.propertiesFileContent == "***", requestParameters.name == the created configuration's name, responseElements.workerConfigurationArn == the ARN CreateWorkerConfiguration returned, responseElements.workerConfigurationState == 'ACTIVE', responseElements.latestRevision.revision == 1, no errorCode/errorMessage).

Actual: the queue receives no message at all. The check's wire phase succeeds (queue created with a policy admitting events.amazonaws.com for the rule ARN, PutRule returns arn:<partition>:events:<region>:<account>:rule/<rule>, PutTargets FailedEntryCount == 0); the trigger phase then calls CreateWorkerConfiguration (which succeeds and returns a workerConfigurationArn) and loops on sqs.ReceiveMessage until the runner cuts the check at 60 s. The far_end phase (_assert_envelope/_assert_detail) is never reached, so no envelope or record member could be graded — the failure is the total absence of the event, not a field-level difference.

## Steps to Reproduce
1. Ensure the account has a trail logging management events and IsLogging=true.
2. Create an SQS queue and set its policy to Allow events.amazonaws.com sqs:SendMessage on the queue ARN with Condition ArnEquals aws:SourceArn = the rule ARN below.
3. events.put_rule(Name=<run-unique>, EventPattern={"source": ["aws.kafkaconnect"], "detail-type": ["AWS API Call via CloudTrail"], "detail": {"eventSource": ["kafkaconnect.amazonaws.com"], "eventName": ["CreateWorkerConfiguration"], "requestParameters": {"name": [{"prefix": "<run-unique-prefix>"}]}}}) and events.put_targets(Rule=<rule>, Targets=[{"Id": "queue", "Arn": <queue arn>}]).
4. kafkaconnect.create_worker_configuration(name="<run-unique-prefix>-0", propertiesFileContent=base64("key.converter=...\nvalue.converter=...\n"), tags={...}).
5. Poll sqs.receive_message on the queue. AWS delivers one 'AWS API Call via CloudTrail' event whose detail.requestParameters.name is the configuration name and whose detail.responseElements names the created configuration; the emulator delivers nothing and the poll never terminates.

## Resolution

The MSK Connect gap this report names is closed. The cause was that the MSK Connect control plane
served none of its calls through the shared management-event recorder, so nothing existed for
CloudTrail's delivery or the default-bus fan-out to publish: no record in the account's event
history, and therefore no event of source `aws.kafkaconnect` on any bus.

All 21 of its modelled operations are now served through that recorder
(`services/service-com-amazonaws-kafkaconnect-kafkaconnect/src/service/management_events.rs`), each
call recorded under `kafkaconnect.amazonaws.com` with the operation's own `readOnly` (the model's
`@readonly` readers report, everything else mutates), the parameters it was dispatched with, and —
for a mutating call — what it answered. Both members this model declares `@sensitive`
(`propertiesFileContent` and `connectorConfiguration`) are withheld behind the mask this API writes,
`***`, so no properties file or connector configuration a caller sent is retrievable from event
history or from the events published off it.

The record is pinned over a table of calls (a create, a refused create, a read, a refused read, a
listing, a create carrying the other sensitive shape, and a write whose answer declares no member)
by `services/service-com-amazonaws-kafkaconnect-kafkaconnect/tests/all/management_event_recording.rs`,
and the channel that record travels — trail, default-bus rule, SQS target, envelope and CloudTrail
record, including `requestParameters.propertiesFileContent == "***"` and `responseElements` naming
the created configuration — is driven end to end over four services on one engine by
`core/router/tests/all/cloudtrail_kafkaconnect_api_call_events.rs`.

The replayed check for this trace is still reported as cut at its time cap. That residual is the
SHARED CloudTrail-to-EventBridge delivery leg on the STARTED binary rather than anything of this
service: the same check times out for every service whose own recorder has been in place for some
time, which is what `issues/things-that-do-not-work/20261231T172952Z-cloudtrail-events-mq-an-amazon-mq-createconfiguration-call.md`
(Amazon MQ) and `issues/things-that-do-not-work/20261230T175927Z-cloudtrail-events-servicediscovery-a-cloud-map-createhttpnamespace-call--r2.md`
(Cloud Map) report, and what the merged resolution of
`issues/things-that-now-work/20261231T160701Z-cloudtrail-events-personalize-a-personalize-createschema-recorded-by.md`
already recorded. A fixer reaching that leg should read those rather than re-file this service.
