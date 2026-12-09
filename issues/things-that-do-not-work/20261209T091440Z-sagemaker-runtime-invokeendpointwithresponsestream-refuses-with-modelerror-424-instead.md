Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-runtime-response-stream-echo-payload-parts
Issue-Step: task#15
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-runtime-response-stream-echo-payload-parts
Issue-Shape-Id: com.amazonaws.sagemakerruntime#AmazonSageMakerRuntime
Issue-Key: sagemaker-runtime|InvokeEndpointWithResponseStream|2xx->4xx|$.__wire_eventstream__
Issue-Key: sagemaker-runtime|InvokeEndpointWithResponseStream|2xx->4xx|$headers.content-type
Issue-Key: sagemaker-runtime|InvokeEndpointWithResponseStream|2xx->4xx|$headers.x-amzn-invoked-production-variant
Issue-Key: sagemaker-runtime|InvokeEndpointWithResponseStream|2xx->4xx|$headers.x-amzn-sagemaker-content-type
Issue-Key: sagemaker-runtime|InvokeEndpointWithResponseStream|2xx->4xx|status
Issue-Commit: e6a43bfa9b41f498c52f78685bb944c362d3589b

# sagemaker-runtime InvokeEndpointWithResponseStream refuses with ModelError 424 instead of serving an eventstream response

> _Note: this issue was identified against the code base at commit `e6a43bfa9b41f498c52f78685bb944c362d3589b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeEndpointWithResponseStream

## Description
Cause 1 of 1: InvokeEndpointWithResponseStream never produces a streaming response. A well-formed invocation against an existing, InService endpoint is refused with HTTP 424 ModelError and a JSON body instead of a 200 whose payload is an `application/vnd.amazon.eventstream` frame sequence.

AWS: Smithy model services/service-com-amazonaws-sagemakerruntime-amazonsagemakerruntime/smithy-model/com-amazonaws-sagemakerruntime-amazonsagemakerruntime.json — InvokeEndpointWithResponseStream is POST /endpoints/{EndpointName}/invocations-response-stream with http success code 200. Its output member `Body` targets the union `ResponseStream` and is @required, @httpPayload and @streaming; `ResponseStream` has members PayloadPart (structure with an @eventPayload blob member `Bytes`), ModelStreamError and InternalStreamFailure. A successful invocation therefore returns 200 with `Content-Type: application/vnd.amazon.eventstream` and one or more `PayloadPart` event frames carrying the model's bytes. The output also binds three response headers: `ContentType` -> `X-Amzn-SageMaker-Content-Type`, `InvokedProductionVariant` -> `x-Amzn-Invoked-Production-Variant`, and `CustomAttributes` -> `X-Amzn-SageMaker-Custom-Attributes`; `InvokedProductionVariant` must name the production variant that actually served the request, and `ContentType` must carry the content type the container emitted. 424 is modeled for `ModelError` only — documented as "Model (owned by the customer in the container) returned 4xx or 5xx error code" — i.e. it is reserved for a container that itself answered with an error, not for a healthy endpoint that returns a payload. A 424 ModelError body carries `Message`, and optionally `OriginalStatusCode`, `OriginalMessage` and `LogStreamArn`.

Emulator: the replayed step returns status 424 with `content-type: application/json`. There is no eventstream payload at all (`$.__wire_eventstream__` expected a single `PayloadPart` frame whose decoded JSON carries the model's echoed keys, got None), and both bound response headers are absent: `x-amzn-invoked-production-variant` missing (recording has the serving variant, e.g. `primary`) and `x-amzn-sagemaker-content-type` missing (recording has `application/json`, the content type the container emitted). So the emulator is answering the streaming operation with the modeled ModelError refusal rather than implementing the response stream. Note the endpoint it was invoked against was created and described successfully in the same fixture's setup phase, so this is not a missing-endpoint condition.

Why: a client calling InvokeEndpointWithResponseStream gets a hard 424 ModelError for every request, so streaming inference is unusable. AWS SDK streaming clients also key off `Content-Type: application/vnd.amazon.eventstream` to hand the body to the eventstream decoder; an `application/json` body cannot be decoded into `ResponseStream` members, so even a success body in this shape would fail SDK-side deserialization. And because 424/ModelError specifically means "your container returned an error", callers mis-attribute an emulator gap to their own model container, and retry/alarm logic built on ModelError fires spuriously. Missing `x-Amzn-Invoked-Production-Variant` additionally breaks A/B and shadow-variant routing checks that read which variant served a request.

Fix: the InvokeEndpointWithResponseStream handler and its serializer in the sagemaker-runtime service crate. The handler must stop falling through to the ModelError(424) path for a healthy endpoint and instead build the `ResponseStream` output: emit HTTP 200 with `Content-Type: application/vnd.amazon.eventstream`, frame the model's response bytes as one or more `PayloadPart` events with the bytes in the @eventPayload `Bytes` member, and set the header-bound output members from the invocation — `X-Amzn-SageMaker-Content-Type` from the content type the simulated container produced, `x-Amzn-Invoked-Production-Variant` from the production variant selected for the request (resolved against the endpoint's variants in state, honoring X-Amzn-SageMaker-Target-Variant), and `X-Amzn-SageMaker-Custom-Attributes` when the container sets them. Reserve the 424 ModelError response, with its `Message` plus the optional `OriginalStatusCode`/`OriginalMessage`/`LogStreamArn` members, for the case where the simulated container genuinely answers 4xx/5xx. Error-path frames (`ModelStreamError`, `InternalStreamFailure`) belong inside the stream as union members, not as a replacement for the whole response.

Traces: fixture sagemaker-runtime-response-stream-echo-payload-parts, step task#15 (operation InvokeEndpointWithResponseStream, expected 200, actual 424).

Related open issues (neither covers this): 20261029T233857Z-sagemaker-runtime-drops-errorcode-message-from-refusal-bodies.md covers ErrorCode/Message fields and validation ordering in InvokeEndpoint refusal bodies, and 20261031T024432Z-sagemaker-runtime-validationerror-constraint-message-renders-the-member.md covers @pattern rendering in ValidationError messages. This issue is about the streaming operation producing no eventstream response at all.

## Evidence
Replay of fixture `sagemaker-runtime-response-stream-echo-payload-parts`, step `task#15`, operation InvokeEndpointWithResponseStream (service sagemaker-runtime), verdict mismatch:

  status: expected 200, got 424
  $.__wire_eventstream__: missing (expected [{'type': 'PayloadPart', 'keys': ['features', 'label']}], got None)
  $headers.x-amzn-invoked-production-variant: missing (expected 'primary', got None)
  $headers.x-amzn-sagemaker-content-type: missing (expected 'application/json', got None)
  $headers.content-type: value_mismatch (expected 'application/vnd.amazon.eventstream', got 'application/json')

Expected (AWS, per the Smithy model's http success code 200 and @streaming @httpPayload `Body: ResponseStream`): HTTP 200, `Content-Type: application/vnd.amazon.eventstream`, at least one `PayloadPart` event frame whose `Bytes` payload is the model's response, plus response headers `x-Amzn-Invoked-Production-Variant` (the variant that served the request) and `X-Amzn-SageMaker-Content-Type` (the container's content type). The frame contents, the variant name and the content type shown above are this recording's values filling that template; the fixed requirements are the 200 status, the `application/vnd.amazon.eventstream` content type, the presence of PayloadPart framing, and the presence of the two bound headers.

Actual (emulator): HTTP 424 — the status modeled exclusively for `ModelError` ("Model ... returned 4xx or 5xx error code") — with a non-streaming `application/json` body, no eventstream framing, and neither bound response header set. The endpoint had already been created and successfully described in the same fixture's setup phase (setup#14 DescribeEndpoint returned 200), so no missing-endpoint or not-InService condition justifies the refusal.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Fixture `sagemaker-runtime-response-stream-echo-payload-parts` creates a SageMaker endpoint with a single production variant and confirms it via DescribeEndpoint (setup#14 -> 200).
4. Step `task#15` issues POST /endpoints/{EndpointName}/invocations-response-stream with a JSON inference body against that endpoint.
5. Observe HTTP 424 with `content-type: application/json` and no eventstream frames, instead of HTTP 200 with `content-type: application/vnd.amazon.eventstream`, a `PayloadPart` frame carrying the model's bytes, and the `x-amzn-invoked-production-variant` / `x-amzn-sagemaker-content-type` response headers.
