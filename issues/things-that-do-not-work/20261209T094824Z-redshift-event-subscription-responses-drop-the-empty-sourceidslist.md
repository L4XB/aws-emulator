Issue-Source: trace-sweep-divergence
Issue-Trace: redshift-event-subscription-lifecycle
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: redshift-event-subscription-lifecycle redshift-parameter-group-event-subscription-lifecycle
Issue-Shape-Id: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Key: redshift|CreateEventSubscription|2xx->2xx|$.CreateEventSubscriptionResponse.CreateEventSubscriptionResult.EventSubscription.SourceIdsList
Issue-Key: redshift|DescribeEventSubscriptions|2xx->2xx|$.DescribeEventSubscriptionsResponse.DescribeEventSubscriptionsResult.EventSubscriptionsList.EventSubscription.SourceIdsList
Issue-Key: redshift|ModifyEventSubscription|2xx->2xx|$.ModifyEventSubscriptionResponse.ModifyEventSubscriptionResult.EventSubscription.SourceIdsList
Issue-Key: redshift|CreateEventSubscription|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: redshift|CreateEventSubscription|2xx->4xx|$.CreateEventSubscriptionResponse
Issue-Key: redshift|CreateEventSubscription|2xx->4xx|status
Issue-Commit: d6f3b8e29e297cfec5604a0b816ffdda9584a2cf

# redshift: event-subscription responses drop the empty SourceIdsList element, duplicate-name wording diverges, and a cluster-parameter-group subscription is refused with 404

> _Note: this issue was identified against the code base at commit `d6f3b8e29e297cfec5604a0b816ffdda9584a2cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSubscription

## Description
Five net-new causes across the Redshift event-subscription operations. Three are an empty-list serialization fault in the shared EventSubscription shape, one is a diverging duplicate-name message, and one refuses a subscription AWS accepts. An open issue (20261025T194435Z-redshift-createeventsubscription-accepts-an-snstopicarn-naming-a-nonexistent.md) covers a different CreateEventSubscription fault (an unvalidated SnsTopicArn) and carries no replay key for any of the steps below.

Cause 1 of 5: CreateEventSubscription omits SourceIdsList when the subscription has no source ids. AWS: Smithy redshift CreateEventSubscription -> CreateEventSubscriptionResult.EventSubscription (com.amazonaws.redshift#EventSubscription), which models SourceIdsList (SourceIdsList, "A list of the sources that publish events to the ... subscription"). In the awsQuery wire form AWS always serializes the SourceIdsList element, empty when the subscription was created without SourceIds. Emulator: the element is absent from the response. Why: a client that walks EventSubscription.SourceIdsList unconditionally sees a missing container rather than an empty one, which for a strict XML/awsQuery consumer is a different document and can fail deserialization or be read as 'unknown' rather than 'no sources'. Fix: the EventSubscription serializer must emit SourceIdsList even when the id list is empty. Traces: redshift-event-subscription-lifecycle#task#3.

Cause 2 of 5: DescribeEventSubscriptions omits the same empty SourceIdsList element. AWS: EventSubscriptionsMessage.EventSubscriptionsList carries the same EventSubscription shape with the element always present. Emulator: absent. Why/Fix: as cause 1, in the shared EventSubscription serializer reached from DescribeEventSubscriptions. Traces: redshift-event-subscription-lifecycle#task#4 (also task#8).

Cause 3 of 5: ModifyEventSubscription omits the same empty SourceIdsList element. AWS: ModifyEventSubscriptionResult.EventSubscription, element always present. Emulator: absent. Why/Fix: as cause 1, in ModifyEventSubscription's response projection. Traces: redshift-event-subscription-lifecycle#task#7.

Cause 4 of 5: CreateEventSubscription's duplicate-name message is the emulator's own wording. AWS: Smithy redshift CreateEventSubscription models SubscriptionAlreadyExistFault (awsQueryError code SubscriptionAlreadyExist, httpError 400). Recorded message: "Subscription <name> already exists for topic" — fixed text "Subscription " ... " already exists for topic", with the variable part the SubscriptionName from the request. Emulator: right status and error code, but its own message "Cannot create the event subscription because a subscription with the name <name> already exists." Why: the error message is part of the contract; a client matching or logging AWS's text sees text AWS never sends. Fix: the duplicate-name branch of CreateEventSubscription's handler must emit AWS's message template. Traces: redshift-event-subscription-lifecycle#task#5 (also redshift-parameter-group-event-subscription-lifecycle#task#5).

Cause 5 of 5: CreateEventSubscription with SourceType 'cluster-parameter-group' is refused with HTTP 404 instead of creating the subscription. AWS: Smithy redshift CreateEventSubscription.SourceType is a free String, and EventSubscription.SourceType documents 'cluster-parameter-group' among its values; SourceNotFoundFault (404) is reserved for a source that does not exist. The recording shows AWS answering HTTP 200 with a CreateEventSubscriptionResult whose EventSubscription carries SourceType 'cluster-parameter-group', the requested SourceIdsList, EventCategoriesList, Severity, SnsTopicArn, Status 'active' and Enabled 'true'. Emulator: HTTP 404 with no CreateEventSubscriptionResponse at all — it resolves the SourceIds against the wrong resource collection for this SourceType and concludes the source is missing. Why: parameter-group event subscriptions cannot be created at all, so any client wiring up configuration-change notifications fails outright on a call AWS succeeds. Fix: CreateEventSubscription's handler must resolve SourceIds against the collection the requested SourceType names (cluster-parameter-group, not cluster) before raising SourceNotFound. Traces: redshift-parameter-group-event-subscription-lifecycle#task#6.

## Evidence
Cause 1 — redshift-event-subscription-lifecycle#task#3 (CreateEventSubscription), status 200 both sides: $.CreateEventSubscriptionResponse.CreateEventSubscriptionResult.EventSubscription.SourceIdsList expected an empty element, got None.
Cause 2 — same fixture task#4 (DescribeEventSubscriptions), 200: $.DescribeEventSubscriptionsResponse.DescribeEventSubscriptionsResult.EventSubscriptionsList.EventSubscription.SourceIdsList expected an empty element, got None (cluster also affected: task#8).
Cause 3 — same fixture task#7 (ModifyEventSubscription), 200: $.ModifyEventSubscriptionResponse.ModifyEventSubscriptionResult.EventSubscription.SourceIdsList expected an empty element, got None.
Cause 4 — same fixture task#5 (CreateEventSubscription), 400 both sides: $.ErrorResponse.Error.Message expected 'Subscription <name> already exists for topic', got 'Cannot create the event subscription because a subscription with the name <name> already exists.' (cluster also affected: redshift-parameter-group-event-subscription-lifecycle#task#5).
Cause 5 — redshift-parameter-group-event-subscription-lifecycle#task#6 (CreateEventSubscription): status expected 200, got 404; $.CreateEventSubscriptionResponse expected a CreateEventSubscriptionResult whose EventSubscription has SourceType 'cluster-parameter-group', the requested SourceIdsList, EventCategoriesList 'configuration', Severity 'ERROR', Status 'active', Enabled 'true' and CustomerAwsId, got None.
The subscription names, topic ARNs and account id in the recording are per-run values that fill those templates, not requirements.

## Steps to Reproduce
1. Replay fixture redshift-event-subscription-lifecycle. Step task#3 creates an event subscription with no SourceIds: the returned EventSubscription has no SourceIdsList element (AWS serializes an empty one).
2. Step task#4 (DescribeEventSubscriptions) and step task#7 (ModifyEventSubscription) reproduce the same missing empty SourceIdsList.
3. Step task#5 re-creates the same subscription name: the 400 SubscriptionAlreadyExist carries the emulator's message instead of AWS's 'Subscription <name> already exists for topic'.
4. Replay fixture redshift-parameter-group-event-subscription-lifecycle step task#6: CreateEventSubscription with SourceType 'cluster-parameter-group' and SourceIds naming an existing parameter group returns HTTP 404 instead of HTTP 200 with the created subscription.
