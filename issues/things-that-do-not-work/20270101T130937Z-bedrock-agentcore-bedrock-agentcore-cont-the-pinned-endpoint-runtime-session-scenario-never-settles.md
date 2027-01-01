Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__bedrock-agentcore-control__s3.stop-runtime-session-on-pinned-endpoint-restarts-on-its-version
Issue-Key: bedrock-agentcore__bedrock-agentcore-control__s3.stop-runtime-session-on-pinned-endpoint-restarts-on-its-version|_absent#47|Timeout|return False, got["status"]
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.s3#AmazonS3
Issue-Commit: 8c56517f918bdc44088508ab67357c014231baba

# The pinned-endpoint runtime-session scenario never settles: a codeConfiguration agent runtime from an S3 zip never becomes invocable, so StopRuntimeSession's per-session restart is never reached

> _Note: this issue was identified against the code base at commit `8c56517f918bdc44088508ab67357c014231baba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopRuntimeSession

## Description
Cause 1 of 1: the whole pinned-endpoint runtime-session flow reaches no verdict — the check is killed at its 60 s budget with no assertion message, so a code-package agent runtime never becomes invocable and StopRuntimeSession's scope is never exercised. Failing check: bedrock-agentcore__bedrock-agentcore-control__s3.stop-runtime-session-on-pinned-endpoint-restarts-on-its-version.

Note: the open issue 20261229T174915Z-bedrock-agentcore-bedrock-agentcore-cont-bedrock-agentcore-bedrock-agentcore-control-s3-the-pinned.md describes this same scenario and carries this check id, but the replay did NOT mark this check as owned by it, so its replay key is re-filed here rather than dropped; close them together.

AWS: Smithy (services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model) — AgentRuntimeStatus is an enum whose members include CREATING, CREATE_FAILED, UPDATING, READY and DELETING, so a runtime created from a codeConfiguration package must leave CREATING in bounded time and settle READY (or CREATE_FAILED); likewise the endpoint's status must leave CREATING/UPDATING and report its liveVersion. The rest is recorded behavior only: an endpoint pinned to agentRuntimeVersion v keeps serving v's code after the runtime is updated to a later version, InvokeAgentRuntime on a runtimeSessionId through that pinned qualifier answers from the pinned package, StopRuntimeSession ends exactly that one runtimeSessionId (the next invoke on the same id starts a fresh process on the SAME pinned code, so the per-process request counter restarts at 1), and a session on DEFAULT is untouched by that stop, keeping its own process and its own counter.

Emulator: nothing in this flow is observable. Every wait in the check derives its deadline from the remaining budget and its data-plane calls retry RetryableConflictException with a growing pause, yet the replay reports only "Check timed out after 60.0s" with no assertion text — the scenario never reaches an invocable runtime (the codeConfiguration runtime does not leave CREATING, and/or InvokeAgentRuntime keeps answering RetryableConflictException), so neither the pinned-version answer, nor StopRuntimeSession's single-session scope, nor the DEFAULT session's survival is ever reached.

Why: a client that zips an agent, uploads it to S3, calls CreateAgentRuntime with codeConfiguration and waits for READY never gets a usable runtime; every session operation layered on it is unusable in turn — an operator cannot stop one misbehaving session, cannot rely on a pinned endpoint continuing to serve its own version after a stop, and cannot rely on a DEFAULT session surviving another session's stop.

Fix: the agent-runtime lifecycle and version/endpoint pinning in the bedrock-agentcore-control crate (the state machine that moves a codeConfiguration runtime from CREATING to READY once its S3 code object is read, and the endpoint liveVersion resolution) together with the bedrock-agentcore data plane's session store, so InvokeAgentRuntime stops answering RetryableConflictException once the runtime is READY and StopRuntimeSession ends exactly one runtimeSessionId.

Traces: bedrock-agentcore__bedrock-agentcore-control__s3.stop-runtime-session-on-pinned-endpoint-restarts-on-its-version.

## Evidence
Expected (AWS): after CreateAgentRuntime with a codeConfiguration naming the uploaded S3 zip, GetAgentRuntime reports status READY; CreateAgentRuntimeEndpoint(name='held', agentRuntimeVersion=v1) settles READY with liveVersion v1; after UpdateAgentRuntime to v2 the DEFAULT endpoint serves v2 while 'held' still serves v1; two InvokeAgentRuntime calls on one runtimeSessionId through 'held' both answer the v1 package with consecutive per-process counts; StopRuntimeSession(runtimeSessionId=<pinned>, qualifier='held') echoes that session id, and the next invoke on it answers the v1 package with the counter restarted at 1, while the DEFAULT session's counter continues uninterrupted.

Actual (emulator): nothing is observed. Replay verdict: [mismatch] bedrock-agentcore__bedrock-agentcore-control__s3.stop-runtime-session-on-pinned-endpoint-restarts-on-its-version — "Error: Check timed out after 60.0s", with no assertion message, so every assertion above is ungraded and the runtime never became invocable.

## Steps to Reproduce
1. s3.CreateBucket and PutObject two agent code zips (labelled 'old-code' and 'new-code').
2. iam.CreateRole with a bedrock-agentcore.amazonaws.com trust policy and s3:GetObject/logs write permissions.
3. bedrock-agentcore-control.CreateAgentRuntime with agentRuntimeArtifact.codeConfiguration pointing at the old zip, networkMode PUBLIC, serverProtocol HTTP.
4. Poll GetAgentRuntime: status never settles READY within the budget.
5. CreateAgentRuntimeEndpoint(name='held', agentRuntimeVersion=<v1>), UpdateAgentRuntime to the new zip, then InvokeAgentRuntime with a fresh runtimeSessionId and qualifier 'held' — it never answers the pinned package (keeps answering RetryableConflictException), so StopRuntimeSession's per-session scope can never be exercised.
