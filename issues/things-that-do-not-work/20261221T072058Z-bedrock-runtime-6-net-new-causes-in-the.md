Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-runtime.invoke-model-response-stream-embedding-model-unsupported-rejected bedrock-runtime.invoke-model-with-response-stream-embedding-model-refused-while-invoke-serves-it bedrock-runtime.titan-text-embedding-1024-unit-vector-is-default-and-repeats-stably bedrock-runtime.titan-text-binary-embedding-ranks-paraphrase-by-bit-agreement bedrock-runtime.titan-text-embedding-empty-input-text-rejected bedrock-runtime.titan-text-embedding-generation-parameter-rejected-as-extraneous bedrock-runtime.titan-text-embedding-input-over-fifty-thousand-characters-rejected bedrock-runtime.titan-text-embedding-unsupported-dimensions-rejected
Issue-Shape-Id: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Key: bedrock-runtime.invoke-model-response-stream-embedding-model-unsupported-rejected|run#9|AssertionError|assert got == ("ValidationException", "The model is unsupported for streaming."), (
Issue-Key: bedrock-runtime.invoke-model-with-response-stream-embedding-model-refused-while-invoke-serves-it|run#4|AssertionError|assert (code, message) == ("ValidationException", _NO_STREAMING), (
Issue-Key: bedrock-runtime.titan-text-embedding-1024-unit-vector-is-default-and-repeats-stably|run#7|KeyError|assert sorted(payload["embeddingsByType"]) == ["float"], (
Issue-Key: bedrock-runtime.titan-text-binary-embedding-ranks-paraphrase-by-bit-agreement|_binary#2|AssertionError|assert "embedding" not in payload, (
Issue-Key: bedrock-runtime.titan-text-embedding-empty-input-text-rejected|run#8|AssertionError|assert message == expected, f"refusal message was {message!r}, expected {expected!r}"
Issue-Key: bedrock-runtime.titan-text-embedding-generation-parameter-rejected-as-extraneous|_refusal#4|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {sorted(result)!r}")
Issue-Key: bedrock-runtime.titan-text-embedding-input-over-fifty-thousand-characters-rejected|_refusal#7|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {sorted(result)!r}")
Issue-Key: bedrock-runtime.titan-text-embedding-unsupported-dimensions-rejected|run#8|AssertionError|assert message == expected, f"refusal message was {message!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Trace-Services: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Commit: 350e78fa1073fd968dfb24da4609ad1994da8d5f

# bedrock-runtime: 6 net-new causes in the Titan Text Embeddings V2 body path and the streaming capability gate — embeddingTypes/embeddingsByType unimplemented, inputText maxLength and extraneous-key checks missing, three refusal messages worded wrongly

> _Note: this issue was identified against the code base at commit `350e78fa1073fd968dfb24da4609ad1994da8d5f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeModel

## Description
Six independent defects reached through InvokeModel / InvokeModelWithResponseStream with amazon.titan-embed-text-v2:0. They are listed as separate causes because each lives in a different component (the streaming model-capability gate, the Titan embedding response serializer, and the Titan body validator in three distinct rules). ALL SIX must be closed before this issue is submitted.

Note on existing issues: the open issue 20261221T052735Z-bedrock-runtime-6-net-new-causes-in-titan.md describes the same six causes, but the replay report does not mark any of these eight failing checks as OWNED by it, so it carries no replay key for them; this issue restates them with the failing check ids attached so a fixer can re-replay exactly these checks. The other open bedrock-runtime issues (20261028T194707Z-...generation-stage-serves-a-constant-emulator.md, 20261023T232022Z-...guardrailconfig-and-toolconfig-silently.md, 20261024T094806Z-...async-invoke..., 20261216T194413Z-...3-net-new-generation-causes-converse.md) concern text generation, guardrails, async invoke and Converse, not the embedding path or the streaming capability gate.

Cause 1 of 6: InvokeModelWithResponseStream refuses a non-streaming (embedding) model with the wrong message.
AWS: Smithy — InvokeModelWithResponseStream (POST /model/{modelId}/invoke-with-response-stream) lists ValidationException (errorKind client, httpError 400); the model carries no per-model streaming capability, so the refusal text is recorded behavior only. The recording shows AWS refusing an embedding model id with HTTP 400, code ValidationException and message "The model is unsupported for streaming." — that whole sentence is fixed text with no variable part — while the identical modelId and body on InvokeModel (POST /model/{modelId}/invoke) is served normally.
Emulator: the same call is refused as ValidationException with "The provided model ID is not supported. Try again with valid model ID." — its generic unknown-model-id text, i.e. it reports the model as nonexistent rather than present-but-not-streamable.
Why: a client that distinguishes "this model cannot stream, fall back to InvokeModel" from "this model id is wrong, stop retrying" takes the wrong branch, and the emulator contradicts itself because InvokeModel with the same id succeeds.
Fix: the InvokeModelWithResponseStream handler's model-capability gate — resolve the model first and emit the non-streaming refusal for a model it serves on InvokeModel, instead of falling through to the unknown-model-id branch.
Traces: invoke-model-response-stream-embedding-model-unsupported-rejected, invoke-model-with-response-stream-embedding-model-refused-while-invoke-serves-it.

Cause 2 of 6: the Titan V2 embedding response never carries embeddingsByType, and embeddingTypes in the request body is ignored.
AWS: recorded behavior only (InvokeModel.body is an opaque blob in Smithy; the Titan body schema is not modelled). AWS's Titan Text Embeddings V2 response carries embeddingsByType alongside inputTextTokenCount: with no embeddingTypes in the request it holds exactly the key "float" whose value equals the top-level "embedding" array; when the request asks embeddingTypes: ["binary"] only, the response carries embeddingsByType with exactly the key "binary" (a 0/1 array of the requested dimension) and NO top-level "embedding" field.
Emulator: every response body holds only ["embedding", "inputTextTokenCount"]. Reading embeddingsByType raises KeyError on a default request, and a binary-only request still returns the float "embedding" and no embeddingsByType.
Why: a client that selects its vector through embeddingsByType (the only way to ask for binary/int8 vectors) crashes or silently receives floats where it asked for bits, so quantized-index pipelines index the wrong representation.
Fix: the Titan embedding provider's response serializer, plus the request-body reader that must honour embeddingTypes (and suppress the top-level embedding when float is not among the requested types).
Traces: titan-text-embedding-1024-unit-vector-is-default-and-repeats-stably, titan-text-binary-embedding-ranks-paraphrase-by-bit-agreement.

Cause 3 of 6: the empty-inputText refusal message carries a JSON-pointer prefix AWS does not emit.
AWS: ValidationException, HTTP 400, message "Malformed input request: expected minLength: 1, actual: 0, please reformat your input and try again." Fixed text: "Malformed input request: expected minLength: ", ", actual: ", ", please reformat your input and try again."; variable parts: the schema minimum and the actual character count of the request's inputText. AWS does not name the offending member in this sentence.
Emulator: refuses with "Malformed input request: #/inputText: expected minLength: 1, actual: 0, please reformat your input and try again." — an extra "#/inputText: " pointer inserted after the colon (code and status are correct).
Why: a client or test matching AWS's refusal text does not recognise the emulator's refusal, so input-validation assertions diverge for a reason that is not the validation rule.
Fix: the Titan embedding body validator's message formatter — do not prefix the pointer path onto this message class.
Traces: titan-text-embedding-empty-input-text-rejected.

Cause 4 of 6: an extraneous generation key in a Titan embedding body is accepted instead of refused.
AWS: recorded behavior only — the Titan embedding body schema is closed, so a body adding a text-generation key such as maxTokenCount is refused with ValidationException, HTTP 400 and "Malformed input request: extraneous key [maxTokenCount] is not permitted, please reformat your input and try again." Fixed text: "Malformed input request: extraneous key [", "] is not permitted, please reformat your input and try again."; variable part: the offending key name taken from the request body.
Emulator: the call succeeds with a normal embedding body (["embedding", "inputTextTokenCount"]) — the unknown key is silently dropped.
Why: a caller that mixes generation parameters into an embedding body gets a plausible vector from the emulator and a hard 400 from AWS, so the bug surfaces only in production.
Fix: the Titan embedding body validator — reject keys outside the embedding schema rather than ignoring them.
Traces: titan-text-embedding-generation-parameter-rejected-as-extraneous.

Cause 5 of 6: the 50,000-character inputText maximum is not enforced.
AWS: recorded behavior only — Titan Text Embeddings V2 accepts an inputText of exactly 50,000 characters and refuses 50,001 with ValidationException, HTTP 400 and "Malformed input request: expected maxLength: 50000, actual: 50001, please reformat your input and try again." Fixed text: "Malformed input request: expected maxLength: ", ", actual: ", ", please reformat your input and try again."; variable parts: the schema maximum and the actual character count of the request's inputText.
Emulator: a 50,001-character inputText is accepted and answered with a normal embedding body — no length bound exists at all.
Why: a client sized against the documented limit never meets the boundary in the emulator; document-chunking logic is never exercised and fails the first time it meets real Bedrock.
Fix: the Titan embedding body validator — add the inputText maxLength check before embedding, emitting the message above.
Traces: titan-text-embedding-input-over-fifty-thousand-characters-rejected.

Cause 6 of 6: the unsupported-dimensions refusal is worded as an enum violation instead of AWS's subschema sentence.
AWS: ValidationException, HTTP 400, message "Malformed input request: #: only 1 subschema matches out of 2, please reformat your input and try again." — the whole sentence is fixed text for this refusal class (AWS reports the oneOf failure at the document root, naming neither the member nor the rejected value); recorded behavior only.
Emulator: dimensions=384 is refused with "Malformed input request: #/dimensions: 384 is not a valid enum value, please reformat your input and try again." — a different pointer, a different rule name, and the rejected value echoed into the message, which AWS does not do here (code and status are correct).
Why: as cause 3 — refusal-text assertions and log-matching rules diverge between emulator and AWS.
Fix: the Titan embedding body validator's message formatter for the dimensions constraint.
Traces: titan-text-embedding-unsupported-dimensions-rejected.

## Evidence
Cause 1 — expected ('ValidationException', 'The model is unsupported for streaming.'), got ('ValidationException', 'The provided model ID is not supported. Try again with valid model ID.') [invoke-model-response-stream-embedding-model-unsupported-rejected]; "streaming an embedding model was refused as 'ValidationException': 'The provided model ID is not supported. Try again with valid model ID.'" [invoke-model-with-response-stream-embedding-model-refused-while-invoke-serves-it]. In both checks the identical modelId+body on InvokeModel succeeded first (256- and 512-dimension unit vectors), so the model is present and served.

Cause 2 — KeyError: 'embeddingsByType' at assert sorted(payload["embeddingsByType"]) == ["float"] on a dimensions=1024/normalize=true InvokeModel response [titan-text-embedding-1024-unit-vector-is-default-and-repeats-stably]; "a binary-only request still returned the float embedding field: ['embedding', 'inputTextTokenCount']" for body {"inputText": ..., "dimensions": 256, "embeddingTypes": ["binary"]} [titan-text-binary-embedding-ranks-paraphrase-by-bit-agreement].

Cause 3 — refusal message was 'Malformed input request: #/inputText: expected minLength: 1, actual: 0, please reformat your input and try again.', expected 'Malformed input request: expected minLength: 1, actual: 0, please reformat your input and try again.' (ValidationException / HTTP 400 were correct).

Cause 4 — "expected a refusal, but the call succeeded: ['embedding', 'inputTextTokenCount']" for body {"inputText": ..., "dimensions": 256, "maxTokenCount": 5}.

Cause 5 — "expected a refusal, but the call succeeded: ['embedding', 'inputTextTokenCount']" for an inputText of 50,001 characters; the 50,000-character body was served, as AWS does.

Cause 6 — refusal message was 'Malformed input request: #/dimensions: 384 is not a valid enum value, please reformat your input and try again.', expected 'Malformed input request: #: only 1 subschema matches out of 2, please reformat your input and try again.' (ValidationException / HTTP 400 were correct).

## Steps to Reproduce
All against bedrock-runtime with modelId amazon.titan-embed-text-v2:0, contentType/accept application/json.

Cause 1: InvokeModel with body {"inputText":"lantern","dimensions":256,"normalize":true} — served. Then InvokeModelWithResponseStream with the identical body — expect HTTP 400 ValidationException "The model is unsupported for streaming."; the emulator answers "The provided model ID is not supported. Try again with valid model ID.".

Cause 2: (a) InvokeModel with {"inputText":"<any text>","dimensions":1024,"normalize":true} and read embeddingsByType — expect {"float": <the same array as "embedding">}; the key is absent. (b) InvokeModel with {"inputText":"<any text>","dimensions":256,"embeddingTypes":["binary"]} — expect no top-level "embedding" and embeddingsByType == {"binary": [0/1 x 256]}; the emulator returns the float "embedding" and no embeddingsByType.

Cause 3: InvokeModel with {"inputText":"","dimensions":256} — compare Error.Message with AWS's sentence (no "#/inputText: " segment).

Cause 4: InvokeModel with {"inputText":"<any text>","dimensions":256,"maxTokenCount":5} — expect HTTP 400 ValidationException "Malformed input request: extraneous key [maxTokenCount] is not permitted, please reformat your input and try again."; the emulator returns 200 with an embedding.

Cause 5: InvokeModel with {"inputText":"a"*50001,"dimensions":256} — expect HTTP 400 ValidationException naming maxLength 50000 and actual 50001; the emulator returns 200 with an embedding. The 50,000-character body must keep succeeding.

Cause 6: InvokeModel with {"inputText":"<any text>","dimensions":384} — compare Error.Message with AWS's "#: only 1 subschema matches out of 2" sentence; dimensions 256 and 512 must keep returning unit vectors of that length.
