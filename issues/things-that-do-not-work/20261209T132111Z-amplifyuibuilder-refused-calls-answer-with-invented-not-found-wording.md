Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-form-listing-and-tags
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-form-listing-and-tags amplifyuibuilder-form-create-list-export
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|UntagResource|4xx->4xx|$.message
Issue-Key: amplifyuibuilder|UntagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: amplifyuibuilder|CreateForm|4xx->4xx|$.errors.fields.formToCreate.formActionType
Issue-Commit: 705d5fe561c2f06521cffa74ee4daa096a6ecf9b

# Refused calls answer with invented not-found wording and omit the wire's error discriminator and field errors

> _Note: this issue was identified against the code base at commit `705d5fe561c2f06521cffa74ee4daa096a6ecf9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UntagResource

## Description
This bundle carries TWO causes that share one fault: the emulator's refusal responses are not shaped like the recorded ones - the error-type discriminator header is deliberately suppressed, the not-found message is an invented literal, and the 400 validation body carries none of the per-member detail the recording carries. Both must be closed before this issue is submitted.

Cause 1 of 2 - the 404 of a tagging call on a resource that no longer exists carries the wrong message and no x-amzn-errortype header.
AWS: the model declares ResourceNotFoundException with httpError 404 and a `message` member, documented "The requested resource does not exist, or access was denied." (smithy_query query=shape shape=ResourceNotFoundException); it states no message text, so the text is recorded behavior: the message is the FIXED sentence "Resource was not found" - all fixed text, interpolating nothing from the request (no ARN, no app id, no resource id) - and the response carries an `x-amzn-errortype` header (the fixture asserts its presence, not its value; AWS sets it to the modelled error's shape name, i.e. ResourceNotFoundException).
Emulator: answers 404 with message "The item specified was not found" and NO x-amzn-errortype header. The literal is crate::state::ITEM_NOT_FOUND_MESSAGE (src/state.rs:2545) and the header suppression is deliberate: src/state.rs:2527-2538 states "AmplifyUIBuilder answers a refused resource call with NO error-type discriminator (see `crate::service::untyped_errors`): no `x-amzn-errortype` header and no `__type` / `code` / `Code` member", a claim the recording contradicts.
Why: an AWS SDK maps a REST-JSON refusal onto its modelled exception through x-amzn-errortype; without it every refusal of this service degrades to a generic error, so a client's `catch ResourceNotFoundException` / idempotent-delete branch never fires, and a client matching on message text sees wording AWS never emits. The same invented family covers the sibling literals in that section ("Unable to find item to delete", "Item name already exists", "The item requests does not belong to that app or environment"), which should be revisited with it.
Fix: the service-wide error serializer (crate::service::untyped_errors, which strips the discriminator) and the refusal message constants in src/state.rs that the tagging and resource handlers raise.
Traces: amplifyuibuilder-form-listing-and-tags#task#10.

Cause 2 of 2 - the 400 for an invalid CreateForm payload carries no per-member `errors` detail.
AWS: the model declares InvalidParameterException (httpError 400, `message`) and FormActionType as an enum of create|update, so the model states only the status and class; the recorded 400 body additionally carries an `errors.fields` object keyed by the offending INPUT MEMBER PATH - here `formToCreate.formActionType`, the member the request got wrong - with the recorded entry carrying no value.
Emulator: answers 400 with a body holding only `message`; the path $.errors.fields.formToCreate.formActionType does not exist in the response at all.
Why: a client (and the Amplify console) reads errors.fields to tell the user WHICH input member was rejected; against the emulator there is no machine-readable member path, only prose, so field-level validation reporting silently disappears.
Fix: the CreateForm validation refusal path and the error serializer that renders it - the 400 body must carry the `errors.fields` member-path object beside `message`, keyed by the input member the request got wrong.
Traces: amplifyuibuilder-form-create-list-export#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1, verdict mismatch:

- UntagResource, amplifyuibuilder-form-listing-and-tags#task#10, status matched 404 -> 404: "$.message: value_mismatch (expected 'Resource was not found', got 'The item specified was not found')" and "$headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)".
- CreateForm, amplifyuibuilder-form-create-list-export#task#6, status matched 400 -> 400: "$.errors.fields.formToCreate.formActionType: missing" - the recorded body has that member path, the emulator's body has no `errors` member.

Code evidence: src/state.rs:2527-2545 (the untyped-error decision and `pub const ITEM_NOT_FOUND_MESSAGE: &str = "The item specified was not found";`), src/state.rs:2546-2569 (the sibling invented literals), crate::service::untyped_errors. Model evidence: smithy_query query=shape shape=ResourceNotFoundException,InvalidParameterException,FormActionType - 404/400 classes with a `message` member and no text, FormActionType = [create, update].

## Steps to Reproduce
1. Create a form, delete it, then call DELETE /tags/{resourceArn}?tagKeys=... against that form's ARN -> emulator 404 with {"message":"The item specified was not found"} and no x-amzn-errortype header; recorded 404 with {"message":"Resource was not found"} and the x-amzn-errortype header set.
2. POST /app/{appId}/environment/{env}/forms with a formToCreate whose formActionType is not create|update -> emulator 400 with only `message`; recorded 400 also carries errors.fields.formToCreate.formActionType.
Replay fixtures amplifyuibuilder-form-listing-and-tags and amplifyuibuilder-form-create-list-export.
