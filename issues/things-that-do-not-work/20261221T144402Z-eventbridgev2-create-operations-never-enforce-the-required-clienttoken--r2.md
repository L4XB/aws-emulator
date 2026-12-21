Issue-Source: trace-sweep-divergence
Issue-Trace: eventbridgev2-create-event-bus-validation-errors
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: eventbridgev2-create-event-bus-validation-errors eventbridgev2-event-source-and-subscriber-reference-missing-bus
Issue-Shape-Id: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Key: eventbridgev2|CreateEventBus|4xx->2xx|$.Message
Issue-Key: eventbridgev2|CreateEventBus|4xx->2xx|$.__type
Issue-Key: eventbridgev2|CreateEventBus|4xx->2xx|status
Issue-Key: eventbridgev2|CreateEventSource|4xx->4xx|$.Message
Issue-Key: eventbridgev2|CreateEventSource|4xx->4xx|$.__type
Issue-Key: eventbridgev2|CreateEventSource|4xx->4xx|status
Issue-Key: eventbridgev2|CreateSubscriber|4xx->4xx|$.__type
Issue-Key: eventbridgev2|CreateSubscriber|4xx->4xx|status
Issue-Related: 20261221T112741Z-eventbridgev2-createsubscriber-jsonata-refusal-message-omits-the-with.md
Issue-Finder-Service: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Trace-Services: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Commit: f9b7b5bd8fc9c3863a9a09f4a839a0c3f918f4ee

# eventbridgev2 create operations never enforce the required ClientToken idempotency parameter

> _Note: this issue was identified against the code base at commit `f9b7b5bd8fc9c3863a9a09f4a839a0c3f918f4ee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventBus

## Description
The eventbridgev2 resource-creating operations (CreateEventBus, CreateEventSource, CreateSubscriber) all accept a request that omits ClientToken. AWS refuses such a request up front with HTTP 400 InvalidInputException and the fixed message "ClientToken is required", and it performs that input check BEFORE any lookup of the referenced event bus. The emulator implements neither half: it never validates the parameter's presence, and where the request also names a bus that does not exist it answers the resource-lookup error instead. This is ONE missing pre-dispatch validation step shared by three operations, with 3 causes to close.

Cause 1 of 3 — CreateEventBus accepts a request with no ClientToken and creates the bus (fixture eventbridgev2-create-event-bus-validation-errors, step task#1).
AWS: recorded behavior only — the Smithy model marks CreateEventBusRequest$ClientToken as @idempotencyToken with @length(min 1, max 64) and @pattern ^[\u0021-\u007E]+$ but not @required; the recording shows the service nonetheless rejecting its absence. Recorded response: HTTP 400 with __type "com.amazon.nexus.v20250515.exceptions#InvalidInputException" (CreateEventBus does model InvalidInputException, httpError 400) and Message "ClientToken is required". The whole message is fixed text — the only variable part is the member name "ClientToken", which comes from the request member that is missing.
Emulator: HTTP 200 with a normal CreateEventBusResponse body; no __type and no Message member at all.
Why: a client that omits the idempotency token gets a bus created instead of a validation error, so the error path is never observable and — because the token is the idempotency key — a retried create silently makes a second resource rather than being refused or de-duplicated. SDK code that catches InvalidInputException to add the token never runs.
Fix: input validation for CreateEventBus in the eventbridgev2 service crate — a required-presence check on ClientToken that runs before the handler mutates state and raises InvalidInputException (400).
Traces: eventbridgev2-create-event-bus-validation-errors#task#1.

Cause 2 of 3 — CreateEventSource reports the missing bus instead of the missing ClientToken (fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus, step task#2).
AWS: recorded behavior only — same ClientToken modelling as above on CreateEventSourceRequest. For a request that BOTH omits ClientToken and names a non-existent event bus, the recording shows input validation winning: HTTP 400, __type "com.amazon.nexus.v20250515.exceptions#InvalidInputException", Message "ClientToken is required" (fixed text; the member name is the only substituted part). ResourceNotFoundException (httpError 404) is modelled on this operation but is not what AWS returns here, establishing the ordering: parameter validation precedes existence lookup.
Emulator: HTTP 404, __type "ResourceNotFoundException", Message "Event bus not found: <event bus name from the request>" — it skips validation and goes straight to the bus lookup.
Why: the client is told to create the bus when the actual defect is its own missing idempotency token; after creating the bus the same call fails again, so the error is not actionable. The status class is wrong too (404 vs 400), so retry/error-classification logic treats a permanent input error as a missing-resource condition.
Fix: input validation for CreateEventSource in the eventbridgev2 service crate — validate ClientToken presence before resolving EventBusArn in the handler.
Traces: eventbridgev2-event-source-and-subscriber-reference-missing-bus#task#2.

Cause 3 of 3 — CreateSubscriber reports the missing bus instead of the missing ClientToken (same fixture, step task#3).
AWS: recorded behavior only — same ClientToken modelling on CreateSubscriberRequest. Recorded response for a request that omits ClientToken and references a non-existent bus: HTTP 400, __type "com.amazon.nexus.v20250515.exceptions#InvalidInputException", Message "ClientToken is required".
Emulator: HTTP 404, __type "ResourceNotFoundException", Message "Event bus not found: <event bus name from the request>".
Why: identical to cause 2 — wrong status class and an error naming the wrong subject, so a client cannot discover that its request was malformed.
Fix: input validation for CreateSubscriber in the eventbridgev2 service crate — validate ClientToken presence before resolving EventBusArn.
Traces: eventbridgev2-event-source-and-subscriber-reference-missing-bus#task#3.

Note: the open issue 20261221T112741Z-eventbridgev2-createsubscriber-jsonata-refusal-message-omits-the-with.md also concerns CreateSubscriber input validation, but it covers the JSONata delimiter wording only and does not cover ClientToken presence or validation ordering.

## Evidence
Replay of trace set simparity-wire-aws-v1 (19 fixtures, 212 steps, 208 passed):

1) eventbridgev2-create-event-bus-validation-errors#task#1 — CreateEventBus
   expected: status 400, $.__type = 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', $.Message = 'ClientToken is required'
   actual:   status 200, $.__type missing, $.Message missing
   divergence_key: service=eventbridgev2|CreateEventBus|status=400->200|keys=$.Message,$.__type,status

2) eventbridgev2-event-source-and-subscriber-reference-missing-bus#task#2 — CreateEventSource
   expected: status 400, $.__type = 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', $.Message = 'ClientToken is required'
   actual:   status 404, $.__type = 'ResourceNotFoundException', $.Message = 'Event bus not found: <bus name>'
   divergence_key: service=eventbridgev2|CreateEventSource|status=400->404|keys=$.Message,$.__type,status

3) eventbridgev2-event-source-and-subscriber-reference-missing-bus#task#3 — CreateSubscriber
   expected: status 400, $.__type = 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', $.Message = 'ClientToken is required'
   actual:   status 404, $.__type = 'ResourceNotFoundException', $.Message = 'Event bus not found: <bus name>'
   divergence_key: service=eventbridgev2|CreateSubscriber|status=400->404|keys=$.Message,$.__type,status

Model citation (services/service-com-amazonaws-eventbridgev2-awseventsv2/smithy-model/com-amazonaws-eventbridgev2-awseventsv2.json): CreateEventBus/CreateEventSource/CreateSubscriber each take ClientToken (@idempotencyToken, @length 1..64, @pattern ^[\u0021-\u007E]+$) and each model InvalidInputException (client, httpError 400); CreateEventSource and CreateSubscriber additionally model ResourceNotFoundException (client, httpError 404), which the emulator returns in its place.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus on trace set simparity-wire-aws-v1).
2. Cause 1: call eventbridgev2 CreateEventBus with a valid Name and NO ClientToken member (fixture eventbridgev2-create-event-bus-validation-errors, step task#1). Observe HTTP 200 and a created bus; expect HTTP 400 InvalidInputException with Message 'ClientToken is required'.
3. Cause 2: call CreateEventSource with a valid Name and Configuration, an EventBusArn naming a bus that does not exist, and NO ClientToken (fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus, step task#2). Observe HTTP 404 ResourceNotFoundException 'Event bus not found: <name>'; expect HTTP 400 InvalidInputException 'ClientToken is required'.
4. Cause 3: same fixture, step task#3 — call CreateSubscriber with a valid Name and InvokeConfiguration, an EventBusArn naming a bus that does not exist, and NO ClientToken. Observe HTTP 404 ResourceNotFoundException; expect HTTP 400 InvalidInputException 'ClientToken is required'.
5. Re-replay all three steps after the fix: each must answer 400 with __type 'com.amazon.nexus.v20250515.exceptions#InvalidInputException' and Message 'ClientToken is required'.
