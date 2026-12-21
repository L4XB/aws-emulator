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
Issue-Commit: e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7

# eventbridgev2 CreateEventBus refuses a valid create with HTTP 400 instead of minting the bus

> _Note: this issue was identified against the code base at commit `e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventBus

## Description
Cause 1 of 1: a CreateEventBus request that AWS accepts and provisions is refused by the emulator with HTTP 400, so no event bus is ever minted for the scenario that builds a bus, an event source and an SQS-targeted subscriber on top of it.

  AWS:      CreateEventBus creates the bus and answers HTTP 200 with a CreateEventBusResponse. Smithy (com.amazonaws.eventbridgev2#AWSEventsV2, operation CreateEventBus): input requires Name only (EventBusName, @length 1..256, @pattern ^[A-Za-z0-9][\.\-_A-Za-z0-9]*$); Description, EncryptionConfiguration, StorageConfiguration, Tags and ClientToken are all OPTIONAL, and ClientToken is documented "The SDK generates one automatically when the field is omitted". StorageConfiguration.RetentionPeriodInDays is an integer with @range(min 1, max 365), so a retention of 1 day is inside the modelled range. The success body carries EventBusArn (shape EventBusArn, pattern ^arn:aws(-[a-z0-9]+)*:events:<region>:<12-digit account>:event-busv2\/<name>\/[a-z0-9]{25}$), Name echoed from the request, State = CREATING (BusState; the operation documents "Provisioning is asynchronous: the bus is returned in the CREATING state"), CreationTime, and StorageConfiguration as StorageConfigurationOutput carrying the requested RetentionPeriodInDays plus a RetentionWindowStartTime. The recorded response for this step is exactly that: 200, State 'CREATING', StorageConfiguration {RetentionPeriodInDays: 1, RetentionWindowStartTime: <timestamp>}, Name = the requested bus name, EventBusArn in the event-busv2 form, CreationTime present. The generated bus id, the account, the region, the concrete name and the timestamps in that recording are per-run values, not requirements; the requirement is the 200 and the member set with State CREATING and the requested retention echoed back.

  Emulator: HTTP 400 with an error body that carries none of the response members. Replay reports "status: expected 200, got 400", and $.CreationTime, $.EventBusArn, $.Name, $.State and $.StorageConfiguration all "missing ... got None". Every 400 this operation can produce is a refusal (the service's modelled InvalidInputException, @httpError 400, whose only member is Message, or LimitExceededException, @httpError 400), so the create is being rejected rather than served, and nothing is written to the bus registry.

              Hypothesis (not stated by the model or the recording): the refusal is the unconditional idempotency-token gate on the create path. services/service-com-amazonaws-eventbridgev2-awseventsv2/src/ops/create_event_bus.rs returns InvalidInputException with Message 'ClientToken is required' as the FIRST thing the handler does whenever the request states no ClientToken (crate::service::idempotency_token::states_a_client_token / CLIENT_TOKEN_REQUIRED), ahead of the store, the quota checks and the mint. The model does not mark ClientToken @required and documents it as SDK-generated when omitted, and this recording shows AWS provisioning a bus for the request as sent, so a blanket "absent ClientToken => 400" rule cannot be the service's behaviour. Open issue 20261216T195128Z-eventbridgev2-create-operations-never-validate-the-required-clienttoken.md asserts the opposite rule from fixture eventbridgev2-create-event-bus-validation-errors#task#1; it does NOT cover this divergence (this step was reported with an empty owned_by and no stub_path), and the two recordings together bound the real rule: whatever makes AWS refuse that other request, it is not the mere absence of ClientToken on an otherwise valid create. The other 400 on this path, the per-region quota (crate::state::MAX_EVENT_BUSES = 100) and the per-process bound, are the alternative suspects if the token gate is not what fires here.

  Why:      A client that creates an event bus the way this scenario does is told its request is invalid and gets no bus. Every resource built on that bus (event source, subscriber, delivery to the SQS target) is then impossible, so a whole EventBridge v2 workflow that works against AWS cannot be run against the emulator at all, and the client cannot tell a malformed request from an emulator that will not serve a well-formed one. The 400 also misclassifies: the request breaks no modelled constraint, so a client's validation-error handling fires on a request AWS accepts.

  Fix:      CreateEventBus's request validation on the create path - the pre-store refusal that answers 400 before the bus is minted - must admit a create that states only what the model requires (Name), with optional StorageConfiguration/Description/Tags/EncryptionConfiguration and with ClientToken absent, and let it reach the mint so the bus is stored and projected back as State CREATING with the requested retention. Files to start from are cited under Traces.

  Traces:   eventbridgev2-subscriber-delivers-published-event-to-sqs#task#4. Code: services/service-com-amazonaws-eventbridgev2-awseventsv2/src/ops/create_event_bus.rs lines 206-218 (the ClientToken refusal, ahead of everything else) and lines 283-310 (the two LimitExceededException bounds); services/service-com-amazonaws-eventbridgev2-awseventsv2/src/service/idempotency_token.rs lines 24-35 (CLIENT_TOKEN_REQUIRED and states_a_client_token); services/service-com-amazonaws-eventbridgev2-awseventsv2/src/service/validation.rs (the modelled-input front door that also answers InvalidInputException/400).

Not covered by any open issue: the open eventbridgev2 issues concern SNS-target subscriber delivery, PutRawEvents per-entry refusal wording, GetResourcePolicy's ResourceNotFoundException message, Step Functions subscriber targets, and the ClientToken validation rule filed from a different fixture. None of them owns this step - replay reported it with an empty owned_by and no stub_path.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 19 fixtures, 212 steps, 201 passed, 3 mismatched, 8 blocked, score 94.8%, emulator_up true, bootstrap_signal false.

Divergence (fixture eventbridgev2-subscriber-delivers-published-event-to-sqs, step task#4, operation CreateEventBus, service eventbridgev2, verdict mismatch, stub_path empty, owned_by empty, affected_count 1):
  expected_status 200, actual_status 400
  detail:
    status: expected 200, got 400
    $.CreationTime: missing (expected '<shaped-not-asserted>', got None)
    $.EventBusArn: missing (expected 'arn:aws:events:us-west-2:000000000000:event-busv2/<bus-name>/<25-char id>', got None)
    $.Name: missing (expected '<the requested bus name>', got None)
    $.State: missing (expected 'CREATING', got None)
    $.StorageConfiguration: missing (expected {'RetentionPeriodInDays': 1, 'RetentionWindowStartTime': '<shaped-not-asserted>'}, got None)
  divergence_key: service=eventbridgev2|CreateEventBus|status=200->400|keys=$.CreationTime,$.EventBusArn,$.Name,$.State,$.StorageConfiguration,status

The emulator returned no $.__type or $.Message that replay could diff (the expected body is a success body), so the error code of the 400 is not in the replay record; only a refusal can produce a 400 on this operation, since its sole 400-mapped modelled errors are InvalidInputException and LimitExceededException.

Model evidence (smithy_query on services/service-com-amazonaws-eventbridgev2-awseventsv2/smithy-model/com-amazonaws-eventbridgev2-awseventsv2.json):
  CreateEventBus input: Name (required, EventBusName, len 1..256, pattern ^[A-Za-z0-9][\.\-_A-Za-z0-9]*$), Description (optional), EncryptionConfiguration (optional), StorageConfiguration (optional), Tags (optional, len ..200), ClientToken (optional, @idempotencyToken, len 1..64, pattern ^[\u0021-\u007E]+$).
  StorageConfiguration.RetentionPeriodInDays: integer, @range min 1 max 365 -> a value of 1 is valid.
  StorageConfigurationOutput: RetentionPeriodInDays + RetentionWindowStartTime (timestamp).
  BusState values: CREATING | CREATE_FAILED | UPDATING | UPDATE_FAILED | DELETING | ACTIVE | DELETE_FAILED.
  CreateEventBus errors: ConcurrentModificationException 409, IdempotentParameterMismatchException 409, InvalidStateException 409, LimitExceededException 400, ResourceAlreadyExistsException 409, AccessDeniedException 403, InternalException 500, InvalidInputException 400, ThrottlingException 429.

Code evidence: ops/create_event_bus.rs refuses with InvalidInputException('ClientToken is required') before touching the store whenever input.client_token is None (service/idempotency_token.rs::states_a_client_token), which contradicts the model's optional, SDK-generated ClientToken and this recording's 200.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus against trace set simparity-wire-aws-v1), or drive the step directly.
2. Send a CreateEventBus request to the eventbridgev2 endpoint as fixture eventbridgev2-subscriber-delivers-published-event-to-sqs step task#4 does: a valid bus Name (matching ^[A-Za-z0-9][\.\-_A-Za-z0-9]*$) and StorageConfiguration {"RetentionPeriodInDays": 1}, with no other members set and no ClientToken.
3. Observe HTTP 400 with an error body and none of EventBusArn / Name / State / StorageConfiguration / CreationTime.
   AWS returns HTTP 200 with EventBusArn in the event-busv2 ARN form, Name echoed from the request, State 'CREATING', CreationTime, and StorageConfiguration {RetentionPeriodInDays: 1, RetentionWindowStartTime: <timestamp>}, and the bus is subsequently visible to DescribeEventBus / ListEventBuses and usable as the EventBusArn of CreateEventSource and CreateSubscriber.
4. To confirm a fix, re-replay eventbridgev2-subscriber-delivers-published-event-to-sqs#task#4; it must pass (and the later steps of that fixture must no longer be blocked on a missing bus).
