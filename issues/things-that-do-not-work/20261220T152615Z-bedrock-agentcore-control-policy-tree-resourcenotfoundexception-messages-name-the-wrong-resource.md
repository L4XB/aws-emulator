Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-not-found-error-paths
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-not-found-error-paths bedrock-agentcore-control-policy-summary-id-constraints bedrock-agentcore-control-policy-generation-from-gateway-tools
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|GetPolicy|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|GetPolicySummary|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|GetPolicyGeneration|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 69bf34eaf6d6dcf0feca6ba9ce3b181294131f36

# Policy-tree ResourceNotFoundException messages name the wrong resource in the path

> _Note: this issue was identified against the code base at commit `69bf34eaf6d6dcf0feca6ba9ce3b181294131f36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPolicy, GetPolicySummary, GetPolicyGeneration

## Description
Three net-new causes, one root cause: for the two-segment policy-engine paths (/policy-engines/{policyEngineId}/policies/{policyId}, .../policy-summaries/{policyId}, .../policy-generations/{policyGenerationId}) the emulator answers the right status (404 ResourceNotFoundException) but its message names a different resource than AWS's does — it reports whichever of its own lookups failed rather than the resource AWS reports for that operation.

AWS: Smithy models GetPolicy (GET /policy-engines/{policyEngineId}/policies/{policyId}), GetPolicySummary (GET /policy-engines/{policyEngineId}/policy-summaries/{policyId}) and GetPolicyGeneration (GET /policy-engines/{policyEngineId}/policy-generations/{policyGenerationId}) with ResourceNotFoundException (httpError 404, member `message` NonBlankString), documented as "thrown when a resource referenced by the operation does not exist". The model does not fix the message text, so the wording below is recorded behavior only; the recordings show a stable template per operation whose only variable part is the resource id taken from the request path.

Cause 1 of 3 — GetPolicy, fixture bedrock-agentcore-control-not-found-error-paths#task#4. AWS: 404 with message "Policy with ID <policyId> not found" — fixed text "Policy with ID " ... " not found", variable part the request's policyId (recorded: Probenofakepolicy-abcdefghij). Emulator: 404, but message "Policy engine with ID <policyEngineId> not found" (recorded: Probenofakeengine-abcdefghij) — it reports the parent engine and the policyEngineId from the path instead of the policy the caller asked for.

Cause 2 of 3 — GetPolicySummary, fixture bedrock-agentcore-control-policy-summary-id-constraints#task#1. Identical shape: AWS 404 "Policy with ID <policyId> not found" (recorded: Absentpolicy-h3n8d2w6z0); emulator 404 "Policy engine with ID <policyEngineId> not found" (recorded: Absentengine-q7m2x9k4p1).

Cause 3 of 3 — GetPolicyGeneration, fixture bedrock-agentcore-control-policy-generation-from-gateway-tools#teardown#22, read after the policy engine has been deleted. Here the subjects are swapped the other way: AWS 404 "Policy engine with ID <policyEngineId> not found" (fixed text "Policy engine with ID " ... " not found", variable part the path's policyEngineId), because a generation is only reachable through its engine and the engine is gone; the emulator answers 404 "Policy generation with ID <policyGenerationId> not found", naming the child instead of the missing parent.

Why: the message is the only part of a 404 that tells a client WHICH identifier it got wrong. A caller that reports or branches on the message — "create the policy engine first" vs "the policy id is stale" — is sent to the wrong remediation in every one of these cases, and an id that was never in the request (the engine id, in causes 1 and 2) is echoed back as the thing that is missing. Hypothesis: a single shared resolver reports the first lookup that misses, so the leaf/parent subject is whichever the emulator happens to look up first, rather than the subject AWS reports per operation.

Fix: the not-found construction and lookup order in the three read handlers — services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/src/ops/get_policy.rs, src/ops/get_policy_summary.rs and src/ops/get_policy_generation.rs (and any shared policy-engine resolver in crate::state they call). GetPolicy/GetPolicySummary must report the policy id from the request when the policy cannot be read; GetPolicyGeneration must report the policy engine id when the engine does not exist.

Traces: bedrock-agentcore-control-not-found-error-paths#task#4; bedrock-agentcore-control-policy-summary-id-constraints#task#1; bedrock-agentcore-control-policy-generation-from-gateway-tools#teardown#22.

## Evidence
Cause 1 — GetPolicy, 404/404, $.message value_mismatch: expected "Policy with ID Probenofakepolicy-abcdefghij not found", got "Policy engine with ID Probenofakeengine-abcdefghij not found".
Cause 2 — GetPolicySummary, 404/404, $.message value_mismatch: expected "Policy with ID Absentpolicy-h3n8d2w6z0 not found", got "Policy engine with ID Absentengine-q7m2x9k4p1 not found".
Cause 3 — GetPolicyGeneration, 404/404, $.message value_mismatch: expected "Policy engine with ID sim2real_probe_acpg_eng_29d6e0d8-acjb4ejqhv not found", got "Policy generation with ID sim2real_probe_acpg_gen_d5e52acd-zsbe80bfa9 not found".

In every case the status (404) and the error shape (ResourceNotFoundException) match; only the message's subject noun and the echoed identifier diverge. The ids above are this recording's values filling the template — the requirement is the template and which request identifier fills it.

## Steps to Reproduce
1. Boot the emulator and point a bedrock-agentcore-control client at it.
2. Cause 1: GetPolicy(policyEngineId=<engine id that does not exist>, policyId=<policy id that does not exist>).
   Expected: 404 ResourceNotFoundException, message "Policy with ID <policyId> not found".
   Actual: 404 with "Policy engine with ID <policyEngineId> not found".
3. Cause 2: GetPolicySummary with the same two absent identifiers — same divergence.
4. Cause 3: CreatePolicyEngine, StartPolicyGeneration against it, then DeletePolicyEngine; now GetPolicyGeneration(policyEngineId=<deleted engine id>, policyGenerationId=<generation id>).
   Expected: 404 "Policy engine with ID <policyEngineId> not found".
   Actual: 404 "Policy generation with ID <policyGenerationId> not found".
