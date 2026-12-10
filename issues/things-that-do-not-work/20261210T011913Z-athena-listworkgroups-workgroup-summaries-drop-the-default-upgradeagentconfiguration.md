Issue-Source: trace-sweep-divergence
Issue-Trace: athena-workgroup-creation-time-epoch-seconds
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: athena-workgroup-creation-time-epoch-seconds
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena|ListWorkGroups|2xx->2xx|$.WorkGroups[Name="sim2real-probe-athena-wgts-80754d38"].UpgradeAgentConfiguration
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: 582ef6a18e77b81162bcf12c6297a979109f1b00

# athena: ListWorkGroups workgroup summaries drop the default UpgradeAgentConfiguration structure

> _Note: this issue was identified against the code base at commit `582ef6a18e77b81162bcf12c6297a979109f1b00`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListWorkGroups

## Description
ONE cause: the emulator's ListWorkGroups summary projection omits the upgrade-agent configuration sub-structure that AWS reports on every workgroup summary.

Cause 1 of 1: ListWorkGroups returns a workgroup summary with no UpgradeAgentConfiguration member.
AWS: recorded behavior only. The on-disk Smithy model for com.amazonaws.athena#AmazonAthena models WorkGroupSummary with exactly Name, State, Description, CreationTime, EngineVersion and IdentityCenterApplicationArn, and has no UpgradeAgentConfiguration shape at all (smithy_query shape="WorkGroupSummary,UpgradeAgentConfiguration" on services/service-com-amazonaws-athena-amazonathena/smithy-model/com-amazonaws-athena-amazonathena.json -> "shape 'UpgradeAgentConfiguration' not found"). The recording shows that the live ListWorkGroups answer (status 200) carries, on every workgroup summary it returns, an UpgradeAgentConfiguration sub-structure holding a single Status member, whose value for a workgroup created without any upgrade-agent setting is the fixed token 'OFF'. The structure is present unconditionally, not only when an upgrade-agent setting was supplied at creation. The workgroup name that appears in the recorded expectation and in the divergence key is a per-run generated value and is NOT part of the requirement; the requirement is that each summary in the page carries the structure with its default Status.
Emulator: answers 200 with the summary otherwise correctly shaped but the UpgradeAgentConfiguration key entirely absent (replay detail: $.WorkGroups[Name="<generated-workgroup-name>"].UpgradeAgentConfiguration: missing (expected {'Status': 'OFF'}, got None)). Status matched (200 vs 200), so only the response body shape diverges; no error code or message is involved.
Why: a client that inventories upgrade-agent state per workgroup from the listing cannot tell "upgrade agent is off" from "the service did not report it". On AWS the member is always present with an explicit token, so a reader that indexes the structure unconditionally raises a missing-key error against the emulator, and a configuration-drift or compliance sweep that compares the listing's upgrade-agent status against a desired 'OFF' reports an unknown/absent value instead of a match.
Fix: the ListWorkGroups response projection in the athena service crate - the summary builder that maps a stored workgroup to a WorkGroupSummary - must emit the upgrade-agent configuration structure with its default Status for every workgroup in the page, and persist a supplied value when CreateWorkGroup/UpdateWorkGroup carry one.
Traces: athena-workgroup-creation-time-epoch-seconds#task#4.

Relation to already-open work: the open issue 20261209T181949Z-athena-listworkgroups-omits-upgradeagentconfiguration-from-every-workgroup-summary.md and "Cause 2 of 4" of 20261209T103156Z-athena-workgroup-configuration-and-endpoint-notebook-payload-serialization.md describe this same symptom, but each of their recorded replay keys embeds a per-run generated workgroup name (…wgts-4caa173a…, …wgts-542e1def…), so this run's cluster (…wgts-80754d38…) does not join either of them and the replay report returned it UNOWNED. It is filed here so the divergence carries a replay key that matches the current corpus; a fixer closing either of those causes closes this one too, and should re-replay the step named above to confirm.

## Evidence
Fixture athena-workgroup-creation-time-epoch-seconds, step task#4, operation ListWorkGroups, service athena.
Expected status 200; actual status 200 (status matched, no error code or message diverges).
Body divergence, verbatim from the replay: $.WorkGroups[Name="sim2real-probe-athena-wgts-80754d38"].UpgradeAgentConfiguration: missing (expected {'Status': 'OFF'}, got None).
Divergence key: service=athena|ListWorkGroups|status=200->200|keys=$.WorkGroups[Name="sim2real-probe-athena-wgts-80754d38"].UpgradeAgentConfiguration
The workgroup name inside the key and the expectation is a per-run generated value and is not a requirement; the requirement is the presence of the UpgradeAgentConfiguration structure with its default Status token 'OFF' on each returned summary.
Model evidence: smithy_query(query="shape", shape="WorkGroupSummary,UpgradeAgentConfiguration", model_path="services/service-com-amazonaws-athena-amazonathena/smithy-model/com-amazonaws-athena-amazonathena.json") - WorkGroupSummary members are Name, State, Description, CreationTime, EngineVersion, IdentityCenterApplicationArn; UpgradeAgentConfiguration is absent from the model, so the expectation rests on the recording.
Ownership: owned_by was empty and stub_path was empty for this cluster in this replay, i.e. no open issue carries this replay key.

## Steps to Reproduce
1. athena:CreateWorkGroup for a workgroup exactly as the athena-workgroup-creation-time-epoch-seconds fixture does, supplying no upgrade-agent setting.
2. athena:ListWorkGroups.
3. Find the summary whose Name is the workgroup just created: it has no UpgradeAgentConfiguration member, where AWS returns UpgradeAgentConfiguration = {'Status': 'OFF'} on that summary (and on every other summary in the page).
4. Replay fixture athena-workgroup-creation-time-epoch-seconds step task#4 to confirm.
