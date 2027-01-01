Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore.runtime-command-large-stdout-arrives-in-bounded-deltas bedrock-agentcore.runtime-session-keeps-process-memory-until-stop-runtime-session
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore.runtime-command-large-stdout-arrives-in-bounded-deltas|_started_runtime#2|AssertionError|assert status == "READY", f"the agent runtime settled in {status!r}, expected 'READY'"
Issue-Key: bedrock-agentcore.runtime-session-keeps-process-memory-until-stop-runtime-session|_tally#19|Timeout|return json.loads(resp["response"].read())["tally"]
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: cee5b450e9809ca636f1999ed5c3120d2ca4ef7c

# bedrock-agentcore: a code-package (codeConfiguration) agent runtime never leaves CREATING, so no READY runtime is ever reachable for the runtime-command and runtime-session data plane

> _Note: this issue was identified against the code base at commit `cee5b450e9809ca636f1999ed5c3120d2ca4ef7c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAgentRuntime

## Description
Cause 1 of 1: an agent runtime created from an S3 code package (agentRuntimeArtifact.codeConfiguration) is minted in CREATING and never settles — every subsequent GetAgentRuntime keeps reporting status 'CREATING', with no terminal status and no failureReason, for as long as a caller is willing to poll. Failing check ids for this cause: bedrock-agentcore.runtime-command-large-stdout-arrives-in-bounded-deltas, bedrock-agentcore.runtime-session-keeps-process-memory-until-stop-runtime-session.

AWS: Smithy (bedrock-agentcore-control) — CreateAgentRuntime is @http(code: 202, method: PUT, uri: "/runtimes/") and its output member `status` targets the enum AgentRuntimeStatus with values CREATING | CREATE_FAILED | UPDATING | UPDATE_FAILED | READY | DELETING | DELETE_FAILED; GetAgentRuntime (GET /runtimes/{agentRuntimeId}/) returns the same required `status` plus an optional `failureReason`. The 202 and the CREATING member exist precisely because creation is asynchronous and then CONVERGES: a runtime whose agentRuntimeArtifact.codeConfiguration names a readable S3 object, a supported `runtime` enum value (PYTHON_3_13) and a valid `entryPoint`, with an assumable roleArn granting s3:GetObject on the package and logs:CreateLogGroup/CreateLogStream/PutLogEvents, leaves CREATING for READY; a runtime that cannot be built leaves CREATING for CREATE_FAILED and carries the reason in `failureReason`. CREATING is a transient state in AWS, never a resting one.

Emulator: the runtime is created (agentRuntimeId, agentRuntimeArn and agentRuntimeVersion all come back in the documented form) but its status never advances. One check polls GetAgentRuntime and then asserts `the agent runtime settled in 'CREATING', expected 'READY'`; the other spends its entire run budget inside the same settle loop and is killed by the runner (`Check timed out after 60.0s`) with the runtime still in a settling state. Neither READY nor CREATE_FAILED is ever reported, and `failureReason` stays absent, so a caller cannot even learn that the build failed.

Why: a client that follows the documented lifecycle — create, poll GetAgentRuntime until status leaves CREATING, then invoke — blocks forever. The whole code-package runtime data plane is unreachable behind it: InvokeAgentRuntime (session-affinity / process-memory behaviour), InvokeAgentRuntimeCommand (the streamed contentStart/contentDelta/contentStop transcript and its exit status) and StopRuntimeSession can never be exercised, because no runtime ARN ever becomes invocable. Orchestration code (CDK/CloudFormation custom resources, CI deploy scripts) that waits on READY hangs rather than failing, so the divergence surfaces as an unbounded stall rather than an error.

Fix: the agent-runtime state machine behind CreateAgentRuntime in the bedrock-agentcore-control service — the provisioning step that fetches and unpacks the codeConfiguration package and then advances the stored runtime's status. It must drive the record out of CREATING in bounded time: to READY once the package is resolvable and the entry point is accepted, or to CREATE_FAILED with a populated `failureReason` when it is not, and GetAgentRuntime must serve that settled status (and `lastUpdatedAt`) from state.

Traces: see trace_ids — bedrock-agentcore.runtime-command-large-stdout-arrives-in-bounded-deltas (assertion 'the agent runtime settled in CREATING, expected READY') and bedrock-agentcore.runtime-session-keeps-process-memory-until-stop-runtime-session (run budget consumed in _settled_status). Note: open issue 20261216T200854Z-bedrock-agentcore-ec2-a-deployed-agent-runtime-has.md is about an EC2/capacity-provider-backed runtime having no host network or filesystem, and 20261225T011729Z-bedrock-agentcore-2-net-new-invokeagentruntimecommand-causes-a.md is about command execution semantics once a runtime is invocable; neither covers a PUBLIC-network code-package runtime that never leaves CREATING at all.

## Evidence
Expected (AWS): CreateAgentRuntime answers 202 with status 'CREATING'; polling GetAgentRuntime then reports a settled status — 'READY' for a runtime whose codeConfiguration package is readable and whose roleArn is assumable, or 'CREATE_FAILED' with a non-empty failureReason otherwise. AgentRuntimeStatus (Smithy enum): CREATING, CREATE_FAILED, UPDATING, UPDATE_FAILED, READY, DELETING, DELETE_FAILED.

Actual (emulator): CreateAgentRuntime succeeds and returns a well-formed agentRuntimeId/agentRuntimeArn, but GetAgentRuntime reports status 'CREATING' on every poll, indefinitely, with failureReason absent.
  - bedrock-agentcore.runtime-command-large-stdout-arrives-in-bounded-deltas:
      AssertionError: the agent runtime settled in 'CREATING', expected 'READY'
      (check_bedrock_agentcore_runtime_command_large_stdout_arrives_in_bounded_deltas.py line 177, in _started_runtime, after polling control.get_agent_runtime(agentRuntimeId=...)["status"])
  - bedrock-agentcore.runtime-session-keeps-process-memory-until-stop-runtime-session:
      Check timed out after 60.0s — the run never gets past _settled_status(ctx, control, runtime_id, 900.0), which loops while status is in ("CREATING", "UPDATING").

Consequence observed: no InvokeAgentRuntime / InvokeAgentRuntimeCommand / StopRuntimeSession call in either check is ever reached.

## Steps to Reproduce
1. Create an S3 bucket and put a zip containing a single-file HTTP agent (serves 200 on GET /ping, 200 JSON on POST) at a key such as code/agent.zip.
2. Create an IAM role trusted by bedrock-agentcore.amazonaws.com with s3:GetObject on that key and logs:CreateLogGroup/CreateLogStream/PutLogEvents on /aws/bedrock-agentcore/*.
3. Call bedrock-agentcore-control CreateAgentRuntime with agentRuntimeName=<name>, roleArn=<role>, agentRuntimeArtifact={"codeConfiguration":{"code":{"s3":{"bucket":<bucket>,"prefix":"code/agent.zip"}},"runtime":"PYTHON_3_13","entryPoint":["agent.py"]}}, networkConfiguration={"networkMode":"PUBLIC"}, protocolConfiguration={"serverProtocol":"HTTP"}.
4. Poll GetAgentRuntime(agentRuntimeId=<id from step 3>) in a loop.
   Expected: status leaves CREATING within the provisioning window — READY, or CREATE_FAILED with a failureReason.
   Actual: status stays 'CREATING' on every poll for the whole budget; no terminal status and no failureReason is ever served, so no InvokeAgentRuntime / InvokeAgentRuntimeCommand against the runtime ARN is ever attempted.
