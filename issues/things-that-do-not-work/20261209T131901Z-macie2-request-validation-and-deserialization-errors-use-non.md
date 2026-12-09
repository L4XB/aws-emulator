Issue-Source: trace-sweep-divergence
Issue-Trace: macie2-classification-scope-and-identifier-lookup-validation
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: macie2-classification-scope-and-identifier-lookup-validation macie2-search-resources-request-validation macie2-tagging-request-validation
Issue-Shape-Id: com.amazonaws.macie2#Macie2
Issue-Key: macie2|BatchGetCustomDataIdentifiers|4xx->4xx|$.Message
Issue-Key: macie2|BatchGetCustomDataIdentifiers|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: macie2|SearchResources|4xx->4xx|$.message
Issue-Key: macie2|SearchResources|4xx->4xx|$.Message
Issue-Key: macie2|SearchResources|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: macie2|TagResource|4xx->4xx|$.message
Issue-Commit: a9aaa599477d712c6ec84b47c744d552d0037c19

# macie2 request validation and deserialization errors use non-AWS message wording

> _Note: this issue was identified against the code base at commit `a9aaa599477d712c6ec84b47c744d552d0037c19`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchResources

## Description
FOUR causes, all in macie2's shared pre-handler request pipeline (deserialize -> validate -> handle). Every one returns the right HTTP status (400) but a body message that is not the message AWS produces for that error class, so a client that reads or matches on the message text sees something AWS never sends. All four are message-fidelity defects in the shared deserializer/validator, NOT in any operation handler (the handlers are never reached: `services/service-com-amazonaws-macie2-macie2/src/ops/search_resources.rs` notes that modeled constraints are refused BEFORE `handle` runs).

Cause 1 of 4: BatchGetCustomDataIdentifiers, wrong-JSON-type body member reports a parser-internal message (fixture macie2-classification-scope-and-identifier-lookup-validation, step task#2).
  AWS: Smithy: BatchGetCustomDataIdentifiers POST /custom-data-identifiers/get, input member `ids` targets `__listOf__string` (jsonName `ids`); modeled error ValidationException (HTTP 400, member `message`). The model does not fix the coercion-failure wording, so: recorded behavior only - when `ids` carries a JSON string where a list is modeled, the recorded response is HTTP 400 whose body member `Message` (capital M, i.e. the coercion-layer envelope, not the modeled lowercase `message`) is exactly `Expected list or null`, and whose `x-amzn-errortype` header does NOT have the shape `ValidationException`. The fixed text of that message is `Expected list or null`; it names the expected JSON type for the member and has no request-derived variable part.
  Emulator: HTTP 400 with `$.Message` = `expected array start, got string` and header `x-amzn-errortype: ValidationException`.
  Why: a client (or an SDK error-matcher) keyed on AWS's coercion message or on the absence of a ValidationException error type classifies this response differently than against AWS - the body is a parser-internal diagnostic (`expected array start, got string`) that no AWS API emits, and the error type header mislabels a deserialization failure as a modeled ValidationException.
  Fix: the shared request deserializer's type-coercion error path and the error-envelope serializer that stamps `x-amzn-errortype` - the body-shape coercion failure must render AWS's `Expected list or null` form and must not be reclassified as the modeled ValidationException.
  Traces: macie2-classification-scope-and-identifier-lookup-validation#task#2.

Cause 2 of 4: SearchResources, the enum value set in the constraint message is listed in the wrong order (fixture macie2-search-resources-request-validation, steps task#1 and task#2).
  AWS: Smithy: SearchResources.sortCriteria -> SearchResourcesSortCriteria.attributeName targets enum SearchResourcesSortAttributeName; the model declares its values ACCOUNT_ID, RESOURCE_NAME, S3_CLASSIFIABLE_OBJECT_COUNT, S3_CLASSIFIABLE_SIZE_IN_BYTES; modeled error ValidationException (400). Recorded behavior only for the ORDER the service enumerates them in the message: AWS answers 400 with body member `message` = `1 validation error detected: Value '<value>' at '<path>' failed to satisfy constraint: Member must satisfy enum value set: [S3_CLASSIFIABLE_OBJECT_COUNT, ACCOUNT_ID, RESOURCE_NAME, S3_CLASSIFIABLE_SIZE_IN_BYTES]`. Fixed text: `1 validation error detected: Value '` ... `' at '` ... `' failed to satisfy constraint: Member must satisfy enum value set: [...]` and the bracketed set with its service-side ordering; variable parts taken from the request: the rejected value and the member path (`sortCriteria.attributeName` in these steps).
  Emulator: same status and same template, but the set is emitted in sorted/model-declaration order: `... enum value set: [ACCOUNT_ID, RESOURCE_NAME, S3_CLASSIFIABLE_OBJECT_COUNT, S3_CLASSIFIABLE_SIZE_IN_BYTES]`.
  Why: the bracketed set is fixed text of the message, so a client asserting on or diffing the validation message against AWS never matches; tests and golden files recorded against AWS fail against the emulator even though the rejection itself is right.
  Fix: the shared enum-constraint validator's message rendering - the valid-value list must be emitted in the service's own enumeration order rather than re-sorted.
  Traces: macie2-search-resources-request-validation#task#1 (cluster also covers #task#2).

Cause 3 of 4: SearchResources, non-numeric value for an integer member reports a parser-internal message (fixture macie2-search-resources-request-validation, step task#3).
  AWS: Smithy: SearchResources.maxResults targets `__integer` (jsonName `maxResults`); modeled error ValidationException (400). Wording is recorded behavior only: a string where an integer is modeled yields HTTP 400 whose `Message` member is `<value> can not be converted to an Integer` - fixed text ` can not be converted to an Integer`, with the offending literal from the request as the leading variable part (the recording's request carried the literal `STRING_VALUE`). The recorded response's `x-amzn-errortype` does not have the shape `ValidationException`.
  Emulator: HTTP 400 with `$.Message` = `expected number, got string` and header `x-amzn-errortype: ValidationException`.
  Why: same class of breakage as cause 1 - the emulator substitutes its own JSON-parser diagnostic for AWS's coercion message and adds an error-type header AWS does not send here, so client error handling keyed on either diverges.
  Fix: the shared request deserializer's numeric-coercion error path plus the error-envelope serializer (same component as cause 1).
  Traces: macie2-search-resources-request-validation#task#3.

Cause 4 of 4: TagResource, a missing required body member reports the constraint-style message instead of AWS's missing-required-property message (fixture macie2-tagging-request-validation, step task#1).
  AWS: Smithy: TagResource POST /tags/{resourceArn}; `tags` targets TagMap and is `required` (clientOptional); the operation models no errors of its own, so the refusal is the service's generic 400. Recorded behavior only for the wording: AWS answers 400 with body member `message` = `[object has missing required properties (["tags"])]`. Fixed text: `[object has missing required properties ([` ... `])]`; the variable part is the list of absent required member names, quoted, taken from the request (`"tags"` here).
  Emulator: HTTP 400 with `$.message` = `1 validation error detected: Value null at 'tags' failed to satisfy constraint: Member must not be null`.
  Why: the emulator applies the enum/constraint-style validation template to a missing-member case, which AWS reports with a different message family entirely; a client that distinguishes "required member absent" from "member value invalid" by message text misclassifies the failure. Note this is the mirror image of cause 2: there the emulator must keep the constraint template and fix only its value list, here it must not use that template at all.
  Fix: the shared input validator's required-member check - a missing required body member must render AWS's missing-required-properties message rather than the per-member constraint message.
  Traces: macie2-tagging-request-validation#task#1.

Related open issue, which does NOT cover any of these: `20261101T224706Z-macie2-testcustomdataidentifier-stub.md` (TestCustomDataIdentifier scaffold stub).

## Evidence
Replay of trace set simparity-wire-aws-v1 (29 steps, 6 passed, 22 mismatched, score 20.7%), macie2:

Cause 1 - BatchGetCustomDataIdentifiers, macie2-classification-scope-and-identifier-lookup-validation#task#2: status expected 400 / actual 400; $.Message expected 'Expected list or null', actual 'expected array start, got string'; $headers.x-amzn-errortype shape_mismatch (expected '<shaped-not-asserted>', actual 'ValidationException').

Cause 2 - SearchResources, macie2-search-resources-request-validation#task#1 (+#task#2): status expected 400 / actual 400; $.message expected "1 validation error detected: Value 'BUCKET_NAME' at 'sortCriteria.attributeName' failed to satisfy constraint: Member must satisfy enum value set: [S3_CLASSIFIABLE_OBJECT_COUNT, ACCOUNT_ID, RESOURCE_NAME, S3_CLASSIFIABLE_SIZE_IN_BYTES]", actual "... enum value set: [ACCOUNT_ID, RESOURCE_NAME, S3_CLASSIFIABLE_OBJECT_COUNT, S3_CLASSIFIABLE_SIZE_IN_BYTES]" (identical but for the ordering of the bracketed set).

Cause 3 - SearchResources, macie2-search-resources-request-validation#task#3: status expected 400 / actual 400; $.Message expected 'STRING_VALUE can not be converted to an Integer', actual 'expected number, got string'; $headers.x-amzn-errortype shape_mismatch (expected '<shaped-not-asserted>', actual 'ValidationException').

Cause 4 - TagResource, macie2-tagging-request-validation#task#1: status expected 400 / actual 400; $.message expected '[object has missing required properties (["tags"])]', actual "1 validation error detected: Value null at 'tags' failed to satisfy constraint: Member must not be null".

Model evidence (services/service-com-amazonaws-macie2-macie2/smithy-model/com-amazonaws-macie2-macie2.json): BatchGetCustomDataIdentifiersRequest.ids -> __listOf__string; SearchResourcesRequest.maxResults -> __integer, SearchResourcesSortAttributeName values [ACCOUNT_ID, RESOURCE_NAME, S3_CLASSIFIABLE_OBJECT_COUNT, S3_CLASSIFIABLE_SIZE_IN_BYTES]; TagResourceRequest.tags required; ValidationException httpError 400 with member 'message'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Cause 1: POST /custom-data-identifiers/get with body {"ids": "some-string"} (a JSON string where a list is modeled). Expect 400 with body Message 'Expected list or null' and no ValidationException error-type header; observe 'expected array start, got string' with x-amzn-errortype: ValidationException. Fixture macie2-classification-scope-and-identifier-lookup-validation step task#2.
3. Cause 2: POST /datasources/search-resources with {"sortCriteria":{"attributeName":"BUCKET_NAME"}}. Compare the bracketed enum value set in the 400 message against the recorded order [S3_CLASSIFIABLE_OBJECT_COUNT, ACCOUNT_ID, RESOURCE_NAME, S3_CLASSIFIABLE_SIZE_IN_BYTES]. Fixture macie2-search-resources-request-validation steps task#1 and task#2.
4. Cause 3: POST /datasources/search-resources with a non-numeric maxResults (e.g. "STRING_VALUE"). Expect 400 Message '<literal> can not be converted to an Integer'; observe 'expected number, got string'. Fixture macie2-search-resources-request-validation step task#3.
5. Cause 4: POST /tags/{resourceArn} with a body omitting 'tags'. Expect 400 message '[object has missing required properties (["tags"])]'; observe the '1 validation error detected: ... Member must not be null' form. Fixture macie2-tagging-request-validation step task#1.
