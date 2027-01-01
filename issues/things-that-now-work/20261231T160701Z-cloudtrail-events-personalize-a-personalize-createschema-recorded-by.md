Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__events__personalize.create-schema-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event
Issue-Key: cloudtrail__events__personalize.create-schema-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event|_deliver#2|Timeout|time.sleep(1)
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.eventbridge#AWSEvents com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: 10c641fdf465498b9f5168ea646296c1c5cd9f11

# cloudtrail__events__personalize: a Personalize CreateSchema recorded by the account's trail still never reaches a default-bus EventBridge rule as an 'AWS API Call via CloudTrail' event

> _Note: this issue was identified against the code base at commit `10c641fdf465498b9f5168ea646296c1c5cd9f11`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchema

## Description
Cause 1 of 1: a Personalize management API call recorded by the account's trail is never published to the EventBridge default bus, so a default-bus rule that matches it never fires and its target is never invoked.

Related open issue: 20261229T112424Z-cloudtrail-events-personalize-no-aws-api-call-via-cloudtrail-event-for.md describes the same delivery gap for this operation, but the suite does not report this check as owned by it, so it is filed again here and that issue is named rather than assumed to cover it.

AWS: Smithy (com.amazonaws.personalize#AmazonPersonalize) models CreateSchema with required `name` (@length 1-63, @pattern ^[a-zA-Z0-9][a-zA-Z0-9\-_]*$) and required `schema` (AvroSchema, @length 0-20000), answering `schemaArn`; it is a write (readOnly false) management operation. The CloudTrail/EventBridge behavior is recorded behavior only (documented, not modelled): a trail that logs management events hands every management API call to EventBridge on the default bus as an event whose envelope is source "aws.personalize", detail-type "AWS API Call via CloudTrail", version "0", the caller's account id, the call's region, a non-empty string id, an RFC3339 `time` ending in Z, and `resources` [] for this call; whose `detail` is the CloudTrail record itself — eventSource "personalize.amazonaws.com", eventName "CreateSchema", awsRegion = the call's region, recipientAccountId = the caller's account, eventType "AwsApiCall", eventCategory "Management", managementEvent true, readOnly false, an eventVersion of the form <digits>.<digits>, non-empty eventID and an eventTime ending in Z, userIdentity (type IAMUser/AssumedRole/Root per the caller's STS ARN, accountId = the caller's account), a non-empty sourceIPAddress, requestParameters carrying the request's `name` and `schema`, and responseElements carrying {"schemaArn": <the created schema's ARN>}; and that carries no errorCode/errorMessage for an accepted call. Delivery is best-effort within seconds to minutes. References the check cites: Personalize logging-using-cloudtrail, EventBridge eb-service-event-cloudtrail, CloudTrail cloudtrail-event-reference-record-contents.

Emulator: with a trail in place, an SQS queue whose policy admits events.amazonaws.com for the rule ARN, and a default-bus rule whose pattern names source [aws.personalize], detail-type [AWS API Call via CloudTrail], detail.eventSource [personalize.amazonaws.com], detail.eventName [CreateSchema] and a prefix match on detail.requestParameters.name, CreateSchema succeeds and returns the expected schema ARN but no matching message ever lands on the queue. The check sits in its delivery poll (SQS ReceiveMessage inside _drain, driven by _deliver) and is killed by the harness per-check cap: "Error: Check timed out after 60.0s". Nothing in the replay shows any aws.personalize / "AWS API Call via CloudTrail" event on the bus, so neither the envelope members nor the CloudTrail record members above are ever observable.

Why: a client that reacts to Personalize control-plane activity through EventBridge — audit automation, drift detection, security-response or change-notification rules keyed on "AWS API Call via CloudTrail" — sees nothing at all against this emulator. The rule matches zero events and the downstream target is never invoked, so the CloudTrail→EventBridge integration silently does nothing instead of failing loudly, and every workflow that triggers off a recorded management call stalls forever rather than erroring.

Fix: the CloudTrail management-event delivery path and its EventBridge default-bus publication (the component that turns a recorded management API call into a default-bus event), together with the Personalize control plane's emission of CreateSchema into the trail. The published event must carry the envelope and CloudTrail record members listed under AWS so a default-bus pattern on source/detail-type/detail.eventSource/detail.eventName/detail.requestParameters can match it, and so the matched event's responseElements name the created schema's ARN.

Traces: cloudtrail__events__personalize.create-schema-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event.

## Evidence
Expected (AWS): within seconds of a successful CreateSchema, the SQS target of a default-bus rule holds a message whose body is an event with source="aws.personalize", detail-type="AWS API Call via CloudTrail", version="0", account=<caller account>, region=<call region>, resources=[], and detail.eventSource="personalize.amazonaws.com", detail.eventName="CreateSchema", detail.awsRegion=<call region>, detail.recipientAccountId=<caller account>, detail.eventType="AwsApiCall", detail.eventCategory="Management", detail.managementEvent=true, detail.readOnly=false, detail.eventVersion matching \d+\.\d+, non-empty detail.eventID, detail.eventTime ending in "Z", detail.userIdentity.type in {IAMUser, AssumedRole, Root} with accountId=<caller account>, non-empty detail.sourceIPAddress, detail.requestParameters.name=<the schema name requested>, detail.requestParameters.schema=<the Avro schema submitted>, detail.responseElements={"schemaArn": <the ARN CreateSchema returned>}, and no errorCode/errorMessage.

Actual (emulator): CreateSchema returns arn:<partition>:personalize:<region>:<account>:schema/<name> as expected, but the rule's queue receives no matching message on any of the check's trigger attempts. The check never leaves the ReceiveMessage poll in _drain and is terminated by the per-check cap — the suite reports "Error: Check timed out after 60.0s" for cloudtrail__events__personalize.create-schema-call-reaches-the-rule-queue-as-a-cloudtrail-api-call-event. (The 60 s figure is this runner's cap, not a requirement; the defect is that zero matching events are ever published.)

## Steps to Reproduce
1. Create a CloudTrail trail for the account that logs management events.
2. Create an SQS queue and set its policy to Allow Principal Service events.amazonaws.com the action sqs:SendMessage on the queue ARN, conditioned on aws:SourceArn equal to the rule ARN created in step 3.
3. PutRule on the default event bus with EventPattern {"source":["aws.personalize"],"detail-type":["AWS API Call via CloudTrail"],"detail":{"eventSource":["personalize.amazonaws.com"],"eventName":["CreateSchema"],"requestParameters":{"name":[{"prefix":"<run prefix>"}]}}} and PutTargets with the queue ARN (expect FailedEntryCount 0).
4. Call personalize CreateSchema(name="<run prefix>-1", schema=<minimal Interactions Avro schema>) and record the returned schemaArn.
5. Poll the queue with ReceiveMessage (MaxNumberOfMessages=10, MessageAttributeNames=["All"]).

Observed: no message with source "aws.personalize" and detail-type "AWS API Call via CloudTrail" ever arrives; the queue stays empty for the whole poll and the check is killed by its time cap.

## Resolution

The Personalize-side gap this report names is closed: the Amazon Personalize control plane served none of its calls through the shared management-event recorder, so nothing existed for CloudTrail's delivery or the default-bus fan-out to publish. All 71 of its modelled operations are now served through that recorder (`services/service-com-amazonaws-personalize-amazonpersonalize/src/service/management_events.rs`), each call is recorded under `personalize.amazonaws.com`, and the event published from that record is driven end to end — trail, default-bus rule, SQS target, envelope and CloudTrail record — by `core/router/tests/all/cloudtrail_personalize_api_call_events.rs`, with the record itself pinned over a table of calls by `services/service-com-amazonaws-personalize-amazonpersonalize/tests/all/dataset_group_lifecycle/management_event_recording.rs`.

The replayed check for this trace was still reported as cut at its time cap when that change landed. That residual is the SHARED CloudTrail-to-EventBridge delivery leg rather than anything of this service: the same check times out for services whose own recorder has been in place for some time, which is what `issues/things-that-do-not-work/20261231T172952Z-cloudtrail-events-mq-an-amazon-mq-createconfiguration-call.md` (Amazon MQ) and `issues/things-that-do-not-work/20261230T175927Z-cloudtrail-events-servicediscovery-a-cloud-map-createhttpnamespace-call--r2.md` (Cloud Map) report. A fixer reaching that leg should read those two rather than re-file this service.
