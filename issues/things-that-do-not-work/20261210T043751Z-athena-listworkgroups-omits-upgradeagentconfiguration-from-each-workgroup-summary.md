Issue-Source: trace-sweep-divergence
Issue-Trace: athena-workgroup-creation-time-epoch-seconds
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: athena-workgroup-creation-time-epoch-seconds
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena|ListWorkGroups|2xx->2xx|$.WorkGroups[Name="sim2real-probe-athena-wgts-0619b8c6"].UpgradeAgentConfiguration
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: 17a84906390594f7e96f127a55e0b404f0025cf9

# athena ListWorkGroups omits UpgradeAgentConfiguration from each workgroup summary

> _Note: this issue was identified against the code base at commit `17a84906390594f7e96f127a55e0b404f0025cf9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListWorkGroups

## Description
ONE cause: the ListWorkGroups summary projection drops the upgrade-agent configuration sub-structure that AWS reports on every workgroup summary.

Cause 1 of 1: ListWorkGroups returns each workgroup's summary without UpgradeAgentConfiguration.
AWS: Smithy: ListWorkGroups (GET /workgroups, 200, readonly, paginated on NextToken/MaxResults) returns WorkGroups, a WorkGroupsList of WorkGroupSummary. The on-disk model's WorkGroupSummary declares only Name, State, Description, CreationTime, EngineVersion and IdentityCenterApplicationArn -- it has no UpgradeAgentConfiguration shape at all, so this member is recorded behavior only. The recording shows AWS returning, on the summary of the workgroup under test, an UpgradeAgentConfiguration sub-structure holding a single Status member, whose value for a workgroup created without any upgrade-agent setting is the fixed token 'OFF'. The structure is present and explicit rather than elided; 'OFF' is the fixed text and the workgroup name selecting the summary is a value from the request/state (the fixture's generated workgroup name is only an example of that, never part of the requirement).
Emulator: answers 200 with the summary otherwise matching, but with UpgradeAgentConfiguration absent (got None) from the workgroup's entry.
Why: a client that lists workgroups to inventory upgrade-agent state per workgroup reads a missing structure instead of an explicit 'OFF'. It therefore cannot distinguish 'upgrade agent not enabled' from 'the service did not report upgrade-agent state', so a reconciler either reports a spurious configuration drift or silently skips the workgroup; code that dereferences the structure unconditionally, as it safely can against AWS, gets a null dereference instead of a Status.
Fix: the ListWorkGroups summary projection in the athena service crate -- emit the upgrade-agent configuration structure with its default Status for every workgroup summary, including workgroups created without any upgrade-agent setting.
Traces: athena-workgroup-creation-time-epoch-seconds#task#4.

Relation to an already-open issue: the open issue 20261209T103156Z-athena-workgroup-configuration-and-endpoint-notebook-payload-serialization.md describes this same cause as its 'Cause 2 of 4', but its replay pointer does NOT cover this step: its Issue-Key for ListWorkGroups is keyed on a workgroup name from an earlier run ($.WorkGroups[Name="sim2real-probe-athena-wgts-542e1def"].UpgradeAgentConfiguration), while this replay diverges under a freshly generated name ($.WorkGroups[Name="sim2real-probe-athena-wgts-0619b8c6"].UpgradeAgentConfiguration). Because the generated workgroup name is a per-run value baked into that stale key, the replay reported this cluster as unowned, so it is filed here to keep a live replay key bound to the divergence. A fixer closing the other issue should close this one with the same edit.

## Evidence
athena-workgroup-creation-time-epoch-seconds#task#4, ListWorkGroups, expected status 200 / actual status 200 (verdict: mismatch).
$.WorkGroups[Name="<workgroup-name>"].UpgradeAgentConfiguration: missing -- expected {'Status': 'OFF'}, got None.
The workgroup name selecting the summary (sim2real-probe-athena-wgts-0619b8c6 in this run) is a per-run generated value and is not part of the requirement; the requirement is that every returned WorkGroupSummary carries the UpgradeAgentConfiguration structure with its Status, defaulting to the fixed token 'OFF' for a workgroup created without an upgrade-agent setting. The on-disk Smithy model does not declare the member (WorkGroupSummary members: Name, State, Description, CreationTime, EngineVersion, IdentityCenterApplicationArn), so the recorded response is the only source for it.

## Steps to Reproduce
1. athena:CreateWorkGroup for a workgroup as the athena-workgroup-creation-time-epoch-seconds fixture does, supplying no upgrade-agent setting.
2. athena:ListWorkGroups (GET /workgroups) and locate the summary whose Name is that workgroup.
3. Observe the summary has no UpgradeAgentConfiguration member, where AWS returns UpgradeAgentConfiguration = {'Status': 'OFF'}.
4. Replay fixture athena-workgroup-creation-time-epoch-seconds, step task#4, to confirm.
