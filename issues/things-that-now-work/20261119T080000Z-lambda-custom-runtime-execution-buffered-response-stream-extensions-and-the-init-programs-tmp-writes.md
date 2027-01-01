Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.custom-runtime-streaming-response-mode-delivers-chunks-via-invoke-with-response-stream lambda.invoke-with-response-stream-managed-streaming lambda.deep-lambda-runtime-truth-stream-first-chunk-reaches-client-before-handler-finishes lambda.external-extension-registers-receives-invoke-and-shutdown-events lambda.extension-that-never-registers-fails-the-invoke lambda.external-extension-that-exits-before-registering-fails-the-invoke lambda.extension-register-after-init-is-refused lambda.external-extension-layer-runs-identically-across-runtime-families lambda.exec-wrapper-script-starts-the-runtime-with-its-environment-and-arguments lambda.exec-wrapper-naming-a-missing-file-rejected-at-invoke
Issue-Key: lambda|InvokeWithResponseStream|InvalidRuntimeException
Issue-Key: lambda.invoke-with-response-stream-managed-streaming|run#13|AssertionError|assert spread >= 1.0, f"chunks arrived within {spread:.3f}s of each other - looks buffered, not streamed: {chunk_times}"
Issue-Key: lambda.deep-lambda-runtime-truth-stream-first-chunk-reaches-client-before-handler-finishes|run#10|AssertionError|assert rest == b"", f"stream ended mid-line: trailing bytes {rest[:200]!r}"
Issue-Key: lambda.external-extension-registers-receives-invoke-and-shutdown-events|run#20|AssertionError|assert last["ext_log_exists"], (
Issue-Key: lambda.extension-that-never-registers-fails-the-invoke|run#8|AssertionError|assert bad["status"] == 200 and bad["error"] == "Unhandled", (
Issue-Key: lambda.external-extension-that-exits-before-registering-fails-the-invoke|run#8|AssertionError|assert bad["status"] == 200 and bad["error"] == "Unhandled", (
Issue-Key: lambda.extension-register-after-init-is-refused|run#12|AssertionError|assert late, f"no late-register attempt recorded for this invocation: {records!r}"
Issue-Key: lambda.external-extension-layer-runs-identically-across-runtime-families|run#7|AssertionError|assert not cold["function_error"], (
Issue-Key: lambda.exec-wrapper-script-starts-the-runtime-with-its-environment-and-arguments|run#10|AssertionError|assert isinstance(argv, list) and len(argv) >= 2, f"wrapper argument record {argv!r}"
Issue-Key: lambda.exec-wrapper-naming-a-missing-file-rejected-at-invoke|run#8|AssertionError|assert (doc.get("errorType"), doc.get("errorMessage")) == (
Issue-Commit: dbc7a9345cb4b5979ee804f4356bfda7c955f7e9
Issue-Resolution: PARTIAL — cause 4's first half is fixed: `/tmp` belongs to the EXECUTION
 ENVIRONMENT, so what the program that starts the runtime and what an external extension leave
 there is in the storage the handler reads (`crate::state::execution::environment_ephemeral`,
 `guest_ephemeral`'s `_tmp_seed`, and the node runtime's filesystem module). Replay key
 `lambda.exec-wrapper-script-starts-the-runtime-with-its-environment-and-arguments|run#10|…`
 is fixed. Cause 1 (the `provided.*` custom runtime) and cause 2 (the buffered response stream)
 stay still_failing and are blocked in the read-only core at
 vendor/smithy-server-runtime/src/multi_service_router.rs:138-141, whose `dispatch` is
 `http::Request<bytes::Bytes> -> http::Response<bytes::Bytes>`; cause 3 (the Extensions API
 lifecycle) and cause 4's second half (the wording of the missing-wrapper document) stay
 still_failing as well. Those nine keys are re-filed in
 issues/things-that-do-not-work/20261119T083000Z-lambda-custom-runtime-execution-buffered-response-stream-extension-lifecycle-and-the-missing-wrapper-document.md.

# lambda: a custom runtime's package is never executed, the response stream is buffered by the core router, nothing runs an extension, and the files the init's own program leaves in `/tmp` do not reach the handler

> _Split out of `issues/things-that-now-work/20261118T120000Z-lambda-cross-region-store-isolation-response-streaming-extensions-and-the-exec-wrapper.md`, whose cause 5 (the exec wrapper) is implemented: the initialization of an execution environment now starts the managed runtime THROUGH the program `AWS_LAMBDA_EXEC_WRAPPER` names (`crate::state::execution::exec_wrapper`), so the variables that program exported are the runtime's — and therefore the handler's — and a wrapper that starts no runtime fails the invocation as the platform states it. This report carries the replay keys that still do NOT pass, re-filed here so they are not recorded as working. Everything below is what that fix established about them; a later fixer starts from here rather than from scratch._

## Operation
Invoke

## Description
Four causes are open. One needs an execution capability this emulator does not have yet, one is
blocked on the read-only core, one needs the first capability plus the Extensions API lifecycle, and
one is a small gap left at the edge of the exec-wrapper fix.

Cause 1 of 4: InvokeWithResponseStream refuses the custom runtime it must support.
AWS: InvokeWithResponseStream is modeled (POST
/2021-11-15/functions/{FunctionName}/response-streaming-invocations) with
InvalidRuntimeException typed as a SERVER error (HTTP 502) — i.e. not the answer for a validly
configured function. provided.al2023 is a supported Lambda runtime identifier.
Emulator: InvokeWithResponseStream (and Invoke) answer InvalidRuntimeException with message
"The runtime provided.al2023 is not supported by this emulator, which runs the Python and node
runtimes." — an emulator-authored message naming its own limits, and the SDK retries it to max
retries first.
Why: a client exercising a custom-runtime streaming function gets a 502-class server error
instead of its response stream; the message tells it about the emulator rather than about AWS.
Fix: a custom-runtime (`provided.*`) execution path — run the package's own `bootstrap` and
serve the INVOCATION half of the Runtime API, which `crate::state::execution::runtime_api`
deliberately answers as unrouted today (it serves the restore path, the Extensions API's register
endpoint and the Telemetry API). The program itself can be PERFORMED in process: the exec-wrapper
fix runs a program the deployment ships through `::service_common::posix_shell_session` over an
in-memory tree (`crate::state::execution::exec_wrapper`), which is the same engine a `bootstrap`
needs — what is missing is a program that OUTLIVES the call that started it, and the invocation
half of the interface for it to take its event from.
Traces: lambda.custom-runtime-streaming-response-mode-delivers-chunks-via-invoke-with-response-stream.

Cause 2 of 4: InvokeWithResponseStream buffers the whole response instead of streaming it.
AWS: the operation's output member EventStream is @streaming (httpPayload), so chunks reach the
caller as the handler writes them, spread over time.
Emulator: all chunks arrive within 0.000 s of each other (inter-arrival times ~1.4e-4 s), i.e.
the body is produced and then flushed at once; a related check sees the stream end mid-line
with the trailing error document of a run the platform ended.
Why: a client that streams to reduce time-to-first-byte, or that consumes a long-running
response incrementally, cannot observe or validate that behaviour.
Fix: BLOCKED on the read-only core. The router buffers every response body —
`MultiServiceRouter::dispatch` is `http::Request<bytes::Bytes> -> http::Response<bytes::Bytes>`
(vendor/smithy-server-runtime/src/multi_service_router.rs:138-141) — so no handler under
`services/` can hand the client bytes as it produces them, however the invoke path is written.
It needs a core response body an operation can write incrementally (a streaming body type out
of `dispatch`), after which the invoke path can run the handler on its own task and frame each
write as it happens. Until the core carries one, the honest exit for this cause alone is
mark_wont_fix(vendor_blocker) naming that file and symbol.
Traces: lambda.invoke-with-response-stream-managed-streaming,
lambda.deep-lambda-runtime-truth-stream-first-chunk-reaches-client-before-handler-finishes.

Cause 3 of 4: Lambda extensions never run and the Extensions API lifecycle is not enforced.
AWS: recorded behavior only; AWS executes every executable under /opt/extensions during init,
requires each external extension to call Register before init completes, fails the invocation
when an extension exits before registering or never registers, and refuses a late Register.
Emulator: nothing under /opt/extensions/ is executed (the extension never wrote its /tmp file);
a never-registering extension and a crashing extension both leave the invoke answering 200 with
FunctionError absent and the handler's normal payload; no late-register attempt is recorded at
all; and in the cross-runtime leg the extension's presence turns the invoke into a run the
platform ended on the function's timeout.
Why: a client cannot test an extension (telemetry agent, secrets cache) at all, and a broken
extension that AWS would surface as a failed invocation passes silently.
Fix: the half that PERFORMS a program a layer ships inside the sandbox now exists
(`crate::state::execution::exec_wrapper` runs one at initialization, bounded, in process). What is
missing is everything about an extension OUTLIVING that call: the program on a thread of its own,
the Extensions API's event pump (INVOKE / SHUTDOWN) answering it from the environment's own state
beside the register endpoint that is already served
(`crate::state::execution::runtime_api::extensions`), the init phase failing the invocation when a
registered extension does not come up, and a register made after init being refused.
Traces: lambda.external-extension-registers-receives-invoke-and-shutdown-events,
lambda.extension-that-never-registers-fails-the-invoke,
lambda.external-extension-that-exits-before-registering-fails-the-invoke,
lambda.extension-register-after-init-is-refused,
lambda.external-extension-layer-runs-identically-across-runtime-families.

Cause 4 of 4: what the INIT's own program leaves in `/tmp` is not there for the handler, and the
document a wrapper naming a missing file answers with is not asserted to match the recording.
AWS: `/tmp` belongs to the execution environment, so a file the program that started the runtime
wrote there is a file the handler reads; and an invocation whose exec wrapper names a file the
deployment does not hold fails with the platform's own document for an entrypoint that could not
be started.
Emulator: FIXED for the first half — the `/tmp` of one execution environment is now held for
every program that environment runs (`crate::state::execution::environment_ephemeral`): the
program that starts the runtime and each external extension are seeded from it and harvested back
into it, and its entries are put into the interpreter's own storage by `guest_ephemeral`'s
`_tmp_seed` (and into the node runtime's filesystem module) both when the environment is built and
when each invocation served in it begins. The SECOND half is still open and re-filed: the failure
document the emulator answers is
`{"errorType":"Runtime.InvalidEntrypoint","errorMessage":"RequestId: <id> Error: fork/exec <the
path the variable named>: no such file or directory"}`, and the check's exact comparison of that
pair still fails, so the recording words at least one of the two differently.
Fix: DONE for the first half; for the second, take the recorded error document for the
missing-file leg as the wording.
Traces: lambda.exec-wrapper-script-starts-the-runtime-with-its-environment-and-arguments (now
passes), lambda.exec-wrapper-naming-a-missing-file-rejected-at-invoke (re-filed).

## Evidence
Expected vs actual, from the replay taken after the exec-wrapper fix:
- custom-runtime-streaming-response-mode-delivers-chunks-via-invoke-with-response-stream: botocore.errorfactory.InvalidRuntimeException on InvokeWithResponseStream (after max retries): "The runtime provided.al2023 is not supported by this emulator, which runs the Python and node runtimes."
- invoke-with-response-stream-managed-streaming: AssertionError: chunks arrived within 0.000s of each other - looks buffered, not streamed
- deep-lambda-runtime-truth-stream-first-chunk-reaches-client-before-handler-finishes: AssertionError: stream ended mid-line: trailing bytes of the platform's own document for a run it ended
- external-extension-registers-receives-invoke-and-shutdown-events: AssertionError: the extension never wrote '/tmp/<file>'; nothing under /opt/extensions/ was executed
- extension-that-never-registers-fails-the-invoke: AssertionError: never-registering extension: status=200 FunctionError=None raw=b'{"ok": true}'
- external-extension-that-exits-before-registering-fails-the-invoke: AssertionError: crashing extension: status=200 FunctionError=None raw=b'{"ok": true}'
- extension-register-after-init-is-refused: AssertionError: no late-register attempt recorded for this invocation: []
- external-extension-layer-runs-identically-across-runtime-families: AssertionError: python3.13/arm64: the extension must not break the invocation: FunctionError='Unhandled' with the platform's timeout document
- exec-wrapper-script-starts-the-runtime-with-its-environment-and-arguments: AssertionError: wrapper argument record None (the wrapper's export now reaches the handler; the file it recorded its arguments in does not)
- exec-wrapper-naming-a-missing-file-rejected-at-invoke: AssertionError: invoke 1 error document {'errorType': 'Runtime.InvalidEntrypoint', 'errorMessage': 'RequestId: <id> Error: fork/exec /var/task/not-packaged.sh: no such file or directory'}

## Steps to Reproduce
1. Custom runtime: CreateFunction with Runtime='provided.al2023' plus a bootstrap, call
   InvokeWithResponseStream.
2. Streaming: call InvokeWithResponseStream on a supported runtime whose handler writes chunks
   with delays, timing the chunk arrivals.
3. Extensions: attach a layer containing extensions/<name> (executable) and invoke; also use an
   extension that never registers, one that exits before registering, and one that registers
   late.
4. Exec wrapper: set AWS_LAMBDA_EXEC_WRAPPER to a layer-shipped wrapper that records its
   arguments in a file under /tmp and invoke a handler that reads that file; and set it to a
   missing file and compare the error document with the recorded one.
5. Re-replay the check ids in trace_ids.
