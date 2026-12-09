Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-runtime-count-tokens-input-forms-agree
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-runtime-count-tokens-input-forms-agree
Issue-Shape-Id: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Key: bedrock-runtime|CountTokens|2xx->2xx|$.inputTokens
Issue-Key: bedrock-runtime|CountTokens|4xx->2xx|$.message
Issue-Key: bedrock-runtime|CountTokens|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: bedrock-runtime|CountTokens|4xx->2xx|status
Issue-Key: bedrock-runtime|Converse|2xx->2xx|$.usage.cacheReadInputTokenCount
Issue-Key: bedrock-runtime|Converse|2xx->2xx|$.usage.cacheReadInputTokens
Issue-Key: bedrock-runtime|Converse|2xx->2xx|$.usage.cacheWriteInputTokenCount
Issue-Key: bedrock-runtime|Converse|2xx->2xx|$.usage.cacheWriteInputTokens
Issue-Key: bedrock-runtime|Converse|2xx->2xx|$.usage.inputTokens
Issue-Key: bedrock-runtime|Converse|2xx->2xx|$.usage.totalTokens
Issue-Commit: dc88739b64736e2bdccc32f4085b65cdca4fb9de

# bedrock-runtime token accounting is not derived from the request: CountTokens and Converse usage are constants and the unsupported-model refusal is missing

> _Note: this issue was identified against the code base at commit `dc88739b64736e2bdccc32f4085b65cdca4fb9de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CountTokens

## Description
THREE CAUSES on the bedrock-runtime token-accounting surface (CountTokens and the Converse `usage` block). All three are the same underlying fault seen from three sides: the emulator never tokenizes the request, so every token number it serves is a fixed placeholder and the one model-capability refusal that CountTokens owns is never raised. Model read for all three: services/service-com-amazonaws-bedrockruntime-amazonbedrockfrontendservice/smithy-model/com-amazonaws-bedrockruntime-amazonbedrockfrontendservice.json.

Cause 1 of 3 - CountTokens serves a constant inputTokens instead of the token count of the submitted input.
AWS: Smithy CountTokens -> POST /model/{modelId}/count-tokens, input `input` -> CountTokensInput, a union of {invokeModel: InvokeModelTokensRequest, converse: ConverseTokensRequest}; output member `inputTokens` -> Integer, @required. The operation doc states the returned count 'will match the token count that would be charged if the same input were sent to the model in an InvokeModel or Converse request' and that 'Token counting is model-specific because different models use different tokenization strategies'. So inputTokens is a FUNCTION of the request's content (and the model's tokenizer): the same text submitted through the `invokeModel` arm and through the `converse` arm must produce the SAME count, and a different text must produce a different count.
Emulator: inputTokens comes back as the same fixed number for every request body, independent of the text submitted and of the input form - on this fixture every one of the three CountTokens steps answered 200 with inputTokens=10 where the recording has 33. The two input forms 'agree' only because both are the same constant.
Why: CountTokens exists so a client can estimate cost and fit a prompt inside a model's token limit before paying for inference. A constant answer makes every such estimate wrong, silently: prompt-trimming loops converge on the wrong length, budget/quota pre-checks pass prompts that AWS will reject, and cost projections are meaningless. Nothing in the response signals that the number is synthetic.
Fix: the CountTokens handler's counting stage - count tokens over the decoded CountTokensInput (both the invokeModel raw-body arm and the converse messages/system arm) with a per-model tokenization, rather than returning a fixed value.
Traces: bedrock-runtime-count-tokens-input-forms-agree#task#1 (representative; same cluster also covers task#2 and task#3).

Cause 2 of 3 - CountTokens accepts a model that does not support token counting and answers 200 instead of refusing it (OVER-PERMISSIVE).
AWS: CountTokens is only supported for models whose tokenizer Bedrock can run; for a model that does not support it the request is refused with the modeled ValidationException (Smithy: errorKind client, httpError 400, member `message` -> NonBlankString), i.e. HTTP 400 with the x-amzn-errortype header naming the error shape and body message 'The provided model doesn't support counting tokens.' That message is entirely FIXED text for this error class - it carries no value taken from the request or from emulator state, so it must be reproduced verbatim.
Emulator: the same request is answered HTTP 200 with a normal CountTokensResponse body; there is no `message` member and no x-amzn-errortype header at all (recorded expectation: status 400, $.message 'The provided model doesn't support counting tokens.', x-amzn-errortype present).
Why: a client probing whether a model supports token counting is told 'yes, and the count is N' for a model AWS refuses. Feature-detection branches take the wrong path, and the bogus count from Cause 1 is then propagated as if it were authoritative. Error-handling code around CountTokens is never exercised here but is on the hot path in production.
Fix: the CountTokens handler's model-capability validation (before counting, decide whether the resolved model supports token counting and map the unsupported case to ValidationException/400 with the fixed message above).
Traces: bedrock-runtime-count-tokens-input-forms-agree#task#4.

Cause 3 of 3 - the Converse response's `usage` block is a constant and omits the cache-token members.
AWS: Smithy ConverseResponse member `usage` -> TokenUsage, @required, with @required inputTokens / outputTokens / totalTokens (Integer, @range min 0; totalTokens documented as 'The total of input tokens and tokens generated by the model') plus optional cacheReadInputTokens and cacheWriteInputTokens (Integer, @range min 0). inputTokens must be the count of the tokens actually sent for that turn - the SAME number CountTokens reports for the equivalent input (Cause 1) - and totalTokens must equal inputTokens + outputTokens. The recording additionally carries cacheReadInputTokens, cacheWriteInputTokens and the cacheReadInputTokenCount / cacheWriteInputTokenCount pair as 0 on a turn with no prompt cache in play; the *TokenCount spellings are not modeled members, so for those two: recorded behavior only - the recording shows the service emitting both spellings, zero-valued, on every non-cached turn.
Emulator: Converse answers 200 but with the same fixed usage numbers for any prompt (inputTokens=10, totalTokens=11 where the recording has 17 and 18), and the cache members are absent entirely rather than present and zero. inputTokens does not agree with what CountTokens reports for the same input, so the two surfaces contradict each other.
Why: per-invocation token accounting is the basis of cost attribution, rate/quota budgeting and prompt-cache effectiveness measurement. A constant usage block makes all of it a no-op, and because the cache members are missing rather than zero, a client reading usage['cacheReadInputTokens'] gets a KeyError against the emulator where AWS hands it 0 - so cache-aware clients fail on the shape, not just the value.
Fix: the Converse handler's usage accounting / response serializer - derive inputTokens from the submitted messages+system with the same tokenizer CountTokens uses, set totalTokens = inputTokens + outputTokens, and always emit the cache-token members on a turn with no cache hit.
Traces: bedrock-runtime-count-tokens-input-forms-agree#task#5.

Related but NOT covering these: the open issues 'bedrock-runtime generation stage serves a constant emulator-notice string ...' (20261028T194707Z) and 'bedrock-runtime synchronous inference: guardrailConfig and toolConfig silently ignored ...' (20261023T232022Z) concern the generated TEXT and the guardrail/tool/stream contracts, not token counting; neither names CountTokens or the usage block's derivation, and neither carries these fixture steps' replay keys.

## Evidence
Wire corpus simparity-wire-aws-v1, fixture bedrock-runtime-count-tokens-input-forms-agree: 5 of its steps diverged, clustered into the 3 causes above. Emulator was up (/__admin/health 200, data listener accepting); all steps were answered, so this is a fidelity divergence, not a bootstrap gap.

Cause 1 - step task#1 (cluster also covers task#2, task#3), operation CountTokens, expected status 200, actual 200:
  $.inputTokens: value_mismatch (expected 33, got 10)

Cause 2 - step task#4, operation CountTokens, expected status 400, actual 200:
  status: expected 400, got 200
  $.message: missing (expected "The provided model doesn't support counting tokens.", got None)
  $headers.x-amzn-errortype: missing (expected shaped error type, got None)

Cause 3 - step task#5, operation Converse, expected status 200, actual 200:
  $.usage.inputTokens: value_mismatch (expected 17, got 10)
  $.usage.totalTokens: value_mismatch (expected 18, got 11)
  $.usage.cacheReadInputTokens: missing (expected 0, got None)
  $.usage.cacheWriteInputTokens: missing (expected 0, got None)
  $.usage.cacheReadInputTokenCount: missing (expected 0, got None)
  $.usage.cacheWriteInputTokenCount: missing (expected 0, got None)

Model evidence (smithy_query, services/service-com-amazonaws-bedrockruntime-amazonbedrockfrontendservice/smithy-model/com-amazonaws-bedrockruntime-amazonbedrockfrontendservice.json): CountTokens input {modelId @httpLabel @required, input -> CountTokensInput @required}, output {inputTokens -> Integer @required}, errors include ValidationException (client, 400); CountTokensInput is a union {invokeModel, converse}; TokenUsage members inputTokens/outputTokens/totalTokens @required @range(min 0), cacheReadInputTokens/cacheWriteInputTokens optional @range(min 0); ConverseResponse.usage -> TokenUsage @required. The recorded numbers 33 / 17 / 18 are that recording's inputs' counts and are NOT the requirement - the requirement is that the count is derived from the request with a per-model tokenizer and that CountTokens and Converse.usage agree for the same input.

## Steps to Reproduce
1. git_clone the repo and let the emulator build and boot from that checkout.
2. Call replay_wire_corpus() and look at fixture bedrock-runtime-count-tokens-input-forms-agree, steps task#1..task#5.
3. Cause 1: POST /model/{modelId}/count-tokens with input={"converse": {...}} and then the equivalent input={"invokeModel": {"body": ...}} for a token-counting-capable model, then again with a clearly longer prompt. Expected: inputTokens equal for the two equivalent forms and larger for the longer prompt; observed: the same fixed value (10) in every case.
4. Cause 2: POST /model/{modelId}/count-tokens naming a model that does not support token counting. Expected: HTTP 400, x-amzn-errortype naming ValidationException, body message "The provided model doesn't support counting tokens."; observed: HTTP 200 with a CountTokensResponse body and no message/errortype.
5. Cause 3: POST /model/{modelId}/converse with a multi-message conversation, then with a different, longer conversation. Expected: usage.inputTokens tracks the submitted content and equals what CountTokens returns for the same input, usage.totalTokens = inputTokens + outputTokens, and usage.cacheReadInputTokens / cacheWriteInputTokens (and the recorded cacheReadInputTokenCount / cacheWriteInputTokenCount) present as 0 on an uncached turn; observed: usage.inputTokens=10 and usage.totalTokens=11 for any prompt, and all four cache members absent.
6. Re-replay the fixture steps listed in Issue-Trace/Issue-Step and Issue-Trace-Ids to confirm all three causes are closed.
