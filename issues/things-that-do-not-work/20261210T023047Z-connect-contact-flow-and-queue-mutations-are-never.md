Issue-Source: trace-sweep-divergence
Issue-Trace: connect-contact-flow-rename-versions-and-module-versions
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connect-contact-flow-rename-versions-and-module-versions connect-flow-and-module-alias-lifecycle connect-queue-capacity-hours-search-lifecycle
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect|DescribeContactFlow|2xx->2xx|$.ContactFlow.Description
Issue-Key: connect|DescribeContactFlow|2xx->2xx|$.ContactFlow.IsDefault
Issue-Key: connect|DescribeContactFlow|2xx->2xx|$.ContactFlow.LastModifiedTime
Issue-Key: connect|DescribeContactFlow|2xx->2xx|$.ContactFlow.Name
Issue-Key: connect|DescribeContactFlow|2xx->2xx|$.ContactFlow.Tags
Issue-Key: connect|DescribeContactFlow|4xx->2xx|$.Message
Issue-Key: connect|DescribeContactFlow|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: connect|DescribeContactFlow|4xx->2xx|status
Issue-Key: connect|DescribeContactFlow|2xx->2xx|$.ContactFlow.Content
Issue-Key: connect|DescribeContactFlow|2xx->2xx|$.ContactFlow.FlowContentSha256
Issue-Key: connect|DescribeQueue|2xx->2xx|$.Queue.HoursOfOperationId
Issue-Key: connect|DescribeQueue|2xx->2xx|$.Queue.LastModifiedTime
Issue-Key: connect|DescribeQueue|2xx->2xx|$.Queue.MaxContacts
Issue-Key: connect|DescribeQueue|2xx->2xx|$.Queue.Tags
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService
Issue-Commit: 727b5a301510142e60bcd63296c59beb7559e257

# connect: contact-flow and queue mutations are never persisted — reads serve the pre-update record, deletes leave the resource readable, and modeled members are omitted

> _Note: this issue was identified against the code base at commit `727b5a301510142e60bcd63296c59beb7559e257`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeContactFlow

## Description
This issue bundles 6 causes, all in the connect crate, that share one fault: the write operations of the contact-flow and queue lifecycles are accepted (200) but never mutate the stored resource, so every later read serves the resource exactly as it was created; and the read serializers additionally drop members AWS populates.

Cause 1 of 6 — UpdateContactFlowName does not persist Name/Description.
AWS: Smithy: UpdateContactFlowName -> POST /contact-flows/{InstanceId}/{ContactFlowId}/name, input members Name (ContactFlowName, @length min 1) and Description (ContactFlowDescription), empty output, errors DuplicateResourceException(409)/InvalidParameterException(400)/InvalidRequestException(400)/ResourceNotFoundException(404). The flow record it edits is shape ContactFlow, read back by DescribeContactFlow -> GET /contact-flows/{InstanceId}/{ContactFlowId}. After a successful rename AWS's DescribeContactFlow reports the NEW Name and the NEW Description.
Emulator: DescribeContactFlow after the rename still reports the Name and Description supplied at CreateContactFlow time (the response carries the create-time name and the create-time description, not the ones the rename request carried).
Why: a client that renames a flow and then reads it back — the normal console/IaC read-after-write — is told the rename did not happen, and any workflow keyed on the flow's current name resolves to the stale one. The 200 on the write makes this silent.
Fix: the connect crate's UpdateContactFlowName handler / the contact-flow state store it should write through to (the handler is answering success without committing the mutation).
Traces: connect-contact-flow-rename-versions-and-module-versions#task#5.

Cause 2 of 6 — DeleteContactFlow leaves the flow readable; DescribeContactFlow answers 200 instead of 404.
AWS: Smithy: DeleteContactFlow -> DELETE /contact-flows/{InstanceId}/{ContactFlowId}, empty output. After it succeeds, DescribeContactFlow on that id answers HTTP 404 with error ResourceNotFoundException (shape ResourceNotFoundException, member Message, @httpError 404), the restJson1 error code carried in the x-amzn-errortype response header. The recorded Message is "Cannot find flow with id: <ContactFlowId>": the fixed text is "Cannot find flow with id: " and the only variable part is the ContactFlowId taken verbatim from the request URI (the recording's d2946025-a759-444d-983b-5364e178c6e7 is that run's id, not part of the template).
Emulator: DescribeContactFlow on the deleted flow answers HTTP 200 with a full ContactFlow body; there is no Message and no x-amzn-errortype header at all.
Why: deletion is unobservable. A client cannot distinguish a live flow from a deleted one, cleanup/idempotency logic that waits for the 404 never terminates, and "recreate after delete" paths see a phantom resource.
Fix: the connect crate's DeleteContactFlow handler / contact-flow state store (remove or tombstone the record) plus DescribeContactFlow's not-found path, which must raise ResourceNotFoundException with the message above.
Traces: connect-contact-flow-rename-versions-and-module-versions#task#19 (cluster also covers connect-flow-and-module-alias-lifecycle#task#24).

Cause 3 of 6 — UpdateContactFlowContent does not persist Content, and FlowContentSha256 is not recomputed.
AWS: Smithy: UpdateContactFlowContent -> POST /contact-flows/{InstanceId}/{ContactFlowId}/content, required input Content (ContactFlowContent), errors InvalidContactFlowException(400)/InvalidParameterException(400)/ResourceNotFoundException(404). ContactFlow.FlowContentSha256 (@length 1..64, @pattern ^[a-zA-Z0-9]{64}$) is documented as "the checksum value of the flow content", so it is a function of the stored Content. After a content update AWS's DescribeContactFlow returns the newly supplied flow JSON and a FlowContentSha256 that is the SHA-256 of that new content.
Emulator: DescribeContactFlow returns the create-time flow JSON (the single-action DisconnectParticipant flow) instead of the updated one (the two-action MessageParticipant -> DisconnectParticipant flow the update supplied), and FlowContentSha256 is the digest of that stale content.
Why: flow authoring is a read-modify-write loop; the client is told its published content is live while the emulator still serves the old flow, and the checksum — the one field a client can use to confirm a publish landed — confirms the wrong content.
Fix: the connect crate's UpdateContactFlowContent handler / contact-flow state store, and the FlowContentSha256 derivation in the ContactFlow serializer (it must digest the stored content after the write).
Traces: connect-flow-and-module-alias-lifecycle#task#6.

Cause 4 of 6 — the same staleness after a rename AND a content update in one lifecycle.
AWS: as causes 1 and 3; a flow that has been renamed (Name + Description) and had its Content replaced reports all four updated values, with FlowContentSha256 matching the new Content.
Emulator: DescribeContactFlow reports the create-time Name, Description, Content and the digest of the create-time Content — none of the two preceding writes is visible.
Why: confirms the staleness is in the shared state write path, not in one handler, so a client sees a flow frozen at creation no matter how many updates it applies.
Fix: as causes 1 and 3 — the shared contact-flow state store the update handlers must commit to.
Traces: connect-flow-and-module-alias-lifecycle#task#9.

Cause 5 of 6 — UpdateQueueHoursOfOperation and UpdateQueueMaxContacts do not persist; DescribeQueue serves the create-time queue.
AWS: Smithy: UpdateQueueHoursOfOperation -> POST /queues/{InstanceId}/{QueueId}/hours-of-operation with required HoursOfOperationId, and UpdateQueueMaxContacts -> POST /queues/{InstanceId}/{QueueId}/max-contacts with MaxContacts (QueueMaxContacts, @range min 0); both have empty output. DescribeQueue -> GET /queues/{InstanceId}/{QueueId} returns shape Queue, whose HoursOfOperationId and MaxContacts members report the queue's current configuration. After both updates AWS reports the newly associated hours-of-operation id and the newly set MaxContacts.
Emulator: DescribeQueue keeps reporting the hours-of-operation id the queue was created with and the create-time MaxContacts, both before and after the updates (the cluster shows the same stale pair at two different points of the lifecycle). Hypothesis: the queue update handlers return 200 without writing to the queue record, the same shape of defect as causes 1-4.
Why: queue capacity and operating hours are the two settings a routing client changes at runtime; the emulator accepts the change and then routes/reports against the old values, so capacity and schedule management cannot be exercised at all.
Fix: the connect crate's UpdateQueueHoursOfOperation and UpdateQueueMaxContacts handlers / the queue state store.
Traces: connect-queue-capacity-hours-search-lifecycle#task#8 (cluster also covers connect-queue-capacity-hours-search-lifecycle#task#14).

Cause 6 of 6 — ContactFlow and Queue read responses omit members AWS always populates (IsDefault, Tags).
AWS: recorded behavior only for IsDefault — the on-disk ContactFlow shape does not declare it, but the recorded DescribeContactFlow response carries ContactFlow.IsDefault with the value false for a customer-created flow, so AWS serves it. Tags IS modeled on both ContactFlow and Queue (target TagMap) and the recording shows AWS serving it as an empty object {} for an untagged resource rather than omitting it.
Emulator: DescribeContactFlow omits IsDefault entirely and omits Tags entirely; DescribeQueue omits Tags entirely (the keys are absent from the JSON body, not present-and-empty).
Why: a client that reads response.ContactFlow.IsDefault or iterates response.Queue.Tags gets a missing key instead of a value — in a typed SDK an absent-vs-empty difference changes branch behaviour, and code distinguishing default from customer flows has nothing to test.
Fix: the ContactFlow and Queue output serializers in the connect crate (emit IsDefault for every flow and emit Tags as an empty map when the resource carries no tags).
Traces: connect-contact-flow-rename-versions-and-module-versions#task#5, connect-flow-and-module-alias-lifecycle#task#6, connect-flow-and-module-alias-lifecycle#task#9, connect-queue-capacity-hours-search-lifecycle#task#8.

## Evidence
Replay of trace set simparity-wire-aws-v1 (5 divergence clusters, all service=connect):

1) connect-contact-flow-rename-versions-and-module-versions#task#5 DescribeContactFlow — expected 200, got 200:
   $.ContactFlow.Name: expected the renamed flow name, got the create-time name
   $.ContactFlow.Description: expected 'renamed flow that ends the contact', got 'flow that ends the contact'
   $.ContactFlow.IsDefault: missing (expected 'false', got None)
   $.ContactFlow.Tags: missing (expected {}, got None)

2) connect-contact-flow-rename-versions-and-module-versions#task#19 DescribeContactFlow (after DeleteContactFlow) — expected 404, got 200:
   status: expected 404, got 200
   $.Message: missing (expected 'Cannot find flow with id: <ContactFlowId>', got None)
   $headers.x-amzn-errortype: missing (expected an error type, got None)
   also affects connect-flow-and-module-alias-lifecycle#task#24

3) connect-flow-and-module-alias-lifecycle#task#6 DescribeContactFlow — expected 200, got 200:
   $.ContactFlow.Content: expected the updated two-action flow ({"Version":"2019-10-30","StartAction":"<msg action>","Actions":[MessageParticipant -> DisconnectParticipant]}), got the create-time single-action flow ({"Version":"2019-10-30","StartAction":"<disconnect action>","Actions":[DisconnectParticipant]})
   $.ContactFlow.FlowContentSha256: expected the digest of the updated content, got the digest of the create-time content
   $.ContactFlow.IsDefault: missing (expected 'false', got None)

4) connect-flow-and-module-alias-lifecycle#task#9 DescribeContactFlow — expected 200, got 200:
   $.ContactFlow.Name: expected the renamed name, got the create-time name
   $.ContactFlow.Description: expected 'renamed for review', got 'first draft'
   $.ContactFlow.Content + $.ContactFlow.FlowContentSha256: stale as in (3)
   $.ContactFlow.IsDefault: missing (expected 'false', got None)

5) connect-queue-capacity-hours-search-lifecycle#task#8 DescribeQueue — expected 200, got 200:
   $.Queue.HoursOfOperationId: expected the hours-of-operation id associated by UpdateQueueHoursOfOperation, got the create-time id
   $.Queue.MaxContacts: expected 12 (the value UpdateQueueMaxContacts set), got 5 (the create-time value)
   $.Queue.Tags: missing (expected {}, got None)
   also affects connect-queue-capacity-hours-search-lifecycle#task#14

Not filed as a cause: $.ContactFlow.LastModifiedTime / $.Queue.LastModifiedTime appear in these clusters, but the corpus records them as '<shaped-not-asserted>' — they are per-run clock values and no requirement is asserted on them.

## Steps to Reproduce
1. CreateContactFlow(InstanceId=<id>, Name=<n1>, Type=CONTACT_FLOW, Content=<single-action DisconnectParticipant flow>, Description='flow that ends the contact').
2. UpdateContactFlowName(InstanceId, ContactFlowId, Name=<n2>, Description='renamed flow that ends the contact') -> 200.
3. DescribeContactFlow(InstanceId, ContactFlowId): the body still carries <n1> and the old Description, and carries no IsDefault and no Tags key (cause 1, cause 6).
4. UpdateContactFlowContent(InstanceId, ContactFlowId, Content=<two-action MessageParticipant -> DisconnectParticipant flow>) -> 200, then DescribeContactFlow: Content and FlowContentSha256 still describe the create-time flow (causes 3 and 4).
5. DeleteContactFlow(InstanceId, ContactFlowId) -> 200, then DescribeContactFlow(InstanceId, ContactFlowId): expect 404 ResourceNotFoundException with Message 'Cannot find flow with id: <ContactFlowId>' and an x-amzn-errortype header; observe 200 and a full ContactFlow body (cause 2).
6. CreateQueue(InstanceId, HoursOfOperationId=<h1>, MaxContacts=5), then CreateHoursOfOperation -> <h2>, UpdateQueueHoursOfOperation(HoursOfOperationId=<h2>) and UpdateQueueMaxContacts(MaxContacts=12), both 200.
7. DescribeQueue(InstanceId, QueueId): HoursOfOperationId is still <h1>, MaxContacts is still 5, and there is no Tags key (cause 5, cause 6).
