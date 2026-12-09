Issue-Source: trace-sweep-divergence
Issue-Trace: athena-workgroup-creation-time-epoch-seconds
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: athena-workgroup-creation-time-epoch-seconds
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena|ListWorkGroups|2xx->2xx|$.WorkGroups[Name="sim2real-probe-athena-wgts-4caa173a"].UpgradeAgentConfiguration
Issue-Commit: a7bdb4e62b4c1f16474d4559dac92c47685fb61e

# athena: ListWorkGroups omits UpgradeAgentConfiguration from every workgroup summary

> _Note: this issue was identified against the code base at commit `a7bdb4e62b4c1f16474d4559dac92c47685fb61e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListWorkGroups

## Description
ONE cause: the emulator's ListWorkGroups summary projection drops the upgrade-agent configuration sub-structure that AWS reports on every workgroup summary.

Cause 1 of 1: ListWorkGroups returns a workgroup summary with no UpgradeAgentConfiguration member.
AWS: the on-disk Smithy model for com.amazonaws.athena#AmazonAthena has NO UpgradeAgentConfiguration shape at all (smithy_query shape=UpgradeAgentConfiguration -> "shape 'UpgradeAgentConfiguration' not found"; WorkGroupSummary models only Name, State, Description, CreationTime, EngineVersion, IdentityCenterApplicationArn). This is therefore recorded behavior only: the recorded ListWorkGroups response (GET /workgroups, status 200) carries, on the summary of the workgroup under test, an UpgradeAgentConfiguration sub-structure holding a single Status member, whose value for a workgroup created without any upgrade-agent setting is the fixed token 'OFF'. The structure is present unconditionally, not only when the feature was requested. The workgroup name in the recording is a per-run generated value and is not part of the requirement; the requirement is that EVERY summary the listing returns carries the sub-structure with its default Status.
Emulator: answers 200 with the summary otherwise shaped correctly but the UpgradeAgentConfiguration key entirely absent (replay: $.WorkGroups[Name="<workgroup-name>"].UpgradeAgentConfiguration missing, expected {'Status': 'OFF'}, got None). Status matched (200 vs 200), so only the body shape diverges.
Why: a client that inventories upgrade-agent state per workgroup from the listing cannot distinguish "upgrade agent is off" from "the service did not report it": on AWS the member is always there with an explicit token, so a reader that indexes the structure unconditionally raises a missing-key error against the emulator, and a configuration-drift or compliance sweep that compares the listing's upgrade-agent status against a desired 'OFF' reports an unknown/absent value instead of a match.
Fix: the ListWorkGroups response projection in the athena service crate (the summary builder that maps a stored workgroup to a WorkGroupSummary) - emit the upgrade-agent configuration structure with its default Status for every workgroup in the page, and persist the value when CreateWorkGroup/UpdateWorkGroup supply one.
Traces: athena-workgroup-creation-time-epoch-seconds#task#4.

Relation to already-open work: the open issue 20261209T103156Z-athena-workgroup-configuration-and-endpoint-notebook-payload-serialization.md describes this same symptom as its "Cause 2 of 4", but its recorded replay key for ListWorkGroups embeds a per-run generated workgroup name ($.WorkGroups[Name="sim2real-probe-athena-wgts-542e1def"].UpgradeAgentConfiguration), so this run's cluster ($.WorkGroups[Name="sim2real-probe-athena-wgts-4caa173a"].UpgradeAgentConfiguration) does not join it and the replay report returned this cluster UNOWNED. It is filed here so the divergence carries a replay key that matches the current corpus; a fixer closing the other issue's cause 2 closes this one too, and should re-replay the step named above to confirm.

## Evidence
Fixture athena-workgroup-creation-time-epoch-seconds, step task#4, operation ListWorkGroups, service athena.
Expected status 200; actual status 200 (status matched).
Body divergence: $.WorkGroups[Name="sim2real-probe-athena-wgts-4caa173a"].UpgradeAgentConfiguration: missing (expected {'Status': 'OFF'}, got None).
Divergence key: service=athena|ListWorkGroups|status=200->200|keys=$.WorkGroups[Name="sim2real-probe-athena-wgts-4caa173a"].UpgradeAgentConfiguration
The workgroup name in the key/expectation is a per-run generated value, not a requirement; the requirement is the presence of the UpgradeAgentConfiguration structure with Status 'OFF' on each returned summary.
Model evidence: smithy_query(shape="WorkGroupSummary,UpgradeAgentConfiguration") on services/service-com-amazonaws-athena-amazonathena/smithy-model/com-amazonaws-athena-amazonathena.json - WorkGroupSummary members are Name, State, Description, CreationTime, EngineVersion, IdentityCenterApplicationArn; UpgradeAgentConfiguration is not in the model, so the expectation rests on the recording.

## Steps to Reproduce
1. athena:CreateWorkGroup for a workgroup as the athena-workgroup-creation-time-epoch-seconds fixture does (no upgrade-agent setting supplied).
2. athena:ListWorkGroups.
3. Locate the summary whose Name is the workgroup just created: observe it has no UpgradeAgentConfiguration member, where AWS returns UpgradeAgentConfiguration = {'Status': 'OFF'} on that summary.
4. Replay fixture athena-workgroup-creation-time-epoch-seconds step task#4 to confirm.
