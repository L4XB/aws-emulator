Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.create-inference-profile-duplicate-name-succeeds
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock.create-inference-profile-duplicate-name-succeeds|run#6|AssertionError|assert bad_code == "ValidationException", (
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: bbf06ad09bac5592cea8c18c528269b98a317977

# bedrock CreateInferenceProfile refuses an ill-formed foundation-model copyFrom ARN as 404 ResourceNotFoundException "Model not found." instead of 400 ValidationException "The provided ARN is invalid."

> _Note: this issue was identified against the code base at commit `bbf06ad09bac5592cea8c18c528269b98a317977`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInferenceProfile

## Description
One net-new root cause in the bedrock control plane's inference-profile create path.

Cause 1 of 1: a `modelSource.copyFrom` ARN whose `foundation-model/<id>` segment is not a well-formed Bedrock model id is answered as a missing resource (404) instead of an invalid request (400).

AWS: Smithy `CreateInferenceProfile` (POST /inference-profiles, success @http code 201) declares both `ValidationException` (httpError 400) and `ResourceNotFoundException` (httpError 404); the input member `modelSource` targets the union `InferenceProfileModelSource`, whose single member `copyFrom` targets `InferenceProfileModelSourceArn` (@length 1..2048, @pattern `^arn:aws(|-us-gov|-cn|-iso|-iso-b):bedrock:(|[0-9a-z-]{0,20}):(|[0-9]{12}):(inference-profile|foundation-model)/[a-zA-Z0-9-:.]+$`). Recorded behavior: for `copyFrom` = `arn:aws:bedrock:<region>::foundation-model/<id>` where `<id>` is not a Bedrock foundation-model id at all (the recording submits a bare, provider-less token — a model id AWS writes as `<provider>.<model>-v<n>[:<variant>]`, e.g. `amazon.nova-micro-v1:0`), AWS refuses the create with HTTP 400, error code `ValidationException`, and the message `The provided ARN is invalid.` — the entire message is FIXED text; it interpolates no part of the request (no ARN, no model id, no member path). This is a different refusal class from an ARN whose model-id form is well formed but names a model the account/region does not hold: that one is the already-filed 404 `ResourceNotFoundException` "Model not found." (see open issue 20261209T125847Z-bedrock-accepts-control-plane-requests-aws-refuses-invalid.md, cause 2, and open issue 20261029T172312Z-bedrock-control-plane-is-over-permissive-enforced-guardrail.md, neither of which covers this check's replay key). Hypothesis: AWS validates the shape of the model id carried inside the ARN before it resolves it against any catalog, so an id outside the model-id grammar never reaches the lookup and is reported as an invalid ARN.

Emulator: the create is refused, but with HTTP 404, error code `ResourceNotFoundException`, message `Model not found.`. The handler applies only the modeled @length/@pattern of `InferenceProfileModelSourceArn` (which admits any `[a-zA-Z0-9-:.]+` resource id) as its 400 class, and sends every id the catalogue does not recognise down the 404 "Model not found." path — so the two distinct AWS refusal classes are collapsed onto the not-found one.

Why: a client that distinguishes a malformed/mistyped source ARN (a bug in its own request, 400, not retryable, surfaced to the caller as input validation) from a model that is merely absent in this region (404, retryable against another region or after model access is granted) takes the wrong branch. botocore/SDK error-type dispatch on `ValidationException` never fires, retry and region-fallback logic keyed on `ResourceNotFoundException` fires where AWS would have failed fast, and the client never sees AWS's "The provided ARN is invalid." wording.

Fix: the `CreateInferenceProfile` handler's model-source validation in the bedrock control-plane crate — the source-ARN admission check must also hold the `foundation-model/<id>` segment to the Bedrock model-id form and refuse an id outside it with the modeled `ValidationException` (400) and AWS's fixed message, ahead of the catalogue resolution that produces the existing 404 "Model not found." for a well-formed but unheld model.

Traces: behavioral check `bedrock.create-inference-profile-duplicate-name-succeeds` (the rest of that check — a duplicate `inferenceProfileName` minting a second profile with a distinct ARN, and both profiles listing under `typeEquals=APPLICATION` — is never reached because the check asserts this refusal first). Handler: services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/src/ops/create_inference_profile.rs — `refused_model_source` (lines 437-475, the 400 class), `routed_models`/`names_a_model` (lines 354-408) and `MODEL_SOURCE_NOT_FOUND` (line 415, the 404 class taken here).

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout.

[mismatch] bedrock.create-inference-profile-duplicate-name-succeeds
  check_bedrock_create_inference_profile_duplicate_name_succeeds.py, line 31, in run
    assert bad_code == "ValidationException", (f"code={bad_code!r}")
  AssertionError: code='ResourceNotFoundException'

Request made by the check: CreateInferenceProfile with
  inferenceProfileName = <unique name>
  modelSource = {"copyFrom": "arn:aws:bedrock:<region>::foundation-model/sim2real-does-not-exist-v1"}
(the `<region>` and the unique name are per-run values, not requirements; the requirement is the refusal class for a foundation-model ARN whose model id is not a Bedrock model id.)

Expected (AWS, as the check asserts): HTTP 400, Error.Code = "ValidationException", Error.Message = "The provided ARN is invalid." (fixed text, no interpolation).
Actual (emulator): HTTP 404, Error.Code = "ResourceNotFoundException", Error.Message = "Model not found.".

The check would next have asserted the exact message (line 34: `assert bad_message == "The provided ARN is invalid."`), so both the code and the message diverge.

Model citations (Smithy services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json): CreateInferenceProfile @http POST /inference-profiles code 201; errors include ValidationException (httpError 400) and ResourceNotFoundException (httpError 404); modelSource @required targets InferenceProfileModelSource; copyFrom targets InferenceProfileModelSourceArn @length 1..2048 @pattern ^arn:aws(|-us-gov|-cn|-iso|-iso-b):bedrock:(|[0-9a-z-]{0,20}):(|[0-9]{12}):(inference-profile|foundation-model)/[a-zA-Z0-9-:.]+$.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Call CreateInferenceProfile with a unique inferenceProfileName and modelSource = {"copyFrom": "arn:aws:bedrock:<region>::foundation-model/not-a-model-id"} — i.e. a syntactically valid Bedrock ARN whose foundation-model id does not follow AWS's `<provider>.<model>-v<n>` model-id form.
3. Observe the refusal: the emulator answers 404 ResourceNotFoundException "Model not found."; AWS answers 400 ValidationException "The provided ARN is invalid.".
4. Confirm the other class is unaffected: a well-formed but unheld model id (e.g. "amazon.does-not-exist-v1:0") must still be refused 404 ResourceNotFoundException "Model not found.".
5. Re-replay behavioral check bedrock.create-inference-profile-duplicate-name-succeeds; after the fix it must proceed past the refusal assertions to the duplicate-name creates and the ListInferenceProfiles read-back.
