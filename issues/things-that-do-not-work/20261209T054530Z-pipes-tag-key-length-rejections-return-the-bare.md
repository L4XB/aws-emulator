Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes.tag-resource-invalid-key-validation-rejected pipes.untag-resource-malformed-key-validation-rejected
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes.tag-resource-invalid-key-validation-rejected|run#7|AssertionError|assert message == expected_message, f"unexpected TagResource message {message!r}"
Issue-Key: pipes.untag-resource-malformed-key-validation-rejected|run#8|AssertionError|assert message == expected_message, f"unexpected UntagResource message {message!r}"
Issue-Commit: 2915410a129dfd1002f081e324df4f47a78422d4

# pipes: tag-key length rejections return the bare validation sentence as Error.Message instead of AWS's JSON-object-literal BadRequestException envelope

> _Note: this issue was identified against the code base at commit `2915410a129dfd1002f081e324df4f47a78422d4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Cause 1 of 1: EventBridge Pipes rejects a tag key that violates the modeled TagKey length bound with a `BadRequestException` whose `Error.Message` is a **JSON-object literal** — the validation sentence nested under a `message` key — not the bare sentence. The emulator produces the correct HTTP status and error code but serializes the inner sentence directly into `Error.Message`, dropping the `{"message": ...}` envelope. The same single serialization defect shows on both tagging entry points (TagResource and UntagResource), which is why they are one cause.

AWS: Smithy (services/service-com-amazonaws-pipes-pipes/smithy-model/com-amazonaws-pipes-pipes.json) models `TagKey` as string with `@length(min: 1, max: 128)`; `TagResource.tags` targets `TagMap` (key -> TagKey) and `UntagResource.tagKeys` targets `TagKeyList` (member -> TagKey). The model's declared error for both operations is `ValidationException` (client, httpError 400), but the recorded behavior shows the Pipes frontend rejects an over-long tag key ahead of the modeled surface with error code `BadRequestException` at HTTP 400, and its `Error.Message` is the literal string:

  {"message": "1 validation error detected: Value '<rendered-value>' at '<location>' failed to satisfy constraint: <constraint-clause>: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}

That whole JSON object — braces, the `message` key, the quoting, and the backslash-escaped single quotes around the rendered value — is the fixed text of the message. The variable parts come from the request: `<rendered-value>` is the offending input rendered in its container's shape (for a map input, `{key=value}`; for a list input, `[key]`), `<location>` is the service-side input member name (`addedTags` for TagResource, `removedTagKeys` for UntagResource), `<constraint-clause>` is `Map keys must satisfy constraint` for the map-valued input and `Member must satisfy constraint` for the list-valued input, and `1` is the count of violating entries. The two bracketed length clauses are fixed text derived from the TagKey bound (128 / 1). Recorded behavior only for the BadRequestException code and the JSON envelope; the length bound itself is modeled.

Emulator: returns code `BadRequestException` (correct) but the message is the inner sentence with the envelope stripped. For TagResource the emulator answered `1 validation error detected: Value '{<key>=v}' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]`, and for UntagResource `1 validation error detected: Value '[<key>]' at 'removedTagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]`. In both cases the inner sentence — including the location name, the constraint clause and the length bounds — is already correct; only the surrounding `{"message": "..."}` JSON-object wrapper and its escaping are missing.

Why: a client that reads `Error.Message` to surface or parse the rejection sees a different payload than AWS sends. Callers and SDK middlewares that JSON-parse this message (the envelope is a documented-by-behavior JSON object for this error class in Pipes) fail to parse it at all against the emulator, and any client that string-matches or re-serializes the message diverges. Because the status and code are right, the divergence is invisible until the message is consumed, so error-handling paths validated against the emulator break on real AWS.

Fix: the serializer for the pre-model tagging validation rejection in the Pipes service — the component that builds the `BadRequestException` body for the TagResource/UntagResource tag-key length check. It must wrap the already-correct validation sentence in the JSON-object envelope under a `message` key (with the inner single quotes escaped as AWS escapes them) rather than emitting the sentence as the message directly. The inner sentence construction needs no change.

Traces: pipes.tag-resource-invalid-key-validation-rejected (assertion at check_pipes_tag_resource_invalid_key_validation_rejected.py line 31, `unexpected TagResource message`) and pipes.untag-resource-malformed-key-validation-rejected (assertion at check_pipes_untag_resource_malformed_key_validation_rejected.py line 33, `unexpected UntagResource message`). Note: the open issue 20261122T181839Z-pipes-empty-body-tagging-responses-omit-the-content.md also touches the tagging operations, but it concerns a missing Content-Length header on empty-body success responses and does not cover this error-message envelope.

## Evidence
Check pipes.tag-resource-invalid-key-validation-rejected — TagResource(resourceArn=<pipe arn>, tags={<201-char key>: "v"}):
  Expected Error.Code: BadRequestException (matched)
  Expected Error.Message: {"message": "1 validation error detected: Value \'{<key>=v}\' at \'addedTags\' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}
  Actual   Error.Message: 1 validation error detected: Value '{<key>=v}' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]
  -> AssertionError: unexpected TagResource message (JSON `{"message": ...}` envelope absent)

Check pipes.untag-resource-malformed-key-validation-rejected — UntagResource(resourceArn=<pipe arn>, tagKeys=[<201-char key>]):
  Expected Error.Code: BadRequestException (matched)
  Expected Error.Message: {"message": "1 validation error detected: Value \'[<key>]\' at \'removedTagKeys\' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}
  Actual   Error.Message: 1 validation error detected: Value '[<key>]' at 'removedTagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]
  -> AssertionError: unexpected UntagResource message (same missing envelope)

In both checks the effect-absence and positive-control assertions were never reached because the message assertion precedes them; the emulator did correctly refuse the call and did correctly classify it as BadRequestException.

Model grounding: TagKey = string @length(min 1, max 128); TagMap key -> TagKey; TagKeyList member -> TagKey; TagResource POST /tags/{resourceArn}, UntagResource DELETE /tags/{resourceArn}; both declare ValidationException (400) — AWS's recorded refusal uses BadRequestException with the JSON-object message.

## Steps to Reproduce
1. Create an SQS source queue and an SQS target queue, and an IAM role trusted by pipes.amazonaws.com with sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes/SendMessage.
2. CreatePipe with Source=<source queue arn>, SourceParameters={SqsQueueParameters:{BatchSize:1}}, Target=<target queue arn>, RoleArn=<role arn>, DesiredState=STOPPED; wait for CurrentState=STOPPED and keep the returned Arn.
3. Call TagResource(resourceArn=<pipe arn>, tags={"k"*200: "v"}). Observe the ClientError: Error.Code is BadRequestException as AWS returns, but Error.Message is the bare validation sentence rather than the JSON object literal `{"message": "<sentence>"}` AWS returns.
4. Call UntagResource(resourceArn=<pipe arn>, tagKeys=["k"*200]). Observe the same divergence: correct BadRequestException code, message missing the `{"message": ...}` envelope.
5. Replay checks pipes.tag-resource-invalid-key-validation-rejected and pipes.untag-resource-malformed-key-validation-rejected to confirm.
