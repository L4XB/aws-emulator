Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__events__sqs.eventbridge-datasource-non-object-detail-rejects-whole-batch
Issue-Key: appsync__events__sqs.eventbridge-datasource-non-object-detail-rejects-whole-batch|run#30|AssertionError|assert errs[0].get("errorType") == _INVALID_DETAIL_ERROR_TYPE, (
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: 57b52a999a227e5bc642686eb416c767b25af205

# appsync__events__sqs: the AMAZON_EVENTBRIDGE data source does not reject a non-object event detail, so the batch is forwarded and surfaces as a GraphQL nullability error with no errorType

> _Note: this issue was identified against the code base at commit `57b52a999a227e5bc642686eb416c767b25af205`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
Cause 1 of 1: an AppSync AMAZON_EVENTBRIDGE resolver whose PutEvents request carries an entry with a non-object `detail` is not refused pre-flight; the emulator forwards the batch to EventBridge and the failure surfaces only as a GraphQL schema-nullability error.

AWS: recorded behavior only — the AppSync resolver data plane is not in the Smithy model (the eventbridge model's PutEventsRequestEntry.Detail is a String that must carry a JSON object). AppSync validates the resolver's PutEvents request BEFORE calling EventBridge: an entry whose `detail` is not a JSON object fails the WHOLE batch, no entry is emitted to the bus, `data.<field>` is null, and the response carries exactly one GraphQL error whose `errorType` is the fixed string 'Code' and whose message locates the offending member by the request-derived JSON path '[events][<index>][detail]' — here index 1, the entry the resolver built with the bare string. The fixed part of the message is AppSync's own validation sentence for a malformed member; the variable part is the index/member path taken from the request. This is the same pre-flight validator that already produces 'Code' errors for a bad `time` (see open issue 20261216T202848Z-appsync-events-sqs-the-amazon-eventbridge-time-validator.md, which covers the `time` member only and does not cover `detail`).

Emulator: no detail validation runs. The batch is handed to EventBridge; the second entry comes back with no EventId, so the resolver's response mapping (`ctx.result.Entries.map(e => e.EventId)`) yields null inside the non-nullable `[String!]!`, and the only error returned is the GraphQL engine's nullability error: errorType is absent (None), path ['placePair','eventIds',1], message "Cannot return null for non-nullable type: 'String' within parent 'PutEventsResult' (/placePair/eventIds[1])". The error therefore names the schema type rather than the offending request member, and because the call did reach EventBridge the valid sibling entry (index 0) of a batch AWS never sends is published to the bus.

Why: a client cannot tell a rejected request from a server-side partial failure. It sees no 'Code' errorType to branch on, no '[events][1][detail]' pointer telling it which entry it built wrongly, and — worse — the sibling entry of a batch AWS refuses whole is delivered, so downstream consumers observe half of an operation the API reported as failed.

Fix: the AppSync AMAZON_EVENTBRIDGE data-source request validation (the same component that validates `time`): check that every entry's `detail` is a JSON object and refuse the whole batch before any EventBridge call, emitting a single GraphQL error with errorType 'Code' whose message carries the '[events][<index>][detail]' path.

Traces: appsync__events__sqs.eventbridge-datasource-non-object-detail-rejects-whole-batch.

## Evidence
Expected (AWS): the mutation returns data.placePair = null and one GraphQL error with errorType 'Code' and a message containing '[events][1][detail]'; no entry of that batch reaches the bus.
Actual (emulator): AssertionError: errorType was None, expected 'Code': [{'path': ['placePair', 'eventIds', 1], 'message': "Cannot return null for non-nullable type: 'String' within parent 'PutEventsResult' (/placePair/eventIds[1])", 'locations': [{'line': 1, 'column': 108, 'sourceName': None}], 'data': None, 'errorInfo': None}] — i.e. the request was forwarded to EventBridge, entry 1 came back without an EventId, and the only error raised is the schema nullability error, with no errorType and no pointer to the offending request member.

## Steps to Reproduce
1. Create an EventBridge bus with a rule {"detail": {"tier": ["gold"]}} targeting an SQS queue.
2. Create a GraphQL API (API_KEY) with an AMAZON_EVENTBRIDGE data source bound to that bus and a JS resolver whose request() returns operation 'PutEvents' with two events, the second one's `detail` set to the bare string 'not-an-object'.
3. Invoke the mutation. Expected: data.placePair null and one error with errorType 'Code' whose message names '[events][1][detail]'. Observed: errorType None and the message "Cannot return null for non-nullable type: 'String' within parent 'PutEventsResult' (/placePair/eventIds[1])".
4. Drain the queue: the batch's valid entry 0 must never appear, since AWS refuses the batch whole.
5. Re-replay the check id in trace_ids.
