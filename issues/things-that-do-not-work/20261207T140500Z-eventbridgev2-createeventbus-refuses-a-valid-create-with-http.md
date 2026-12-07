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
Issue-Commit: 5993a0aeb5de2bdbf268ea97c7237e861e69e999

# eventbridgev2 CreateEventBus refuses a valid create with HTTP 400 and mints no event bus

> _Note: this issue was identified against the code base at commit `5993a0aeb5de2bdbf268ea97c7237e861e69e999`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventBus

## Description
Cause 1 of 1: CreateEventBus answers HTTP 400 for a create AWS accepts, so no event bus is ever minted and every bus-addressed call after it in the fixture is unreachable (8 steps of this fixture were blocked behind it).

AWS: Smithy (services/service-com-amazonaws-eventbridgev2-awseventsv2/smithy-model/com-amazonaws-eventbridgev2-awseventsv2.json) CreateEventBus declares exactly ONE required input member, Name (EventBusName, @length 1..256, @pattern ^[A-Za-z0-9][\.\-_A-Za-z0-9]*$). Description, EncryptionConfiguration, StorageConfiguration, Tags and ClientToken are all OPTIONAL; ClientToken is @idempotencyToken (@length 1..64, @pattern ^[\u0021-\u007E]+$) and is documented as "Unique, case-sensitive identifier that ensures the idempotency of the request. The SDK generates one automatically when the field is omitted" — it is NOT @required, so a request that omits it is a well-formed create. A create the model accepts succeeds on HTTP 200 and returns EventBusArn, Name, State and CreationTime, plus StorageConfiguration as StorageConfigurationOutput{RetentionPeriodInDays, RetentionWindowStartTime}; provisioning is asynchronous, so State is CREATING (BusState enum: CREATING|CREATE_FAILED|UPDATING|UPDATE_FAILED|DELETING|ACTIVE|DELETE_FAILED). The operation's only modelled 400s are InvalidInputException ("A request parameter is missing or not valid.") and LimitExceededException ("The request would exceed a service quota for the account"); a name collision is ResourceAlreadyExistsException on 409. The recording confirms the 200 contract: the step records status 200 with EventBusArn of the form arn:aws:events:<region>:<account>:event-busv2/<bus-name>/<25-char lowercase-alnum id> (the modelled EventBusArn @pattern), Name echoing the requested name, State 'CREATING', CreationTime, and StorageConfiguration{RetentionPeriodInDays, RetentionWindowStartTime}.

Emulator: the step is answered with HTTP 400 and the response carries none of the output members — $.EventBusArn, $.Name, $.State, $.CreationTime and $.StorageConfiguration are all absent. No bus is created, so the subscriber/publish steps that depend on the returned bus identity cannot run.

Hypothesis: the refusal comes from this service's input-validation front door rather than from the handler. The handler (services/service-com-amazonaws-eventbridgev2-awseventsv2/src/ops/create_event_bus.rs) has no 400 path that fits — its LimitExceededException needs 100 buses in the region and its collision answer is 409 — while the front door enforces one NON-modelled requirement of its own: a create whose request states no usable ClientToken (member omitted, or present with a zero-length value) is refused with InvalidInputException on 400 and the whole Message 'ClientToken is required'. In that message only the member name 'ClientToken' is derived from the model; the rest is fixed emulator-authored text, and AWS has no such requirement for this operation — an omitted @idempotencyToken member is legal input, so the correct answer is 200 with a freshly minted bus (the emulator may generate its own replay token internally). Whatever the exact clause, a request the recording shows AWS creating a bus for must not be refused: this operation's 400 must be reserved for an input the MODEL rejects (InvalidInputException) or a genuine quota breach (LimitExceededException).

Why: a client that creates an event bus without supplying the optional idempotency token — any raw/HTTP-level caller, and any SDK call path that does not auto-fill it — cannot create a bus at all against the emulator, and receives a 400 'missing parameter' diagnostic about a member AWS does not require. Because every other EventBridge v2 resource hangs off a bus, this single refusal makes subscribers, event sources, publishing and delivery unexercisable: the whole remainder of this fixture is blocked.

Fix: this service's request-validation front door and the create handler's refusal set — services/service-com-amazonaws-eventbridgev2-awseventsv2/src/service/validation.rs (ModelledInputRefusal::refusal / states_no_token) together with crate::state::states_no_idempotency_token and crate::state::idempotency_token_required in src/state.rs. The front door must refuse only what the model refuses for CreateEventBus, and the handler must mint the bus and project it into the 200 response (created_response), State CREATING, StorageConfiguration defaulted when the request names none.

Traces: eventbridgev2-subscriber-delivers-published-event-to-sqs#task#4.

## Evidence
Fixture eventbridgev2-subscriber-delivers-published-event-to-sqs, step task#4, operation CreateEventBus (service eventbridgev2), verdict mismatch.

Expected (recorded AWS): status 200 with body members
  $.EventBusArn = arn:aws:events:<region>:<account>:event-busv2/<name>/<25-char id>   (recording: arn:aws:events:us-west-2:000000000000:event-busv2/sim2real-probe-ebv2-bus-b3a5544a/et2wqptl9wxzahpx6vlnlh2jt — region, account, name and id are per-run values, the ARN GRAMMAR is the requirement)
  $.Name  = the requested bus name (recording: sim2real-probe-ebv2-bus-b3a5544a)
  $.State = 'CREATING'   (fixed enum value of BusState for a fresh create)
  $.CreationTime = a timestamp (shape asserted, value not)
  $.StorageConfiguration = {RetentionPeriodInDays: 1, RetentionWindowStartTime: <timestamp>}

Actual (emulator): status 400; $.CreationTime, $.EventBusArn, $.Name, $.State and $.StorageConfiguration all missing (None).

Replay detail, verbatim:
  status: expected 200, got 400
  $.CreationTime: missing (expected '<shaped-not-asserted>', got None)
  $.EventBusArn: missing (expected 'arn:aws:events:us-west-2:000000000000:event-busv2/sim2real-probe-ebv2-bus-b3a5544a/et2wqptl9wxzahpx6vlnlh2jt', got None)
  $.Name: missing (expected 'sim2real-probe-ebv2-bus-b3a5544a', got None)
  $.State: missing (expected 'CREATING', got None)
  $.StorageConfiguration: missing (expected {'RetentionPeriodInDays': 1, 'RetentionWindowStartTime': '<shaped-not-asserted>'}, got None)

Collateral: 8 steps of this fixture were blocked because the bus identity this step should have returned never existed; the two SQS steps that still ran diverged as well (filed separately under service sqs).

Note: open issues 20261113T094431Z-eventbridgev2-iam-sns-sqs-... (SNS-target subscriber never delivers), 20261118T030000Z-eventbridgev2-putrawevents-... and 20261120T125732Z-eventbridgev2-getresourcepolicy-... are about other operations and do not cover this CreateEventBus refusal.

## Steps to Reproduce
1. Replay fixture eventbridgev2-subscriber-delivers-published-event-to-sqs against the emulator and stop at step task#4.
2. Equivalently, call eventbridgev2 CreateEventBus with only the required input — Name set to a name matching ^[A-Za-z0-9][\.\-_A-Za-z0-9]*$ (no ClientToken, no StorageConfiguration) — against a region holding far fewer than 100 buses.
3. Observe HTTP 400 with an InvalidInputException-class body instead of HTTP 200 carrying EventBusArn, Name, State='CREATING', CreationTime and StorageConfiguration.
4. Repeat with ClientToken supplied to confirm the create otherwise succeeds, which isolates the refusal to the optional idempotency-token requirement the front door adds.
