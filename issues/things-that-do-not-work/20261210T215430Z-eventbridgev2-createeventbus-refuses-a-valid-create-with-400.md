Issue-Source: trace-sweep-divergence
Issue-Trace: eventbridgev2-subscriber-delivers-published-event-to-sqs
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: eventbridgev2-subscriber-delivers-published-event-to-sqs
Issue-Shape-Id: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Key: eventbridgev2|CreateEventBus|2xx->4xx|$.CreationTime
Issue-Key: eventbridgev2|CreateEventBus|2xx->4xx|$.EventBusArn
Issue-Key: eventbridgev2|CreateEventBus|2xx->4xx|$.Name
Issue-Key: eventbridgev2|CreateEventBus|2xx->4xx|$.State
Issue-Key: eventbridgev2|CreateEventBus|2xx->4xx|$.StorageConfiguration
Issue-Key: eventbridgev2|CreateEventBus|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Trace-Services: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Commit: 9bf1ab6742284d6f01769ebe657acb026faa88a3

# eventbridgev2 CreateEventBus refuses a valid create with 400 instead of minting the bus 200 in CREATING

> _Note: this issue was identified against the code base at commit `9bf1ab6742284d6f01769ebe657acb026faa88a3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventBus

## Description
Cause 1 of 1: a CreateEventBus call that AWS accepts (a bus name plus a StorageConfiguration naming a RetentionPeriodInDays inside the modelled range) is refused by the emulator with HTTP 400, so no event bus is ever minted and the rest of the recorded scenario cannot run.

AWS: Smithy (com.amazonaws.eventbridgev2#CreateEventBus) models input Name (EventBusName, @required, @length 1..256, @pattern ^[A-Za-z0-9][\.\-_A-Za-z0-9]*$), Description, EncryptionConfiguration, StorageConfiguration (member RetentionPeriodInDays, @range 1..365), Tags and ClientToken (@idempotencyToken, OPTIONAL, documented "The SDK generates one automatically when the field is omitted"). Its documentation states "Provisioning is asynchronous: the bus is returned in the CREATING state and transitions to ACTIVE when ready", and the success status is 200 with output members EventBusArn (arn:aws:events:<region>:<account>:event-busv2/<name>/<25-char id>), Name, State (BusState, CREATING on a fresh create), CreationTime and StorageConfiguration (StorageConfigurationOutput: RetentionPeriodInDays plus RetentionWindowStartTime). The recorded response is exactly that shape: 200, State "CREATING", Name echoing the requested bus name, StorageConfiguration.RetentionPeriodInDays 1, a RetentionWindowStartTime and a CreationTime. The operation's only modelled 400 answers are LimitExceededException ("The request would exceed a service quota for the account") and InvalidInputException ("A request parameter is missing or not valid."); neither applies to a first create of a uniquely named bus whose members are all inside their modelled constraints, so for this request class 200 — not any error code or message — is the requirement.

Emulator: answers HTTP 400 and serves no output body members at all for the same call — the replay reports status expected 200, got 400, with $.EventBusArn, $.Name, $.State, $.CreationTime and $.StorageConfiguration all absent from the response. The two 400-class answers this operation can produce in the emulator are the input-validation front door's InvalidInputException (services/service-com-amazonaws-eventbridgev2-awseventsv2/src/service/validation.rs, which routes every modelled operation through ModelledInputRefusal) and LimitExceededException from the handler (src/ops/create_event_bus.rs); the handler's quota paths cannot fire on an empty registry, so the refusal comes from the front door. Hypothesis: the front door states ONE requirement no shape declares — CreateEventBus is registered with requiring_idempotency_token and a request that carries no value in the optional ClientToken member is refused with InvalidInputException "ClientToken is required" (validation.rs, idempotency_token_required; src/state.rs CLIENT_TOKEN_MEMBER / idempotency_token_of) — and the recording shows AWS serving exactly such a create with 200, so a request that omits an @idempotencyToken member must not be refused. If the refusal is instead the modelled constraint envelope ("N validation error(s) detected: ..."), the recording still shows every submitted member inside its modelled @length/@pattern/@range, so whichever rule the door is applying is being applied to a value AWS accepts.

Why: a client cannot create an event bus at all on this path. Every later call that addresses the bus by name or ARN fails for the wrong reason (the bus does not exist), so subscribers, publishes and deliveries built on it never happen: in this fixture 8 further steps are blocked outright and the downstream SQS observations in the same fixture (GetQueueAttributes reporting ApproximateNumberOfMessages 0 and ReceiveMessage returning an empty body) cannot be satisfied. Those two SQS steps are already owned by open issues 20261207T010255Z-sqs-getqueueattributes-reports-approximatenumberofmessages-0-on-a-queue--r2.md and 20261207T140500Z-sqs-a-queue-targeted-by-an-eventbridge-v2.md and are NOT re-filed here; this issue is only about the CreateEventBus refusal. The other open eventbridgev2 issues (PutRawEvents per-entry wording, GetResourcePolicy message, the SNS-target subscriber delivery issue, and the CreateEventBus/UpdateEventBus KMS-alias issue 20261206T170621Z) describe different operations or different refusal classes and do not cover a 400 on an otherwise valid create.

Fix: the CreateEventBus input-validation path — the service's refusal front door in services/service-com-amazonaws-eventbridgev2-awseventsv2/src/service/validation.rs (its refusal_table registration for CreateEventBus and the model-unstated idempotency-token requirement it adds) — so a create whose members satisfy the model's own constraints reaches the handler in src/ops/create_event_bus.rs and is answered 200 with the bus in CREATING and its effective StorageConfiguration.

Traces: eventbridgev2-subscriber-delivers-published-event-to-sqs#task#4.

## Evidence
Replay of fixture eventbridgev2-subscriber-delivers-published-event-to-sqs, step task#4 (CreateEventBus, service eventbridgev2), verdict mismatch:
  status: expected 200, got 400
  $.CreationTime: missing (expected '<shaped-not-asserted>', got None)
  $.EventBusArn: missing (expected 'arn:aws:events:us-west-2:000000000000:event-busv2/<bus-name>/<25-char id>', got None)
  $.Name: missing (expected the requested bus name, got None)
  $.State: missing (expected 'CREATING', got None)
  $.StorageConfiguration: missing (expected {'RetentionPeriodInDays': 1, 'RetentionWindowStartTime': '<shaped-not-asserted>'}, got None)
Expected (AWS, recorded): HTTP 200 with EventBusArn, Name, State=CREATING, CreationTime and StorageConfiguration populated.
Actual (emulator): HTTP 400 with none of those members.
Consequence in the same replay: 8 subsequent steps blocked; the fixture's later SQS steps (task#9 GetQueueAttributes, task#10 ReceiveMessage) also diverge but are already owned by open issues.
Model evidence: smithy_query(query="operation", operation="CreateEventBus") — Name @required/@length 1..256/@pattern ^[A-Za-z0-9][\.\-_A-Za-z0-9]*$, ClientToken @idempotencyToken and optional, errors LimitExceededException (400) and InvalidInputException (400) only for the 400 class; smithy_query(query="shape", shape="StorageConfiguration,StorageConfigurationOutput,BusState") — RetentionPeriodInDays @range 1..365, StorageConfigurationOutput adds RetentionWindowStartTime, BusState includes CREATING.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Fixture eventbridgev2-subscriber-delivers-published-event-to-sqs, step task#4 issues CreateEventBus against the eventbridgev2 endpoint with a fresh bus name matching ^[A-Za-z0-9][\.\-_A-Za-z0-9]*$ and a StorageConfiguration whose RetentionPeriodInDays is inside @range 1..365 (1 in the recording), against an empty bus registry.
3. Observe HTTP 400 with no CreateEventBus output members, instead of the recorded 200 carrying EventBusArn, Name, State=CREATING, CreationTime and StorageConfiguration.
4. Equivalently, send the same CreateEventBus without a ClientToken member: the emulator's validation front door refuses it, where AWS mints the bus.
