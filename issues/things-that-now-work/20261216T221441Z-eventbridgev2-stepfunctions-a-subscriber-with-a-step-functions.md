Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eventbridgev2__stepfunctions.batch-size-one-starts-one-execution-per-event eventbridgev2__stepfunctions.invocation-timeout-over-30-seconds-rejected-30-accepted-and-delivers eventbridgev2__stepfunctions.name-expression-names-each-execution-from-its-event eventbridgev2__stepfunctions.sfn-target-batch-size-one-starts-one-execution-per-event eventbridgev2__stepfunctions.subscriber-filter-withholds-non-matching-events-from-the-state-machine eventbridgev2__stepfunctions.sfn-target-batch-size-above-target-maximum-rejected eventbridgev2__stepfunctions.sfn-target-parameters-read-original-event-and-keep-embedded-text-literal
Issue-Key: eventbridgev2__stepfunctions.batch-size-one-starts-one-execution-per-event|run#17|Timeout|time.sleep(2)
Issue-Key: eventbridgev2__stepfunctions.invocation-timeout-over-30-seconds-rejected-30-accepted-and-delivers|run#29|Timeout|time.sleep(2)
Issue-Key: eventbridgev2__stepfunctions.name-expression-names-each-execution-from-its-event|run#17|Timeout|time.sleep(2)
Issue-Key: eventbridgev2__stepfunctions.sfn-target-batch-size-one-starts-one-execution-per-event|run#15|Timeout|time.sleep(2)
Issue-Key: eventbridgev2__stepfunctions.subscriber-filter-withholds-non-matching-events-from-the-state-machine|_await_marker#15|Timeout|time.sleep(2)
Issue-Key: eventbridgev2__stepfunctions.sfn-target-batch-size-above-target-maximum-rejected|_refusal#14|AssertionError|raise AssertionError(f"expected a refusal, the create returned {result!r}")
Issue-Key: eventbridgev2__stepfunctions|CreateSubscriber|InvalidInputException
Issue-Finder-Service: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Trace-Services: com.amazonaws.eventbridgev2#AWSEventsV2 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: d1413f9d0686d70d0c4ae7461f0f7219bb4a1568

# eventbridgev2__stepfunctions: a subscriber with a Step Functions state-machine target never starts an execution, MaxBatchSize is not capped at the target's maximum of 100, and a TraceHeader that merely embeds a JSONata expression is refused

> _Note: this issue was identified against the code base at commit `d1413f9d0686d70d0c4ae7461f0f7219bb4a1568`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
Three root causes, all in the eventbridgev2 Step Functions target path, grounded in the 7 failing checks of this service heading (0/7 passed).

=== Cause 1 of 3: the Step Functions state-machine target of an EventBridge v2 subscriber is inert — no execution is ever started ===
Failing checks: eventbridgev2__stepfunctions.batch-size-one-starts-one-execution-per-event, eventbridgev2__stepfunctions.sfn-target-batch-size-one-starts-one-execution-per-event, eventbridgev2__stepfunctions.name-expression-names-each-execution-from-its-event, eventbridgev2__stepfunctions.subscriber-filter-withholds-non-matching-events-from-the-state-machine, eventbridgev2__stepfunctions.invocation-timeout-over-30-seconds-rejected-30-accepted-and-delivers
AWS: recorded behavior only for the delivery itself (Smithy models the shapes, not the dispatch). A subscriber created on an ACTIVE event bus whose InvokeConfiguration.TargetArn is a state machine, with a delivery role allowed states:StartExecution on it, starts executions of that machine for every matched event: with BatchConfiguration MaxBatchSize 1 / MaxBatchWindowInSeconds 0 one execution per published event, each execution's input the one-element JSON array holding that event (members source, detail-type, detail as published), each execution reaching SUCCEEDED for a Pass machine with output equal to input. On top of that same delivery the checks grade: a JSONata StepFunctionsParameters.Name evaluated per batch so the execution is retrievable at <stateMachineArn with :stateMachine: replaced by :execution:>:<name>; a FilterConfiguration that withholds non-matching events from the machine; and that a subscriber created with StepFunctionsParameters.InvocationTimeoutSeconds "30" (the documented maximum) still delivers. PutEvents answers FailedEntryCount 0 in all of these.
Emulator: PutEvents answers FailedEntryCount 0 (the publisher is told the event was accepted), but ListExecutions/DescribeExecution on the target state machine never show an execution. All five checks hang in their delivery/warm-up poll loop — each republishes a marker event every 10 s and polls until its 180-240 s delivery budget — and are killed by the harness ("Check timed out after 60.0s"); they never reach the grading assertions that follow the loop. The control-plane steps before those loops all succeed, including the InvocationTimeoutSeconds 31 refusal and the "30" read-back in invocation-timeout-over-30-seconds-rejected-30-accepted-and-delivers, so the only unsatisfied step is the delivery itself. This is the same silent-delivery shape as the already-open issues 20261113T094431Z-eventbridgev2-iam-sns-sqs-an-eventbridge-v2-subscriber.md (SNS target) and 20261207T140500Z-sqs-a-queue-targeted-by-an-eventbridge-v2.md (SQS target); neither names the Step Functions target type and the suite binds none of these checks to them.
Why: an event-driven workflow fan-out is dead with no error surface — the publisher gets a 200 with FailedEntryCount 0, the state machine never runs, and nothing (no dead-letter, no failure entry) tells a client the event was dropped. Every client that triggers Step Functions from a custom bus gets no executions and no diagnosis.
Fix: the eventbridgev2 subscriber delivery dispatcher — the state-machine target type (StartExecution for InvocationType EVENT), its batching (MaxBatchSize / MaxBatchWindowInSeconds), its StepFunctionsParameters.Name expression evaluation and its FilterConfiguration gate.

=== Cause 2 of 3: CreateSubscriber/UpdateSubscriber do not enforce the Step Functions target's MaxBatchSize maximum of 100 ===
Failing check: eventbridgev2__stepfunctions.sfn-target-batch-size-above-target-maximum-rejected
AWS: Smithy BatchConfiguration.MaxBatchSize is @range min 1 max 500 and its documentation states "Valid range is 1-500 (default: 10, or the target API's per-batch maximum)" — the service resolves the per-target cap, which for a Step Functions target is 100. A CreateSubscriber (and an UpdateSubscriber) carrying MaxBatchSize 101 against a state-machine target is refused with HTTP 400, error code InvalidInputException and message "BatchConfiguration.MaxBatchSize must be between 1 and 100 for this target" — fixed text, with the bounds 1 and 100 the target type's resolved limits and the member path the offending member — and creates/changes nothing: the refused name is not listed by ListSubscribers and a refused update leaves the stored MaxBatchSize untouched.
Emulator: CreateSubscriber with BatchConfiguration {"MaxBatchSize": 101} is ACCEPTED — HTTP 200 with a full subscriber body (SubscriberArn, Name, EventBusArn, Type UNORDERED, StartingPosition LATEST, State RUNNING, CreationTime) — so the check's _refusal helper raises "expected a refusal, the create returned {...}". Only the modeled 1-500 range appears to be applied; the per-target cap is never resolved. The earlier steps of the same check pass (MaxBatchSize 100 stored as 100, an omitted BatchConfiguration reading back the default 10), so this is purely the missing upper bound.
Why: a client that over-sizes a batch gets a subscriber the real service would never have created; it is then configured for a batch size the target API cannot accept, so the divergence surfaces later as broken delivery instead of a 400 at create time, and client-side validation tests that expect InvalidInputException see success.
Fix: CreateSubscriber and UpdateSubscriber input validation in the eventbridgev2 handler — resolve the target type from InvokeConfiguration.TargetArn and enforce its per-batch maximum before any state is written.

=== Cause 3 of 3: a TraceHeader that only EMBEDS a JSONata expression in surrounding text is refused as not being a JSONata expression ===
Failing check: eventbridgev2__stepfunctions.sfn-target-parameters-read-original-event-and-keep-embedded-text-literal
AWS: Smithy StepFunctionsParameters.TraceHeader is a String, @length max 8192, documented "X-Ray trace header for distributed tracing. Accepts JSONata expression", and the structure's own doc says "Every string member accepts a literal or a JSONata expression (e.g. \"{% $events.Data.executionName %}\")". A value is an expression only when the WHOLE string is wrapped in {% %}; a value that merely contains a {% ... %} substring inside other text is a literal and is accepted, reaching the started execution verbatim as its traceHeader. CreateSubscriber therefore succeeds for a TraceHeader of the form "Root=1-<hex8>-<hex24>;Sampled=0;Note=run-{% $events[0].Data.detail.runName %}-end".
Emulator: CreateSubscriber is refused with InvalidInputException: "StepFunctionsParameters.TraceHeader is not a valid JSONata expression. It must be wrapped in {% %} delimiters with no surrounding whitespace and parse as JSONata." The validator evidently treats any value containing {% as an expression that must span the entire string, instead of only treating a fully-wrapped value as an expression and everything else as a literal. (The same check also grades that StepFunctionsParameters.Name reads the ORIGINAL event rather than the Transformer payload and that the Transformer's one-element batch is the execution input; those are unobservable until the create is accepted and Cause 1 is fixed.)
Why: a legitimate X-Ray trace header — literal text with an embedded expression, the documented way to splice a value into a trace header — cannot be configured at all; the subscriber cannot be created, so the workflow it belongs to cannot be deployed.
Fix: the JSONata-vs-literal classification used by CreateSubscriber/UpdateSubscriber validation for StepFunctionsParameters string members (Name, TraceHeader, InvocationTimeoutSeconds): validate as JSONata only when the trimmed value starts with {% and ends with %} spanning the whole string; otherwise accept it as a literal.

Traces: the 7 failing checks listed per cause above.

## Evidence
Cause 1 (5 checks, all verdict [mismatch] "Check timed out after 60.0s"):
  batch-size-one-starts-one-execution-per-event — hangs in the warm-up loop at `while not any(warm in _markers(d) for d in seen.values())` (publishes a marker every 10 s, polls ListExecutions/DescribeExecution, budget 240 s). Expected: one execution per event, input a one-element array holding the event, status SUCCEEDED, output == input.
  sfn-target-batch-size-one-starts-one-execution-per-event — same delivery poll, budget 180 s.
  name-expression-names-each-execution-from-its-event — same warm-up loop; expected an execution retrievable at <sm arn as :execution:>:<prefix+marker>.
  subscriber-filter-withholds-non-matching-events-from-the-state-machine — same delivery poll; expected matching events delivered and non-matching withheld.
  invocation-timeout-over-30-seconds-rejected-30-accepted-and-delivers — the refusal of InvocationTimeoutSeconds "31" and the "30" read-back both pass; it then hangs at `while not any(marker in _markers(d) and d["status"] != "RUNNING" ...)`, budget 240 s.
  In every case PutEvents answered FailedEntryCount 0 (a non-zero count asserts instead of hanging), so the publish is accepted and nothing is delivered; ListExecutions stays empty.

Cause 2 — sfn-target-batch-size-above-target-maximum-rejected:
  File "check_eventbridgev2__stepfunctions_sfn_target_batch_size_above_target_maximum_rejected.py", line 189, in run -> line 132, in _refusal
    AssertionError: expected a refusal, the create returned {'SubscriberArn': 'arn:aws:events:...:subscriber/<name>/<id>', 'Name': '<name>', 'EventBusArn': 'arn:aws:events:...:event-busv2/<bus>/<id>', 'Type': 'UNORDERED', 'StartingPosition': 'LATEST', 'State': 'RUNNING', 'CreationTime': ..., 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  Expected: HTTP 400, Error.Code "InvalidInputException", Error.Message "BatchConfiguration.MaxBatchSize must be between 1 and 100 for this target" (fixed text; 1/100 are the target type's resolved bounds, the leading token is the offending member path), and the refused name absent from ListSubscribers.
  Actual: HTTP 200 with a created subscriber.

Cause 3 — sfn-target-parameters-read-original-event-and-keep-embedded-text-literal:
  botocore.errorfactory.InvalidInputException: An error occurred (InvalidInputException) when calling the CreateSubscriber operation: StepFunctionsParameters.TraceHeader is not a valid JSONata expression. It must be wrapped in {% %} delimiters with no surrounding whitespace and parse as JSONata.
  Request carried StepFunctionsParameters {"InvocationType": "EVENT", "Name": "{% $events[0].Data.detail.runName %}", "TraceHeader": "Root=1-<hex8>-<hex24>;Sampled=0;Note=run-{% $events[0].Data.detail.runName %}-end"}.
  Expected: HTTP 200, the subscriber created, and the TraceHeader text reaching the started execution verbatim as DescribeExecution.traceHeader.
  Actual: HTTP 400 InvalidInputException; nothing is created.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite (eventbridgev2__stepfunctions group).
2. CreateEventBus and poll DescribeEventBus until State is ACTIVE.
3. Create an IAM role assumable by states.amazonaws.com and a STANDARD state machine with definition {"StartAt":"Echo","States":{"Echo":{"Type":"Pass","End":true}}}; create a second role assumable by events.amazonaws.com allowed states:StartExecution on that machine.
4. Cause 1: CreateSubscriber on the bus with InvokeConfiguration {RoleArn: <delivery role>, TargetArn: <state machine arn>, StepFunctionsParameters: {InvocationType: "EVENT"}} and BatchConfiguration {MaxBatchSize: 1, MaxBatchWindowInSeconds: 0}. PutEvents one entry on the bus (FailedEntryCount comes back 0) and poll ListExecutions/DescribeExecution on the state machine — no execution ever appears. Repeat with a JSONata StepFunctionsParameters.Name and with a FilterConfiguration: still nothing.
5. Cause 2: CreateSubscriber with the same InvokeConfiguration and BatchConfiguration {MaxBatchSize: 101} — it returns HTTP 200 and a subscriber instead of InvalidInputException "BatchConfiguration.MaxBatchSize must be between 1 and 100 for this target". Same for UpdateSubscriber with MaxBatchSize 101 on an existing subscriber.
6. Cause 3: CreateSubscriber with StepFunctionsParameters.TraceHeader = "Root=1-<hex8>-<hex24>;Sampled=0;Note=run-{% $events[0].Data.detail.runName %}-end" — it is refused with InvalidInputException "StepFunctionsParameters.TraceHeader is not a valid JSONata expression..." instead of being accepted as literal text.
