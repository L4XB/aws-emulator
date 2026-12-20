Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-policy-generation-from-gateway-tools
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-policy-generation-from-gateway-tools policy-generation-reads
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|GetPolicyGeneration|2xx->2xx|$.status
Issue-Key: bedrock-agentcore-control|GetPolicyGeneration|2xx->2xx|$.statusReasons[*]
Issue-Key: bedrock-agentcore-control|GetPolicyGenerationSummary|2xx->2xx|$.status
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 69bf34eaf6d6dcf0feca6ba9ce3b181294131f36

# Policy generation reads settle GENERATE_FAILED with an emulator-authored statusReason instead of GENERATED

> _Note: this issue was identified against the code base at commit `69bf34eaf6d6dcf0feca6ba9ce3b181294131f36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPolicyGeneration, GetPolicyGenerationSummary

## Description
Two net-new causes, one root cause: a policy generation started against an existing policy engine and a READY gateway resource never reaches the terminal status GENERATED on the wire — both reads of its status settle at GENERATE_FAILED, and GetPolicyGeneration additionally reports an emulator-authored statusReasons entry that AWS does not send.

AWS: Smithy (services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json) models GetPolicyGeneration (GET /policy-engines/{policyEngineId}/policy-generations/{policyGenerationId}) and GetPolicyGenerationSummary (GET /policy-engines/{policyEngineId}/policy-generation-summaries/{policyGenerationId}), both 200, with required `status` of enum PolicyGenerationStatus = GENERATING | GENERATED | GENERATE_FAILED | DELETE_FAILED; GetPolicyGeneration also carries required `statusReasons`. StartPolicyGeneration's own documentation says the generation "analyzes the natural language input along with the Gateway's tool context to produce validated policy options" and that "Generated policy assets are automatically deleted after 7 days, so you should review and create policies from the generated assets within this timeframe" — so for a well-formed request the terminal status is GENERATED, and GENERATE_FAILED is reserved for a generation the service genuinely could not translate. The recordings confirm it: both reads are polled to a terminal status and answer status="GENERATED" with no statusReasons entry.

Cause 1 of 2 — GetPolicyGeneration, fixture bedrock-agentcore-control-policy-generation-from-gateway-tools#task#12. Emulator: 200 with status "GENERATE_FAILED" after 2 poll attempts (GENERATE_FAILED is in the fixture's fail_on set), plus statusReasons[0] = "No Dogwood policy statements were generated for this content: this emulator runs no generative model for the translation." — a sentence with no variable parts that describes the emulator rather than the caller's request, and which AWS never sends on this path.

Cause 2 of 2 — GetPolicyGenerationSummary, fixture policy-generation-reads#task#7. Emulator: 200 with status "GENERATE_FAILED" where the recording polls to "GENERATED"; the summary read exposes the same terminal status from the same generation record.

Why: every documented consumer of policy generation is gated on reaching GENERATED — list the generation's assets, pick one, and call CreatePolicy from it. A client polling either read never leaves the failure branch, and because GENERATE_FAILED is also AWS's legitimate "your text produced no policy" outcome, the caller cannot distinguish an emulator that performs no translation from a real authoring error: it retries forever or reports a false authoring failure to its user. The extra statusReasons string is itself a wire divergence — a real GENERATE_FAILED reason is AWS's fixed text with its variable parts taken from the request and state, never a sentence about the emulator's implementation.

Related open issue: 20261219T094755Z-bedrock-agentcore-control-startpolicygeneration-always-settles-generate-failed-and-produces-no.md records the same root cause from the behavioral suite, but it carries no wire replay key, so these two fixture steps are filed here with theirs; a fix must re-replay both.

Fix: the policy-generation state machine in crate::state (the generation record's terminal status and the POLICY_GENERATION_NOT_PERFORMED_REASON constant) together with services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/src/ops/start_policy_generation.rs, which chooses that terminal status; the two read handlers (src/ops/get_policy_generation.rs, src/ops/get_policy_generation_summary.rs) then simply project it. A well-formed generation against an existing engine and resource must settle GENERATED with an empty statusReasons.

Traces: bedrock-agentcore-control-policy-generation-from-gateway-tools#task#12; policy-generation-reads#task#7.

## Evidence
Cause 1 — GetPolicyGeneration (200/200): $.status value_mismatch, expected "GENERATED", got "GENERATE_FAILED" (poll: 'GENERATE_FAILED' is in fail_on after 2 attempts); $.statusReasons[0] extra, expected absent, got "No Dogwood policy statements were generated for this content: this emulator runs no generative model for the translation."

Cause 2 — GetPolicyGenerationSummary (200/200): $.status value_mismatch, expected "GENERATED", got "GENERATE_FAILED" (poll: 'GENERATE_FAILED' is in fail_on after 2 attempts).

Both reads are of a generation started against an existing ACTIVE policy engine with a READY gateway as its `resource`, i.e. the success path, not a request AWS would refuse.

## Steps to Reproduce
1. Boot the emulator and point a bedrock-agentcore-control client at it.
2. CreateGateway(... protocolType=MCP, authorizerType=AWS_IAM); poll GetGateway until status == READY; note gatewayArn.
3. CreatePolicyEngine(name=<engine name>); poll GetPolicyEngine until status == ACTIVE.
4. StartPolicyGeneration(policyEngineId=<engine id>, resource={arn: <gatewayArn>}, content={rawText: <a plain-English description of the access to allow>}, name=<generation name>).
5. Poll GetPolicyGeneration(policyEngineId=<engine id>, policyGenerationId=<generation id>) until status != GENERATING.
   Expected: 200 with status "GENERATED" and no statusReasons entry.
   Actual: 200 with status "GENERATE_FAILED" and statusReasons[0] = "No Dogwood policy statements were generated for this content: this emulator runs no generative model for the translation."
6. Poll GetPolicyGenerationSummary with the same identifiers.
   Expected: status "GENERATED".
   Actual: status "GENERATE_FAILED".
