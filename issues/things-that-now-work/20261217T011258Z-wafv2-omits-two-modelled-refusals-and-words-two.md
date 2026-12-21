Issue-Source: trace-sweep-divergence
Issue-Trace: wafv2-create-api-key-token-domain-length-bound
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wafv2-create-api-key-token-domain-length-bound wafv2-logging-redacted-json-body-included-path-length wafv2-decrypt-api-key-length-and-pattern-edges wafv2-revenue-time-series-currency-mode-value-in-lowercase-rejected
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2|CreateAPIKey|4xx->2xx|$.Message
Issue-Key: wafv2|CreateAPIKey|4xx->2xx|$.__type
Issue-Key: wafv2|CreateAPIKey|4xx->2xx|status
Issue-Key: wafv2|PutLoggingConfiguration|4xx->2xx|$.Field
Issue-Key: wafv2|PutLoggingConfiguration|4xx->2xx|$.Parameter
Issue-Key: wafv2|PutLoggingConfiguration|4xx->2xx|$.Reason
Issue-Key: wafv2|PutLoggingConfiguration|4xx->2xx|$.__type
Issue-Key: wafv2|PutLoggingConfiguration|4xx->2xx|$.message
Issue-Key: wafv2|PutLoggingConfiguration|4xx->2xx|status
Issue-Key: wafv2|GetDecryptedAPIKey|4xx->4xx|$.Reason
Issue-Key: wafv2|GetRevenueStatisticsTimeSeries|4xx->4xx|$.Field
Issue-Key: wafv2|GetRevenueStatisticsTimeSeries|4xx->4xx|$.Reason
Issue-Key: wafv2|GetRevenueStatisticsTimeSeries|4xx->4xx|$.message
Issue-Related: 20261217T011258Z-wafv2-validation-clause-elides-long-apikey-description-and-botcategory.md
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 4969611d00509e0d46df4a54fb24b5fd96939771

# wafv2 omits two modelled refusals and words two others' Reason and Field wrongly

> _Note: this issue was identified against the code base at commit `4969611d00509e0d46df4a54fb24b5fd96939771`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAPIKey

## Description
Four causes about WAF's own refusals: two requests WAF rejects are accepted, and two refusals that do happen carry the wrong `Reason`/`Field`.

Cause 1 of 4: CreateAPIKey accepts a `TokenDomains` list whose encoded size exceeds the API-key limit.
AWS: Smithy binds `WAFLimitsExceededException` to CreateAPIKey, and `APIKeyTokenDomains` is `@length(min 1)` over `TokenDomain` `@length(1..253)`; recorded behavior — 400 `WAFLimitsExceededException` with `Message` "AWS WAF couldn’t perform the operation because you exceeded your resource limit API_KEY_KMS_DATA_BYTES_LENGTH". Fixed text: the whole sentence, including the curly apostrophe in "couldn’t" and the limit name `API_KEY_KMS_DATA_BYTES_LENGTH`.
Emulator: 200 with an issued API key.
Why: a client that packs domains into one key is handed a key that real WAF would never have issued, so the limit is discovered only against AWS.
Fix: enforce the key's encoded-size limit in CreateAPIKey's validation (the `token_domains`/`api_keys` components of this service's state) and raise the modelled limits error.
Traces: wafv2-create-api-key-token-domain-length-bound#task#1.

Cause 2 of 4: PutLoggingConfiguration accepts a redacted-field `JsonBody` WAF refuses.
AWS: Smithy binds `WAFInvalidParameterException`; recorded behavior — 400 `WAFInvalidParameterException` with `Field` `FIELD_TO_MATCH`, `Parameter` `JsonBody`, `Reason` "The parameter value isn't supported.", message `Error reason: <Reason>, field: <Field>, parameter: <Parameter>` — i.e. a `JsonBody` is not a field WAF will redact in logging.
Emulator: 200, the configuration is stored.
Why: a client believes a field is being redacted from its WAF logs when WAF would have refused the configuration outright — a privacy-relevant difference, not just an error-shape one.
Fix: validate `LoggingConfiguration.RedactedFields` members in PutLoggingConfiguration's validation.
Traces: wafv2-logging-redacted-json-body-included-path-length#task#3.

Cause 3 of 4: GetDecryptedAPIKey's malformed-key refusal carries a made-up `Reason`.
AWS: recorded behavior — 400 `WAFInvalidParameterException` with `Reason` "The parameter contains formatting that is not valid." and message `Error reason: The parameter contains formatting that is not valid., field: null, parameter: <the APIKey sent>`. Fixed text: the `Reason` sentence and the `Error reason: …, field: …, parameter: …` frame; variable: the echoed key and the `field` (here the literal `null`).
Emulator: the right status, code and frame, but `Reason` "Your request in not valid." (also ungrammatical) and that sentence inside the message.
Why: a client that surfaces or matches WAF's prose sees a sentence WAF never emits, and cannot distinguish a formatting failure from any other invalid parameter.
Fix: the refusal's `Reason` constant in the API-key validation component.
Traces: wafv2-decrypt-api-key-length-and-pattern-edges#task#4.

Cause 4 of 4: GetRevenueStatisticsTimeSeries' filter refusal omits `Field` and words `Reason` differently.
AWS: recorded behavior — 400 `WAFInvalidParameterException` with `Field` `SCOPE_VALUE` (a `ParameterExceptionField` member), `Parameter` the rejected filter value as sent, `Reason` "Invalid value '<value>' for filter 'CurrencyMode'. Allowed: [REAL, TEST]", and message `Error reason: <Reason>, field: SCOPE_VALUE, parameter: <value>`. Fixed text: `Invalid value '`, `' for filter '`, `'. Allowed: [REAL, TEST]`, and the message frame; variable: the value the request sent and the filter's name.
Emulator: `Field` absent (`field: null` in the message) and `Reason` "CurrencyMode takes one of REAL, TEST".
Why: a client branching on `Field` gets nothing to branch on, and the sentence does not name the rejected value.
Fix: the monetization filter validation (the `monetization` component) — set `Field` and compose the documented sentence.
Traces: wafv2-revenue-time-series-currency-mode-value-in-lowercase-rejected#task#2.

## Evidence
Cause 1 — status: expected 400, got 200; `$.__type` expected 'WAFLimitsExceededException', missing; `$.Message` expected 'AWS WAF couldn’t perform the operation because you exceeded your resource limit API_KEY_KMS_DATA_BYTES_LENGTH', missing.
Cause 2 — status: expected 400, got 200; expected `__type` 'WAFInvalidParameterException', `Field` 'FIELD_TO_MATCH', `Parameter` 'JsonBody', `Reason` "The parameter value isn't supported." and message "Error reason: The parameter value isn't supported., field: FIELD_TO_MATCH, parameter: JsonBody" — all missing.
Cause 3 — `$.Reason` expected 'The parameter contains formatting that is not valid.', got 'Your request in not valid.'; `$.message` diverges on the same clause.
Cause 4 — `$.Field` expected 'SCOPE_VALUE', missing; `$.Reason` expected "Invalid value 'test' for filter 'CurrencyMode'. Allowed: [REAL, TEST]", got 'CurrencyMode takes one of REAL, TEST'; `$.message` expected "Error reason: Invalid value 'test' for filter 'CurrencyMode'. Allowed: [REAL, TEST], field: SCOPE_VALUE, parameter: test", got "Error reason: CurrencyMode takes one of REAL, TEST, field: null, parameter: test" ('test' is the request's value).

## Steps to Reproduce
1. CreateAPIKey (Scope REGIONAL) with TokenDomains whose combined encoded length exceeds the API-key data limit — fixture wafv2-create-api-key-token-domain-length-bound step task#1: expect 400 WAFLimitsExceededException, observe 200 with an APIKey.
2. PutLoggingConfiguration with a RedactedFields entry carrying a JsonBody FieldToMatch — wafv2-logging-redacted-json-body-included-path-length#task#3: expect 400 WAFInvalidParameterException Field FIELD_TO_MATCH / Parameter JsonBody, observe 200.
3. GetDecryptedAPIKey with an APIKey that breaks the member's pattern — wafv2-decrypt-api-key-length-and-pattern-edges#task#4: compare `Reason`.
4. GetRevenueStatisticsTimeSeries with a CurrencyMode filter value in lowercase — wafv2-revenue-time-series-currency-mode-value-in-lowercase-rejected#task#2: compare `Field`, `Reason` and `message`.
