Issue-Source: trace-sweep-divergence
Issue-Trace: odb-associate-iam-role-input-validation
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: odb-associate-iam-role-input-validation odb-database-and-server-lookups-reject-malformed-ids odb-delete-autonomous-database-id-constraints odb-delete-exascale-storage-vault-id-too-short odb-exadata-infrastructure-requests-reject-malformed-ids odb-list-operations-reject-out-of-range-paging odb-network-and-peering-requests-reject-malformed-input
Issue-Shape-Id: com.amazonaws.odb#Odb
Issue-Key: odb|AssociateIamRoleToResource|4xx->4xx|$.message
Issue-Key: odb|DeleteAutonomousDatabase|4xx->4xx|$.message
Issue-Key: odb|DeleteExascaleDbStorageVault|4xx->4xx|$.message
Issue-Key: odb|GetCloudExadataInfrastructure|4xx->4xx|$.message
Issue-Key: odb|ListCloudAutonomousVmClusters|4xx->4xx|$.message
Issue-Key: odb|GetOdbNetwork|4xx->4xx|$.message
Issue-Commit: 2e7e466d433060585e16a01326de041d1f31e661

# odb joins a multi-clause ValidationException message with a semicolon instead of AWS's comma

> _Note: this issue was identified against the code base at commit `2e7e466d433060585e16a01326de041d1f31e661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateIamRoleToResource

## Description
6 causes. When one input member violates two constraints at once (too short AND failing its pattern), odb returns the right class and status (HTTP 400 / ValidationException) and the right two clauses, but concatenates them with the wrong separator. AWS joins clauses with a bare comma and no space; the emulator joins them with a semicolon and a space. These clusters additionally carry the renderer's other three faults — the inflected preamble, the interpolated rejected value, and the ^/$ anchors left on the quoted pattern.

AWS: Smithy com.amazonaws.odb#ValidationException (errorKind client, httpError 400). Constraints cited: com.amazonaws.odb#ResourceIdOrArn @length {min:6,max:2048} @pattern "^(arn:...|[a-zA-Z0-9_~.-]{6,64})$" (target of DeleteAutonomousDatabase.autonomousDatabaseId, DeleteExascaleDbStorageVault.exascaleDbStorageVaultId, GetCloudExadataInfrastructure.cloudExadataInfrastructureId, ListCloudAutonomousVmClusters.cloudExadataInfrastructureId, GetOdbNetwork.odbNetworkId); AssociateIamRoleToResource.iamRoleArn target com.amazonaws.odb#RoleArn @length {min:20,max:2048} @pattern "^arn:(?:aws|aws-cn|aws-us-gov|aws-iso-{0,1}[a-z]{0,1}):iam::[0-9]{12}:role/.+$". Recorded AWS message template: "<N> validation error(s) detected: <clause 1>,<clause 2>[,...]" where each clause is "Value at '<member>' failed to satisfy constraint: Member must have length greater than or equal to <min>" / "... Member must satisfy regular expression pattern: <unanchored pattern>". Fixed text: "validation error(s) detected: " and the clause bodies; the clause SEPARATOR is the single character ",". Variable parts: <N> (clause count), <member>, <min>/<max> and <pattern> (all from the model and the request). Recorded status 400, error ValidationException.
Emulator: joins the clauses with "; " and renders each clause in the wrong form — e.g. "2 validation errors detected: Value 'abcde' at '<member>' failed ... >= 6; Value 'abcde' at '<member>' failed ... pattern: ^(...)$".
Why: a client that splits AWS's message on "," to enumerate the individual field violations gets one undifferentiated clause from the emulator, so multi-violation refusals cannot be decomposed; and nothing that matches AWS's refusal text matches at all.
Fix: the shared Smithy constraint-validation message renderer the odb crate's generated input validation dispatches into. Join clauses with "," (no space), restrict value interpolation to the null-required clause, strip the pattern's ^/$ anchors, and emit the literal "validation error(s) detected".

Cause 1 of 6: AssociateIamRoleToResource, iamRoleArn violates RoleArn @length min 20 and its @pattern — two clauses. Fixture odb-associate-iam-role-input-validation, step task#1.
Cause 2 of 6: DeleteAutonomousDatabase, autonomousDatabaseId violates @length min 6 and the ResourceIdOrArn @pattern. Fixture odb-database-and-server-lookups-reject-malformed-ids, step task#2.
Cause 3 of 6: DeleteExascaleDbStorageVault, exascaleDbStorageVaultId violates @length min 6 and the @pattern. Fixture odb-delete-exascale-storage-vault-id-too-short, step task#1.
Cause 4 of 6: GetCloudExadataInfrastructure, cloudExadataInfrastructureId violates @length min 6 and the @pattern. Fixture odb-exadata-infrastructure-requests-reject-malformed-ids, step task#1.
Cause 5 of 6: ListCloudAutonomousVmClusters, cloudExadataInfrastructureId violates @length min 6 and the @pattern. Fixture odb-exadata-infrastructure-requests-reject-malformed-ids, step task#7.
Cause 6 of 6: GetOdbNetwork, odbNetworkId violates @length min 6 and the @pattern. Fixture odb-network-and-peering-requests-reject-malformed-input, step task#1.

## Evidence
All six: expected status 400, actual status 400; divergence confined to $.message.

Representative (AssociateIamRoleToResource, odb-associate-iam-role-input-validation#task#1):
  expected: "2 validation error(s) detected: Value at 'iamRoleArn' failed to satisfy constraint: Member must have length greater than or equal to 20,Value at 'iamRoleArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:(?:aws|aws-cn|aws-us-gov|aws-iso-{0,1}[a-z]{0,1}):iam::[0-9]{12}:role/.+"
  actual:   "2 validation errors detected: Value 'arn:aws:iam::1:role' at 'iamRoleArn' failed to satisfy constraint: Member must have length greater than or equal to 20; Value 'arn:aws:iam::1:role' at 'iamRoleArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:(?:aws|aws-cn|aws-us-gov|aws-iso-{0,1}[a-z]{0,1}):iam::[0-9]{12}:role/.+$"

Four independent edits in each cluster: "error(s)" -> "errors"; "," -> "; " between clauses; an inserted "'<rejected value>' " fragment in each clause; ^/$ anchors retained on the quoted pattern. The clause bodies, bounds and pattern bodies otherwise match AWS. Smithy citation: AssociateIamRoleToResource.iamRoleArn target RoleArn length {min:20,max:2048} pattern "^arn:...:role/.+$"; ResourceIdOrArn length {min:6,max:2048}; ValidationException httpError 400.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the odb wire corpus.
2. Call AssociateIamRoleToResource with an iamRoleArn that is both shorter than 20 characters' worth of valid role ARN and not matching the RoleArn pattern (e.g. an ARN with a 1-digit account id and no role name).
3. Observe the HTTP 400 ValidationException message joins its two clauses with "; " where AWS joins them with ",".
4. Repeat for the other five operations/fixtures under Traces, each passing a 5-character identifier that trips both the length minimum and the pattern.
