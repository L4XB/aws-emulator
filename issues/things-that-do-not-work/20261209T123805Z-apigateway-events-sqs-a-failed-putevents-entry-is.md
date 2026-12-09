Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__events__sqs.putevents-integration-maps-a-failed-entry-into-the-method-response
Issue-Key: apigateway__events__sqs.putevents-integration-maps-a-failed-entry-into-the-method-response|run#38|AssertionError|assert (status, json.loads(text)) == (200, want), (
Issue-Commit: f663039a1c60e8dd8e4d4501b1ed43ad0cfd3fa7

# apigateway__events__sqs: a FAILED PutEvents entry is still returned with an EventId, so the response entry is indistinguishable from an ingested one

> _Note: this issue was identified against the code base at commit `f663039a1c60e8dd8e4d4501b1ed43ad0cfd3fa7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
Cause 1 of 1: EventBridge PutEvents populates PutEventsResultEntry.EventId on an entry that FAILED validation, instead of returning only ErrorCode/ErrorMessage for it. Observed through an API Gateway AWS-integration whose response mapping template reports `#if($input.path('$.Entries[0].EventId') != "")true#{else}false#end`, i.e. it reads the raw PutEvents response the emulator serves. Failing check: apigateway__events__sqs.putevents-integration-maps-a-failed-entry-into-the-method-response.

AWS: Smithy (com.amazonaws.eventbridge) — PutEventsResultEntry documents the two mutually exclusive shapes of a result entry: "If the submission was successful, the entry has the event ID in it. Otherwise, you can use the error code and error message to identify the problem with the entry." PutEventsResponse.Entries repeats the same rule ("If the ingestion was successful, the entry has the event ID in it. Otherwise ... the error code and error message"), and PutEventsResultEntry.ErrorCode enumerates `MalformedDetail` ("The JSON provided is not valid.") among the non-retryable per-entry errors. So for an entry whose Detail is not a JSON object, AWS answers HTTP 200 with FailedEntryCount = 1 and that entry carrying ErrorCode `MalformedDetail` and ErrorMessage `Detail is malformed.` and NO EventId member at all; EventId is minted only for entries that were ingested. The fixed text here is the error code `MalformedDetail` and the message `Detail is malformed.`; the variable part of the response is only the entry's position in Entries (index-aligned with the request) and, for successful entries, the minted event id — never a value from any one recording.

Emulator: the per-entry refusal itself is right — the replay shows HTTP 200, FailedEntryCount 1, ErrorCode `MalformedDetail`, ErrorMessage `Detail is malformed.`, and the event correctly never reaches the rule's SQS target. But the same failed entry also carries a non-empty EventId, so the mapped method response came back `{"failed": 1, "code": "MalformedDetail", "message": "Detail is malformed.", "hasId": true}` where AWS yields `hasId: false`.

Why: EventId presence is the documented discriminator for per-entry success in a partial-failure batch. A client that walks Entries and treats an entry with an EventId as ingested (a very common pattern, since it needs the id to correlate or to log the accepted events) records the rejected event as accepted, and any id-keyed bookkeeping ends up holding an id for an event that was never put on the bus. It also means the emulator allocates and leaks event ids for events it refused.

Fix: the PutEvents handler's response construction for EventBridge — the per-entry result serializer must emit EventId only on the success branch and omit the member entirely on the failure branch (where ErrorCode/ErrorMessage are set), rather than minting an id for every request entry before validating it.

Traces: apigateway__events__sqs.putevents-integration-maps-a-failed-entry-into-the-method-response (the accepted-entry leg of the same check passes, including `hasId: true` for the ingested event, so only the failure branch diverges).

## Evidence
Check: apigateway__events__sqs.putevents-integration-maps-a-failed-entry-into-the-method-response [mismatch]

AssertionError: the malformed entry answered 200 '{"failed": 1, "code": "MalformedDetail", "message": "Detail is malformed.", "hasId": true}', expected 200 {'failed': 1, 'code': 'MalformedDetail', 'message': 'Detail is malformed.', 'hasId': False}

Expected (AWS): HTTP 200; FailedEntryCount=1; Entries[0] = {ErrorCode: "MalformedDetail", ErrorMessage: "Detail is malformed."} with NO EventId member -> mapping template renders hasId=false.
Actual (emulator): HTTP 200; FailedEntryCount=1; Entries[0] carries ErrorCode "MalformedDetail" AND a non-empty EventId -> mapping template renders hasId=true.

Model citation: Smithy com.amazonaws.eventbridge#PutEventsResultEntry — "If the submission was successful, the entry has the event ID in it. Otherwise, you can use the error code and error message to identify the problem with the entry."; ErrorCode doc lists MalformedDetail as a non-retryable per-entry error.

Not affected / correct in the emulator: status code (200), FailedEntryCount (1), ErrorCode, ErrorMessage, and the suppression of delivery to the rule's SQS target (no event arrived for the failed entry).

## Steps to Reproduce
1. events.CreateEventBus(Name=<bus>); sqs.CreateQueue; events.PutRule(Name=<rule>, EventBusName=<bus>, EventPattern={"source":["sim2real.putevents"],"detail-type":["probe"]}); events.PutTargets(Rule=<rule>, EventBusName=<bus>, Targets=[{Id:"queue", Arn:<queue arn>}]) with the queue policy allowing events.amazonaws.com for that rule ARN.
2. Call events.PutEvents with a single entry whose Detail is NOT a JSON object, e.g. Entries=[{Source:"sim2real.putevents", DetailType:"probe", EventBusName:<bus>, Detail:"\"not-an-object\""}].
3. Inspect the response: FailedEntryCount is 1 and Entries[0].ErrorCode is "MalformedDetail" with ErrorMessage "Detail is malformed." — but Entries[0].EventId is also present and non-empty. AWS omits EventId for that entry.
4. Equivalent end-to-end path used by the check: proxy the same PutEvents through an API Gateway REST method (type=AWS, uri=arn:aws:apigateway:<region>:events:action/PutEvents) with an integration response template that renders `#if($input.path('$.Entries[0].EventId') != "")true#{else}false#end`; POST {"detail": "not-an-object"} and observe hasId=true instead of false. The accepted case (POST {"detail": {...}}) correctly yields {"failed":0, "code":"", "message":"", "hasId":true}.
