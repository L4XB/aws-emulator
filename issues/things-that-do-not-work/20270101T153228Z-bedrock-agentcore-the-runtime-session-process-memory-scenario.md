Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore.runtime-session-keeps-process-memory-until-stop-runtime-session
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore.runtime-session-keeps-process-memory-until-stop-runtime-session|_tally#19|Timeout|return json.loads(resp["response"].read())["tally"]
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: a228cde87e3a39e4a1a74d2528bdcd1c2e932acb

# bedrock-agentcore: the runtime-session process-memory scenario never completes — a session's InvokeAgentRuntime calls are not served in bounded time, so per-session process memory and StopRuntimeSession's per-session restart are never observable

> _Note: this issue was identified against the code base at commit `a228cde87e3a39e4a1a74d2528bdcd1c2e932acb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeAgentRuntime

## Description
Cause 1 of 1: the runtime-session process-memory scenario reaches no verdict at all — the check is killed at its 60 s budget with no assertion message, so not one of InvokeAgentRuntime's session-affinity answers, nor StopRuntimeSession's per-session scope, is ever graded. Failing check id for this cause: bedrock-agentcore.runtime-session-keeps-process-memory-until-stop-runtime-session.

AWS: Smithy (services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/smithy-model) — InvokeAgentRuntime is @http(POST /runtimes/{agentRuntimeArn}/invocations, code 200); its input binds `runtimeSessionId` to the header X-Amzn-Bedrock-AgentCore-Runtime-Session-Id (@length 33..256) and its output echoes that session id back in the same header together with the agent's own `statusCode` (httpResponseCode) and streamed `response` payload. Its modeled errors are AccessDeniedException(403), InternalServerException(500), ResourceNotFoundException(404), RetryableConflictException(409, @retryable), RuntimeClientError(424), ServiceQuotaExceededException(402), ThrottlingException(429), ValidationException(400) — RetryableConflictException exists for the transient window while a session's compute is still being placed, not as a resting answer. StopRuntimeSession is @http(POST /runtimes/{agentRuntimeArn}/stopruntimesession, code 200) and answers the stopped `runtimeSessionId` plus statusCode. The session semantics themselves are recorded behavior only (https://docs.aws.amazon.com/bedrock-agentcore/latest/devguide/runtime-sessions.html): invocations sharing one runtimeSessionId reach the same live process, so a counter the agent keeps in process memory grows 1, 2, 3 across them; a different runtimeSessionId gets its own process and starts again at 1; StopRuntimeSession ends only the named session, so the next invocation on that id meets a fresh process (back to 1) while a sibling session's process is untouched (continues at 2). Each such invocation is a single round trip to an already-running process and answers in seconds, independently of how many invocations the session has already served.

Emulator: none of that is observable. The replay verdict is `[mismatch] ... Error: Check timed out after 60.0s` with no assertion text, i.e. the run never got through the seven invocations of the scenario (three on session A, one on session B, StopRuntimeSession, then one more on each). Note that this is no longer the CREATING stall that fixed issue 20261226T044405Z-bedrock-agentcore-a-code-package-codeconfiguration-agent-runtime.md described: its other trace, bedrock-agentcore.runtime-command-large-stdout-arrives-in-bounded-deltas, now PASSES, so a codeConfiguration runtime does reach READY and the remaining stall is on the data-plane invoke path of an established session. Open issue 20261229T174915Z-bedrock-agentcore-bedrock-agentcore-cont-bedrock-agentcore-bedrock-agentcore-control-s3-the-pinned.md reports the same never-settling symptom for the pinned-endpoint variant of the scenario under a different service heading; it does not carry this check's replay key, so this check is filed here. Hypothesis: the handler reconstructs a session's process memory by re-running the deployed entry point from scratch and re-delivering every payload the session has already served ahead of the current one (`earlier: &earlier` / `record_delivery`), so the N-th invocation of a session costs N agent runs; a session of a handful of invocations then cannot answer inside any realistic client timeout even though each individual answer would be correct.

Why: a client that relies on AWS's session affinity — keep a conversational agent's state in process memory, address it by a stable runtimeSessionId, and end it with StopRuntimeSession — gets no answer at all. Invocation latency grows with the length of the session instead of staying flat, so an agent loop that works for two turns stalls by the tenth, and an operator cannot verify that StopRuntimeSession restarted exactly one session because no call in the sequence returns in time.

Fix: the InvokeAgentRuntime handler and the runtime-session store in the bedrock-agentcore data-plane crate (src/ops/invoke_agent_runtime.rs and the RuntimeSessionRecord delivery/replay machinery in src/state.rs) — a session must hold its agent's state so that each invocation is bounded work regardless of the number of invocations already served, and StopRuntimeSession must discard exactly that one session's state; the 409 RetryableConflictException must be a transient answer only.

Traces: bedrock-agentcore.runtime-session-keeps-process-memory-until-stop-runtime-session (runner verdict: Check timed out after 60.0s, no assertion message).

## Evidence
Expected (AWS): with a READY codeConfiguration runtime serving an agent that counts POSTs in process memory — InvokeAgentRuntime(runtimeSessionId=A) answers tally 1, then 2; InvokeAgentRuntime(runtimeSessionId=B) answers tally 1; InvokeAgentRuntime(A) answers 3; StopRuntimeSession(runtimeSessionId=A) answers statusCode 200 echoing A in X-Amzn-Bedrock-AgentCore-Runtime-Session-Id; InvokeAgentRuntime(A) then answers 1 again and InvokeAgentRuntime(B) answers 2. Every one of those calls returns within seconds; RetryableConflictException (409) appears at most transiently while a session is being placed.

Actual (emulator): the check never produces any of those readings. Replay output: `[mismatch] bedrock-agentcore.runtime-session-keeps-process-memory-until-stop-runtime-session — Error: Check timed out after 60.0s`, with no assertion message, so the sequence of seven invocations did not complete inside the runner's budget. For contrast, the sibling check bedrock-agentcore.runtime-command-large-stdout-arrives-in-bounded-deltas — which deploys the same kind of S3 code-package runtime and previously failed on 'the agent runtime settled in CREATING, expected READY' — now passes, placing the remaining stall after the runtime is READY, on the per-session invoke path.

## Steps to Reproduce
1. Create a bucket and put a zip containing a single-file HTTP agent that answers 200 {"status":"Healthy"} on GET /ping and, on each POST, increments a counter held in process memory and answers 200 {"tally": <count>}.
2. Create an IAM role trusted by bedrock-agentcore.amazonaws.com with s3:GetObject on that key and logs:CreateLogGroup/CreateLogStream/PutLogEvents on /aws/bedrock-agentcore/*.
3. CreateAgentRuntime with agentRuntimeArtifact={"codeConfiguration":{"code":{"s3":{"bucket":<bucket>,"prefix":<key>}},"runtime":"PYTHON_3_13","entryPoint":[<file>]}}, networkConfiguration={"networkMode":"PUBLIC"}, protocolConfiguration={"serverProtocol":"HTTP"}; poll GetAgentRuntime until status is READY.
4. Call InvokeAgentRuntime twice with the same runtimeSessionId A (payload b"{}"), once with a second runtimeSessionId B, then once more with A.
   Expected: tallies 1, 2, 1, 3, each answered within seconds.
   Actual: the sequence does not complete — the run is still inside these invocations when the 60 s budget ends, so no tally is ever read.
5. Call StopRuntimeSession(agentRuntimeArn=<arn>, runtimeSessionId=A), then InvokeAgentRuntime(A) and InvokeAgentRuntime(B).
   Expected: statusCode 200 echoing A, then tally 1 for A and tally 2 for B.
   Actual: never reached, because step 4 does not finish.
