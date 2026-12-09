Issue-Source: trace-sweep-divergence
Issue-Trace: polly-unknown-voice-arn-tagging-refused
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: polly-unknown-voice-arn-tagging-refused
Issue-Shape-Id: com.amazonaws.polly#Parrot_v1
Issue-Key: polly|TagResource|4xx->4xx|$.fields
Issue-Key: polly|TagResource|4xx->4xx|$.message
Issue-Key: polly|TagResource|4xx->4xx|$.reason
Issue-Key: polly|TagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: polly|TagResource|4xx->4xx|status
Issue-Key: polly|ListTagsForResource|4xx->4xx|$.fields
Issue-Key: polly|ListTagsForResource|4xx->4xx|$.message
Issue-Key: polly|ListTagsForResource|4xx->4xx|$.reason
Issue-Key: polly|ListTagsForResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: polly|ListTagsForResource|4xx->4xx|status
Issue-Key: polly|UntagResource|4xx->4xx|$.fields
Issue-Key: polly|UntagResource|4xx->4xx|$.message
Issue-Key: polly|UntagResource|4xx->4xx|$.reason
Issue-Key: polly|UntagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: polly|UntagResource|4xx->4xx|status
Issue-Commit: ae4cf013b972e56d09d6ce5d20f2d54091f00478

# Polly tagging APIs misclassify an invalid ResourceArn as ResourceNotFound and return the wrong not-found message (4 causes)

> _Note: this issue was identified against the code base at commit `ae4cf013b972e56d09d6ce5d20f2d54091f00478`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
The Polly resource-tagging operations (TagResource, ListTagsForResource, UntagResource) do not validate the SYNTAX of the ResourceArn input member before resolving it against state: every unusable ARN is reported as a missing resource. On top of that, the ResourceNotFoundException the emulator does raise carries the exception's generic documentation sentence as its message instead of the per-resource message AWS words for a lookup miss. Four causes, all in the same tagging path.

Cause 1 of 4 - TagResource with a syntactically invalid ResourceArn (fixture polly-unknown-voice-arn-tagging-refused, step task#2).
AWS: Smithy: TagResource.ResourceArn -> AmazonResourceName (string, @length min 1 max 1011), @required; TagResource errors include ValidationException (client, httpError 400) and ResourceNotFoundException (client, httpError 404). ValidationException's members are message (@required), reason (@required, enum ValidationExceptionReason with value fieldValidationFailed) and fields (list of ValidationExceptionField {name, message}). A ResourceArn that is not a parseable ARN fails input validation, so AWS answers HTTP 400 with error type ValidationException, reason "fieldValidationFailed", fields naming the offending member, and the standard validation message. Message template: the fixed text is "<N> validation error(s) detected: Invalid <Member> parameter" followed by a blank line and then "<Member>: <field message>"; the variable parts are the error count, the input member name (here ResourceArn) and the per-field reason (here the fixed field text "Invalid ARN format."). In the recording that renders as "1 validation error detected: Invalid ResourceArn parameter\n\nResourceArn: Invalid ARN format." and the per-field entry is {"name": "ResourceArn", "message": "Invalid ARN format."}.
Emulator: answers HTTP 404 with x-amzn-errortype "ResourceNotFoundException:http://polly.amazonaws.com/doc/v1", message "Amazon Polly can't find the specified resource. Verify that the resource exists in the Amazon Web Services account and Region of the request and that its ARN or ID is spelled correctly, and then try again.", and no $.reason and no $.fields at all.
Why: a client cannot distinguish a malformed request it must fix from a resource that genuinely does not exist. 400-vs-404 drives retry and error-mapping logic in every AWS SDK, and SDK consumers that read ValidationException.fields/reason to point a user at the bad parameter get nothing.
Fix: ResourceArn syntax validation in the TagResource handler's input validation (shared ARN parsing for the tagging operations), plus the error serializer so the ValidationException shape (message + reason + fields) is emitted rather than ResourceNotFoundException.

Cause 2 of 4 - ListTagsForResource with a syntactically invalid ResourceArn (fixture polly-unknown-voice-arn-tagging-refused, step task#3).
AWS: Smithy: ListTagsForResource GET /v1/listTagsForResource, ResourceArn bound @httpQuery("arn"), @required, AmazonResourceName @length 1..1011; errors include ValidationException (400) and ResourceNotFoundException (404). Same validation-first contract and same message template as Cause 1, with the member name ResourceArn.
Emulator: HTTP 404 ResourceNotFoundException with the generic "Amazon Polly can't find the specified resource..." sentence; $.reason and $.fields absent.
Why: same as Cause 1 - an unparseable query-string ARN is a client request defect surfaced as a nonexistent resource, so callers retry a request that can never succeed instead of correcting the parameter.
Fix: the ListTagsForResource handler's input validation (validate the httpQuery-bound ResourceArn before state lookup) and the error serializer.

Cause 3 of 4 - UntagResource with a syntactically invalid ResourceArn (fixture polly-unknown-voice-arn-tagging-refused, step task#4).
AWS: Smithy: UntagResource.ResourceArn @required AmazonResourceName @length 1..1011; errors include ValidationException (400) and ResourceNotFoundException (404). Same validation-first contract and message template as Cause 1.
Emulator: HTTP 404 ResourceNotFoundException with the generic sentence; $.reason and $.fields absent.
Why: same as Cause 1.
Fix: the UntagResource handler's input validation and the error serializer.

Cause 4 of 4 - ResourceNotFoundException message text for a well-formed ARN naming a resource that does not exist (fixture polly-unknown-voice-arn-tagging-refused, step task#5: TagResource on a syntactically valid lexicon ARN with no such lexicon).
AWS: Smithy: ResourceNotFoundException (client, httpError 404) with required members message, resourceId and resourceType. The status 404 is correct here; the message is not the shape's documentation sentence. Recorded behavior shows AWS words a lookup miss as "Resource <arn> does not exist": the fixed text is "Resource " ... " does not exist" and the single variable part is the ResourceArn taken verbatim from the request (in the recording the lexicon ARN the request passed). The generic "Amazon Polly can't find the specified resource. Verify that..." wording is the exception's doc string, not the wire message for this case.
Emulator: HTTP 404 (correct) but message is the generic "Amazon Polly can't find the specified resource. Verify that the resource exists in the Amazon Web Services account and Region of the request and that its ARN or ID is spelled correctly, and then try again." for every miss, so the message never names which resource was missing.
Why: the error message is a requirement, and callers and operators rely on it to identify the resource that was not found; a constant sentence hides which ARN failed and breaks message-matching assertions.
Fix: the not-found error construction in the tagging handlers / Polly error-message templates - build the message from the request's ResourceArn instead of emitting the exception's doc text.

Note: the open issue "Implement polly StartSpeechSynthesisTask: unimplemented scaffold stub" and the SynthesizeSpeech output-stream issue cover unrelated operations; no open issue carries these tagging steps' replay keys.

## Evidence
Replay of fixture polly-unknown-voice-arn-tagging-refused (trace set simparity-wire-aws-v1), 4 mismatched steps:

Step task#2 TagResource (invalid ARN):
  status: expected 400, got 404
  $.message: expected '1 validation error detected: Invalid ResourceArn parameter\n\nResourceArn: Invalid ARN format.'
               got "Amazon Polly can't find the specified resource. Verify that the resource exists in the Amazon Web Services account and Region of the request and that its ARN or ID is spelled correctly, and then try again."
  $.reason: expected 'fieldValidationFailed', got None (member missing)
  $.fields: expected [{'name': 'ResourceArn', 'message': 'Invalid ARN format.'}], got None (member missing)
  $headers.x-amzn-errortype: got 'ResourceNotFoundException:http://polly.amazonaws.com/doc/v1' (expected the ValidationException type)

Step task#3 ListTagsForResource (invalid ARN): identical divergence set - status expected 400, got 404; same message/reason/fields divergence; errortype ResourceNotFoundException.

Step task#4 UntagResource (invalid ARN): identical divergence set - status expected 400, got 404; same message/reason/fields divergence; errortype ResourceNotFoundException.

Step task#5 TagResource (valid ARN, absent lexicon):
  status 404 matches.
  $.message: expected 'Resource <lexicon-arn-from-request> does not exist' (recording: 'Resource arn:aws:polly:us-west-2:000000000000:lexicon/sim2real9f647e250831 does not exist')
               got "Amazon Polly can't find the specified resource. Verify that the resource exists in the Amazon Web Services account and Region of the request and that its ARN or ID is spelled correctly, and then try again."

Model evidence (services/service-com-amazonaws-polly-parrot-v1/smithy-model/com-amazonaws-polly-parrot-v1.json): TagResource/UntagResource/ListTagsForResource each list ValidationException (httpError 400) and ResourceNotFoundException (httpError 404); ValidationException requires message + reason (enum including 'fieldValidationFailed') and carries fields: list<ValidationExceptionField{name,message}>; ResourceArn targets AmazonResourceName (@length 1..1011).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture polly-unknown-voice-arn-tagging-refused from trace set simparity-wire-aws-v1.
2. Cause 1 (step task#2): POST /v1/tagResource with a ResourceArn that is not a parseable ARN and a non-empty Tags map. Expect HTTP 400, x-amzn-errortype ValidationException, body {message: '1 validation error detected: Invalid ResourceArn parameter\n\nResourceArn: Invalid ARN format.', reason: 'fieldValidationFailed', fields: [{name: 'ResourceArn', message: 'Invalid ARN format.'}]}. Observe HTTP 404 ResourceNotFoundException with the generic not-found sentence and no reason/fields.
3. Cause 2 (step task#3): GET /v1/listTagsForResource?arn=<same invalid ARN>. Same expectation, same 404 observed.
4. Cause 3 (step task#4): POST /v1/untagResource with the same invalid ResourceArn and a TagKeys list. Same expectation, same 404 observed.
5. Cause 4 (step task#5): POST /v1/tagResource with a syntactically VALID lexicon ARN for a lexicon that was never created. Expect HTTP 404 with message 'Resource <that ARN> does not exist'. Observe HTTP 404 with the generic "Amazon Polly can't find the specified resource..." sentence, which never names the ARN from the request.
