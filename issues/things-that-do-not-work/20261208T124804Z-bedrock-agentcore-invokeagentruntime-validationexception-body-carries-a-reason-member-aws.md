Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-agentcore-traj-invoke-deleted-runtime
Issue-Step: task#2
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-agentcore-traj-invoke-deleted-runtime
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore|InvokeAgentRuntime|4xx->4xx|$.reason
Issue-Commit: f50306d1aa1422800e32982fb1d09abb098c9e5e

# InvokeAgentRuntime ValidationException body carries a reason member AWS omits

> _Note: this issue was identified against the code base at commit `f50306d1aa1422800e32982fb1d09abb098c9e5e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeAgentRuntime

## Description
Cause 1 of 1: the 400 ValidationException the bedrock-agentcore data plane returns for a rejected InvokeAgentRuntime request carries a `reason` member that the real service does not put on the wire for this operation.

AWS: Smithy (services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/smithy-model/com-amazonaws-bedrockagentcore-amazonbedrockagentcore.json) binds InvokeAgentRuntime (POST /runtimes/{agentRuntimeArn}/invocations) to error ValidationException with @httpError 400; the shape ValidationException declares members `message` (required), `reason` (ValidationExceptionReason: CannotParse | FieldValidationFailed | IdempotentParameterMismatchException | EventInOtherSession | ResourceConflict) and `fieldList`. Recorded behavior: for this refusal the service answers HTTP 400 with x-amzn-errortype ValidationException and a body whose ONLY populated member is `message` — no `reason` key is serialized at all, despite the model marking it required. In the recorded message the fixed text is the standard AWS validation-error template ("<N> validation error(s) detected: Value '<value>' at '<memberName>' failed to satisfy constraint: <constraint text>"); the count, the offending value, the member name and the constraint bound are variable parts taken from the request and from the member's modeled constraints, and the emulator already reproduces that message correctly here (the step's only diverging key is $.reason).

Emulator: the same step answers HTTP 400 with the correct message but ADDS "reason": "FieldValidationFailed" to the error body. Replay reports `$.reason: type_mismatch (expected None, got 'FieldValidationFailed')` — expected None meaning the key is absent from the recorded response, while the emulator emits a value.

Why: a client that branches on the presence of ValidationException.reason behaves differently against the emulator than against AWS. Against AWS the member is absent, so SDK/consumer code takes its "reason unknown" path; against the emulator it takes the FieldValidationFailed path. Test suites and retry/classification logic written against the real data plane (and golden-response comparisons of the serialized error body) therefore disagree with the emulator on an error every malformed invocation produces, and the divergence is invisible in the message itself.

Hypothesis: the emulator builds this error through a shared validation-error constructor that always populates `reason` from the generic constraint-violation enum, rather than through the bedrock-agentcore data-plane error mapping, which must leave `reason` unset for InvokeAgentRuntime.

Fix: the InvokeAgentRuntime request-validation/error path and the ValidationException serializer it feeds (the centralized deserialize -> validate step that refuses this request before `handle` runs) must omit the `reason` member for this operation's constraint refusals, serializing `message` only.

Traces: bedrock-agentcore-agentcore-traj-invoke-deleted-runtime#task#2 (the single affected step; cluster key service=bedrock-agentcore|InvokeAgentRuntime|status=400->400|keys=$.reason). Handler and its documented validate stage: services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/src/ops/invoke_agent_runtime.rs lines 40-45; modeled error shape per smithy_query(query="shape", shape="ValidationException"). Note: steps task#3 and task#4 of this same fixture also diverge but are already owned by the open issue 20261102T113600Z-bedrock-agentcore-agentcore-not-found-refusals-diverge-wrong-status-wrong.md (ResourceNotFoundException status/resource/message); that issue does not cover the extra `reason` member on the 400 path, which is what this issue reports.

## Evidence
Fixture bedrock-agentcore-agentcore-traj-invoke-deleted-runtime, step task#2, operation InvokeAgentRuntime, verdict mismatch.
Expected (recorded AWS): HTTP 400, x-amzn-errortype ValidationException, body with `message` only — `reason` ABSENT.
Actual (emulator): HTTP 400, correct `message`, but body additionally contains "reason": "FieldValidationFailed".
Replay detail verbatim: `$.reason: type_mismatch (expected None, got 'FieldValidationFailed')`.
Affected steps in cluster: bedrock-agentcore-agentcore-traj-invoke-deleted-runtime#task#2 (affected_count 1).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture bedrock-agentcore-agentcore-traj-invoke-deleted-runtime and stop at step task#2: an InvokeAgentRuntime POST to /runtimes/{agentRuntimeArn}/invocations whose input violates a modeled member constraint, so the service refuses it with ValidationException 400.
3. Compare the JSON error body against the recording: the status (400), the x-amzn-errortype header (ValidationException) and the validation message all match, but the emulator's body contains an extra top-level key `reason` with value FieldValidationFailed where the recorded response has no `reason` key.
4. Expected after the fix: the 400 ValidationException body for InvokeAgentRuntime serializes `message` only, and step task#2 passes.
