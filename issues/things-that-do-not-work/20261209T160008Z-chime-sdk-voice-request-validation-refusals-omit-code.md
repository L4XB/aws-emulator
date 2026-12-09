Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-voice-phone-number-orders-page-size-bounds
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-voice-phone-number-orders-page-size-bounds chime-sdk-voice-phone-numbers-by-own-connector-filter chime-sdk-voice-external-systems-configuration-lifecycle
Issue-Shape-Id: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Key: chime-sdk-voice|ListPhoneNumberOrders|4xx->4xx|$.Code
Issue-Key: chime-sdk-voice|ListPhoneNumberOrders|4xx->4xx|$.RequestId
Issue-Key: chime-sdk-voice|ListPhoneNumbers|4xx->4xx|$.Code
Issue-Key: chime-sdk-voice|ListPhoneNumbers|4xx->4xx|$.RequestId
Issue-Key: chime-sdk-voice|ListPhoneNumberOrders|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: chime-sdk-voice|ListPhoneNumberOrders|4xx->4xx|$.message
Issue-Key: chime-sdk-voice|ListPhoneNumbers|4xx->4xx|$.message
Issue-Key: chime-sdk-voice|ListPhoneNumbers|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: chime-sdk-voice|PutVoiceConnectorExternalSystemsConfiguration|4xx->4xx|$.message
Issue-Commit: dc88739b64736e2bdccc32f4085b65cdca4fb9de

# chime-sdk-voice request-validation refusals omit Code/RequestId and state wrong limits

> _Note: this issue was identified against the code base at commit `dc88739b64736e2bdccc32f4085b65cdca4fb9de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPhoneNumberOrders

## Description
Four independent root causes in how this service answers a request the model's own constraints refuse. They are numbered; each must be closed before this issue is submitted. All four are on the centralized validate step (deserialize -> validate -> handle -> serialize), not in any one handler's business logic.

=== Cause 1 of 4: the 400 refusal payload omits $.Code and $.RequestId ===
AWS: Smithy: ListPhoneNumberOrders (GET /phone-number-orders) and ListPhoneNumbers (GET /phone-numbers) both model BadRequestException @httpError 400; BadRequestException's members are Code (target ErrorCode, an enum) and Message. The recording shows that a constraint violation on a query parameter is answered HTTP 400 with Code = "BadRequest" and, beyond the modelled members, a RequestId member -- RequestId is not in the model, so it is recorded behavior only: every 400 of this service carries one, and its value is a per-run identifier (shape-asserted, never compared literally). The sentence itself is the framework validation sentence (see Cause 3).
Emulator: status (400) and the sentence are right, but the body carries NEITHER member: $.Code is absent (expected "BadRequest") and $.RequestId is absent. The handler-level refusals of this service do populate Code (services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/state.rs bad_request()/not_found() set it), so only the pre-handler validation path emits a Code-less, RequestId-less body.
Why: a client branches on Code, not on prose -- botocore exposes it as e.response['Error']['Code'] and every retry/classification layer keys on it. With the member absent the error reads as an unclassified failure, so a caller that catches "BadRequest" never matches, and a caller that logs the RequestId for support has nothing to log.
Fix: the service's request-validation error construction/serializer -- the component that turns a constraint violation into the modelled BadRequestException before `handle` runs -- must populate Code with the model's "BadRequest" ErrorCode value and attach a RequestId, exactly as the handler-level constructors in src/state.rs already do.
Traces: chime-sdk-voice-phone-number-orders-page-size-bounds#task#3 (representative) and chime-sdk-voice-phone-numbers-by-own-connector-filter#task#7 (ListPhoneNumbers, same body defect).

=== Cause 2 of 4: the x-amzn-errortype header of a validation refusal has the wrong shape ===
AWS: restJson1 error responses carry the error type in the x-amzn-errortype header. The recording pins only the SHAPE of that header for this refusal (the corpus masks its value), and the bare exception name the emulator sends does not satisfy it. Hypothesis: AWS appends the Coral shape reference, i.e. "BadRequestException:http://internal.amazon.com/coral/com.amazonaws.chimesdkvoice/", which is the usual form for this service family; the requirement from the recording is only that the header's form is not the bare "BadRequestException".
Emulator: sends exactly `x-amzn-errortype: BadRequestException`, which the corpus reports as shape_mismatch against the recorded header.
Why: a client (or proxy/telemetry layer) that parses the errortype header by splitting on ':' to recover the shape name plus its namespace reference gets a different value from the emulator than from AWS, so error classification done off the header rather than the body diverges.
Fix: the restJson1 error serializer's x-amzn-errortype header derivation for this service (the serialize step), which currently emits only the shape's short name.
Traces: chime-sdk-voice-phone-number-orders-page-size-bounds#task#4 (header only) -- the same header also diverges on task#5 and on chime-sdk-voice-phone-numbers-by-own-connector-filter#task#8, which are listed under Cause 3.

=== Cause 3 of 4: the maxResults ceiling is stated as 99 instead of the modelled 100 ===
AWS: Smithy: both ListPhoneNumberOrders$MaxResults and ListPhoneNumbers$MaxResults target ResultMax with @range(min:1, max:100) and are bound @httpQuery("max-results"). A value above the ceiling is refused 400 with the framework validation sentence "1 validation error detected: Value '<value>' at '<memberName>' failed to satisfy constraint: Member must have value less than or equal to <max>". Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must have value less than or equal to "; the variable parts are the rejected value and the member name taken from the request and the ceiling taken from the model's @range max -- i.e. 100. (101 and 'maxResults' in the recording are one run's request values, not part of the template.)
Emulator: refuses with the same template but the WRONG limit: "... Member must have value less than or equal to 99". The ceiling the validator enforces/reports is one below the modelled @range max, so the quoted bound contradicts the published model, and a request with max-results=100 -- legal per the model -- is refused by this emulator at all.
Why: a client that reads the limit out of the message to retry with a legal page size retries with 99 and believes 100 is illegal; worse, a client that legitimately asks for the modelled maximum of 100 results is refused outright where AWS serves the page.
Fix: the ResultMax range check in the validation step (the @range max the generated/handwritten validator for these two inputs uses), which must be the model's 100 for both the accept/refuse decision and the message's limit substitution.
Traces: chime-sdk-voice-phone-number-orders-page-size-bounds#task#5 and chime-sdk-voice-phone-numbers-by-own-connector-filter#task#8 (ListPhoneNumbers, identical divergence).

=== Cause 4 of 4: an enum-list violation is reported per-element instead of per-member, with the values re-ordered ===
AWS: Smithy: PutVoiceConnectorExternalSystemsConfiguration (PUT /voice-connectors/{VoiceConnectorId}/external-systems-configuration) takes SessionBorderControllerTypes: SessionBorderControllerTypeList of SessionBorderControllerType, whose values are RIBBON_SBC, ORACLE_ACME_PACKET_SBC, AVAYA_SBCE, CISCO_UNIFIED_BORDER_ELEMENT, AUDIOCODES_MEDIANT_SBC; BadRequestException is modelled @httpError 400. The recording shows the refusal reports the WHOLE list member once: "1 validation error detected: Value '[<list, as submitted, comma-space separated, in brackets>]' at '<memberName>' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [<the enum's values, in the order the model declares them>]]". Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [", "]]"; the variable parts are the submitted list rendered whole, the member name ('sessionBorderControllerTypes', no index), and the enum value set. (The RIBBON_SBC/UNLISTED_SBC values in the recording are one run's request.)
Emulator: reports the OFFENDING ELEMENT instead of the member: "1 validation error detected: Value 'UNLISTED_SBC' at 'sessionBorderControllerTypes.2.member' failed to satisfy constraint: Member must satisfy enum value set: [...]" -- it quotes only the bad element rather than the submitted list, indexes the member path ('.2.member'), drops the outer "Member must satisfy constraint: [...]" wrapper, and lists the enum values ALPHABETICALLY rather than in model-declaration order.
Why: a client or recorded test fixture that asserts on, or parses, the validation sentence for a list-of-enum member sees a path and a value AWS never emits; the alphabetised value set also means the emulator's message cannot be compared against AWS's even after the per-run values are masked.
Fix: the enum-list constraint reporting in the validation step: the message must be built for the list MEMBER (whole submitted value, unindexed member name, nested "Member must satisfy constraint: [...]" wrapper) and must enumerate the enum's values in the order the Smithy model declares them.
Traces: chime-sdk-voice-external-systems-configuration-lifecycle#task#6.

No open issue covers any of the four: the open chime-sdk-voice issues are the GetVoiceConnectorGroup not-found wording, two scaffold stubs (ListVoiceConnectorGroups, GetVoiceConnectorLoggingConfiguration) and the behavioral Voice-Connector-group/termination refusal issue, none of which touch the validation path.

## Evidence
Cause 1 -- chime-sdk-voice-phone-number-orders-page-size-bounds#task#3 [mismatch, expected 400 / actual 400]
  detail: $.Code: missing (expected 'BadRequest', got None)
          $.RequestId: missing (expected '<shaped-not-asserted>', got None)
  Expected (AWS): HTTP 400 { "Code": "BadRequest", "Message"/"message": "<validation sentence>", "RequestId": "<per-run id>" }
  Actual (emulator): HTTP 400 with the sentence only -- no Code, no RequestId.
  Same on chime-sdk-voice-phone-numbers-by-own-connector-filter#task#7 (ListPhoneNumbers).

Cause 2 -- chime-sdk-voice-phone-number-orders-page-size-bounds#task#4 [mismatch, 400 -> 400]
  detail: $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'BadRequestException')

Cause 3 -- chime-sdk-voice-phone-number-orders-page-size-bounds#task#5 [mismatch, 400 -> 400]
  detail: $.message: value_mismatch
    expected "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"
    got      "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 99"
    (plus the Cause-2 header mismatch on the same step)
  Identical on chime-sdk-voice-phone-numbers-by-own-connector-filter#task#8 (cluster of 2 steps: task#8, task#9).
  Model: ResultMax @range(min:1,max:100) -- the limit in the sentence must be 100.

Cause 4 -- chime-sdk-voice-external-systems-configuration-lifecycle#task#6 [mismatch, 400 -> 400]
  detail: $.message: value_mismatch
    expected "1 validation error detected: Value '[RIBBON_SBC, UNLISTED_SBC]' at 'sessionBorderControllerTypes' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [ORACLE_ACME_PACKET_SBC, RIBBON_SBC, AUDIOCODES_MEDIANT_SBC, CISCO_UNIFIED_BORDER_ELEMENT, AVAYA_SBCE]]"
    got      "1 validation error detected: Value 'UNLISTED_SBC' at 'sessionBorderControllerTypes.2.member' failed to satisfy constraint: Member must satisfy enum value set: [AUDIOCODES_MEDIANT_SBC, AVAYA_SBCE, CISCO_UNIFIED_BORDER_ELEMENT, ORACLE_ACME_PACKET_SBC, RIBBON_SBC]"
  (the quoted request values are this run's; the fixed text, the unindexed member name, the nested wrapper and the declaration-order value set are the requirement)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Cause 1: fixture chime-sdk-voice-phone-number-orders-page-size-bounds, step task#3 -- GET /phone-number-orders?max-results=<illegal value> (ListPhoneNumberOrders). Observe HTTP 400 whose body has no Code and no RequestId; AWS answers Code "BadRequest" plus a RequestId. Same via chime-sdk-voice-phone-numbers-by-own-connector-filter#task#7 (GET /phone-numbers).
3. Cause 2: same fixture, step task#4 -- inspect the response's x-amzn-errortype header; the emulator sends the bare "BadRequestException".
4. Cause 3: same fixture, step task#5 -- GET /phone-number-orders?max-results=101. The emulator's message quotes the limit 99; AWS quotes 100 (ResultMax @range max). Also send max-results=100: AWS serves it, the emulator refuses it. Same via chime-sdk-voice-phone-numbers-by-own-connector-filter#task#8/#task#9.
5. Cause 4: fixture chime-sdk-voice-external-systems-configuration-lifecycle, step task#6 -- PUT /voice-connectors/<id>/external-systems-configuration with SessionBorderControllerTypes containing a value outside the enum. Compare the $.message sentence against the AWS form quoted under Evidence.
