Issue-Source: trace-sweep-divergence
Issue-Trace: athena-workgroup-creation-time-epoch-seconds
Issue-Step: task#4
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: athena-workgroup-creation-time-epoch-seconds
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena|ListWorkGroups|2xx->2xx|$.WorkGroups[Name="sim2real-probe-athena-wgts-82d6dadd"].UpgradeAgentConfiguration
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: fed5083b4b1b1a7428966430130ca958e7ce5704

# athena ListWorkGroups omits UpgradeAgentConfiguration from every workgroup summary

> _Note: this issue was identified against the code base at commit `fed5083b4b1b1a7428966430130ca958e7ce5704`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListWorkGroups

## Description
ONE cause: the emulator's ListWorkGroups summary projection drops the upgrade-agent configuration sub-structure that AWS reports on every workgroup summary.

Cause 1 of 1: ListWorkGroups omits each summary's UpgradeAgentConfiguration.
AWS: the on-disk Smithy model (services/service-com-amazonaws-athena-amazonathena) models ListWorkGroups as GET /workgroups -> 200 with WorkGroups: WorkGroupsList (@length 0..50) and NextToken, and WorkGroupSummary as a structure of Name, State, Description, CreationTime, EngineVersion and IdentityCenterApplicationArn only -- there is no UpgradeAgentConfiguration shape in the model at all (smithy_query shape=UpgradeAgentConfiguration -> 'shape not found'). So this is recorded behavior only: the recorded AWS response carries, on the summary of the workgroup under test, an additional member UpgradeAgentConfiguration whose value is a sub-structure with a single Status member, and for a workgroup created without any upgrade-agent setting that Status is the fixed token 'OFF' -- i.e. {"Status": "OFF"}. The member name, the nested member name and the token 'OFF' are the fixed parts; nothing in it is derived from the request, so there is no per-run value here.
Emulator: answers ListWorkGroups 200 with a summary for that workgroup that has no UpgradeAgentConfiguration key at all (expected {'Status': 'OFF'}, got None). Every other asserted member of the summary matches, so the divergence is purely the omitted structure.
Why: a client that walks the listing to inventory upgrade-agent state per workgroup cannot distinguish 'upgrade agent is explicitly off' from 'the service did not report it'. Code that reads summary['UpgradeAgentConfiguration']['Status'] -- the natural shape for an AWS-recorded listing -- raises a KeyError/nil-deref against the emulator rather than reading 'OFF', and a drift check that compares a workgroup's reported configuration against a desired state reports a spurious difference on every workgroup.
Fix: the ListWorkGroups summary projection in the athena service crate (the handler that builds each WorkGroupSummary for the listing response, and the workgroup state it reads from): emit the upgrade-agent configuration structure for every workgroup, defaulting its Status to 'OFF' when the workgroup was created without an upgrade-agent setting. Note this is a newer member than the checked-in Smithy model, so the response serializer must carry it even though the model does not declare it.
Traces: athena-workgroup-creation-time-epoch-seconds#task#4.

Related open issue, NOT a duplicate pointer: 20261209T103156Z-athena-workgroup-configuration-and-endpoint-notebook-payload-serialization.md describes this same omission as its 'Cause 2 of 4', but its Issue-Key for it is athena|ListWorkGroups|2xx->2xx|$.WorkGroups[Name="sim2real-probe-athena-wgts-542e1def"].UpgradeAgentConfiguration -- the key embeds a workgroup name generated per run, so it does not join to this run's step (whose name is sim2real-probe-athena-wgts-82d6dadd) and the replay reports the step as unowned. A fixer closing either issue should fix the same projection once; this issue exists so the divergence is not left without a replay key that actually matches.

## Evidence
Fixture athena-workgroup-creation-time-epoch-seconds, step task#4, operation ListWorkGroups, service athena. Expected status 200, actual status 200 -- the divergence is in the body.

Expected (recorded AWS): $.WorkGroups[Name="<workgroup-name>"].UpgradeAgentConfiguration = {'Status': 'OFF'}
Actual (emulator):       that member is missing (None).

Replay verdict: mismatch; divergence_key service=athena|ListWorkGroups|status=200->200|keys=$.WorkGroups[Name="..."].UpgradeAgentConfiguration; affected_count 1. The workgroup name inside the JSONPath selector is generated per run and is not part of the requirement; the requirement is that every workgroup summary carries UpgradeAgentConfiguration with Status 'OFF' for a workgroup created without an upgrade-agent setting.

Smithy evidence: ListWorkGroups -> GET /workgroups, 200, output {WorkGroups: WorkGroupsList, NextToken: Token}; WorkGroupSummary members = Name, State, Description, CreationTime, EngineVersion, IdentityCenterApplicationArn; shape UpgradeAgentConfiguration not present in the model -- hence 'recorded behavior only' for this member.

## Steps to Reproduce
1. Replay fixture athena-workgroup-creation-time-epoch-seconds against the emulator.
2. Setup/task: athena:CreateWorkGroup with a generated workgroup name and a Configuration that sets no upgrade-agent option.
3. At step task#4, call athena:ListWorkGroups (GET /workgroups).
4. Locate the entry in $.WorkGroups whose Name equals the workgroup created in step 2.
5. Observe that entry has no UpgradeAgentConfiguration member. AWS returns UpgradeAgentConfiguration = {"Status": "OFF"} on that summary.
