Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-runtime.bidirectional-stream-prompt-start-unlisted-voice-rejected bedrock-runtime.bidirectional-stream-prompt-start-unlisted-output-sample-rate-rejected
Issue-Shape-Id: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Key: bedrock-runtime.bidirectional-stream-prompt-start-unlisted-voice-rejected|__init__#2|AwsCrtError|).result(30)
Issue-Key: bedrock-runtime.bidirectional-stream-prompt-start-unlisted-output-sample-rate-rejected|__init__#2|AwsCrtError|).result(30)
Issue-Finder-Service: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Trace-Services: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Commit: d9e33186181ab21ca7aa7e12c2e4563609a525c2

# bedrock-runtime: InvokeModelWithBidirectionalStream promptStart audio-configuration refusals are ungradable — the announced HTTPS endpoint still fails TLS/ALPN negotiation for h2, so the unlisted-voiceId and unlisted-sampleRateHertz validationException legs never run

> _Note: this issue was identified against the code base at commit `d9e33186181ab21ca7aa7e12c2e4563609a525c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeModelWithBidirectionalStream

## Description
Cause 1 of 1: the bedrock-runtime HTTPS front door the emulator announces aborts the TLS handshake instead of negotiating `h2` in ALPN, so the HTTP/2-only duplex data plane (InvokeModelWithBidirectionalStream) can never be opened. As a result the two promptStart audio-output-configuration validation legs of that operation — an unlisted `voiceId` and an unlisted `sampleRateHertz` — are never exercised at all. Failing check ids for this cause: bedrock-runtime.bidirectional-stream-prompt-start-unlisted-voice-rejected, bedrock-runtime.bidirectional-stream-prompt-start-unlisted-output-sample-rate-rejected.

AWS: Smithy (services/service-com-amazonaws-bedrockruntime-amazonbedrockfrontendservice/smithy-model/com-amazonaws-bedrockruntime-amazonbedrockfrontendservice.json) models InvokeModelWithBidirectionalStream as `POST /model/{modelId}/invoke-with-bidirectional-stream` returning HTTP 200, with both the input and output `body` members @streaming + @httpPayload (an `application/vnd.amazon.eventstream` request body AND response body on a single exchange, which is expressible only over HTTP/2); its modeled client errors include ValidationException (httpError 400), ResourceNotFoundException (404), AccessDeniedException (403), ModelStreamErrorException (424) and ThrottlingException (429). The in-stream event vocabulary (sessionStart / promptStart / contentStart / textInput / audioInput / contentEnd / promptEnd / sessionEnd) is recorded behavior only — the Smithy model types the body as an opaque streaming union here. Recorded: the real endpoint advertises `h2` alongside `http/1.1` in the TLS ALPN extension; a promptStart whose audioOutputConfiguration names a LISTED voice (`tiffany`) at a LISTED rate (24000 Hz) opens a session answered `:status 200`, `content-type: application/vnd.amazon.eventstream`, with `:message-type: event` frames including a usageEvent whose totalInputTokens is greater than zero. A promptStart carrying an UNLISTED voiceId is refused on that same 200 stream by exactly one `exception` frame of type `validationException` whose body has ONLY a `message` member, with no event frame preceding it and none following it; after the `RequestId=<uuid> : ` prefix the message's fixed text is `Received invalid id: '<voiceId>'. Please check AWS documentation for valid voiceIds.` — the quoted id is the voiceId taken from the request, the rest is AWS's fixed wording for that class. A promptStart whose audioOutputConfiguration names a sampleRateHertz outside the closed set is refused the same way with the fixed text `Error(s):\nError 1 : Invalid audio format: audio/lpcm;sample-rate=<rate>;sample-size-bits=<bits>;channel-count=<channels>;encoding=<encoding>. Expected LPCM format with sample rate in [8000, 16000, 24000], sample size bits of 16 and channel count of 1` — the sample-rate/sample-size-bits/channel-count/encoding values are echoed from the request's audioOutputConfiguration, the bracketed accepted set and the trailing sentence are fixed. The `RequestId=<uuid>` prefix value itself is per-run and is not part of the requirement.

Emulator: pointing an HTTP/2 client at the endpoint the emulator itself announces for bedrock-runtime makes the server fail ALPN negotiation rather than select `h2`. Both checks die in the transport before any HTTP request is written: `awscrt.exceptions.AwsCrtError: AWS_IO_TLS_ERROR_NEGOTIATION_FAILURE: TLS (SSL) negotiation failed`. No `:status`, no headers and zero response bytes are ever observed, so neither the served 200/usageEvent leg nor either validationException frame can be produced or graded. Host and port are per-run values and are not the requirement — the origin is the one the emulator announced, so the refusal is the emulator's and not the runner's network (HTTP/1.1 calls to the same announced endpoint succeed in this same replay: bedrock-runtime passed 73/147 unary checks).

Why: a client relying on AWS's behavior cannot open a bidirectional (speech-to-speech / Nova Sonic style) session at all, and a TLS handshake failure is classified by SDKs as a retryable connectivity or certificate fault rather than a permanent 400 or an unimplemented feature. Specifically for these two legs, a client that sends a mistyped voiceId or an unsupported output sample rate gets a transport error instead of the 200-plus-validationException frame AWS returns, so it cannot discover which field of its audioOutputConfiguration is wrong or that the accepted LPCM sample rates are [8000, 16000, 24000].

Fix: the HTTPS front door's TLS configuration for the bedrock-runtime endpoint — advertise `h2` in the ALPN protocol list alongside `http/1.1` and serve HTTP/2 — and then, in the InvokeModelWithBidirectionalStream handler, the promptStart validation stage: validate audioOutputConfiguration.voiceId against the served voice list and audioOutputConfiguration.sampleRateHertz/sampleSizeBits/channelCount against the LPCM constraints, emitting a single `validationException` event-stream frame (message-only body) on the open 200 stream before any output event, and emitting no further frames afterwards.

Related: open issue 20261205T221525Z-bedrock-runtime-invokemodelwithbidirectionalstream-is-unreachable-the-https-front.md reports the same ALPN/h2 gap and open issue 20261118T165638Z-bedrock-runtime-the-https-front-door-refuses-h2.md reports it for ConverseStream, but NEITHER carries the replay key of these two promptStart audio-configuration checks, so closing those two issues would leave both of these legs unrun.

Traces: bedrock-runtime.bidirectional-stream-prompt-start-unlisted-voice-rejected and bedrock-runtime.bidirectional-stream-prompt-start-unlisted-output-sample-rate-rejected, the only two bedrock-runtime bidirectional-stream failures in this replay marked neither "ALREADY FILED" nor "OWNED by". Smithy cited above: services/service-com-amazonaws-bedrockruntime-amazonbedrockfrontendservice/smithy-model/com-amazonaws-bedrockruntime-amazonbedrockfrontendservice.json.

## Evidence
Replayed behavioral suite simparity-behavioral-aws-v1: 135/228 passed overall; bedrock-runtime 73/147 (50%), 74 failed.

[error] bedrock-runtime.bidirectional-stream-prompt-start-unlisted-voice-rejected
[error] bedrock-runtime.bidirectional-stream-prompt-start-unlisted-output-sample-rate-rejected
  both: File "_base.py", line 401, in __get_result / raise self._exception
        awscrt.exceptions.AwsCrtError: AWS_IO_TLS_ERROR_NEGOTIATION_FAILURE: TLS (SSL) negotiation failed

Observed: TLS/ALPN negotiation fails against the endpoint the emulator announces for bedrock-runtime; no HTTP/2 session is established, status is None, zero response bytes, so no event-stream frame of any kind is returned.

Expected (unlisted voice, model amazon.nova-2-sonic-v1:0, promptStart.audioOutputConfiguration = {mediaType: audio/lpcm, sampleRateHertz: 24000, sampleSizeBits: 16, channelCount: 1, voiceId: <unlisted>, encoding: base64, audioType: SPEECH}):
  HTTP :status 200, content-type: application/vnd.amazon.eventstream;
  exactly one frame, an `exception` frame of type `validationException`, body keys == {"message"};
  message after stripping the `RequestId=<uuid> : ` prefix:
    Received invalid id: '<voiceId from the request>'. Please check AWS documentation for valid voiceIds.
  no event frame before it and no frame after it.

Expected (unlisted output sample rate, same model, voiceId=tiffany, sampleRateHertz=<unlisted, e.g. a rate outside [8000,16000,24000]>):
  HTTP :status 200, content-type: application/vnd.amazon.eventstream;
  exactly one `validationException` exception frame, body keys == {"message"};
  message after stripping the `RequestId=<uuid> : ` prefix:
    Error(s):\nError 1 : Invalid audio format: audio/lpcm;sample-rate=<rate>;sample-size-bits=16;channel-count=1;encoding=base64. Expected LPCM format with sample rate in [8000, 16000, 24000], sample size bits of 16 and channel count of 1
  (fixed text: everything except the echoed sample-rate/sample-size-bits/channel-count/encoding values, which come from the request's audioOutputConfiguration).

Control leg in both checks, also ungradable today: the LISTED voice at 24000 Hz must open with :status 200 and deliver event frames including a usageEvent with totalInputTokens > 0.

The HTTP/1.1 unary calls of this emulator's bedrock-runtime endpoint answer normally in the same replay, so this is a server-side ALPN gap, not a runner network or missing-tool condition.

## Steps to Reproduce
1. Point an HTTP/2-only client at the endpoint the emulator announces for bedrock-runtime (e.g. the SDK's awscrt event-stream transport used by bedrock-runtime:invoke_model_with_bidirectional_stream, or `node -e 'require("node:http2").connect(ORIGIN)'`). Expect ALPN to select `h2`; observe AWS_IO_TLS_ERROR_NEGOTIATION_FAILURE / a fatal no_application_protocol alert and no session.
2. With h2 available, open `:method POST`, `:path /model/amazon.nova-2-sonic-v1%3A0/invoke-with-bidirectional-stream`, `content-type: application/vnd.amazon.eventstream`, SigV4-signed with `x-amz-content-sha256: STREAMING-AWS4-HMAC-SHA256-EVENTS` and per-event chained `:chunk-signature` headers.
3. Send sessionStart, then promptStart with audioOutputConfiguration {mediaType: audio/lpcm, sampleRateHertz: 24000, sampleSizeBits: 16, channelCount: 1, voiceId: 'tiffany', encoding: base64, audioType: SPEECH}, then a SYSTEM TEXT contentStart/textInput/contentEnd, a USER AUDIO contentStart + a few audioInput frames of silence + contentEnd, promptEnd, sessionEnd. Expect :status 200 and only `:message-type: event` frames, including a usageEvent whose totalInputTokens > 0.
4. Repeat step 3 but set promptStart.audioOutputConfiguration.voiceId to an id that is not on the served list. Expect :status 200 and exactly one `validationException` exception frame whose only body member is `message`, reading `RequestId=<uuid> : Received invalid id: '<that voiceId>'. Please check AWS documentation for valid voiceIds.`, with no event frame before it and no frame after it.
5. Repeat step 3 but set promptStart.audioOutputConfiguration.sampleRateHertz to a rate outside [8000, 16000, 24000] (e.g. 44100). Expect :status 200 and exactly one `validationException` exception frame reading `RequestId=<uuid> : Error(s):\nError 1 : Invalid audio format: audio/lpcm;sample-rate=44100;sample-size-bits=16;channel-count=1;encoding=base64. Expected LPCM format with sample rate in [8000, 16000, 24000], sample size bits of 16 and channel count of 1`.
6. Re-replay bedrock-runtime.bidirectional-stream-prompt-start-unlisted-voice-rejected and bedrock-runtime.bidirectional-stream-prompt-start-unlisted-output-sample-rate-rejected to confirm.
