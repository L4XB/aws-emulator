Issue-Source: trace-sweep-divergence
Issue-Trace: gateway-mcp-server-target-synchronize
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: gateway-mcp-server-target-synchronize bedrock-agentcore-control-evaluator-update-description-and-rubric
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|GetGatewayTarget|2xx->2xx|$.lastSynchronizedAt
Issue-Key: bedrock-agentcore-control|GetGatewayTarget|2xx->2xx|$.status
Issue-Key: bedrock-agentcore-control|SynchronizeGatewayTargets|2xx->2xx|$.targets[*].lastSynchronizedAt
Issue-Key: bedrock-agentcore-control|UpdateEvaluator|2xx->2xx|$.status
Issue-Key: bedrock-agentcore-control|UpdateEvaluator|2xx->2xx|$.updatedAt
Issue-Commit: 457cf64e1bf9bb740504a580680eecf9f9caff1d

# Asynchronous lifecycle statuses diverge: gateway target synchronization fails and evaluator updates report UPDATING

> _Note: this issue was identified against the code base at commit `457cf64e1bf9bb740504a580680eecf9f9caff1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetGatewayTarget

## Description
4 causes. The emulator's asynchronous status machines settle in the wrong terminal state: an MCP-server gateway target goes FAILED where AWS reaches READY, and an evaluator update reports a transient status where AWS reports the settled one.

Cause 1 of 4: GetGatewayTarget settles FAILED after the first synchronization.
AWS: Smithy: GetGatewayTarget returns the target's status enum plus lastSynchronizedAt; the recording shows an MCP-server target reaching status READY with lastSynchronizedAt populated after SynchronizeGatewayTargets.
Emulator: 200 but $.status is 'FAILED' (the poll aborts because FAILED is a fail_on state, after 2 attempts) and $.lastSynchronizedAt is absent.
Why: a client that waits for READY before routing tool calls through the gateway target never proceeds, and treats a healthy target as permanently broken. Because FAILED is terminal, no amount of polling recovers.
Fix: the gateway-target synchronization worker and the target state's status transitions (CREATING/SYNCHRONIZING -> READY, and set lastSynchronizedAt on success).
Traces: gateway-mcp-server-target-synchronize#task#10.

Cause 2 of 4: GetGatewayTarget is still FAILED after a second synchronization.
AWS: the recording shows the target still READY after a repeat SynchronizeGatewayTargets.
Emulator: 200 with $.status 'FAILED' again, poll aborted after 2 attempts.
Why: re-synchronizing does not clear the failure, so there is no client-side remedy.
Fix: as cause 1 — the synchronization worker must be able to drive a target back to READY.
Traces: gateway-mcp-server-target-synchronize#task#13.

Cause 3 of 4: SynchronizeGatewayTargets rewrites lastSynchronizedAt on a no-op re-synchronization.
AWS: the recording asserts that the second SynchronizeGatewayTargets returns the SAME lastSynchronizedAt the first one established (the fixture binds it as first_sync_at and compares) — i.e. the timestamp advances only when a synchronization actually re-reads the target, not on every call.
Emulator: 202 with $.targets[0].lastSynchronizedAt set to a fresh instant, different from the value the earlier synchronization returned. (The instant itself is a per-run value; the divergence is that it changed at all.)
Why: a client that uses lastSynchronizedAt to decide whether a target's tool schema is stale sees it refresh on every call and never detects staleness.
Fix: the SynchronizeGatewayTargets handler must preserve the stored lastSynchronizedAt unless the synchronization re-read the target.
Traces: gateway-mcp-server-target-synchronize#task#12.

Cause 4 of 4: UpdateEvaluator reports status UPDATING where AWS reports ACTIVE.
AWS: Smithy: UpdateEvaluator returns status: EvaluatorStatus (required) with http code 202. The recording shows the update answer carrying status ACTIVE — the evaluator update is applied synchronously, so the response already reports the settled status.
Emulator: 202 with $.status 'UPDATING' (and $.updatedAt at microsecond precision).
Why: a client that polls until the evaluator leaves UPDATING waits on a transition the emulator may never report, and a client that reads the status straight from the update answer concludes the evaluator is not yet usable.
Fix: the UpdateEvaluator handler's status transition (settle to ACTIVE before answering).
Traces: bedrock-agentcore-control-evaluator-update-description-and-rubric#task#3.

## Evidence
Replay of simparity-wire-aws-v1. GetGatewayTarget 200 (task#10): `$.status: value_mismatch (expected 'READY', got 'FAILED')`, `$.status: poll: 'FAILED' is in fail_on after 2 attempt(s)`, `$.lastSynchronizedAt: missing (expected '<shaped-not-asserted>', got None)`. GetGatewayTarget 200 (task#13): the same status divergence. SynchronizeGatewayTargets 202 (task#12): `$.targets[0].lastSynchronizedAt: value_mismatch (expected '{{first_sync_at}}', got '2026-12-09T09:48:50.229988Z')` — the fixture's binding to the earlier synchronization's value, versus a freshly minted one. UpdateEvaluator 202: `$.status: value_mismatch (expected 'ACTIVE', got 'UPDATING')` and `$.updatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1796809989.2562222)`.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay gateway-mcp-server-target-synchronize through task#10 — GetGatewayTarget reports status FAILED with no lastSynchronizedAt, and the poll aborts.
3. Continue to task#12 — SynchronizeGatewayTargets returns a lastSynchronizedAt different from the one the first synchronization returned.
4. Continue to task#13 — GetGatewayTarget is still FAILED.
5. Replay bedrock-agentcore-control-evaluator-update-description-and-rubric task#3 — UpdateEvaluator answers 202 with status UPDATING instead of ACTIVE.
