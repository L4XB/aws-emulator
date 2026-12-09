Issue-Source: trace-sweep-divergence
Issue-Trace: odb-db-node-stop-and-exascale-cluster-delete-input-validation
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: odb-db-node-stop-and-exascale-cluster-delete-input-validation odb-delete-autonomous-database-backup-id-constraints odb-delete-cloud-vm-cluster-unknown-id odb-list-gi-minor-versions-input-validation odb-network-and-peering-requests-reject-malformed-input odb-stop-autonomous-database-id-constraints
Issue-Shape-Id: com.amazonaws.odb#Odb
Issue-Key: odb|StopDbNode|4xx->4xx|$.message
Issue-Key: odb|DeleteExadbVmCluster|4xx->4xx|$.message
Issue-Key: odb|DeleteAutonomousDatabaseBackup|4xx->4xx|$.message
Issue-Key: odb|DeleteCloudVmCluster|4xx->4xx|$.message
Issue-Key: odb|ListGiMinorVersions|4xx->4xx|$.message
Issue-Key: odb|DeleteOdbNetwork|4xx->4xx|$.message
Issue-Key: odb|DeleteOdbPeeringConnection|4xx->4xx|$.message
Issue-Key: odb|StopAutonomousDatabase|4xx->4xx|$.message
Issue-Commit: 2e7e466d433060585e16a01326de041d1f31e661

# odb ValidationException preamble says "validation error detected" where AWS says "validation error(s) detected"

> _Note: this issue was identified against the code base at commit `2e7e466d433060585e16a01326de041d1f31e661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopDbNode

## Description
8 causes. odb refuses a request that omits a @required input member with the right class and status (HTTP 400 / ValidationException) but the message's counted preamble is worded wrong. AWS's preamble is the FIXED text "validation error(s) detected: " — literally with the parenthesised "(s)", regardless of how many clauses follow; the only variable part is the leading count. The emulator instead inflects the noun itself, emitting "validation error detected: " for one clause (and "validation errors detected: " for several). On these eight causes the per-clause text after the colon already matches AWS exactly, so the preamble is the whole divergence.

AWS: Smithy com.amazonaws.odb#ValidationException (errorKind client, httpError 400, required member `message`). Each listed input member carries @required in the model, so a null/absent value is a constraint violation. Recorded AWS message template: "<N> validation error(s) detected: Value null at '<member>' failed to satisfy constraint: Member must not be null". Fixed text: "validation error(s) detected: ", "Value null at '", "' failed to satisfy constraint: Member must not be null". Variable parts: <N> (clause count, from the request) and <member> (the member name the request omitted). Recorded status 400, error ValidationException.
Emulator: identical except the preamble, which reads "<N> validation error detected: " (singular inflection) instead of "<N> validation error(s) detected: ".
Why: a client or test that matches AWS's refusal text — the SDK-generated and documented wording, which every AWS service renders with the literal "(s)" — fails to match the emulator's message, so required-field refusals are misclassified as unexpected errors even though the status and error code are right. Anything that parses the preamble to recover the clause count also mis-parses.
Fix: the shared Smithy constraint-validation message renderer the odb crate's generated input validation dispatches into (the ValidationException preamble is built centrally, not per handler — all eight operations below render the same wrong string). Emit the literal "validation error(s) detected" and never pluralise the noun.

Cause 1 of 8: StopDbNode, required `dbNodeId` null. Fixture odb-db-node-stop-and-exascale-cluster-delete-input-validation, step task#1.
Cause 2 of 8: DeleteExadbVmCluster, required `exadbVmClusterId` null. Fixture odb-db-node-stop-and-exascale-cluster-delete-input-validation, step task#4.
Cause 3 of 8: DeleteAutonomousDatabaseBackup, required `autonomousDatabaseBackupId` null. Fixture odb-delete-autonomous-database-backup-id-constraints, step task#1.
Cause 4 of 8: DeleteCloudVmCluster, required `cloudVmClusterId` null. Fixture odb-delete-cloud-vm-cluster-unknown-id, step task#1.
Cause 5 of 8: ListGiMinorVersions, required `giVersion` null. Fixture odb-list-gi-minor-versions-input-validation, step task#1.
Cause 6 of 8: DeleteOdbNetwork, required `deleteAssociatedResources` null. Fixture odb-network-and-peering-requests-reject-malformed-input, step task#2.
Cause 7 of 8: DeleteOdbPeeringConnection, required `odbPeeringConnectionId` null. Fixture odb-network-and-peering-requests-reject-malformed-input, step task#5.
Cause 8 of 8: StopAutonomousDatabase, required `autonomousDatabaseId` null. Fixture odb-stop-autonomous-database-id-constraints, step task#1.

## Evidence
All eight: expected status 400, actual status 400; divergence confined to $.message.

Representative (StopDbNode, odb-db-node-stop-and-exascale-cluster-delete-input-validation#task#1):
  expected: "1 validation error(s) detected: Value null at 'dbNodeId' failed to satisfy constraint: Member must not be null"
  actual:   "1 validation error detected: Value null at 'dbNodeId' failed to satisfy constraint: Member must not be null"

The same single edit — "error(s)" -> "error" — is the entire diff on all eight clusters, with the member name varying per cause (exadbVmClusterId, autonomousDatabaseBackupId, cloudVmClusterId, giVersion, deleteAssociatedResources, odbPeeringConnectionId, autonomousDatabaseId). The replay reports these as 23 affected steps across 8 clusters.

Smithy citation: com.amazonaws.odb#ValidationException httpError 400; StopDbNode.dbNodeId @required (target ResourceId), DeleteExadbVmCluster.exadbVmClusterId @required, DeleteOdbNetwork.deleteAssociatedResources @required.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the odb wire corpus.
2. Invoke StopDbNode with `dbNodeId` absent from the request body.
3. Observe HTTP 400 ValidationException whose message begins "1 validation error detected:" instead of AWS's "1 validation error(s) detected:".
4. Repeat for the other seven operations/fixtures listed under Traces; each omits its own @required member and shows the same preamble divergence.
