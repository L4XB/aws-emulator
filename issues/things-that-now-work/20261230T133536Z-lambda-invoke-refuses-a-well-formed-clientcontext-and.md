Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-invoke-non-object-client-context-and-alias-weight-rule-breaks
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-invoke-non-object-client-context-and-alias-weight-rule-breaks lambda-ruby-and-java-invokes-with-client-contexts lambda-invoke-request-id-header-must-be-a-uuid
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|Invoke|2xx->4xx|$.errorMessage
Issue-Key: lambda|Invoke|2xx->4xx|$.errorType
Issue-Key: lambda|Invoke|2xx->4xx|$.requestId
Issue-Key: lambda|Invoke|2xx->4xx|$.stackTrace
Issue-Key: lambda|Invoke|2xx->4xx|$headers.x-amz-executed-version
Issue-Key: lambda|Invoke|2xx->4xx|$headers.x-amz-function-error
Issue-Key: lambda|Invoke|2xx->4xx|$headers.x-amz-log-result
Issue-Key: lambda|Invoke|2xx->4xx|status
Issue-Key: lambda|Invoke|2xx->4xx|$.event
Issue-Key: lambda|Invoke|2xx->4xx|$.function_arn
Issue-Key: lambda|Invoke|2xx->4xx|$.function_version
Issue-Key: lambda|Invoke|2xx->4xx|$.memory_limit_in_mb
Issue-Key: lambda|Invoke|2xx->4xx|$.remaining_ms
Issue-Key: lambda|Invoke|2xx->4xx|$.request_id
Issue-Key: lambda|Invoke|2xx->4xx|$.client_context
Issue-Key: lambda|Invoke|4xx->2xx|$.Type
Issue-Key: lambda|Invoke|4xx->2xx|$.message
Issue-Key: lambda|Invoke|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lambda|Invoke|4xx->2xx|status
Issue-Key: lambda|Invoke|2xx->2xx|$.request_id
Issue-Key: lambda|Invoke|4xx->2xx|$
Issue-Key: lambda|Invoke|4xx->2xx|$headers.content-length
Issue-Key: lambda|InvokeWithResponseStream|4xx->2xx|$.Type
Issue-Key: lambda|InvokeWithResponseStream|4xx->2xx|$.message
Issue-Key: lambda|InvokeWithResponseStream|4xx->2xx|$headers.content-type
Issue-Key: lambda|InvokeWithResponseStream|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lambda|InvokeWithResponseStream|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 57329af06e512859cfe5d3c203fb13e95dfae9d5

# lambda: Invoke refuses a well-formed ClientContext and never validates the caller request id

> _Note: this issue was identified against the code base at commit `57329af06e512859cfe5d3c203fb13e95dfae9d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
9 causes in Invoke's request handling. AWS passes X-Amz-Client-Context through to the runtime and lets the handler fail (or succeed) on it, and it validates the caller-supplied x-amzn-RequestId as a UUID before invoking. The emulator inverts both: it refuses the context itself with 400 and accepts any request id, so neither surface behaves as recorded.

Cause 1 of 9: a non-object ClientContext is refused instead of being delivered to a Python handler.
AWS: Smithy: Invoke.ClientContext -> String bound to httpHeader X-Amz-Client-Context; errors include InvalidParameterValueException @400. Recorded behavior: HTTP 200 with the runtime's unhandled-error envelope - errorType 'AttributeError', errorMessage "'int' object has no attribute 'get'", the awslambdaric lambda_context.py stackTrace, header x-amz-function-error 'Unhandled' and x-amz-executed-version '$LATEST'. The fixed parts are the error class/message and the lambda_context.py frames; the offending value comes from the request header.
Emulator: 400 with none of the envelope members and none of the x-amz-* headers.
Why: the invocation never happens, so a caller cannot observe the handler-side failure AWS reports, and 200-with-FunctionError is a different control path from a 400 refusal (billed invocation, logs, x-amz-function-error branch).
Fix: the Invoke handler's ClientContext handling - pass the decoded header to the runtime instead of validating its shape.
Traces: lambda-invoke-non-object-client-context-and-alias-weight-rule-breaks#task#12 (cluster of 9: also task#13..20).

Cause 2 of 9: a ClientContext a handler ignores still fails the invoke.
AWS: 200 with the handler's own result object ({event, request_id, function_arn, function_version, memory_limit_in_mb, remaining_ms}) and headers x-amz-executed-version '$LATEST' and x-amz-log-result.
Emulator: 400 and no body members at all.
Why: a successful invocation is reported as a client error.
Fix: as cause 1.
Traces: lambda-invoke-non-object-client-context-and-alias-weight-rule-breaks#task#21 (cluster of 2: also task#22).

Cause 3 of 9: the same refusal without the log header.
AWS: 200 with the handler result and x-amz-executed-version '$LATEST'.
Emulator: 400, body empty.
Why: as cause 2.
Fix: as cause 1.
Traces: lambda-invoke-non-object-client-context-and-alias-weight-rule-breaks#task#23.

Cause 4 of 9: a Ruby handler's ClientContext invoke is refused.
AWS: 200 with the handler result, including `client_context` as the handler observed it, plus x-amz-executed-version and x-amz-log-result.
Emulator: 400, no body members.
Why: as cause 2, for the Ruby runtime.
Fix: as cause 1.
Traces: lambda-ruby-and-java-invokes-with-client-contexts#task#9.

Cause 5 of 9: a Java handler's ClientContext invoke is refused instead of returning the Gson failure.
AWS: 200 with errorType 'com.amazonaws.lambda.thirdparty.com.google.gson.JsonSyntaxException', errorMessage 'java.lang.IllegalStateException: Expected BEGIN_OBJECT but was BEGIN_ARRAY at line 1 column 2 path $', the GsonFactory stackTrace and x-amz-function-error 'Unhandled'.
Emulator: 400, no envelope.
Why: as cause 1 - the Java runtime's deserialization failure is a handler error (200 + FunctionError), not a request refusal.
Fix: as cause 1.
Traces: lambda-ruby-and-java-invokes-with-client-contexts#task#12.

Cause 6 of 9: a non-UUID x-amzn-RequestId is accepted.
AWS: 400 with `Type` = 'User' and `message` = "Invalid Request ID: The 'x-amzn-RequestId' header must be a valid UUID format string." - fixed text, no request-derived part.
Emulator: 200, the invoke proceeds.
Why: the caller's malformed correlation id is silently adopted, so the id it logs is not the id the service used and the documented refusal never fires.
Fix: the Invoke handler's request-id validation (pre-invoke).
Traces: lambda-invoke-request-id-header-must-be-a-uuid#task#4 (cluster of 2: also task#5).

Cause 7 of 9: a valid caller-supplied request id is not used as the invocation's request id.
AWS: when x-amzn-RequestId is a valid UUID, that UUID is the invocation's request id and the handler sees it in its context (`request_id`).
Emulator: generates its own UUID and gives that to the handler.
Why: the caller cannot correlate its own request id with the invocation's logs or the handler's context, which is the entire point of supplying it.
Fix: the Invoke handler - thread the validated caller request id into the invocation context.
Traces: lambda-invoke-request-id-header-must-be-a-uuid#task#6.

Cause 8 of 9: an invalid request id on an Event-type invoke returns 204 instead of the refusal.
AWS: 400 with the same body as cause 6 ({Type: 'User', message: "Invalid Request ID: The 'x-amzn-RequestId' header must be a valid UUID format string."}) and a content-length and x-amzn-errortype header.
Emulator: 204 with an empty body - the async invoke was accepted.
Why: the caller believes an asynchronous invocation was queued when AWS rejected it outright.
Fix: the same validation, applied before the InvocationType branch.
Traces: lambda-invoke-request-id-header-must-be-a-uuid#task#8.

Cause 9 of 9: InvokeWithResponseStream does not validate the request id either.
AWS: 400, content-type 'application/json', body {Type: 'User', message: "Invalid Request ID: The 'x-amzn-RequestId' header must be a valid UUID format string."}.
Emulator: 200 with content-type 'application/vnd.amazon.eventstream' - it opens a stream.
Why: the caller starts consuming an event stream for a request AWS refuses, and the refusal is never surfaced.
Fix: the InvokeWithResponseStream handler - share the request-id validation with Invoke.
Traces: lambda-invoke-request-id-header-must-be-a-uuid#task#10.

## Evidence
Causes 1-5: expected 200 with the runtime envelope/handler result and the x-amz-function-error / x-amz-executed-version / x-amz-log-result headers; actual 400 with none of those members (e.g. expected errorType 'AttributeError', errorMessage "'int' object has no attribute 'get'").
Cause 6: expected 400 / `Type` 'User' / "Invalid Request ID: The 'x-amzn-RequestId' header must be a valid UUID format string."; actual 200.
Cause 7: expected `$.request_id` to equal the caller's x-amzn-RequestId UUID; actual a server-generated UUID.
Cause 8: expected 400 with that body plus content-length and x-amzn-errortype; actual 204 with an empty body.
Cause 9: expected 400 / content-type 'application/json' / the same message; actual 200 / content-type 'application/vnd.amazon.eventstream'.

## Steps to Reproduce
Replay lambda-invoke-non-object-client-context-and-alias-weight-rule-breaks steps task#12, task#21 and task#23; lambda-ruby-and-java-invokes-with-client-contexts steps task#9 and task#12; lambda-invoke-request-id-header-must-be-a-uuid steps task#4, task#6, task#8 and task#10.
