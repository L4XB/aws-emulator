Issue-Source: trace-sweep-divergence
Issue-Trace: eventbridgev2-create-subscriber-starting-position-transformer-and-universal-target-validation
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: eventbridgev2-create-subscriber-starting-position-transformer-and-universal-target-validation
Issue-Shape-Id: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Key: eventbridgev2|CreateSubscriber|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Trace-Services: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Commit: a9f40d235b2154c05c0a6c15b3ce80ca742c224d

# eventbridgev2 CreateSubscriber JSONata refusal message omits the "with no surrounding whitespace" delimiter rule

> _Note: this issue was identified against the code base at commit `a9f40d235b2154c05c0a6c15b3ce80ca742c224d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSubscriber

## Description
Cause 1 of 1: CreateSubscriber rejects a universal-target parameter whose value is not a valid JSONata expression with the right HTTP status and error class, but with a truncated error message that drops the clause stating the delimiters may not be surrounded by whitespace.

AWS: Universal-target parameters such as InvokeConfiguration's SqsParameters.DelaySeconds accept a JSONata expression (Smithy: SqsParameters.DelaySeconds — "Delay in seconds before the message becomes visible, standard queues only. Accepts JSONata expression."). When the supplied value is not a valid JSONata expression, CreateSubscriber fails with HTTP 400 / InvalidInputException (Smithy: CreateSubscriber errors include InvalidInputException, client, httpError 400). The model does not state the message text, so for the wording this is recorded behavior only: the recording shows the fixed text "<Parameter> is not a valid JSONata expression. It must be wrapped in {% %} delimiters with no surrounding whitespace and parse as JSONata." Fixed text: " is not a valid JSONata expression. It must be wrapped in {% %} delimiters with no surrounding whitespace and parse as JSONata." Variable part: only the leading parameter path, taken from the request — here the dotted path of the offending member within InvokeConfiguration ("SqsParameters.DelaySeconds" in this recording; it is the request's member path, not a literal).

Emulator: returns the same HTTP 400 and the same error class, but the message reads "SqsParameters.DelaySeconds is not a valid JSONata expression. It must be wrapped in {% %} delimiters and parse as JSONata." — the clause "with no surrounding whitespace" is missing from the fixed text, so the emulator states a weaker delimiter rule than AWS does.

Why: a client (or a test fixture, console, or CLI surface) that matches on or displays this refusal gets a message that does not tell the caller why "{% ... %}" with surrounding whitespace is rejected; message-text assertions against AWS fail, and a caller debugging a whitespace-padded expression is pointed at the wrong cause even though the status and error code look correct. It also means the emulator's accept/reject rule for whitespace around the delimiters should be checked: AWS's wording asserts padded delimiters are invalid.

Fix: the CreateSubscriber handler's input validation for InvokeConfiguration universal-target parameters — specifically the JSONata-expression validator that formats this InvalidInputException message. Restore the full fixed text including "with no surrounding whitespace" between "delimiters" and "and parse as JSONata.", keeping the parameter path as the only interpolated value.

Traces: eventbridgev2-create-subscriber-starting-position-transformer-and-universal-target-validation#task#8.

## Evidence
Replay step eventbridgev2-create-subscriber-starting-position-transformer-and-universal-target-validation#task#8 (CreateSubscriber), verdict mismatch, expected_status 400, actual_status 400.
$.Message: value_mismatch
  expected: 'SqsParameters.DelaySeconds is not a valid JSONata expression. It must be wrapped in {% %} delimiters with no surrounding whitespace and parse as JSONata.'
  actual:   'SqsParameters.DelaySeconds is not a valid JSONata expression. It must be wrapped in {% %} delimiters and parse as JSONata.'
The sole difference is the missing fixed clause "with no surrounding whitespace". Status and error class match. Smithy: CreateSubscriber -> InvalidInputException (client, httpError 400); SqsParameters.DelaySeconds documented as "Accepts JSONata expression". No open issue covers this message (open eventbridgev2 issues cover PutRawEvents per-entry wording, GetResourcePolicy ResourceNotFoundException wording, CreateEventBus 400, and SNS-target delivery).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture 'eventbridgev2-create-subscriber-starting-position-transformer-and-universal-target-validation'.
2. At step task#8, call CreateSubscriber with a valid Name/EventBusArn and an InvokeConfiguration whose universal-target SqsParameters.DelaySeconds carries a value that is not a valid JSONata expression (e.g. not wrapped in {% %} delimiters, or wrapped with surrounding whitespace).
3. Observe HTTP 400 with the InvalidInputException message; compare its text to the recorded AWS message. The emulator's message omits "with no surrounding whitespace".
