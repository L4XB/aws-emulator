Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.create-inference-profile-missing-required-member-rejected
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock.create-inference-profile-missing-required-member-rejected|run#8|AssertionError|assert no_source == ("ValidationException", (
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 2f451cee25678f0d5906ea5aee14b6a25c5f777f

# bedrock CreateInferenceProfile: missing-required-member ValidationException message drops AWS's "null" value token ("Value at 'modelSource'" instead of "Value null at 'modelSource'")

> _Note: this issue was identified against the code base at commit `2f451cee25678f0d5906ea5aee14b6a25c5f777f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInferenceProfile

## Description
Cause 1 of 1: the null-required-member ValidationException message emitted by CreateInferenceProfile is missing the serialized value token that AWS puts between "Value" and "at", so the fixed text of the message differs from AWS's.

AWS: Smithy (services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json) models CreateInferenceProfileRequest with BOTH `inferenceProfileName` (target InferenceProfileName, @required, @length 1..64, pattern ^([0-9a-zA-Z][ _-]?)+$) and `modelSource` (target InferenceProfileModelSource, @required); the operation declares error ValidationException (errorKind client, httpError 400). When a required member is absent, Bedrock's control plane answers HTTP 400 with code `ValidationException` and the AWS-standard constraint-envelope message whose template is:
  `<N> validation error detected: Value <serialized-value> at '<memberPath>' failed to satisfy constraint: Member must not be null`
Fixed text of that template: `validation error detected: Value`, ` at '`, `' failed to satisfy constraint: Member must not be null`. Variable parts taken from the request: `<N>` (the count of violations in this request, 1 here), `<serialized-value>` (the serialized form of the member's value — for an absent/null member AWS serializes the literal `null`), and `<memberPath>` (the offending member's name as modeled, e.g. `modelSource` or `inferenceProfileName`). The check asserts AWS's recorded form, `1 validation error detected: Value null at 'modelSource' failed to satisfy constraint: Member must not be null`.

Emulator: the status (400) and the error code (`ValidationException`) are correct, and the member path and violation count are correct, but the serialized value token is omitted entirely — the emulator answers `1 validation error detected: Value at 'modelSource' failed to satisfy constraint: Member must not be null`. The `Value`/`at` pair is emitted with nothing between them, i.e. the template renders the `<serialized-value>` slot as empty rather than as `null` for an absent member. The check fails on the first assertion (`a create without modelSource gave ('ValidationException', "1 validation error detected: Value at 'modelSource' failed to satisfy constraint: Member must not be null")`), so the same assertion for the second required member, `inferenceProfileName`, is never reached — the defect is in the shared envelope renderer, not in one member, so expect `inferenceProfileName` to be worded the same way.

Why: the error message is part of the contract for this error class. Clients, SDK-level error-message assertions, log scrapers and support tooling that match AWS's `Value <value> at '<member>'` envelope (the same envelope AWS uses across services for required/constraint violations) do not match the emulator's text, so a caller cannot tell from the message which value was rejected, and tests written against real AWS wording fail against the emulator even though the operation was correctly refused.

Fix: the shared required-member/constraint validation envelope renderer used by the Bedrock control-plane input validation — it must render the serialized value into the slot, emitting the literal `null` when the member is absent or null, rather than collapsing the slot and leaving `Value at '<member>'`. The CreateInferenceProfile input validation for `modelSource` and `inferenceProfileName` is the entry point exercised here (its handler is services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/src/ops/create_inference_profile.rs).

Traces: bedrock.create-inference-profile-missing-required-member-rejected.

## Evidence
Check: bedrock.create-inference-profile-missing-required-member-rejected (verdict: mismatch).

Failure site:
  File "check_bedrock_create_inference_profile_missing_required_member_rejected.py", line 76, in run
    assert no_source == ("ValidationException", (...))
  AssertionError: a create without modelSource gave ('ValidationException', "1 validation error detected: Value at 'modelSource' failed to satisfy constraint: Member must not be null")

Expected (AWS), HTTP 400:
  Error.Code    = ValidationException
  Error.Message = 1 validation error detected: Value null at 'modelSource' failed to satisfy constraint: Member must not be null

Actual (emulator), HTTP 400:
  Error.Code    = ValidationException
  Error.Message = 1 validation error detected: Value at 'modelSource' failed to satisfy constraint: Member must not be null

Diff: the serialized value token `null` is missing between `Value` and `at`. Status and error code match; only the message's fixed template rendering diverges.

Message template (fixed text vs. variables):
  fixed:    "validation error detected: Value" / " at '" / "' failed to satisfy constraint: Member must not be null"
  variable: violation count (from the request: 1), serialized value (literal `null` for an absent member), member path (from the request/model: modelSource, inferenceProfileName)

Smithy: CreateInferenceProfile input requires both `modelSource` (InferenceProfileModelSource) and `inferenceProfileName` (InferenceProfileName, @length 1..64); modeled error ValidationException @httpError 400; http POST /inference-profiles, success code 201.

Note: the check's second assertion — the same refusal for an absent `inferenceProfileName` — was never reached because the first assertion aborted the check, so its wording is unverified but is produced by the same renderer.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Create a bedrock client with botocore client-side parameter validation disabled (botocore.config.Config(parameter_validation=False)) so the incomplete request reaches the service.
3. Call CreateInferenceProfile with only `inferenceProfileName` (a name matching ^([0-9a-zA-Z][ _-]?)+$, length 1..64) and `tags`, omitting the required `modelSource`.
4. Observe the ClientError: Error.Code is ValidationException (HTTP 400, correct), but Error.Message reads "1 validation error detected: Value at 'modelSource' failed to satisfy constraint: Member must not be null" instead of AWS's "1 validation error detected: Value null at 'modelSource' failed to satisfy constraint: Member must not be null".
5. Repeat with only `modelSource={"copyFrom": <a SYSTEM_DEFINED inference profile ARN from ListInferenceProfiles(typeEquals="SYSTEM_DEFINED")>} and `tags`, omitting `inferenceProfileName`, to see the same renderer drop the `null` token for that member path.
6. Re-replay bedrock.create-inference-profile-missing-required-member-rejected to confirm the fix.
