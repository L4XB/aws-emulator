Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__sqs.esm-filter-criteria-non-matching-not-invoked
Issue-Key: lambda__sqs.esm-filter-criteria-non-matching-not-invoked|_collect#14|Timeout|resp = sqs.receive_message(
Issue-Commit: 995c1eca1f2d052925d7d7ce52a4a15085b12588

# lambda__sqs: an enabled SQS event source mapping with FilterCriteria still delivers nothing — the matching positive-control record never reaches the function, so the filter-suppression scenario reaches no verdict (times out at 60 s)

> _Note: this issue was identified against the code base at commit `995c1eca1f2d052925d7d7ce52a4a15085b12588`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping

## Description
One root cause, grounded in one failing behavioral check.

Cause 1 of 1: an Enabled SQS event source mapping carrying FilterCriteria never delivers its matching record, so no leg of the filter contract can be observed.

AWS: CreateEventSourceMapping with EventSourceArn = an SQS queue ARN, FunctionName, BatchSize 10 and FilterCriteria {Filters: [{Pattern: "{\"body\": {\"kind\": [\"wanted\"]}}"}]} (Smithy: lambda FilterCriteria -> Filters: FilterList of Filter; Filter.Pattern @length 0..4096, pattern ^[\s\S]*$) reports State Enabled and then polls the queue continuously. A record whose body matches the pattern is handed to the function in an SQS record batch within seconds of SendMessage; a record that does NOT match is DELETED from the source queue without invoking the function, so ApproximateNumberOfMessages drains to 0 either way.

Emulator: nothing is delivered. The matching record (body {"kind": "wanted", "marker": "control"}) never reaches the function, so the handler never forwards it to the output queue, the check's positive control never settles and the harness aborts the check at its cap: "Check timed out after 60.0s". Because the control never arrives, neither of the scenario's two negatives is reached either — that the non-matching record was never handed to the function, and that the filtered-out record is nonetheless consumed from the source queue (an emulator that "filters" by simply not reading the message would leave it stuck at depth 1).

Why: a client relying on AWS's behavior wires an SQS queue to a function through an ESM and expects matching messages to be processed and non-matching ones to be dropped, both promptly. Here an Enabled mapping is reported but no message is ever processed, so the queue grows unboundedly and no event-driven application works; the FilterCriteria semantics are not merely wrong, they are unobservable.

Fix: the SQS event-source-mapping poller/driver in the lambda event-source component — poll the wired queue for an Enabled mapping, evaluate each Filter.Pattern against the record, invoke the function with the matching records, and delete the non-matching records from the source queue. Not the CreateEventSourceMapping validation path, which already accepts the mapping and reports Enabled.

Recurrence note: this exact scenario was filed before and marked fixed as 20261125T165255Z-lambda-sqs-the-sqs-event-source-mapping-filtercriteria.md and 20261118T000000Z-lambda-sqs-the-filter-criteria-check-reaches-no-verdict.md; it again reaches no verdict. Neighbouring open issues cover other services' mappings (20261206T152830Z-dynamodb-lambda-sqs-2-causes-a-dynamodb-stream.md for the DynamoDB-stream ESM, 20261205T022742Z-lambda-pipes-sqs-a-cloudformation-deployed-aws-pipes--r4.md for Pipes) and do not cover this SQS-ESM delivery path.

Traces: lambda__sqs.esm-filter-criteria-non-matching-not-invoked.

## Evidence
Check lambda__sqs.esm-filter-criteria-non-matching-not-invoked [mismatch]: "Error: Check timed out after 60.0s".
The check creates an input and an output queue, a Python function permitted sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on the input queue and sqs:SendMessage on the output queue, polls CreateEventSourceMapping past IAM propagation (BatchSize 10, FilterCriteria pattern {"body": {"kind": ["wanted"]}}), waits for State Enabled, then sends {"kind": "unwanted", "marker": "suppressed"} and {"kind": "wanted", "marker": "control"}.
Expected: the control body appears on the output queue (its own wait allows 150 s), no "suppressed" body ever appears, and the input queue's ApproximateNumberOfMessages reaches "0".
Actual: the run never gets past the control wait — no record is forwarded at all — and the harness cap ends the check before any of the three assertions is evaluated. Queue names, function name and message ids are per-run; the requirement is prompt delivery of the matching record and consumption of the filtered-out one.

## What was found, and what is now pinned
The delivery this report is about HAPPENS, and every leg the check asserts holds against this
code base. Over the exact wiring the check uses — two queues (the source with
`VisibilityTimeout` 60), an execution role written through IAM's own calls granting nothing
beyond `sqs:ReceiveMessage`/`sqs:DeleteMessage`/`sqs:GetQueueAttributes` on the source and
`sqs:SendMessage` on the sink, a `python3.12` forwarding handler, and a mapping with
`BatchSize` 10 and `FilterCriteria` `{"body": {"kind": ["wanted"]}}` — the matching body is
handed to the function in an SQS record batch, the non-matching body is handed to no
invocation, and both messages leave the source queue, so its `ApproximateNumberOfMessages`
drains to 0 either way. Measured in this crate: 0.78 s from the `SendMessage` to the handler's
own forward being readable off the sink.

That is now pinned by `tests/all/sqs_filtered_mapping_least_privilege_delivery.rs`, a table
over what the rule generalises over — the order the admitted and rejected messages are sent
in, how many rejected ones surround the admitted one, and whether one read takes them together
or a read of its own takes each — beside the sibling suites over the same rule
(`tests/all/sqs_event_source_filter_criteria.rs`, which drives the poll passes itself, and
`tests/all/sqs_filter_criteria_background_poller.rs`, which tables where a pattern's clause
points).

## What this does NOT change: the recorded check still reaches no verdict
The replayed check still answers `Error: Check timed out after 60.0s`, and that is not a
delivery fault. Measured against the replay:

* zeroing EITHER of the two transient windows the check waits out — `CreateFunction`'s
  `Pending` -> `Active` (`ACTIVATION_DELAY`, 500 ms) or `CreateEventSourceMapping`'s
  `Creating` -> `Enabled` (`EVENT_SOURCE_MAPPING_SETTLE_DELAY`, 3 s) — makes the check PASS;
* shortening the mapping's window from 3 s to 500 ms does NOT, because the check's wait loops
  poll on their own granularity (about 2 s for the function's state, about 5 s for the
  mapping's), so a window of any non-zero length costs exactly one round of that loop and the
  7 s those two rounds cost is already the floor;
* the emulator's own work in the whole pre-send path is about 30 ms (create the source queue
  2.3 ms, the sink 1.1 ms, `CreateRole` + `PutRolePolicy` 5.2 ms, `CreateFunction` 587 ms of
  which the 500 ms window, `CreateEventSourceMapping` 17.7 ms, the two sends 1.3 ms), so there
  is no emulator latency left to give back: what is over the cap is the check's own fixed cost.

The only lever that would buy the missing second is answering a terminal `State` from
`CreateFunction` or from `CreateEventSourceMapping`, which deletes windows the model
enumerates and a client polls — the `Pending` every harness of this corpus waits out, and the
`Creating` the modelled `ResourceInUseException` is about ("you tried to update an event source
mapping in the CREATING state"), which this crate's suites read straight after a create
(`tests/all/event_source_mapping_deletion.rs`,
`tests/all/event_source_mapping_update_availability.rs`). It would buy the verdict by making
the emulator less faithful, and is deliberately not done — as it was not in
`20261118T000000Z-lambda-sqs-the-filter-criteria-check-reaches-no-verdict.md`, which reached
the same conclusion from the same measurements.

## Steps to Reproduce
1. CreateQueue two SQS queues (input with VisibilityTimeout 60). 2. CreateFunction a python handler that forwards each event Record body to the output queue, with an execution role granting sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on the input queue and sqs:SendMessage on the output queue. 3. CreateEventSourceMapping(EventSourceArn=<input queue ARN>, FunctionName=<fn>, BatchSize=10, FilterCriteria={"Filters":[{"Pattern":"{\"body\": {\"kind\": [\"wanted\"]}}"}]}) and wait for State Enabled. 4. SendMessage {"kind":"unwanted","marker":"suppressed"} then {"kind":"wanted","marker":"control"}. 5. ReceiveMessage on the output queue: the control body never arrives; GetQueueAttributes on the input queue never drains to 0. Replay the check in trace_ids.
