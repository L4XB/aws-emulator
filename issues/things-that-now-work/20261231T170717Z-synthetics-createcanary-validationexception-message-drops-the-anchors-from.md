Issue-Source: trace-sweep-divergence
Issue-Trace: synthetics-canary-create-validation-errors
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: synthetics-canary-create-validation-errors
Issue-Shape-Id: com.amazonaws.synthetics#Synthetics
Issue-Key: synthetics|CreateCanary|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.synthetics#Synthetics
Issue-Trace-Services: com.amazonaws.synthetics#Synthetics
Issue-Commit: 0c6c0c1c39de76cc15fe7654667f7d249a1d1712

# synthetics: CreateCanary ValidationException message drops the anchors from the Name pattern

> _Note: this issue was identified against the code base at commit `0c6c0c1c39de76cc15fe7654667f7d249a1d1712`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCanary

## Description
Cause 1 of 1: CreateCanary rejects a malformed canary name with the right status (400) and the right error code (ValidationException), but the message quotes an UNANCHORED form of the modeled pattern, so the message text diverges from AWS.

AWS: Smithy (services/service-com-amazonaws-synthetics-synthetics): CreateCanary.Name -> CanaryName, required, @length min 1 max 255, @pattern "^[0-9a-z_\\-]+$"; modeled error ValidationException (client, httpError 400). When Name violates the pattern, AWS answers HTTP 400 with x-amzn-errortype: ValidationException and the standard Coral constraint message, which reproduces the modeled pattern VERBATIM, anchors included:
  "1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[0-9a-z_\\-]+$"
Fixed text of the template: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ". Variable parts: the rejected value (taken from the request's Name), the member location ("name", the lowerCamel input member path), and the pattern itself (taken from the model's @pattern for that member, i.e. ^[0-9a-z_\\-]+$ for CanaryName). The recorded response confirms status 400 and that exact message.

Emulator: same status (400) and same error code, but the message reads "... Member must satisfy regular expression pattern: [0-9a-z_\\-]+" — the leading ^ and trailing $ of the modeled pattern are stripped. The emulator is evidently carrying its own copy of the regex (an un-anchored source string, or it strips anchors before interpolating) rather than emitting the modeled @pattern string as written.

Why: clients and test suites assert on the constraint message of a ValidationException — it is the only machine-readable statement of WHICH constraint failed, since the error code is the generic ValidationException for every constraint in the input. A client that compares the reported pattern against the service model's @pattern, logs it for an operator, or re-derives client-side validation from it sees a pattern that is strictly weaker than the real one: [0-9a-z_\\-]+ matches as a substring, so a client that re-tests "Invalid_Canary_NAME!" against the reported pattern finds it VALID and concludes the rejection was spurious. Anchors are the whole content of this constraint, so dropping them inverts the meaning of the message the emulator just sent.

Fix: the CreateCanary input validation in the synthetics service crate — the constraint-violation message builder that formats the pattern-failure text. It must interpolate the member's modeled @pattern exactly as the Smithy model spells it (anchors included) instead of a hand-written or anchor-stripped regex literal, for Name and for every other @pattern-constrained member of the operation (ExecutionRoleArn, KmsKeyArn have anchored patterns too and will diverge the same way).

Traces: fixture synthetics-canary-create-validation-errors step task#2 (CreateCanary with Name='Invalid_Canary_NAME!'): expected and actual both 400/ValidationException, $.Message value_mismatch on the pattern substring only.

## Evidence
Fixture synthetics-canary-create-validation-errors, step task#2, operation CreateCanary, verdict mismatch.

Expected status 400, actual status 400 (status and x-amzn-errortype: ValidationException both match).

$.Message value_mismatch:
  expected: "1 validation error detected: Value 'Invalid_Canary_NAME!' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[0-9a-z_\\-]+$"
  actual:   "1 validation error detected: Value 'Invalid_Canary_NAME!' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [0-9a-z_\\-]+"

Difference: the emitted pattern is missing the leading '^' and trailing '$'. Everything else in the message is byte-identical.

Model evidence (smithy_query, services/service-com-amazonaws-synthetics-synthetics/smithy-model/com-amazonaws-synthetics-synthetics.json):
  CanaryName: type string, length {min 1, max 255}, pattern "^[0-9a-z_\\-]+$"
  CreateCanary.Name: target CanaryName, required, pattern "^[0-9a-z_\\-]+$"
  CreateCanary errors: ValidationException (client, httpError 400), RequestEntityTooLargeException (413), InternalServerException (500)

The anchored pattern in the expected message is exactly the model's @pattern string; the emulator's is that string with the anchors removed.

Note: the value 'Invalid_Canary_NAME!' and the member path 'name' are the request-derived variable parts of the template; the requirement is the fixed text plus the model's pattern, not this recording's particular name.

## Steps to Reproduce
1. Boot the emulator and replay fixture synthetics-canary-create-validation-errors.
2. At step task#2, CreateCanary is called with a Name that violates CanaryName's @pattern (the recording uses 'Invalid_Canary_NAME!' — any value containing an uppercase letter or '!' works).
3. Observe the 400 ValidationException response body's Message field.
4. Expected (AWS): the message's trailing pattern is the modeled pattern verbatim, '^[0-9a-z_\\-]+$'.
5. Actual (emulator): the trailing pattern is '[0-9a-z_\\-]+' — anchors stripped. Status 400 and x-amzn-errortype: ValidationException are both correct; only the message text diverges.

Equivalent via CLI: aws synthetics create-canary --name 'Invalid_Canary_NAME!' --code ... --artifact-s3-location ... --execution-role-arn ... --schedule Expression='rate(0 minute)' --runtime-version syn-nodejs-puppeteer-10.0 and compare the ValidationException message against the service model's @pattern for CanaryName.
