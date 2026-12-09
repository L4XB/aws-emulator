Issue-Source: trace-sweep-divergence
Issue-Trace: rds-cdb-tenant-database-rename-and-delete
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-cdb-tenant-database-rename-and-delete
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeTenantDatabases|2xx->2xx|$.DescribeTenantDatabasesResponse.DescribeTenantDatabasesResult.TenantDatabases
Issue-Key: rds|CreateTenantDatabase|2xx->2xx|$.CreateTenantDatabaseResponse.CreateTenantDatabaseResult.TenantDatabase.CharacterSetName
Issue-Key: rds|CreateTenantDatabase|2xx->2xx|$.CreateTenantDatabaseResponse.CreateTenantDatabaseResult.TenantDatabase.DbiResourceId
Issue-Key: rds|CreateTenantDatabase|2xx->2xx|$.CreateTenantDatabaseResponse.CreateTenantDatabaseResult.TenantDatabase.NcharCharacterSetName
Issue-Key: rds|CreateTenantDatabase|2xx->2xx|$.CreateTenantDatabaseResponse.CreateTenantDatabaseResult.TenantDatabase.PendingModifiedValues
Issue-Key: rds|CreateTenantDatabase|2xx->2xx|$.CreateTenantDatabaseResponse.CreateTenantDatabaseResult.TenantDatabase.TenantDatabaseARN
Issue-Key: rds|DescribeTenantDatabases|2xx->2xx|$.DescribeTenantDatabasesResponse.DescribeTenantDatabasesResult.TenantDatabases.TenantDatabase.CharacterSetName
Issue-Key: rds|DescribeTenantDatabases|2xx->2xx|$.DescribeTenantDatabasesResponse.DescribeTenantDatabasesResult.TenantDatabases.TenantDatabase.DbiResourceId
Issue-Key: rds|DescribeTenantDatabases|2xx->2xx|$.DescribeTenantDatabasesResponse.DescribeTenantDatabasesResult.TenantDatabases.TenantDatabase.NcharCharacterSetName
Issue-Key: rds|DescribeTenantDatabases|2xx->2xx|$.DescribeTenantDatabasesResponse.DescribeTenantDatabasesResult.TenantDatabases.TenantDatabase.PendingModifiedValues
Issue-Key: rds|DescribeDBInstances|2xx->2xx|$.DescribeDBInstancesResponse.DescribeDBInstancesResult.DBInstances.DBInstance.DbiResourceId
Issue-Key: rds|DescribeDBInstances|2xx->2xx|$.DescribeDBInstancesResponse.DescribeDBInstancesResult.DBInstances.DBInstance.Endpoint.Address
Issue-Key: rds|DescribeDBInstances|2xx->2xx|$.DescribeDBInstancesResponse.DescribeDBInstancesResult.DBInstances.DBInstance.MultiTenant
Issue-Key: rds|ModifyTenantDatabase|2xx->2xx|$.ModifyTenantDatabaseResponse.ModifyTenantDatabaseResult.TenantDatabase.CharacterSetName
Issue-Key: rds|ModifyTenantDatabase|2xx->2xx|$.ModifyTenantDatabaseResponse.ModifyTenantDatabaseResult.TenantDatabase.DbiResourceId
Issue-Key: rds|ModifyTenantDatabase|2xx->2xx|$.ModifyTenantDatabaseResponse.ModifyTenantDatabaseResult.TenantDatabase.NcharCharacterSetName
Issue-Key: rds|DeleteTenantDatabase|2xx->2xx|$.DeleteTenantDatabaseResponse.DeleteTenantDatabaseResult.TenantDatabase.CharacterSetName
Issue-Key: rds|DeleteTenantDatabase|2xx->2xx|$.DeleteTenantDatabaseResponse.DeleteTenantDatabaseResult.TenantDatabase.DbiResourceId
Issue-Key: rds|DeleteTenantDatabase|2xx->2xx|$.DeleteTenantDatabaseResponse.DeleteTenantDatabaseResult.TenantDatabase.NcharCharacterSetName
Issue-Key: rds|DeleteTenantDatabase|2xx->2xx|$.DeleteTenantDatabaseResponse.DeleteTenantDatabaseResult.TenantDatabase.PendingModifiedValues
Issue-Key: rds|DeleteTenantDatabase|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: rds|DeleteTenantDatabase|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|DeleteTenantDatabase|4xx->4xx|status
Issue-Commit: 743365fd9a05cce2e2529c97267f49608954668a

# Multi-tenant CDB tenant-database plane omits modeled members and misclassifies the last-tenant deletion refusal

> _Note: this issue was identified against the code base at commit `743365fd9a05cce2e2529c97267f49608954668a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTenantDatabases

## Description
Seven net-new causes on one service (rds), all in the multi-tenant (Oracle CDB) tenant-database plane.

Cause 1 of 7: DescribeTenantDatabases reports no tenant databases for a multi-tenant DB instance that has one.
AWS: Smithy: DescribeTenantDatabases returns TenantDatabases as a list of TenantDatabase; a multi-tenant instance created with a DBName always has its initial tenant database. The recording shows one TenantDatabase element carrying MasterUsername, TenantDBName, CharacterSetName, NcharCharacterSetName, TenantDatabaseARN, DbiResourceId, TenantDatabaseResourceId, DeletionProtection, DBInstanceIdentifier, TagList, PendingModifiedValues and Status.
Emulator: serialises an empty TenantDatabases element.
Why: a client enumerating tenants on a CDB instance sees none, so it cannot address the initial tenant at all.
Fix: the DB-instance creation path must seed the initial tenant database into state, and DescribeTenantDatabases must project it.
Traces: rds-cdb-tenant-database-rename-and-delete#task#8.

Cause 2 of 7: CreateTenantDatabase omits CharacterSetName, NcharCharacterSetName and PendingModifiedValues, and mints a DbiResourceId of its own.
AWS: Smithy: CreateTenantDatabase input accepts CharacterSetName and NcharCharacterSetName and the TenantDatabase output structure carries both back, plus PendingModifiedValues (TenantDatabasePendingModifiedValues) which holds MasterUserPassword while the password change is pending, and DbiResourceId, documented as "the Amazon Web Services Region-unique, immutable identifier for the DB instance".
Emulator: omits CharacterSetName, NcharCharacterSetName and PendingModifiedValues, and returns a freshly generated DbiResourceId instead of the containing DB instance's own.
Why: a client cannot read back the character sets it just requested, and the DbiResourceId it gets does not join to the DB instance, breaking correlation with DescribeDBInstances.
Fix: the CreateTenantDatabase handler's state initialisation (echo the requested character sets, copy the parent instance's DbiResourceId) and the TenantDatabase serializer.
Traces: rds-cdb-tenant-database-rename-and-delete#task#9.

Cause 3 of 7: DescribeTenantDatabases, once a tenant exists, omits the same members.
AWS: as Cause 2 — CharacterSetName, NcharCharacterSetName and PendingModifiedValues are serialised, and DbiResourceId is the parent instance's.
Emulator: omits CharacterSetName, NcharCharacterSetName, PendingModifiedValues; DbiResourceId is the emulator's own value.
Why: the read path never reports a tenant's character sets, so a client cannot verify them after creation or modification.
Fix: the TenantDatabase projection used by DescribeTenantDatabases.
Traces: rds-cdb-tenant-database-rename-and-delete#task#10.

Cause 4 of 7: DescribeDBInstances omits MultiTenant for a multi-tenant instance, reports an unrelated DbiResourceId, and announces an endpoint host it does not own.
AWS: Smithy: DBInstance.MultiTenant (BooleanOptional) indicates whether the instance uses the multi-tenant configuration and is serialised as true for a CDB instance; DbiResourceId is the instance's own immutable id and is the same value the tenant database reports.
Emulator: omits MultiTenant, returns a different DbiResourceId, and returns an Endpoint.Address the replay flags host_not_own (the emulator is not reached at the announced hostname).
Why: a client cannot tell a multi-tenant instance from a single-tenant one, and the resource ids on the instance and its tenants do not join.
Fix: the DBInstance state/serializer — carry the multi-tenant flag, use one DbiResourceId per instance, and only announce a hostname the emulator answers on.
Traces: rds-cdb-tenant-database-rename-and-delete#task#11.

Cause 5 of 7: ModifyTenantDatabase omits CharacterSetName and NcharCharacterSetName and reports the wrong DbiResourceId.
AWS: as Cause 2 — the modify response returns the full TenantDatabase structure.
Emulator: omits both character-set members; DbiResourceId is the emulator's own value.
Why: a client renaming a tenant loses the character-set view of the resource it just modified.
Fix: the ModifyTenantDatabase handler's response projection.
Traces: rds-cdb-tenant-database-rename-and-delete#task#12.

Cause 6 of 7: DeleteTenantDatabase omits CharacterSetName, NcharCharacterSetName and PendingModifiedValues and reports the wrong DbiResourceId.
AWS: as Cause 2 — the delete response returns the full TenantDatabase structure.
Emulator: omits those members; DbiResourceId is the emulator's own value.
Why: the final view of a deleted tenant is incomplete, so a client cannot log or verify what it removed.
Fix: the DeleteTenantDatabase handler's response projection.
Traces: rds-cdb-tenant-database-rename-and-delete#task#16.

Cause 7 of 7: deleting the last tenant database on an instance is reported as a missing tenant instead of an invalid parameter combination.
AWS: Smithy: DeleteTenantDatabase's modeled client errors include TenantDatabaseNotFoundFault (404) and InvalidDBInstanceStateFault; the recording shows AWS answering 400 with Error.Code InvalidParameterCombination and the fixed message "The last tenant database on a DB instance can't be deleted." — the message has no variable parts.
Emulator: answers 404 with code TenantDatabaseNotFound and a message of the form "TenantDatabase <tenantDBName> not found in DB instance <dbInstanceIdentifier>.", because its state never held the tenant (Cause 1).
Why: a client that must distinguish "you may not delete the last tenant" from "that tenant does not exist" takes the wrong branch and may retry a request that can never succeed.
Fix: the DeleteTenantDatabase handler must check the remaining-tenant count before the lookup miss and raise InvalidParameterCombination with AWS's fixed sentence.
Traces: rds-cdb-tenant-database-rename-and-delete#task#19.

## Evidence
task#8 DescribeTenantDatabases: expected one TenantDatabase element, got an empty TenantDatabases.
task#9 CreateTenantDatabase: CharacterSetName ('AL32UTF8') missing, NcharCharacterSetName ('AL16UTF16') missing, PendingModifiedValues ({MasterUserPassword:...}) missing, DbiResourceId not the parent instance's id, TenantDatabaseARN emulator-minted.
task#10 DescribeTenantDatabases: CharacterSetName, NcharCharacterSetName, PendingModifiedValues missing; DbiResourceId mismatched.
task#11 DescribeDBInstances: MultiTenant expected 'true', got none; DbiResourceId mismatched; Endpoint.Address flagged host_not_own.
task#12 ModifyTenantDatabase: CharacterSetName, NcharCharacterSetName missing; DbiResourceId mismatched.
task#16 DeleteTenantDatabase: CharacterSetName, NcharCharacterSetName, PendingModifiedValues missing; DbiResourceId mismatched.
task#19 DeleteTenantDatabase: expected 400 / Error.Code 'InvalidParameterCombination' / "The last tenant database on a DB instance can't be deleted."; got 404 / 'TenantDatabaseNotFound' / 'TenantDatabase <name> not found in DB instance <id>.'

## Steps to Reproduce
Replay fixture rds-cdb-tenant-database-rename-and-delete (steps task#8, task#9, task#10, task#11, task#12, task#16, task#19) against the emulator and compare the TenantDatabase / DBInstance envelopes and the last-tenant delete refusal with the recorded responses.
