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
Issue-Key: eventbridgev2|CreateSubscriber|4xx->4xx|$.Message
Issue-Key: eventbridgev2|CreateSubscriber|4xx->4xx|$.__type
Issue-Key: eventbridgev2|CreateSubscriber|4xx->4xx|status
Issue-Commit: d22d981050464b45b728441d77900069a70b17b0

# eventbridgev2 creates accept a request with no ClientToken instead of refusing it with InvalidInputException

> _Note: this issue was identified against the code base at commit `d22d981050464b45b728441d77900069a70b17b0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventBus

## Description
This bundle has 3 causes, one per create operation of EventBridge v2. All three come from the SAME missing front-door rule: a create whose request states no usable ClientToken must be refused, from the REQUEST alone, with InvalidInputException on HTTP 400 and the whole Message 'ClientToken is required', BEFORE any resource the request names is resolved. The emulator enforces no such rule at all, so each create falls through to its handler and answers whatever that handler decides from state.

Shared requirement (applies to all three causes):
AWS: recorded behavior. Smithy (services/service-com-amazonaws-eventbridgev2-awseventsv2/smithy-model/com-amazonaws-eventbridgev2-awseventsv2.json) does not mark ClientToken @required on any of CreateEventBus/CreateEventSource/CreateSubscriber — it is ClientToken, @idempotencyToken, @length 1..64, @pattern ^[\u0021-\u007E]+$, documented 'Unique, case-sensitive identifier that ensures the idempotency of the request. The SDK generates one automatically when the field is omitted.' The model therefore does not state this rule; the RECORDING does. In all three recorded steps the service answers HTTP 400 with __type 'com.amazon.nexus.v20250515.exceptions#InvalidInputException' and Message 'ClientToken is required' — i.e. the real service enforces the token at its input front door even though the model leaves it optional (the SDK auto-fills it, which is why an SDK-recorded create in another fixture of this same corpus succeeds on 200: that request carried a token). InvalidInputException is modelled on every one of these operations as @error client, @httpError 400, with the single member Message ('A request parameter is missing or not valid.'). Message template: 'ClientToken is required' is ENTIRELY fixed text for this error class; its only model-derived token is the member name 'ClientToken'. Nothing in it comes from the request or from emulator state, so there is no per-run value in it. The discriminator must be serialized namespace-qualified, exactly as recorded: 'com.amazon.nexus.v20250515.exceptions#InvalidInputException'. Ordering is part of the requirement: steps task#2 and task#3 name an event bus that does not exist AND state no token, and AWS answers the 400 ClientToken refusal rather than a 404 — input validation runs ahead of resource resolution.

Cause 1 of 3 — CreateEventBus (fixture eventbridgev2-create-event-bus-validation-errors, step task#1):
AWS: HTTP 400, __type 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', Message 'ClientToken is required'. No event bus is created.
Emulator: HTTP 200. The response carries no __type and no Message (both absent), i.e. the create was ACCEPTED and a bus was minted for a request AWS refuses.
Why: a client that omits the idempotency token gets a bus it must then track, delete and pay quota for, where against AWS it gets a 400 and no resource. Worse, the client never learns it supplied no token, so its retry path silently loses idempotency: a retried create mints a SECOND bus against the emulator instead of being refused (or replayed) the way AWS behaves. Any validation-conformance test of this operation inverts.
Fix: this service's input-validation front door — ModelledInputRefusal::refusal in services/service-com-amazonaws-eventbridgev2-awseventsv2/src/service/validation.rs. Its module doc (lines 48-56) states as policy that 'the idempotency token ... is not one the model requires ... and it is served', which is exactly the recorded behavior it must not have: the door must add this one non-modelled requirement for the creates and state it in the modelled InvalidInputException shape it already serializes (INVALID_INPUT_EXCEPTION / INVALID_INPUT_STATUS). A separate defect of the same serializer: the error discriminator is emitted as a bare shape name rather than the namespace-qualified 'com.amazon.nexus.v20250515.exceptions#...' form AWS serves.
Traces: eventbridgev2-create-event-bus-validation-errors#task#1.

Cause 2 of 3 — CreateEventSource (fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus, step task#2):
AWS: HTTP 400, __type 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', Message 'ClientToken is required' — answered for a request that ALSO names a non-existent event bus, because the parameter check precedes the bus lookup.
Emulator: HTTP 404, __type 'ResourceNotFoundException' (also unqualified), Message 'Event bus not found: <bus identifier from the request>'. Both the status and the error class are wrong, and the message is about a different fault than the one AWS reports.
Why: a client cannot tell a malformed request from a missing resource. It sees a retryable-looking 'resource does not exist' and goes off to create or wait for the bus, when the real service is telling it the call itself is unusable; a 404-vs-400 difference also crosses the client/resource error boundary SDK retry and error-handling policies key off.
Fix: the same front door in src/service/validation.rs, which must refuse before the handler runs. The handler itself documents the assumption and relies on it: reserve() in src/ops/create_event_source.rs resolves the bus FIRST (state.bus(&input.event_bus_arn) -> event_bus_not_found) and its comment at lines 460-462 asserts 'A create that states no usable token in that member was refused for the parameter before the store was taken' — that refusal no longer exists, so the branch at crate::state::idempotency_token_of is simply skipped for a tokenless create.
Traces: eventbridgev2-event-source-and-subscriber-reference-missing-bus#task#2.

Cause 3 of 3 — CreateSubscriber (fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus, step task#3):
AWS: HTTP 400, __type 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', Message 'ClientToken is required', again ahead of the bus lookup.
Emulator: HTTP 404, __type 'ResourceNotFoundException' (unqualified), Message 'Event bus not found: <bus identifier from the request>'.
Why: same as cause 2 — the caller is told the bus is missing rather than that its request is invalid, so its remediation is wrong and its retry classification is wrong.
Fix: the same front door; CreateSubscriber's handler (src/ops/create_subscriber.rs) likewise resolves the bus before reading the token, so the rule belongs in validation.rs ahead of every create, not duplicated per handler.
Traces: eventbridgev2-event-source-and-subscriber-reference-missing-bus#task#3.

Relation to open issues: 20261207T140500Z-eventbridgev2-createeventbus-refuses-a-valid-create-with-http reports the OPPOSITE direction (a create that DID carry a token being refused 400 'ClientToken is required') and does not cover these steps; the fix for it appears to have removed the rule outright instead of correcting when it fires. The correct behavior is both at once: refuse only when no usable token is stated, serve the create when one is. Open issues 20261113T094431Z-eventbridgev2-iam-sns-sqs-..., 20261118T030000Z-eventbridgev2-putrawevents-... and 20261120T125732Z-eventbridgev2-getresourcepolicy-... are about other operations and cover none of these three causes.

## Evidence
Replay of trace set simparity-wire-aws-v1 (19 fixtures, 212 steps, 209 passed) produced exactly these 3 mismatches, all service eventbridgev2, none stub-blocked and none owned by an open issue.

Cause 1 — fixture eventbridgev2-create-event-bus-validation-errors, step task#1, CreateEventBus, verdict mismatch. Replay detail, verbatim:
  status: expected 400, got 200
  $.__type: missing (expected 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', got None)
  $.Message: missing (expected 'ClientToken is required', got None)
Expected: HTTP 400, __type 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', Message 'ClientToken is required' (wholly fixed text for this error class; 'ClientToken' is the model's member name, no request or state value appears in it), and NO event bus created.
Actual: HTTP 200 with neither member present — the create succeeded.

Cause 2 — fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus, step task#2, CreateEventSource, verdict mismatch. Replay detail, verbatim:
  status: expected 400, got 404
  $.__type: value_mismatch (expected 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', got 'ResourceNotFoundException')
  $.Message: value_mismatch (expected 'ClientToken is required', got 'Event bus not found: sim2real-probe-ebv2-missing')
In the actual message, 'Event bus not found: ' is the emulator's fixed text and 'sim2real-probe-ebv2-missing' is the bus identifier taken from this run's request — a per-run value, not part of any requirement. The requirement is that this step is not answered with that error class at all.

Cause 3 — fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus, step task#3, CreateSubscriber, verdict mismatch. Replay detail, verbatim:
  status: expected 400, got 404
  $.__type: value_mismatch (expected 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', got 'ResourceNotFoundException')
  $.Message: value_mismatch (expected 'ClientToken is required', got 'Event bus not found: sim2real-probe-ebv2-missing')

Model evidence (smithy_query, services/service-com-amazonaws-eventbridgev2-awseventsv2/smithy-model/com-amazonaws-eventbridgev2-awseventsv2.json):
  - CreateEventBus input: Name required; ClientToken optional, @idempotencyToken, @length 1..64, @pattern ^[\u0021-\u007E]+$. Errors include InvalidInputException (client, httpError 400).
  - CreateEventSource input: Name, EventBusArn, Configuration required; ClientToken optional with the same traits. Errors include InvalidInputException (400) and ResourceNotFoundException (404).
  - CreateSubscriber input: Name, EventBusArn, InvokeConfiguration required; ClientToken optional with the same traits. Errors include InvalidInputException (400) and ResourceNotFoundException (404).
  - InvalidInputException = com.amazonaws.eventbridgev2#InvalidInputException, structure, client, httpError 400, single member Message, doc 'A request parameter is missing or not valid.'
  - ResourceNotFoundException = com.amazonaws.eventbridgev2#ResourceNotFoundException, client, httpError 404, doc 'The resource does not exist.'
So the model makes the token optional and the recording makes it mandatory on the wire: the requirement here is the RECORDED behavior, and the error shape/status it is stated in is the modelled one.

Code evidence for the shared root cause:
  - services/service-com-amazonaws-eventbridgev2-awseventsv2/src/service/validation.rs lines 48-56: the front door states it enforces 'the MODEL's, and only the model's' rules and explicitly serves a create that states no ClientToken (crate::state::idempotency_token_of). Nothing else runs ahead of the handlers, so no create can produce the recorded 400.
  - services/service-com-amazonaws-eventbridgev2-awseventsv2/src/ops/create_event_source.rs reserve(): bus resolution (lines 438-442, crate::state::event_bus_not_found) precedes the token branch (line 463), and the comment at lines 460-462 still claims the tokenless create was already refused upstream — which is why causes 2 and 3 surface as 404 instead of 400.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture eventbridgev2-create-event-bus-validation-errors; stop at step task#1. Observe HTTP 200 instead of HTTP 400 with __type 'com.amazon.nexus.v20250515.exceptions#InvalidInputException' and Message 'ClientToken is required'.
2. Equivalently, POST eventbridgev2 CreateEventBus with only Name set (a name matching ^[A-Za-z0-9][\.\-_A-Za-z0-9]*$) and NO ClientToken member on the wire. Observe 200 and a minted bus; then call ListEventBuses to confirm a bus AWS would not have created now exists.
3. Replay fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus, steps task#2 and task#3. Observe HTTP 404 ResourceNotFoundException 'Event bus not found: <bus from the request>' instead of HTTP 400 InvalidInputException 'ClientToken is required'.
4. Equivalently, call CreateEventSource (and then CreateSubscriber) with its required members set, EventBusArn naming a bus that does not exist, and NO ClientToken. Observe the 404; repeat with a valid ClientToken and observe the 404 again, which isolates the missing refusal to the absent ClientToken check rather than to the bus lookup.
5. Confirm the ordering requirement: with a ClientToken supplied and an existing ACTIVE bus, both creates must still succeed — the new refusal must fire only when no usable token is stated, and must fire before any bus resolution.
