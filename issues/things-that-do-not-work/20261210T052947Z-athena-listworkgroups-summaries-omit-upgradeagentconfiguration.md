Issue-Source: trace-sweep-divergence
Issue-Trace: athena-workgroup-creation-time-epoch-seconds
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: athena-workgroup-creation-time-epoch-seconds
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena|ListWorkGroups|2xx->2xx|$.WorkGroups[Name="sim2real-probe-athena-wgts-5a838af3"].UpgradeAgentConfiguration
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: 0491ce73ad3c472eebb053042bf7494540dd6b80

# athena: ListWorkGroups summaries omit UpgradeAgentConfiguration

> _Note: this issue was identified against the code base at commit `0491ce73ad3c472eebb053042bf7494540dd6b80`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListWorkGroups

## Description
ONE cause: the ListWorkGroups listing projection drops the upgrade-agent configuration from every workgroup summary it serializes.

Cause 1 of 1: ListWorkGroups omits each summary's UpgradeAgentConfiguration.
AWS: Smithy: ListWorkGroups (GET /workgroups, 200) returns WorkGroups (WorkGroupsList of WorkGroupSummary, @length 0..50) plus NextToken; the on-disk model's WorkGroupSummary declares only Name/State/Description/CreationTime/EngineVersion/IdentityCenterApplicationArn and has NO UpgradeAgentConfiguration shape at all (smithy_query query=shape UpgradeAgentConfiguration -> 'shape not found'), so for this member this is recorded behavior only. The recording shows AWS answering 200 with, on the summary of the workgroup under test, UpgradeAgentConfiguration present as a sub-structure carrying a Status member whose value for a workgroup created without any upgrade-agent setting is the fixed token 'OFF' (recorded: {'Status': 'OFF'}). The structure is reported for every workgroup, not only ones that set it; the workgroup name in the recorded JSONPath is the fixture's generated name and is not part of the requirement.
Emulator: answers 200 with the member entirely absent from that workgroup's summary (expected {'Status': 'OFF'}, got None) — it reports no upgrade-agent configuration at all rather than the explicit default.
Why: a client that reads the listing to inventory per-workgroup upgrade-agent state gets a missing structure instead of an explicit 'OFF', so it cannot distinguish 'upgrade agent not enabled' from 'service did not report it'; code that dereferences summary.UpgradeAgentConfiguration.Status (a member AWS always returns) sees a null and either faults or silently records an unknown state, and any drift/compare job diffing a live listing against an emulated one reports a spurious difference on every workgroup.
Fix: the ListWorkGroups summary projection in the athena service crate (the handler that maps stored workgroups to WorkGroupSummary) — emit the upgrade-agent configuration with its default Status for every workgroup, and persist it on CreateWorkGroup/UpdateWorkGroup so an explicitly set value round-trips.
Traces: athena-workgroup-creation-time-epoch-seconds#task#4.

Relation to existing issues: the open issue 20261209T103156Z-athena-workgroup-configuration-and-endpoint-notebook-payload-serialization.md describes this same symptom as its 'Cause 2', but its replay key for it embeds a per-run workgroup name (Issue-Key athena|ListWorkGroups|2xx->2xx|$.WorkGroups[Name="sim2real-probe-athena-wgts-542e1def"].UpgradeAgentConfiguration) and therefore does not bind to this replay's step, which replayed under a different generated workgroup name and came back unowned. This issue carries the binding for the step that actually diverged in this sweep; closing it should be coordinated with that issue's Cause 2.

## Evidence
Fixture athena-workgroup-creation-time-epoch-seconds, step task#4, ListWorkGroups, expected status 200 / actual status 200 (verdict mismatch).
$.WorkGroups[Name="<workgroup-name>"].UpgradeAgentConfiguration: missing — expected {'Status': 'OFF'}, got None.
Fixed text of the requirement: the summary carries an UpgradeAgentConfiguration structure whose Status is 'OFF' for a workgroup created with no upgrade-agent setting. Variable part: the workgroup name used to select the summary (the fixture's generated name, e.g. sim2real-probe-athena-wgts-<suffix>) — taken from the CreateWorkGroup request, not a requirement.
Model check: smithy_query(operation=ListWorkGroups) shows output WorkGroups: WorkGroupsList; smithy_query(shape=WorkGroupSummary) lists no UpgradeAgentConfiguration member and smithy_query(shape=UpgradeAgentConfiguration) reports the shape is absent from the on-disk model — hence 'recorded behavior only' for this member.

## Steps to Reproduce
1. athena:CreateWorkGroup with a generated name and the fixture's Spark-enabled configuration, supplying no upgrade-agent setting (as fixture athena-workgroup-creation-time-epoch-seconds does).
2. Call athena:ListWorkGroups (GET /workgroups) — this is step task#4 of that fixture.
3. Locate the summary whose Name equals the workgroup created in step 1 and inspect UpgradeAgentConfiguration: AWS returns {"Status": "OFF"}; the emulator returns the summary with the member absent.
4. Re-replay fixture athena-workgroup-creation-time-epoch-seconds step task#4 to confirm a fix.
