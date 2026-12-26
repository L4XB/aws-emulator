Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore.code-interpreter-python-imports-preinstalled-data-libraries bedrock-agentcore.code-interpreter-write-files-body-over-hundred-million-bytes-rejected
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore.code-interpreter-python-imports-preinstalled-data-libraries|run#7|AssertionError|assert not failed, f"importing pandas, numpy and matplotlib failed: {text[:800]!r}"
Issue-Key: bedrock-agentcore|InvokeCodeInterpreter|413
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 039e20fddbafd376dd0581af48db95dce0f801b7

# bedrock-agentcore: the code-interpreter sandbox's preinstalled data libraries, and the 100,000,000-byte request body AWS serves

> _Note: these two causes were filed as causes 6 and 7 of
> `20261221T142207Z-bedrock-agentcore-8-net-new-browser-code-interpreter.md`, whose other six
> causes are resolved (that report is now under `issues/things-that-now-work/`). They are kept
> open here, with their own trace ids and keys, because neither is served yet: each is blocked
> on something outside the service crate, named under "Blocker" below. Nothing in this report
> is claimed to work._

## Operation
InvokeCodeInterpreter

## Description
Two causes on the AgentCore code interpreter: the Python sandbox's package set, and how large a
tool-invocation request body the endpoint serves.

Cause 1 of 2: the code-interpreter Python sandbox has no preinstalled data libraries.
AWS: the aws.codeinterpreter.v1 sandbox ships pandas, numpy and matplotlib preinstalled, so an
executeCode call that imports them and prints their versions succeeds with isError false.
Recorded behavior only (Smithy models InvokeCodeInterpreter's stream but not the sandbox's
contents).
Emulator: the same code fails inside the sandbox — the stream carries isError with "Traceback
(most recent call last): File \"code_interpreter_kernel.py\", line 374, in execute ...
ModuleNotFoundError: No module named 'pandas'".
Why: any agent that does data work in the code interpreter — the primary use of the tool —
fails here while succeeding on AWS.
Blocker: the sandbox's Python is the workspace's one contained RustPython substrate
(`services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/src/state/code_interpreter_python.rs`,
driving `service-com-amazonaws-lambda-awsgirapiservice`'s `state::execution::python`). pandas,
numpy and matplotlib are CPython C-extension packages: that interpreter loads no native
extension module, no maintained crate provides those libraries for it, and binding a
host-installed CPython is out of the question (the guest would get the host). Serving this
faithfully means real array, dataframe and plotting engines reachable from the guest — work of
its own, and not something a module exposing a version string would be: that would report a
success nothing computed.
Traces: bedrock-agentcore.code-interpreter-python-imports-preinstalled-data-libraries.

Cause 2 of 2: a tool-invocation request body AWS serves is refused before the service sees it,
and that refusal carries no message.
AWS: the InvokeCodeInterpreter request body limit is 100,000,000 bytes INCLUSIVE — a body of
exactly 100000000 bytes is accepted and the file it writes is stored whole, while a body of
100000001 bytes is refused before any tool runs, with HTTP status 413, error code "413" and the
message "HTTP content length exceeded 100000000 bytes." Fixed text: "HTTP content length
exceeded 100000000 bytes."; the limit is the only value in it.
Emulator: a writeFiles call inside the accepted range is refused with HTTP 413 and an EMPTY
message ("An error occurred (413) when calling the InvokeCodeInterpreter operation:" with
nothing after the colon), so the check never reaches its over-limit step.
Why: a client writing large files through the code interpreter is refused work AWS performs, and
when it is refused it gets no message naming the limit it crossed.
Blocker: the vendored production listener caps EVERY request body at 16 MiB and answers a
status-only 413 before any service sees the request — `vendor/server/src/lib.rs`'s
`MAX_PRODUCTION_BODY_BYTES` (16 * 1024 * 1024), read by `read_production_body`, which answers
`StatusCode::PAYLOAD_TOO_LARGE` with an empty body. The `vendor/` tree is read-only from a
service crate, so no body between 16 MiB and 100,000,000 bytes can reach the handler over a
socket. The core change this needs is for that reader to take the endpoint's own cap (or to
raise its own) instead of a fixed 16 MiB.
What is already in place: the layer the service crate owns is correct — the tool invocation is
served behind the shared front-door content-length cap at 100,000,000 bytes inclusive
(`src/service.rs`, `MAX_TOOL_INVOCATION_BYTES`), so a body at the cap is served and one past it
is refused with AWS's own sentence; it is pinned in-process by
`tests/all/code_interpreter_request_body_cap.rs`. Only the socket path is still bounded at
16 MiB by the vendored listener.
Traces: bedrock-agentcore.code-interpreter-write-files-body-over-hundred-million-bytes-rejected.

## Evidence
Cause 1 — expected an executeCode run importing pandas/numpy/matplotlib to report isError false
with two version strings; actual isError with "ModuleNotFoundError: No module named 'pandas'"
raised from code_interpreter_kernel.py line 374.

Cause 2 — expected: a 100000000-byte body accepted and stored, then a 100000001-byte body
refused as ('413', 'HTTP content length exceeded 100000000 bytes.', 413). Actual:
botocore.exceptions.ClientError: An error occurred (413) when calling the InvokeCodeInterpreter
operation: <empty message> — raised uncaught from a writeFiles call inside the accepted range, so
the check never reached its over-limit assertion.

## Steps to Reproduce
1. Cause 1: StartCodeInterpreterSession on aws.codeinterpreter.v1, then InvokeCodeInterpreter
   name="executeCode" running `import pandas, numpy, matplotlib` and printing their versions;
   read isError and the stream text.
2. Cause 2: in a code-interpreter session, InvokeCodeInterpreter name="writeFiles" with content
   sized so the serialized request body is exactly 100000000 bytes (must be accepted and the
   file readable back), then 100000001 bytes (must be refused 413 with the quoted message,
   leaving the sandbox unchanged).
