Issue-Source: trace-sweep-divergence
Issue-Trace: comprehendmedical-infer-rxnorm-text-value-forms
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: comprehendmedical-infer-rxnorm-text-value-forms
Issue-Shape-Id: com.amazonaws.comprehendmedical#ComprehendMedical_20181030
Issue-Key: comprehendmedical|InferRxNorm|4xx->4xx|$.__type
Issue-Key: comprehendmedical|InferRxNorm|4xx->4xx|$.message
Issue-Key: comprehendmedical|InferRxNorm|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.comprehendmedical#ComprehendMedical_20181030
Issue-Trace-Services: com.amazonaws.comprehendmedical#ComprehendMedical_20181030
Issue-Commit: 802a735f9ea5356795610566be8cc80e3c5cc5c4

# comprehendmedical InferRxNorm input-refusal error classes diverge: framework ValidationException and SerializationException answered as modeled InvalidRequestException (3 causes)

> _Note: this issue was identified against the code base at commit `802a735f9ea5356795610566be8cc80e3c5cc5c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InferRxNorm

## Description
ComprehendMedical's `InferRxNorm` front door decides every malformed-input refusal inside the operation handler and dresses it in the service's own modeled `InvalidRequestException`. AWS decides these refusals in the awsJson1_1 request pipeline IN FRONT of the handler, and answers two distinct FRAMEWORK error classes there: `ValidationException` for a constraint violation on a readable value, and `SerializationException` for a value whose JSON type cannot be coerced to the modeled shape. All three replayed refusals of this fixture come back with the wrong `__type`, and two also come back with wrong message text. The HTTP status (400) is right in every case; only the classification and the wording diverge. One defect — the operation's input-validation/deserialization layer sits inside the handler instead of in the protocol front door — expressed three times, so it is filed as one issue with three causes.

No open issue covers this. The open `20261226T232704Z-comprehendmedical-infer-ontology-linking-returns-fabricated-entities-instead.md` owns the three 200-vs-200 `Entities` body mismatches of the Infer* family (the replay reported those clusters as owned by it) and says nothing about refusal classification; `20261022T000000Z-stub-text-inference-...` describes these operations as 501 stubs. Neither names this fixture or these steps.

Cause 1 of 3: a constraint-violating Text is refused as InvalidRequestException instead of ValidationException (fixture `comprehendmedical-infer-rxnorm-text-value-forms`, step `task#2`).
  AWS: Smithy (com.amazonaws.comprehendmedical, InferRxNorm) — input member `Text` targets `OntologyLinkingBoundedLengthString`, @required, @length min 1 max 10000. A value that is present and readable as a string but violates that bound never reaches the operation, so none of the operation's six modeled errors (`InternalServerException`, `InvalidEncodingException`, `InvalidRequestException`, `ServiceUnavailableException`, `TextSizeLimitExceededException`, `TooManyRequestsException`) applies: AWS answers HTTP 400 with the awsJson1_1 framework class `ValidationException` and the standard constraint sentence. Its fixed text is the template `N validation error detected: Value '<value>' at '<memberName>' failed to satisfy constraint: <constraint clause>`; the variable parts are the error count, the rejected value as submitted, the lowerCamel member path (`text`) and the clause naming the violated constraint. The recorded response for this step carries exactly that message — the replay reports NO `$.message` divergence for it, only `$.__type` — so the emulator already composes AWS's sentence and only mis-labels the envelope.
  Emulator: HTTP 400 with `$.__type` = `InvalidRequestException` where the recording has `ValidationException`. `InvalidRequestException` is a MODELED ComprehendMedical error documented as "The request that you made is invalid" and reserved for semantically invalid requests the operation itself rejects; it is not the class AWS uses for an input-shape constraint violation.
  Why: an SDK dispatches on `__type`. A client with a `catch ValidationException` arm (the class the SDK generates for protocol-level input validation) never matches, so the refusal falls through to a generic-error path or is retried as if it were the service's own semantic rejection — and code that treats `InvalidRequestException` as retryable or as "this document is not analyzable" draws the wrong conclusion about a request that is simply malformed.
  Fix: the InferRxNorm input-validation component — the @length/@required check on `Text` must run in the awsJson1_1 request pipeline ahead of the handler and raise the framework `ValidationException` class, not the handler's modeled `InvalidRequestException`.
  Traces: comprehendmedical-infer-rxnorm-text-value-forms#task#2.

Cause 2 of 3: a null Text is refused as InvalidRequestException, and the message injects a `null` token AWS omits (fixture `comprehendmedical-infer-rxnorm-text-value-forms`, step `task#3`).
  AWS: Smithy — `InferRxNormRequest$Text` is @required, so a body carrying `"Text": null` (or omitting it) is refused by the protocol layer with HTTP 400 `ValidationException`. For a member that has NO readable value, AWS's constraint sentence omits the value clause entirely: `1 validation error detected: Value at 'text' failed to satisfy constraint: Member must not be null`. Fixed text is everything but the error count and the member path; there is no rejected-value token, because a null member has no value to echo. (Recorded behavior confirms the form: the recorded body for this step is exactly that sentence.)
  Emulator: HTTP 400 with `$.__type` = `InvalidRequestException` (expected `ValidationException`) AND `$.message` = `1 validation error detected: Value null at 'text' failed to satisfy constraint: Member must not be null` — it splices the literal token `null` into the value slot (`Value null at 'text'`) where AWS renders `Value at 'text'`. So this cause is the Cause-1 misclassification plus a second, independent defect in how the null case is rendered: the null-member branch must suppress the value clause rather than stringify the absent value.
  Why: on top of the dispatch failure of Cause 1, a client or test that asserts on the refusal sentence — AWS's constraint messages are stable, documented text that conformance suites and user-facing error surfaces both pin — sees a sentence the service never emits, so a fixture recorded against AWS and replayed here fails on text even once the class is corrected.
  Fix: the same InferRxNorm input-validation component, specifically its constraint-message formatter: the required/not-null branch must emit the no-value form of the sentence (`Value at '<member>'`), while the constrained-value branch keeps the echoed value (`Value '<value>' at '<member>'`).
  Traces: comprehendmedical-infer-rxnorm-text-value-forms#task#3.

Cause 3 of 3: a Text sent as a JSON number is refused as ValidationException with emulator-authored text instead of SerializationException with AWS's coercion message (fixture `comprehendmedical-infer-rxnorm-text-value-forms`, step `task#4`).
  AWS: Smithy — `Text` targets a string shape. A body whose `Text` is a JSON NUMBER cannot be deserialized into that shape at all, so the request never reaches constraint validation: AWS answers HTTP 400 with the awsJson1_1 framework class `SerializationException`, whose payload key is capital-`Message` (not the lowercase `message` of `ValidationException`). The message is the coercion sentence `NUMBER_VALUE can not be converted to a String`; its fixed text is the whole sentence apart from the leading token, which names the JSON type actually received (here `NUMBER_VALUE`) and the target type (`String`) taken from the modeled shape. Recorded behavior: the fixture's recorded response is exactly `{"__type": "SerializationException", "Message": "NUMBER_VALUE can not be converted to a String"}` with status 400.
  Emulator: HTTP 400 with `$.__type` = `ValidationException` (expected `SerializationException`) and `$.Message` = `expected string, got number` (expected `NUMBER_VALUE can not be converted to a String`) — emulator-authored prose in neither AWS's vocabulary (`NUMBER_VALUE`, `String`) nor its grammar. Note the emulator does populate the capital-`Message` key, so the body shape is right and only the class and the sentence are wrong: the codec detects the type mismatch but routes it to the constraint-validation error path instead of the deserialization error path.
  Why: deserialization failures and constraint failures are different contracts — `SerializationException` means "this body is not decodable", is never retryable and is not a per-member validation report, while `ValidationException` carries a member path a client can surface to a user. A client that classifies by `__type` mislabels an undecodable body as a field-level validation problem, and a client that parses the message for the offending member path finds none.
  Fix: the InferRxNorm request deserializer (the awsJson1_1 codec's JSON-type-to-shape coercion step) — a value whose JSON type contradicts the modeled shape must raise the framework `SerializationException` with AWS's `<JSON_TYPE> can not be converted to a <SmithyTargetType>` sentence, before the validation layer of Causes 1 and 2 ever runs.
  Traces: comprehendmedical-infer-rxnorm-text-value-forms#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up true, `/__admin/health` answered 200 and the data listener accepts; 36 steps, 28 passed, 8 mismatched, 6 divergence clusters, score 77.8%). Three of the six clusters are reported `owned_by` `20261226T232704Z-comprehendmedical-infer-ontology-linking-returns-fabricated-entities-instead.md` and are skipped. The three below carry empty `stub_path` and empty `owned_by`; all are service `comprehendmedical`, operation `InferRxNorm`, verdict `mismatch`, expected 400 / actual 400, all on fixture `comprehendmedical-infer-rxnorm-text-value-forms`.

Cause 1 — step `task#2`, divergence_key `service=comprehendmedical|InferRxNorm|status=400->400|keys=$.__type`:
  $.__type: value_mismatch (expected 'ValidationException', got 'InvalidRequestException').
  No `$.message` divergence — the refusal sentence already matches the recording; only the error class is wrong.

Cause 2 — step `task#3`, divergence_key `service=comprehendmedical|InferRxNorm|status=400->400|keys=$.__type,$.message`:
  $.__type: value_mismatch (expected 'ValidationException', got 'InvalidRequestException').
  $.message: value_mismatch (expected "1 validation error detected: Value at 'text' failed to satisfy constraint: Member must not be null", got "1 validation error detected: Value null at 'text' failed to satisfy constraint: Member must not be null") — the emulator adds the token `null` into the value slot that AWS leaves empty for an absent member.

Cause 3 — step `task#4`, divergence_key `service=comprehendmedical|InferRxNorm|status=400->400|keys=$.Message,$.__type`:
  $.__type: value_mismatch (expected 'SerializationException', got 'ValidationException').
  $.Message: value_mismatch (expected 'NUMBER_VALUE can not be converted to a String', got 'expected string, got number').

Model evidence (smithy_query on services/service-com-amazonaws-comprehendmedical-comprehendmedical-20181030/smithy-model/com-amazonaws-comprehendmedical-comprehendmedical-20181030.json):
  InferRxNorm input `Text` -> `OntologyLinkingBoundedLengthString`, required, @length {min 1, max 10000}.
  InferRxNorm errors: InternalServerException(500), InvalidEncodingException(400), InvalidRequestException(400), ServiceUnavailableException(503), TextSizeLimitExceededException(400), TooManyRequestsException(429) — `ValidationException` and `SerializationException` are NOT among them, confirming they are protocol-framework classes raised ahead of the operation rather than modeled operation errors.
  InvalidRequestException: structure, client error, httpError 400, member `Message`, doc "The request that you made is invalid. Check your request to determine why it's invalid and then retry the request."

## Steps to Reproduce
1. Boot the emulator from this checkout and point an awsJson1_1 `comprehendmedical` client (AWS SDK/CLI, or raw POST with `X-Amz-Target: ComprehendMedical_20181030.InferRxNorm`) at its data listener.
2. Cause 1 — replay fixture `comprehendmedical-infer-rxnorm-text-value-forms`, step `task#2`: send an InferRxNorm body whose `Text` is present and a string but violates the shape's @length bound (the fixture's constraint-violating form). Observe HTTP 400 with `"__type": "InvalidRequestException"`; the recorded AWS response has `"__type": "ValidationException"` with the identical constraint sentence.
3. Cause 2 — step `task#3`: send `{"Text": null}`. Observe HTTP 400 with `"__type": "InvalidRequestException"` and `"message": "1 validation error detected: Value null at 'text' failed to satisfy constraint: Member must not be null"`; AWS returns `"__type": "ValidationException"` with `"message": "1 validation error detected: Value at 'text' failed to satisfy constraint: Member must not be null"` — no `null` token in the value slot.
4. Cause 3 — step `task#4`: send a body whose `Text` is a JSON number, e.g. `{"Text": 12345}`. Observe HTTP 400 with `"__type": "ValidationException"` and `"Message": "expected string, got number"`; AWS returns `"__type": "SerializationException"` with `"Message": "NUMBER_VALUE can not be converted to a String"`.
5. Diff each response body against the fixture's recorded response; the replay reports the three clusters above with verdict `mismatch`, expected 400 / actual 400, no stub_path and no owned_by.
