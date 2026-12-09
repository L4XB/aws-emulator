Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-connection-function-name-and-code-length-edges
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-connection-function-name-and-code-length-edges cloudfront-update-connection-function-length-edges cloudfront-test-connection-function-length-edges cloudfront-test-connection-function-stage-enum-edge cloudfront-test-connection-function-version-and-input-refusals
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|TestConnectionFunction|2xx->2xx|$.ConnectionFunctionTestResult.ConnectionFunctionOutput
Issue-Key: cloudfront|TestConnectionFunction|4xx->5xx|$.ErrorResponse.Error.Code
Issue-Key: cloudfront|TestConnectionFunction|4xx->5xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|TestConnectionFunction|4xx->5xx|$.ErrorResponse.Error.Type
Issue-Key: cloudfront|TestConnectionFunction|4xx->5xx|status
Issue-Related: 20261209T101102Z-cloudfront-constraint-violations-answer-validationexception-with-an-anchored.md
Issue-Related: 20261209T101102Z-cloudfront-path-parameter-refusals-answer-the-wrong-error.md
Issue-Commit: 87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74

# CloudFront connection function size refusal, test output and test input refusal all diverge

> _Note: this issue was identified against the code base at commit `87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConnectionFunction

## Description
Three independent faults in the connection-function surface: the 413 size refusal is worded as an internal diagnostic instead of AWS's sentence, TestConnectionFunction returns something other than the function's connection decision, and an invalid test object is reported as a server fault instead of a client error. 4 net-new causes.

Cause 1 of 4: CreateConnectionFunction with code past the per-function size limit.
AWS: 413 with `Error.Code` = `EntitySizeLimitExceeded` (status already matches) and message `Processing your request will cause you to exceed the maximum size allowed for connection function code.` — entirely fixed text, with NO request or limit values interpolated. Smithy: `EntitySizeLimitExceeded` @httpError 413, doc "The entity size limit was exceeded."; `ConnectionFunctionCode` -> `FunctionBlob` @length 1..40960.
Emulator: 413 with message `The entity size limit was exceeded: the code is 40960 bytes and at most 10240 bytes are allowed per connection function` — an internal diagnostic that both re-words the error and leaks a limit (10240) that is not the modeled bound.
Why: a client matching or displaying AWS's quota sentence sees different text, and the leaked limit contradicts the modeled 40960-byte maximum.
Fix: CreateConnectionFunction's size-limit check / error construction — emit AWS's fixed sentence and enforce the modeled bound.
Traces: cloudfront-connection-function-name-and-code-length-edges#task#3.

Cause 2 of 4: UpdateConnectionFunction, same size refusal.
AWS: 413 `EntitySizeLimitExceeded`, same fixed sentence.
Emulator: the same internal diagnostic as Cause 1.
Fix: UpdateConnectionFunction's size-limit check (shared with Cause 1).
Traces: cloudfront-update-connection-function-length-edges#task#5 (also #task#6).

Cause 3 of 4: TestConnectionFunction returns the wrong ConnectionFunctionOutput.
AWS: 200 with `ConnectionFunctionTestResult.ConnectionFunctionOutput` carrying the function's connection decision document, `{"connectionStatus":"ALLOWED","customLogData":""}` — i.e. the connection-function result contract (a connectionStatus plus customLogData), not the test input. Smithy: `ConnectionFunctionTestResult.ConnectionFunctionOutput` -> `sensitiveStringType`, doc "The connection function output."
Emulator: 200 with `ConnectionFunctionOutput` = `{"clientIp":"192.0.2.44","decision":"allow"}` — a document in its own vocabulary that echoes the request's client IP.
Why: a client parsing `connectionStatus` to decide whether its function allows the connection finds no such field, so every function test is uninterpretable.
Fix: TestConnectionFunction's handler — the synthesized function output document.
Traces: cloudfront-test-connection-function-length-edges#task#5 (also cloudfront-test-connection-function-stage-enum-edge#task#4, cloudfront-test-connection-function-version-and-input-refusals#task#2 and #task#9).

Cause 4 of 4: TestConnectionFunction with an invalid test connection object.
AWS: 400 with `Error.Type` = `Sender`, `Error.Code` = `InvalidArgument`, message `The test connection object isn't valid. Verify your input and invoke the function again.` (fixed text). Smithy: TestConnectionFunction models `InvalidArgument` (client, 400) and `TestFunctionFailed` (server, 500); an unusable input is the client error, not the server one.
Emulator: 500 with `Error.Type` = `Receiver`, `Error.Code` = `TestFunctionFailed`, message `The test returned an unexpected result.`
Why: a 5xx/Receiver fault is retried by every SDK's default retry policy, so a permanently bad input is retried to exhaustion instead of being reported to the caller.
Fix: TestConnectionFunction's input validation — refuse an unusable connection object as a client `InvalidArgument` before invoking the function.
Traces: cloudfront-test-connection-function-version-and-input-refusals#task#5.

## Evidence
Replay of simparity-wire-aws-v1 (expected -> actual):
- cloudfront-connection-function-name-and-code-length-edges#task#3 (413->413): Error.Message 'Processing your request will cause you to exceed the maximum size allowed for connection function code.' -> 'The entity size limit was exceeded: the code is 40960 bytes and at most 10240 bytes are allowed per connection function'.
- cloudfront-update-connection-function-length-edges#task#5 (413->413): same message divergence.
- cloudfront-test-connection-function-length-edges#task#5 (200->200): $.ConnectionFunctionTestResult.ConnectionFunctionOutput '{"connectionStatus":"ALLOWED","customLogData":""}' -> '{"clientIp":"192.0.2.44","decision":"allow"}' (4 affected steps).
- cloudfront-test-connection-function-version-and-input-refusals#task#5: status 400 -> 500; Error.Type 'Sender' -> 'Receiver'; Error.Code 'InvalidArgument' -> 'TestFunctionFailed'; Error.Message "The test connection object isn't valid. Verify your input and invoke the function again." -> 'The test returned an unexpected result.'

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. POST /2020-05-31/connection-function with ConnectionFunctionCode of 40960 bytes: observe the 413 message naming a 10240-byte limit instead of AWS's fixed sentence.
3. POST /2020-05-31/connection-function/{Id}/test with a valid connection object: observe ConnectionFunctionOutput carrying clientIp/decision instead of connectionStatus/customLogData.
4. POST the same endpoint with an invalid connection object: observe 500 Receiver/TestFunctionFailed instead of 400 Sender/InvalidArgument.
5. Re-replay the fixture steps under Traces.
