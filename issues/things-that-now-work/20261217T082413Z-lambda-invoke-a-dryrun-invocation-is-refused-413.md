Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.payload-size-refusal-follows-invocation-type-dry-run-exempt-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|Invoke|RequestEntityTooLargeException
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 52b6a3069ce3ad2abf3e0cc1ecb444bc53e0a9b1

# lambda Invoke: a DryRun invocation is refused 413 RequestEntityTooLargeException for a body over the 6 MB cap that AWS answers 204

> _Note: this issue was identified against the code base at commit `52b6a3069ce3ad2abf3e0cc1ecb444bc53e0a9b1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
REOPENS 20261204T011732Z-lambda-invoke-the-oversize-payload-413-is-served.md: its fix left the call refused.

That issue's fix installed the per-invocation-type payload-cap refusal on the Invoke path (and 20261206T034740Z-lambda-invoke-the-oversize-request-413-now-always.md records that the same sentence is now selected globally for that path). The sentence is now emitted for InvocationType=DryRun as well, which AWS exempts from the body limit entirely, so a call AWS answers 2xx is refused. This is not a new defect in the message text — the DryRun call must not be refused at all. The open issue 20261217T065200Z-lambda-control-plane-10-causes-oversize-requests-answer.md does not cover it: it carries none of this check's replay key and all of its own oversize-request checks are RequestResponse/Event, not DryRun.

One cause. Cause 1 of 1: the Invoke synchronous payload-size ceiling is applied to InvocationType=DryRun. Failing check: lambda.payload-size-refusal-follows-invocation-type-dry-run-exempt-rejected.

AWS:      Smithy (com.amazonaws.lambda#AWSGirApiService): Invoke is POST /2015-03-31/functions/{FunctionName}/invocations; InvocationType is bound to header X-Amz-Invocation-Type, Payload is the @httpPayload blob, and the output's StatusCode member is @httpResponseCode. The model's own documentation for InvocationType states DryRun is "Validate parameter values and verify that the user or role has permission to invoke the function" — no execution environment is entered and no body is handed to a runtime, so no per-invocation-type body cap applies. Invoke models two 413 client errors (RequestTooLargeException and SerializedRequestEntityTooLargeException, both httpError 413); the wire error code served on this path is RequestEntityTooLargeException and the message text is recorded behavior only. Recorded behavior: a DryRun carrying a body of any size — including one byte over the synchronous ceiling of 6291456 bytes — answers HTTP 204 with an empty body, while the SAME body is refused 413 RequestEntityTooLargeException on RequestResponse with "<N> byte payload is too large for the RequestResponse invocation type (limit 6291456 bytes)" and on Event with "<N> byte payload is too large for the Event invocation type (limit 1048576 bytes)"; a body exactly at each type's own limit is accepted (200 for RequestResponse, 202 for Event). In those messages the fixed text is " byte payload is too large for the ", " invocation type (limit " and " bytes)"; the slots are the request's own payload length, the request's InvocationType and that type's cap. The byte counts in this replay fill those templates; they are not themselves the requirement, and no such refusal exists for DryRun in any recording.

Emulator: the DryRun is refused with HTTP 413 RequestEntityTooLargeException and the message "<payload length> byte payload is too large for the DryRun invocation type (limit 6291456 bytes)" — the synchronous cap and the RequestResponse sentence template applied to DryRun, with "DryRun" substituted into the invocation-type slot. The check is stopped at its first DryRun assertion and never reaches the RequestResponse, Event or at-limit assertions, so whether those paths are correct in this build is unknown from this replay.

Why:      DryRun is the documented way to check that a caller may invoke a function and that its parameters are well formed, without running it. A client that validates a large request before committing to it — a permission smoke test, a pre-flight in deployment tooling, a guard that calls DryRun first and only then submits the real invocation — gets a hard 413 from the emulator where AWS answers 204, so the pre-flight reports a failure that the subsequent real invoke (on an invocation type whose cap the body does respect, or after moving the payload to S3) would not have had. The refusal also names an invocation type, DryRun, that AWS never names in that sentence, so any consumer matching AWS's refusal text sees a message AWS does not produce.

Fix:      The Invoke handler's payload-size gate and its 413 construction in the lambda service. The body ceiling must be keyed to the invocation type actually being executed — 6291456 bytes for RequestResponse and 1048576 bytes for Event — and skipped entirely for DryRun, whose only work is parameter and permission validation and whose success answer is StatusCode 204 with an empty payload. The invocation-type slot of the refusal sentence must therefore only ever hold RequestResponse or Event.

Traces:   lambda.payload-size-refusal-follows-invocation-type-dry-run-exempt-rejected.

## Evidence
Failing check: [error] lambda.payload-size-refusal-follows-invocation-type-dry-run-exempt-rejected

Replay output (the check aborted on an unexpected ClientError, it did not reach an assertion):
  botocore.exceptions.ClientError: An error occurred (RequestEntityTooLargeException) when calling the Invoke operation: 6291457 byte payload is too large for the DryRun invocation type (limit 6291456 bytes)

The call that produced it (from the check body): `lam.invoke(FunctionName=fn, InvocationType="DryRun", Payload=<a 6291457-byte JSON string literal>)`, preceded by the same call with a 6-byte body. The check asserts `dry["StatusCode"] == 204` for both bodies, with the comment "DryRun validates the request but does not apply the synchronous body limit."

Expected: HTTP 204, empty body, `StatusCode` 204 — no error code, no message.
Actual:   HTTP 413, error code `RequestEntityTooLargeException`, message `6291457 byte payload is too large for the DryRun invocation type (limit 6291456 bytes)`.

Message anatomy of the actual refusal: fixed text " byte payload is too large for the " + " invocation type (limit " + " bytes)"; slots filled from the request and from service-side state are <payload length>=6291457 (the request's own body length), <InvocationType>=DryRun (taken from the request's X-Amz-Invocation-Type header) and <limit>=6291456 (the synchronous ceiling). That sentence is AWS's wording for the RequestResponse and Event caps; AWS emits no 413 at all for DryRun, so no value of those slots makes this response correct.

Assertions the check never reached, which therefore remain unverified in this build: a 6291457-byte RequestResponse invoke refused with `('RequestEntityTooLargeException', '6291457 byte payload is too large for the RequestResponse invocation type (limit 6291456 bytes)')`; a 1048576-byte Event invoke accepted with StatusCode 202; a 6291457-byte Event invoke refused with `('RequestEntityTooLargeException', '6291457 byte payload is too large for the Event invocation type (limit 1048576 bytes)')`; and a 6291456-byte RequestResponse invoke answering 200 with the handler reporting 6291454 characters.

## Steps to Reproduce
1. Create an IAM role trusted by lambda.amazonaws.com and a python3.13 function with a trivial handler that returns the length of its event, e.g. `def handler(event, context): return {'chars': len(event) if isinstance(event, str) else -1}`. Wait for State == Active.
2. Invoke it with `--invocation-type DryRun` and a small body (for example the JSON string `"tiny"`). Expect HTTP 204 / StatusCode 204, empty body.
3. Invoke it again with `--invocation-type DryRun` and a JSON string literal exactly 6291457 bytes long (one byte over the synchronous 6291456-byte cap). AWS answers HTTP 204 / StatusCode 204 with an empty body; the emulator refuses with HTTP 413 `RequestEntityTooLargeException` and the message `6291457 byte payload is too large for the DryRun invocation type (limit 6291456 bytes)`.
4. Confirm the cap still applies to the executing invocation types from the same build: the same 6291457-byte body on `--invocation-type RequestResponse` must be refused 413 `RequestEntityTooLargeException` with `6291457 byte payload is too large for the RequestResponse invocation type (limit 6291456 bytes)`, and on `--invocation-type Event` with `6291457 byte payload is too large for the Event invocation type (limit 1048576 bytes)`, while a 1048576-byte Event body answers 202 and a 6291456-byte RequestResponse body answers 200.
5. Re-replay lambda.payload-size-refusal-follows-invocation-type-dry-run-exempt-rejected; it must pass end to end (the DryRun pair, both refusals, the at-limit Event and the at-limit synchronous invoke).
