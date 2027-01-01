Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.custom-runtime-streaming-response-mode-delivers-chunks-via-invoke-with-response-stream lambda.invoke-with-response-stream-managed-streaming lambda.deep-lambda-runtime-truth-stream-first-chunk-reaches-client-before-handler-finishes lambda.external-extension-registers-receives-invoke-and-shutdown-events lambda.extension-that-never-registers-fails-the-invoke lambda.external-extension-that-exits-before-registering-fails-the-invoke lambda.extension-register-after-init-is-refused lambda.external-extension-layer-runs-identically-across-runtime-families lambda.exec-wrapper-naming-a-missing-file-rejected-at-invoke
Issue-Key: lambda|InvokeWithResponseStream|InvalidRuntimeException
Issue-Key: lambda.invoke-with-response-stream-managed-streaming|run#13|AssertionError|assert spread >= 1.0, f"chunks arrived within {spread:.3f}s of each other - looks buffered, not streamed: {chunk_times}"
Issue-Key: lambda.deep-lambda-runtime-truth-stream-first-chunk-reaches-client-before-handler-finishes|run#10|AssertionError|assert rest == b"", f"stream ended mid-line: trailing bytes {rest[:200]!r}"
Issue-Key: lambda.external-extension-registers-receives-invoke-and-shutdown-events|run#20|AssertionError|assert last["ext_log_exists"], (
Issue-Key: lambda.extension-that-never-registers-fails-the-invoke|run#8|AssertionError|assert bad["status"] == 200 and bad["error"] == "Unhandled", (
Issue-Key: lambda.external-extension-that-exits-before-registering-fails-the-invoke|run#8|AssertionError|assert bad["status"] == 200 and bad["error"] == "Unhandled", (
Issue-Key: lambda.extension-register-after-init-is-refused|run#12|AssertionError|assert late, f"no late-register attempt recorded for this invocation: {records!r}"
Issue-Key: lambda.external-extension-layer-runs-identically-across-runtime-families|run#7|AssertionError|assert not cold["function_error"], (
Issue-Key: lambda.exec-wrapper-naming-a-missing-file-rejected-at-invoke|run#8|AssertionError|assert (doc.get("errorType"), doc.get("errorMessage")) == (
Issue-Commit: dbc7a9345cb4b5979ee804f4356bfda7c955f7e9

# lambda: a custom runtime's package is never executed, the response stream is buffered by the core router, nothing runs an extension's lifecycle, and the missing-wrapper document's wording

> _Re-filed from
> `issues/things-that-now-work/20261119T080000Z-lambda-custom-runtime-execution-buffered-response-stream-extensions-and-the-init-programs-tmp-writes.md`,
> whose cause 4 (first half) is implemented: `/tmp` belongs to the EXECUTION ENVIRONMENT, so
> what the program that starts the runtime and what an external extension leave there is in the
> storage the handler reads (`crate::state::execution::environment_ephemeral`, seeded into the
> interpreter by `guest_ephemeral`'s `_tmp_seed` and into the node runtime's filesystem module).
> These are the replay keys that still do NOT pass, carried here so they are not recorded as
> working. Everything below is what that report established about them._

## Operation
Invoke

## Description

Cause 1 of 4: InvokeWithResponseStream refuses the custom runtime it must support.
AWS: InvokeWithResponseStream is modeled (POST
/2021-11-15/functions/{FunctionName}/response-streaming-invocations) with
InvalidRuntimeException typed as a SERVER error (HTTP 502) — i.e. not the answer for a validly
configured function. provided.al2023 is a supported Lambda runtime identifier.
Emulator: InvokeWithResponseStream (and Invoke) answer InvalidRuntimeException with an
emulator-authored message naming its own limits, and the SDK retries it to max retries first.
Fix: a custom-runtime (`provided.*`) execution path — run the package's own `bootstrap` and serve
the INVOCATION half of the Runtime API, which `crate::state::execution::runtime_api` answers as
unrouted today. The program itself can be PERFORMED in process: an extension program a layer
ships is already run on a thread of its own over an in-memory tree
(`crate::state::execution::external_extensions`), which is the same engine a `bootstrap` needs;
what is missing is the invocation half of the interface for it to take its event from.
Traces: lambda.custom-runtime-streaming-response-mode-delivers-chunks-via-invoke-with-response-stream.

Cause 2 of 4: InvokeWithResponseStream buffers the whole response instead of streaming it.
AWS: the operation's output member EventStream is @streaming (httpPayload), so chunks reach the
caller as the handler writes them, spread over time.
Emulator: all chunks arrive within 0.000 s of each other; a related check sees the stream end
mid-line with the trailing error document of a run the platform ended.
Fix: BLOCKED on the read-only core. The router buffers every response body —
`MultiServiceRouter::dispatch` is `http::Request<bytes::Bytes> -> http::Response<bytes::Bytes>`
(vendor/smithy-server-runtime/src/multi_service_router.rs:138-141) — so no handler under
`services/` can hand the client bytes as it produces them, however the invoke path is written. It
needs a core response body an operation can write incrementally, after which the invoke path can
run the handler on its own task and frame each write as it happens. Until the core carries one,
the honest exit for this cause alone is mark_wont_fix(vendor_blocker) naming that file and symbol.
Note that cause 1's own check asserts chunk arrivals spread over time too, so it is gated here as
well once the custom runtime runs.
Traces: lambda.invoke-with-response-stream-managed-streaming,
lambda.deep-lambda-runtime-truth-stream-first-chunk-reaches-client-before-handler-finishes.

Cause 3 of 4: the Extensions API lifecycle is not enforced, and an extension of a `python3.x`
environment breaks the invocation.
AWS: AWS requires each external extension to call Register before init completes, fails the
invocation when an extension exits before registering or never registers, and refuses a late
Register; and an extension must not break the invocation it runs beside.
Emulator: the programs under `/opt/extensions` ARE started and driven through the event pump
(`crate::state::execution::external_extensions`), and what they write under `/tmp` now reaches the
handler — but a never-registering extension and a crashing extension both leave the invoke
answering 200 with FunctionError absent and the handler's normal payload
(`Extensions::initialized` only warns when the registration span runs out); no late-register
attempt is refused or recorded; and in the cross-runtime leg the extension's presence turns a
`python3.13` invoke into a run the platform ended on the function's timeout
(`Sandbox.Timedout`), which an extension must never do. The `ext_log_exists` check still reports
that nothing under `/opt/extensions/` was executed, so what that environment's extension is and
why its log is not there has to be read from the recording rather than assumed.
Fix: the init phase failing the invocation when a started extension does not come up, a register
made after init being refused, and an extension run that cannot starve the handler it runs beside.
Traces: lambda.external-extension-registers-receives-invoke-and-shutdown-events,
lambda.extension-that-never-registers-fails-the-invoke,
lambda.external-extension-that-exits-before-registering-fails-the-invoke,
lambda.extension-register-after-init-is-refused,
lambda.external-extension-layer-runs-identically-across-runtime-families.

Cause 4 of 4 (second half): the document an invocation whose exec wrapper names a missing file is
answered with does not match the recording.
AWS: an invocation whose exec wrapper names a file the deployment does not hold fails with the
platform's own document for an entrypoint that could not be started.
Emulator: the answer is
`{"errorType":"Runtime.InvalidEntrypoint","errorMessage":"RequestId: <id> Error: fork/exec <the
path the variable named>: no such file or directory"}` — the class and the frame are pinned
end to end by `tests/all/exec_wrapper_starts_the_runtime.rs`, request id included, so the
recording words at least one of the pair differently and the recorded document is what decides.
Traces: lambda.exec-wrapper-naming-a-missing-file-rejected-at-invoke.

## Evidence
Expected vs actual, from the replay taken after the `/tmp` fix:
- custom-runtime-streaming-response-mode-delivers-chunks-via-invoke-with-response-stream: botocore.errorfactory.InvalidRuntimeException on InvokeWithResponseStream (after max retries)
- invoke-with-response-stream-managed-streaming: AssertionError: chunks arrived within 0.000s of each other - looks buffered, not streamed
- deep-lambda-runtime-truth-stream-first-chunk-reaches-client-before-handler-finishes: the call itself timed out after 60 s
- external-extension-registers-receives-invoke-and-shutdown-events: AssertionError: the extension never wrote '/tmp/<file>'
- extension-that-never-registers-fails-the-invoke: AssertionError: status=200 FunctionError=None raw=b'{"ok": true}'
- external-extension-that-exits-before-registering-fails-the-invoke: AssertionError: status=200 FunctionError=None raw=b'{"ok": true}'
- extension-register-after-init-is-refused: AssertionError: no late-register attempt recorded for this invocation: []
- external-extension-layer-runs-identically-across-runtime-families: AssertionError: python3.13/arm64: FunctionError='Unhandled' with the platform's timeout document
- exec-wrapper-naming-a-missing-file-rejected-at-invoke: AssertionError: the error document's pair does not match the recording

## Steps to Reproduce
1. Custom runtime: CreateFunction with Runtime='provided.al2023' plus a bootstrap, call
   InvokeWithResponseStream.
2. Streaming: call InvokeWithResponseStream on a supported runtime whose handler writes chunks
   with delays, timing the chunk arrivals.
3. Extensions: attach a layer containing extensions/<name> (executable) and invoke; also use an
   extension that never registers, one that exits before registering, and one that registers
   late.
4. Exec wrapper: set AWS_LAMBDA_EXEC_WRAPPER to a missing file and compare the error document
   with the recorded one.
5. Re-replay the check ids in trace_ids.
