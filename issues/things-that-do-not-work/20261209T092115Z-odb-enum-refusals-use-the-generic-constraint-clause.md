Issue-Source: trace-sweep-divergence
Issue-Trace: odb-disassociate-iam-role-input-validation
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: odb-disassociate-iam-role-input-validation odb-list-autonomous-database-backups-unknown-database
Issue-Shape-Id: com.amazonaws.odb#Odb
Issue-Key: odb|DisassociateIamRoleFromResource|4xx->4xx|$.message
Issue-Key: odb|ListAutonomousDatabaseBackups|4xx->4xx|$.message
Issue-Commit: 2e7e466d433060585e16a01326de041d1f31e661

# odb enum refusals use the generic constraint clause and the model's value order, not AWS's enum wording

> _Note: this issue was identified against the code base at commit `2e7e466d433060585e16a01326de041d1f31e661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DisassociateIamRoleFromResource

## Description
2 causes. When an input member carries a value outside its modelled enum, odb returns the right class and status (HTTP 400 / ValidationException) but words the clause as a generic constraint failure rather than AWS's dedicated enum clause. AWS writes "Member <member> must satisfy enum value set: [<values>]" — the member name sits directly after "Member" and there is no "Value ... failed to satisfy constraint" wrapper at all. The emulator wraps it in the generic form: "Value '<rejected value>' at '<member>' failed to satisfy constraint: Member must satisfy enum value set: [<values>]". The preamble is inflected the same way as the rest of the renderer ("validation error detected" for AWS's literal "validation error(s) detected"). On cause 2 the listed value set is additionally ordered differently from AWS's.

AWS: Smithy com.amazonaws.odb#ValidationException (errorKind client, httpError 400). Enums cited: DisassociateIamRoleFromResource.awsIntegration target com.amazonaws.odb#SupportedAwsIntegration, values [KmsTde] (@required); ListAutonomousDatabaseBackups.status target com.amazonaws.odb#AutonomousDatabaseBackupStatus, values [ACTIVE, CREATING, UPDATING, DELETING, FAILED]. Recorded AWS message template: "<N> validation error(s) detected: Member <member> must satisfy enum value set: [<values>]". Fixed text: "validation error(s) detected: ", "Member ", " must satisfy enum value set: [", "]". Variable parts: <N> (clause count), <member> (the member name from the request) and <values> (the member's permitted values). The rejected value does not appear in AWS's clause. For <values> the recording lists AutonomousDatabaseBackupStatus as "ACTIVE, FAILED, DELETING, UPDATING, CREATING", which is not the model's declaration order — recorded behavior only for the ordering; the model states the membership, not the order AWS prints.
Emulator: emits the generic constraint wrapper with the rejected value interpolated ("Value 'KmsTDE' at 'awsIntegration' failed to satisfy constraint: Member must satisfy enum value set: [KmsTde]"), the inflected preamble, and — for AutonomousDatabaseBackupStatus — the set in the model's declaration order [ACTIVE, CREATING, UPDATING, DELETING, FAILED] rather than the order AWS serves.
Why: a client matching AWS's enum-refusal text, or extracting the permitted value set from it to present a choice, does not match the emulator's clause shape; and where it does extract a set, the ordering it observes is not the one AWS serves, so an order-sensitive comparison of the permitted values fails. The emulator also echoes the caller's rejected value into a body AWS keeps value-free.
Fix: the shared Smithy constraint-validation message renderer the odb crate's generated input validation dispatches into. Give enum violations their own clause form "Member <member> must satisfy enum value set: [<values>]" (no "Value ... failed to satisfy constraint" wrapper, no rejected value), emit the literal "validation error(s) detected", and serve the value set in the order AWS serves for that enum.

Cause 1 of 2: DisassociateIamRoleFromResource — `awsIntegration` set to a value outside SupportedAwsIntegration ([KmsTde]) is refused with the generic constraint clause and the rejected value echoed, instead of AWS's "Member awsIntegration must satisfy enum value set: [KmsTde]". Fixture odb-disassociate-iam-role-input-validation, step task#1.
Cause 2 of 2: ListAutonomousDatabaseBackups — `status` set to a value outside AutonomousDatabaseBackupStatus is refused with the same generic clause, and the quoted value set is in the model's declaration order rather than AWS's. Fixture odb-list-autonomous-database-backups-unknown-database, step task#3.

## Evidence
Both: expected status 400, actual status 400; divergence confined to $.message.

Cause 1 (DisassociateIamRoleFromResource, odb-disassociate-iam-role-input-validation#task#1, 4 affected steps):
  expected: "1 validation error(s) detected: Member awsIntegration must satisfy enum value set: [KmsTde]"
  actual:   "1 validation error detected: Value 'KmsTDE' at 'awsIntegration' failed to satisfy constraint: Member must satisfy enum value set: [KmsTde]"

Cause 2 (ListAutonomousDatabaseBackups, odb-list-autonomous-database-backups-unknown-database#task#3):
  expected: "1 validation error(s) detected: Member status must satisfy enum value set: [ACTIVE, FAILED, DELETING, UPDATING, CREATING]"
  actual:   "1 validation error detected: Value 'AVAILABLE' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [ACTIVE, CREATING, UPDATING, DELETING, FAILED]"

Smithy citation: com.amazonaws.odb#SupportedAwsIntegration values [KmsTde]; com.amazonaws.odb#AutonomousDatabaseBackupStatus values [ACTIVE, CREATING, UPDATING, DELETING, FAILED] (declaration order — the recorded AWS response prints the same five values in a different order); ValidationException httpError 400.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the odb wire corpus.
2. Call DisassociateIamRoleFromResource with awsIntegration set to a string that is not a SupportedAwsIntegration value (e.g. a differently-cased variant of KmsTde).
3. Observe the HTTP 400 ValidationException message is "1 validation error detected: Value '<value>' at 'awsIntegration' failed to satisfy constraint: Member must satisfy enum value set: [KmsTde]" where AWS returns "1 validation error(s) detected: Member awsIntegration must satisfy enum value set: [KmsTde]".
4. Call ListAutonomousDatabaseBackups with `status` set to a value outside AutonomousDatabaseBackupStatus and observe the same clause shape plus a value set listed in a different order from AWS's.
