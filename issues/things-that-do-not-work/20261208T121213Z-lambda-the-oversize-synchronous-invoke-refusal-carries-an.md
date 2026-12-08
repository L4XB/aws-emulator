Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.invoke-payload-too-large lambda.sync-request-at-the-6mb-limit-reaches-the-handler-intact-one-byte-over-rejected cloudwatch__lambda.metrics-lambda-oversized-payload-rejected-is-never-metered-as-an-invocation
Issue-Key: lambda.invoke-payload-too-large|run#11|AssertionError|assert message == expected_message, f"expected the message {expected_message!r}, got {message!r}"
Issue-Key: lambda.sync-request-at-the-6mb-limit-reaches-the-handler-intact-one-byte-over-rejected|run#14|AssertionError|assert message == want, f"refusal message {message!r}, expected {want!r}"
Issue-Key: cloudwatch__lambda.metrics-lambda-oversized-payload-rejected-is-never-metered-as-an-invocation|run#11|AssertionError|assert got == expected, f"oversized invoke failed with {got!r}, expected {expected!r}"
Issue-Commit: 8e5c6f7b43acb60e5aec6430a3a65b4d5056a6e6

# lambda: the oversize synchronous Invoke refusal carries an emulator-authored message instead of AWS's "<N> byte payload is too large for the RequestResponse invocation type (limit 6291456 bytes)"

> _Note: this issue was identified against the code base at commit `8e5c6f7b43acb60e5aec6430a3a65b4d5056a6e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
One root cause, grounded in three failing checks (two listed under the `lambda` heading, one under the `cloudwatch__lambda` heading — the defect is in Lambda's Invoke path, which is why all three are bundled here).

Cause 1 of 1: the message of the 413 refusal for an over-quota synchronous Invoke request is not AWS's text.

AWS: Invoke whose request body exceeds the synchronous request quota of 6 MiB (6291456 bytes) is refused with HTTP 413 and the wire error code `RequestEntityTooLargeException`. Smithy (com.amazonaws.lambda#Invoke) models the 413 refusals for this operation as `RequestTooLargeException` (errorKind client, httpError 413, doc: "The request payload exceeded the Invoke request body JSON input quota") and `SerializedRequestEntityTooLargeException` (errorKind client, httpError 413); the model does not state the message text, so the message is recorded behavior only. The recordings show the message template: `<serialized-request-byte-count> byte payload is too large for the <InvocationType> invocation type (limit <limit> bytes)`. Its FIXED text is " byte payload is too large for the ", " invocation type (limit " and " bytes)"; its VARIABLE parts are (a) the serialized byte count of the request actually sent (6291457 in lambda.invoke-payload-too-large and lambda.sync-request-at-the-6mb-limit…, 6292491 in the cloudwatch__lambda check — these are per-run request sizes, not part of the template), (b) the invocation type taken from the request's `X-Amz-Invocation-Type` header (`RequestResponse` for a synchronous invoke), and (c) the quota the request was measured against (6291456).

Emulator: the status and the error code are right, but the message is the fixed, request-independent string `Request must be smaller than 6291456 bytes for the InvokeFunction operation`. It names an operation ("InvokeFunction") rather than the invocation type, and omits the request's own size entirely. The size enforcement itself is correct and must not change: a request of exactly 6291456 bytes is admitted and reaches the handler, and one byte over is refused (lambda.sync-request-at-the-6mb-limit-reaches-the-handler-intact-one-byte-over-rejected asserts both and only the message assertion failed).

Why: a client that surfaces, logs or matches on the refusal message gets text AWS never emits. Two facts AWS puts in the message are unavailable: how large the rejected request actually was (so a caller cannot report by how much it must shrink the payload) and WHICH invocation type's quota was applied — AWS states the invocation type because the Event (asynchronous) quota is a different, smaller one, so the emulator's wording makes the two refusals indistinguishable.

Fix: the Lambda Invoke handler's request-size validation — the site that constructs the 413 `RequestEntityTooLargeException` must build the message from the measured request size, the resolved invocation type and the applied limit instead of a constant string.

Traces: lambda.invoke-payload-too-large; lambda.sync-request-at-the-6mb-limit-reaches-the-handler-intact-one-byte-over-rejected; cloudwatch__lambda.metrics-lambda-oversized-payload-rejected-is-never-metered-as-an-invocation (that third check additionally depends on this refusal being produced before it can observe that a refused invoke is never metered as an Invocation).

No open issue carries these replay keys; the nearest-sounding ones (20261110T000000Z-lambda-oversize-createfunction-request-refused-without-an-error-code.md, 20261107T212447Z-lambda-6-net-new-causes-timeout-error-text-oversize…) are about CreateFunction/PublishLayerVersion request sizes, not Invoke.

## Evidence
lambda.invoke-payload-too-large: `AssertionError: expected the message '6291457 byte payload is too large for the RequestResponse invocation type (limit 6291456 bytes)', got 'Request must be smaller than 6291456 bytes for the InvokeFunction operation'`.

lambda.sync-request-at-the-6mb-limit-reaches-the-handler-intact-one-byte-over-rejected: `AssertionError: refusal message 'Request must be smaller than 6291456 bytes for the InvokeFunction operation', expected '6291457 byte payload is too large for the RequestResponse invocation type (limit 6291456 bytes)'`.

cloudwatch__lambda.metrics-lambda-oversized-payload-rejected-is-never-metered-as-an-invocation: `AssertionError: oversized invoke failed with ('RequestEntityTooLargeException', 'Request must be smaller than 6291456 bytes for the InvokeFunction operation'), expected ('RequestEntityTooLargeException', '6292491 byte payload is too large for the RequestResponse invocation type (limit 6291456 bytes)')`.

Expected (AWS): HTTP 413, code `RequestEntityTooLargeException`, message `<N> byte payload is too large for the RequestResponse invocation type (limit 6291456 bytes)` with N the serialized request size.
Actual (emulator): HTTP 413, code `RequestEntityTooLargeException`, message `Request must be smaller than 6291456 bytes for the InvokeFunction operation`.

## Steps to Reproduce
1. CreateFunction with any runtime that echoes its event (e.g. python3.13, 128 MB).
2. Call Invoke with InvocationType=RequestResponse and a JSON payload serializing to 6291457 bytes (one byte over the 6 MiB synchronous request quota).
3. Observe the refusal: HTTP 413 / RequestEntityTooLargeException is correct, but the message is the constant 'Request must be smaller than 6291456 bytes for the InvokeFunction operation' instead of '6291457 byte payload is too large for the RequestResponse invocation type (limit 6291456 bytes)'.
4. Repeat with a payload of exactly 6291456 bytes to confirm the limit itself is enforced correctly (the invoke succeeds and the handler receives the payload intact).
5. Re-replay the three checks named in trace_ids.
