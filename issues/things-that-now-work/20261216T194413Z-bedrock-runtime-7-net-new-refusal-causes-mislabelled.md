Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-runtime.converse-png-bytes-declared-as-jpeg-rejected bedrock-runtime.converse-stream-png-bytes-declared-jpeg-end-in-validation-event-rejected bedrock-runtime.converse-stream-text-bytes-declared-pdf-end-in-validation-event-rejected bedrock-runtime.converse-tool-result-under-the-assistant-role-rejected bedrock-runtime.apply-guardrail-arn-naming-another-region-rejected bedrock-runtime.apply-guardrail-version-length-and-leading-zero-rejected bedrock-runtime.bidirectional-stream-prompt-start-unlisted-output-sample-rate-rejected bedrock-runtime.bidirectional-stream-prompt-start-unlisted-voice-rejected bedrock-runtime.async-invoke-output-retention-window
Issue-Shape-Id: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Key: bedrock-runtime.converse-png-bytes-declared-as-jpeg-rejected|_refusal#8|AssertionError|raise AssertionError(f"expected the request to be refused, but it succeeded: {result!r}")
Issue-Key: bedrock-runtime.converse-stream-png-bytes-declared-jpeg-end-in-validation-event-rejected|run#13|AssertionError|assert error == expected, f"the mislabelled picture's stream ended with {error!r}, not {expected!r}"
Issue-Key: bedrock-runtime.converse-stream-text-bytes-declared-pdf-end-in-validation-event-rejected|run#11|AssertionError|assert error == expected, f"the mislabelled document's stream ended with {error!r}"
Issue-Key: bedrock-runtime.converse-tool-result-under-the-assistant-role-rejected|_refusal#9|AssertionError|raise AssertionError(
Issue-Key: bedrock-runtime.apply-guardrail-arn-naming-another-region-rejected|run#16|AssertionError|assert refused == ("ValidationException", _MISMATCH), (
Issue-Key: bedrock-runtime.apply-guardrail-version-length-and-leading-zero-rejected|run#13|AssertionError|assert nine == ("ValidationException", _MISSING), f"a nine-digit version answered {nine!r}"
Issue-Key: bedrock-runtime.bidirectional-stream-prompt-start-unlisted-output-sample-rate-rejected|__init__#2|AwsCrtError|).result(30)
Issue-Key: bedrock-runtime.bidirectional-stream-prompt-start-unlisted-voice-rejected|__init__#2|AwsCrtError|).result(30)
Issue-Key: bedrock-runtime.async-invoke-output-retention-window|run#10|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Trace-Services: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# bedrock-runtime: 7 net-new refusal causes — mislabelled image/document bytes accepted (sync and stream), assistant-role toolResult accepted, two ApplyGuardrail identifier/version refusals reworded, bidirectional stream unreachable, async-invoke never settles

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Converse

## Description
Seven net-new root causes on bedrock-runtime refusal and settlement paths.

Cause 1 of 7: Converse never checks an image content block's declared `format` against the actual bytes.
AWS: Smithy models ImageBlock.format as ImageFormat (values png, jpeg, gif, webp) with source bytes; the model cannot express the cross-member check, so recorded behavior only: PNG bytes declared as jpeg are refused with HTTP 400 ValidationException whose message is 'The model returned the following errors: The detected file MIME type image/png does not match the expected type image/jpeg. Reformat your input and try again.' Fixed text: 'The model returned the following errors: The detected file MIME type ', ' does not match the expected type ', '. Reformat your input and try again.'; variable parts: the sniffed MIME type and the MIME type implied by the declared `format`.
Emulator: the request succeeds with HTTP 200 and an assistant message (the constant notice text), so the mislabelled picture is accepted.
Why: a client that mislabels an attachment gets a 200 and an answer that cannot have come from the image, instead of a 400 telling it to reformat its input; the bug surfaces only against real AWS.
Fix: the Converse handler's request validation for image/document content blocks — sniff the source bytes' MIME type and compare it with the declared format before generation.
Traces: bedrock-runtime.converse-png-bytes-declared-as-jpeg-rejected.

Cause 2 of 7: ConverseStream never emits the in-stream validationException for mislabelled image or document bytes.
AWS: Smithy models ConverseStream's output as an event stream that can carry a validationException event; recorded behavior only: the HTTP response opens 200, and for PNG bytes declared jpeg (or plain-text bytes declared pdf) the stream ends with error code 'validationException' and the message 'The model returned the following errors: The detected file MIME type <sniffed> does not match the expected type <declared>. Reformat your input and try again.' — with no contentBlockDelta, no messageStop and no metadata event before it.
Emulator: the stream for the mislabelled picture and for the mislabelled document ends with no error at all (the check observes error == None), i.e. a normal finished message is delivered.
Why: a streaming client is handed a complete, apparently successful turn for input AWS refuses, so it never sees the error it must surface and never reformats the attachment.
Fix: the ConverseStream handler's content-block validation and its event-stream serializer — the same declared-format vs sniffed-MIME check as Cause 1, emitted as a validationException event that terminates the stream before any delta.
Traces: bedrock-runtime.converse-stream-png-bytes-declared-jpeg-end-in-validation-event-rejected, bedrock-runtime.converse-stream-text-bytes-declared-pdf-end-in-validation-event-rejected.

Cause 3 of 7: Converse accepts a toolResult block carried in an assistant-role turn.
AWS: Smithy models ToolResultBlock (required toolUseId, required content) and Message.role as ConversationRole; the conversation rule is documented rather than modeled, so recorded behavior only: replaying the model's toolUse and then sending the toolResult under role 'assistant' is refused with HTTP 400 ValidationException and the message 'messages.1.content: Tool use blocks and tool result blocks cannot be provided in the same turn.' Fixed text: ' content: Tool use blocks and tool result blocks cannot be provided in the same turn.'; variable part: the 'messages.<index>' path of the offending turn, taken from the request. The same result under role 'user' is accepted and its value reaches the final answer.
Emulator: the assistant-role toolResult conversation is accepted and answered with stopReason 'end_turn'.
Why: a client that builds its message history incorrectly gets a working conversation from the emulator and a 400 from AWS; the emulator also hides a genuine protocol error that would otherwise be caught in development.
Fix: the Converse/ConverseStream handler's message-history validation, in the per-turn role/content-block compatibility rules that run before generation.
Traces: bedrock-runtime.converse-tool-result-under-the-assistant-role-rejected.

Cause 4 of 7: ApplyGuardrail refuses a guardrail ARN naming another Region with the not-found message instead of the format message.
AWS: Smithy models ApplyGuardrail.guardrailIdentifier as an httpLabel with pattern ^(|([a-z0-9]+)|(arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:guardrail/[a-z0-9]+))$ — a foreign-Region ARN still satisfies the pattern. Recorded behavior only: an ARN that is well formed but names a Region other than the endpoint's is refused with HTTP 400 ValidationException and the message 'Guardrail was enabled but input is in incorrect format.' (entirely fixed text, no request values), while the ARN CreateGuardrail returned keeps applying before and after the refusal.
Emulator: the foreign-Region ARN is refused as ('ValidationException', 'The guardrail identifier or version provided in the request does not exist.') — the wrong message for this class, the one AWS reserves for an identifier/version that simply is not there.
Why: a client cannot distinguish 'you addressed the wrong Region' from 'this guardrail does not exist', so retry/diagnosis logic keyed on the message takes the wrong branch.
Fix: the ApplyGuardrail handler's guardrail-identifier resolution — classify a syntactically valid ARN whose Region differs from the serving Region as the format refusal, before the existence lookup.
Traces: bedrock-runtime.apply-guardrail-arn-naming-another-region-rejected.

Cause 5 of 7: ApplyGuardrail answers a generic 'The provided request is not valid' for guardrailVersion values that AWS classifies precisely.
AWS: Smithy models ApplyGuardrail.guardrailVersion as an httpLabel with pattern ^(|([1-9][0-9]{0,7})|(DRAFT))$. Recorded behavior only: version '99999999' and version '100000000' are both reported with HTTP 400 ValidationException 'The guardrail identifier or version provided in the request does not exist.' (fixed text, no request values), whereas version '0' fails the pattern and is refused with the constraint envelope '1 validation error detected: Value '<value>' at 'guardrailVersion' failed to satisfy constraint: Member must satisfy regular expression pattern: (([1-9][0-9]{0,7})|(DRAFT)|(ENFORCED))' — fixed text apart from the rejected value, which comes from the request.
Emulator: version '100000000' is refused as ('ValidationException', 'The provided request is not valid') — an emulator-authored generic sentence that is neither the missing-version message nor the constraint envelope. (The run stopped there, so the '0' case was not observed.)
Why: a client cannot tell a malformed version from an unpublished one, and a message-matching test or an operator reading the error gets no usable detail.
Fix: the ApplyGuardrail handler's guardrailVersion validation and its error serializer — apply the modeled pattern to produce the constraint envelope, and the existence lookup to produce the missing-identifier-or-version message.
Traces: bedrock-runtime.apply-guardrail-version-length-and-leading-zero-rejected.

Cause 6 of 7: InvokeModelWithBidirectionalStream's prompt-start validation cannot be reached because the HTTPS front door refuses the HTTP/2 negotiation.
AWS: Smithy binds InvokeModelWithBidirectionalStream over an HTTP/2 event stream; recorded behavior only: the connection negotiates, and a promptStart naming an unlisted output sample rate (44100 instead of the listed 24000) or an unlisted voice ('nobody' instead of a listed voice) is refused with a validation error delivered on the stream.
Emulator: the client never gets a connection — the TLS handshake fails with AWS_IO_TLS_ERROR_NEGOTIATION_FAILURE, so no request is ever served and no refusal can be observed. This is the emulator's own front door refusing h2 in ALPN, the same failure the open issue 20261205T221525Z-bedrock-runtime-invokemodelwithbidirectionalstream-is-unreachable-the-https-front.md describes; these two checks were reported as net-new and are recorded here so their replay keys are carried.
Why: the whole bidirectional (speech) data plane is unusable, and every prompt-start validation rule behind it is unverifiable.
Fix: the bedrock-runtime HTTPS front door's TLS/ALPN configuration must offer h2, and the InvokeModelWithBidirectionalStream handler must then validate promptStart's audioOutputConfiguration sampleRate and voiceId against the model's listed values.
Traces: bedrock-runtime.bidirectional-stream-prompt-start-unlisted-output-sample-rate-rejected, bedrock-runtime.bidirectional-stream-prompt-start-unlisted-voice-rejected.

Cause 7 of 7: a Completed async invoke is never observable, so the output-retention scenario never reaches a terminal status.
AWS: Smithy models GetAsyncInvoke/ListAsyncInvokes with an AsyncInvokeStatus that reaches Completed and an outputDataConfig s3Uri that stays resolvable afterwards; recorded behavior only: the invoke settles Completed and the record and its S3 artifact are still readable afterwards.
Emulator: the check makes no progress and is cut off at the harness budget ("Check timed out after 60.0s") — no terminal status and no artifact are ever observed, consistent with the open issue 20261024T094806Z-bedrock-runtime-async-invoke-startasyncinvoke-over-validates-modelinput.md reporting that async jobs never reach Completed, which does not carry this check's replay key. Note: this cause is grounded only in a timeout, so a fixer should confirm whether the budget or the never-settling job is what the replay shows.
Why: a polling client loops forever; no code path that waits for an async invoke's output can be exercised.
Fix: the StartAsyncInvoke/GetAsyncInvoke handlers and the async-invoke state machine — a submitted invoke must progress to a terminal status and keep its output location resolvable.
Traces: bedrock-runtime.async-invoke-output-retention-window.

## Evidence
Cause 1 — bedrock-runtime.converse-png-bytes-declared-as-jpeg-rejected: expected ValidationException 'The model returned the following errors: The detected file MIME type image/png does not match the expected type image/jpeg. Reformat your input and try again.'; actual HTTP 200 with output.message.content[0].text = 'No language model runs in this emulator. amazon.nova-lite-v1:0 generated no text for this request.', stopReason 'end_turn'.
Cause 2 — bedrock-runtime.converse-stream-png-bytes-declared-jpeg-end-in-validation-event-rejected: "the mislabelled picture's stream ended with None, not ('validationException', 'The model returned the following errors: The detected file MIME type image/png does not match the expected type image/jpeg. Reformat your input and try again.')". bedrock-runtime.converse-stream-text-bytes-declared-pdf-end-in-validation-event-rejected: "the mislabelled document's stream ended with None" (expected ('validationException', '... detected file MIME type text/plain does not match the expected type application/pdf ...')).
Cause 3 — bedrock-runtime.converse-tool-result-under-the-assistant-role-rejected: "Converse accepted the conversation it should refuse; stopReason='end_turn'"; expected ('ValidationException', 'messages.1.content: Tool use blocks and tool result blocks cannot be provided in the same turn.').
Cause 4 — bedrock-runtime.apply-guardrail-arn-naming-another-region-rejected: "the ARN naming Region us-east-1 answered ('ValidationException', 'The guardrail identifier or version provided in the request does not exist.')"; expected ('ValidationException', 'Guardrail was enabled but input is in incorrect format.').
Cause 5 — bedrock-runtime.apply-guardrail-version-length-and-leading-zero-rejected: "a nine-digit version answered ('ValidationException', 'The provided request is not valid')"; expected ('ValidationException', 'The guardrail identifier or version provided in the request does not exist.').
Cause 6 — bedrock-runtime.bidirectional-stream-prompt-start-unlisted-output-sample-rate-rejected and bedrock-runtime.bidirectional-stream-prompt-start-unlisted-voice-rejected: awscrt.exceptions.AwsCrtError: AWS_IO_TLS_ERROR_NEGOTIATION_FAILURE: TLS (SSL) negotiation failed.
Cause 7 — bedrock-runtime.async-invoke-output-retention-window: 'Check timed out after 60.0s'; no Completed status observed.

## Steps to Reproduce
Cause 1: Converse amazon.nova-lite-v1:0 with a content block {'image': {'format': 'jpeg', 'source': {'bytes': <PNG bytes>}}} plus a text block — AWS refuses 400 ValidationException with the MIME-mismatch message; the emulator answers 200.
Cause 2: the same mislabelled image, and a {'document': {'format': 'pdf', 'source': {'bytes': <plain text bytes>}}} block, via ConverseStream — AWS opens 200 and ends the stream with a validationException event before any delta; the emulator streams a complete message with no error.
Cause 3: Converse with a forced tool, then resend the history with the toolResult block under role 'assistant' — AWS refuses 400 ValidationException 'messages.1.content: Tool use blocks and tool result blocks cannot be provided in the same turn.'; the emulator answers stopReason 'end_turn'.
Cause 4: CreateGuardrail, wait for READY, then ApplyGuardrail with the returned ARN rewritten to another Region — AWS refuses 400 ValidationException 'Guardrail was enabled but input is in incorrect format.'; the emulator reports the identifier/version as nonexistent.
Cause 5: ApplyGuardrail on a READY guardrail with guardrailVersion='100000000' (and '0') — AWS answers the missing-version message (and the pattern-constraint envelope for '0'); the emulator answers 'The provided request is not valid'.
Cause 6: open an InvokeModelWithBidirectionalStream connection to the emulator's HTTPS endpoint with h2 in ALPN — the TLS handshake fails instead of negotiating.
Cause 7: StartAsyncInvoke a video model with an S3 outputDataConfig and poll GetAsyncInvoke — AWS reaches Completed with a resolvable s3Uri; the emulator never reports a terminal status.
