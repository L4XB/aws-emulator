Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__events__sqs.eventbridge-datasource-offset-time-delivered-as-same-instant appsync__events__sqs.eventbridge-datasource-time-not-rfc3339-rejected
Issue-Key: appsync__events__sqs.eventbridge-datasource-offset-time-delivered-as-same-instant|_emit_accepted#35|AssertionError|raise AssertionError(f"the time {at!r} was not accepted: {body.get('errors')!r}")
Issue-Key: appsync__events__sqs.eventbridge-datasource-time-not-rfc3339-rejected|run#44|AssertionError|assert refusals == [("Code", "The time value is not in correct time format for "
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# appsync__events__sqs: the AMAZON_EVENTBRIDGE time validator rejects RFC3339 offset timestamps and words its refusal differently from AWS (2 causes)

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
Cause 1 of 2: an event whose time carries a numeric UTC offset is refused although RFC3339 permits it.
AWS: recorded behavior only. RFC3339 admits a numeric offset ('2022-01-10T07:00:10+02:00'); the recording shows AppSync accepts it, forwards the entry to EventBridge, and the delivered envelope's time is the same instant normalized to UTC seconds ('2022-01-10T05:00:10Z').
Emulator: the mutation is refused with errorType 'Code' and message 'The time of an event is a timestamp per RFC 3339, which is not what is carried at [events][0][time].', so the event is never delivered.
Why: a client that stamps events with a local offset — the normal output of most date libraries — has every event rejected, and nothing reaches the bus or the downstream queue.
Failing check: appsync__events__sqs.eventbridge-datasource-offset-time-delivered-as-same-instant

Cause 2 of 2: the refusal message for a time that really is not RFC3339 is emulator-authored prose, not AWS's sentence.
AWS: recorded behavior only. For a non-RFC3339 time the recording shows exactly one GraphQL error: errorType 'Code', path ['emit'], message 'The time value is not in correct time format for $[events][0][time]. Please use RFC3339 timestamp format' — fixed text 'The time value is not in correct time format for ' + the request-derived JSON path '$[events][<index>][time]' + fixed text '. Please use RFC3339 timestamp format'; data is {'emit': None}.
Emulator: answers errorType 'Code' with message 'The time of an event is a timestamp per RFC 3339, which is not what is carried at [events][0][time].' — different fixed text, and the path is written without the leading '$'.
Why: clients and tests that match on AppSync's documented message for a bad timestamp do not recognize the refusal, and the index path they parse out of it has a different shape.
Failing check: appsync__events__sqs.eventbridge-datasource-time-not-rfc3339-rejected

Fix: the AppSync EVENTBRIDGE data-source request validation — its RFC3339 parser (accept numeric offsets and normalize to UTC) and the message template it renders when the parse genuinely fails.

Traces: the two failing checks named above.

## Evidence
Cause 1 — Expected: time '2022-01-10T07:00:10+02:00' accepted and delivered as the same instant in UTC seconds. Actual: AssertionError: the time '2022-01-10T07:00:10+02:00' was not accepted: [{'path': ['emit'], 'message': 'The time of an event is a timestamp per RFC 3339, which is not what is carried at [events][0][time].', 'errorType': 'Code'}].
Cause 2 — Expected: [('Code', 'The time value is not in correct time format for $[events][0][time]. Please use RFC3339 timestamp format', ['emit'])]. Actual: [('Code', 'The time of an event is a timestamp per RFC 3339, which is not what is carried at [events][0][time].', ['emit'])].

## Steps to Reproduce
1. Create a GraphQL API with an AMAZON_EVENTBRIDGE data source bound to a bus whose rule targets an SQS queue.
2. Invoke the mutation with time = '2022-01-10T07:00:10+02:00' — it is refused instead of delivered as '2022-01-10T05:00:10Z'.
3. Invoke it with a time that is not RFC3339 at all — the single GraphQL error's message is not AWS's 'The time value is not in correct time format for $[events][0][time]. Please use RFC3339 timestamp format'.
