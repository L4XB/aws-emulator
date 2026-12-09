Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-online-evaluation-config-listing-membership
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-online-evaluation-config-listing-membership bedrock-agentcore-control-online-evaluation-config-update-then-delete
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|CreateOnlineEvaluationConfig|2xx->2xx|$.createdAt
Issue-Key: bedrock-agentcore-control|CreateOnlineEvaluationConfig|2xx->2xx|$.outputConfig.cloudWatchConfig.logGroupName
Issue-Key: bedrock-agentcore-control|GetOnlineEvaluationConfig|2xx->2xx|$.createdAt
Issue-Key: bedrock-agentcore-control|GetOnlineEvaluationConfig|2xx->2xx|$.outputConfig.cloudWatchConfig.logGroupName
Issue-Key: bedrock-agentcore-control|GetOnlineEvaluationConfig|2xx->2xx|$.updatedAt
Issue-Key: bedrock-agentcore-control|UpdateOnlineEvaluationConfig|2xx->2xx|$.updatedAt
Issue-Commit: 457cf64e1bf9bb740504a580680eecf9f9caff1d

# Online evaluation config results log group name omits the /results path segment

> _Note: this issue was identified against the code base at commit `457cf64e1bf9bb740504a580680eecf9f9caff1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateOnlineEvaluationConfig

## Description
3 causes on the online-evaluation-config surface: the service-managed CloudWatch results log group is named with the wrong path, and the update answer's timestamp shape diverges.

Cause 1 of 3: CreateOnlineEvaluationConfig mints the wrong results log group name.
AWS: recorded behavior only — Smithy models outputConfig as OutputConfig with a cloudWatchConfig, but does not state the generated name. The recording shows AWS deriving it as `/aws/bedrock-agentcore/evaluations/results/<onlineEvaluationConfigId>`: the fixed text is the prefix `/aws/bedrock-agentcore/evaluations/results/` and the variable part is the config id the service just generated.
Emulator: 202 with $.outputConfig.cloudWatchConfig.logGroupName = `/aws/bedrock-agentcore/evaluations/<onlineEvaluationConfigId>` — the `results/` segment is missing. (The id itself is a per-run value and is not the divergence.) $.createdAt also carries microsecond precision.
Why: a client that reads evaluation results from CloudWatch Logs, or that grants IAM on the log-group ARN, targets a log group the service never writes to, so results appear empty.
Fix: the CreateOnlineEvaluationConfig handler's output-config derivation.
Traces: bedrock-agentcore-control-online-evaluation-config-listing-membership#setup#1.

Cause 2 of 3: GetOnlineEvaluationConfig reports the same wrong log group name.
AWS: the read echoes the stored `/aws/bedrock-agentcore/evaluations/results/<id>` name.
Emulator: 200 with the `results/` segment missing; $.createdAt/$.updatedAt also at microsecond precision.
Why: as cause 1, for any client that discovers the log group by reading the config back.
Fix: the same derivation, read through the GetOnlineEvaluationConfig projection (fixing the stored value fixes both).
Traces: bedrock-agentcore-control-online-evaluation-config-listing-membership#task#2.

Cause 3 of 3: UpdateOnlineEvaluationConfig returns updatedAt with sub-millisecond precision.
AWS: Smithy: GetOnlineEvaluationConfigResponse.updatedAt is required and targets the prelude smithy.api#Timestamp, so restJson1 emits epoch seconds; the recording shows at most millisecond precision.
Emulator: 202 with $.updatedAt as a 7-fractional-digit epoch float.
Why: a client comparing the returned updatedAt with a stored copy of the same instant sees unequal values.
Fix: the UpdateOnlineEvaluationConfig response serializer / the shared epoch-seconds timestamp encoder.
Traces: bedrock-agentcore-control-online-evaluation-config-update-then-delete#task#6.

## Evidence
Replay of simparity-wire-aws-v1. CreateOnlineEvaluationConfig 202: `$.outputConfig.cloudWatchConfig.logGroupName: value_mismatch (expected '/aws/bedrock-agentcore/evaluations/results/<config-id>', got '/aws/bedrock-agentcore/evaluations/<config-id>')` plus `$.createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1796810193.8031726)`. GetOnlineEvaluationConfig 200: same logGroupName divergence plus createdAt/updatedAt shape. UpdateOnlineEvaluationConfig 202: `$.updatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1796809706.6388502)`. Statuses matched (202/200).

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay bedrock-agentcore-control-online-evaluation-config-listing-membership step setup#1 and read $.outputConfig.cloudWatchConfig.logGroupName — the `results/` segment is missing.
3. Replay step task#2 of the same fixture (GetOnlineEvaluationConfig) — the stored name is likewise wrong.
4. Replay bedrock-agentcore-control-online-evaluation-config-update-then-delete step task#6 — $.updatedAt carries 7 fractional digits.
