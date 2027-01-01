Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__rds-data.aurora-postgresql-pgaudit-log-none-withholds-the-misc-audit-record
Issue-Key: rds__rds-data.aurora-postgresql-pgaudit-log-none-withholds-the-misc-audit-record|_until#41|AssertionError|raise AssertionError(f"{what} not reached within {budget_s:.0f}s; last {value!r}")
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.rdsdata#RdsDataService
Issue-Commit: 878a4a21d7132b0448756bafb21eb0446e917557

# rds__rds-data: an Aurora PostgreSQL writer's engine log carries no pgaudit session audit records — only two synthetic lifecycle lines

> _Note: this issue was identified against the code base at commit `878a4a21d7132b0448756bafb21eb0446e917557`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DownloadDBLogFilePortion

## Description
One net-new root cause, grounded in one failing check that the replay reported neither ALREADY FILED nor OWNED by an open issue.

Cause 1 of 1: with pgaudit loaded and pgaudit.log=misc applied in-sync on the writer, statements executed against the database are never written to the instance's engine log as pgaudit audit records; the engine log only ever holds the emulator's own instance-lifecycle lines.
AWS: recorded behavior plus the AWS Aurora PostgreSQL pgaudit parameter reference (https://docs.aws.amazon.com/AmazonRDS/latest/AuroraUserGuide/Appendix.PostgreSQL.CommonDBATasks.pgaudit.reference.html). With shared_preload_libraries=pgaudit and pgaudit.log='misc' on the writer's DB parameter group (DescribeDBInstances reporting ParameterApplyStatus 'in-sync', and `SELECT current_setting('pgaudit.log')` reading 'misc' through the Data API), a `SET application_name = '<token>'` is written to the engine log as a session audit record: a line containing the fixed marker 'AUDIT: SESSION,' and ending with the fixed field sequence ",MISC,SET,,,SET application_name = '<token>',<not logged>" — the class (MISC), the command (SET), the statement text and the '<not logged>' parameter field are fixed for this statement class; only the token inside the statement comes from the request. A READ-class statement run under pgaudit.log='misc' (the check's `SELECT note FROM <table>`) is NOT written. Switching pgaudit.log to 'none' withholds the record for statements run while it is in effect, and setting it back to 'misc' restores emission while the earlier records stay in the file. Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) is where the log is read from: DescribeDBLogFiles (paginated, FileLastWritten filter) then DownloadDBLogFilePortion (Marker/LogFileData/AdditionalDataPending).
Emulator: every control-plane precondition is met — the parameter group stores pgaudit.log, the writer reaches 'available' with ['in-sync'], the cluster publishes its MasterUserSecret, and statements see pgaudit.log='misc' — but the writer's whole engine log, read across every file written since the run started, is only:
  '<ts> DB instance <writer id> created with engine aurora-postgresql; status creating\n<ts> DB instance status is now available\n'
No 'AUDIT: SESSION,' line is ever present, so the wait for the first MISC audit record exhausts its budget and the later legs (withholding under 'none', restoration under 'misc') are never reached.
Why: pgaudit is the documented audit trail for Aurora PostgreSQL. A client that enables it and then verifies activity from the engine log — compliance evidence collection, audit shipping, parameter-change verification — reads nothing at all, and cannot tell an audit configuration that works from one that is off, since 'misc' and 'none' produce the identical empty log.
Fix: the served aurora-postgresql engine's audit emission plus the DB log-file content the rds crate publishes behind DescribeDBLogFiles/DownloadDBLogFilePortion — executed statements must be appended to the instance's engine log as pgaudit session audit records, gated by the statement classes in the in-sync pgaudit.log value, instead of the log holding only synthesized lifecycle lines.
Not already covered: open issue 20261230T023241Z-rds-5-causes-clone-group-id-never-minted.md names pgaudit only as 'a cluster parameter group lists no pgaudit.log parameter' (Cause 2, CLUSTER parameter groups) and separately that only one log file is ever listed (Cause 4); neither carries this check's replay key and neither asks for audit records to be written, so it would close with this defect unrun.
Traces: rds__rds-data.aurora-postgresql-pgaudit-log-none-withholds-the-misc-audit-record.

## Evidence
Check rds__rds-data.aurora-postgresql-pgaudit-log-none-withholds-the-misc-audit-record, verdict mismatch:
  AssertionError: the MISC audit record of the first SET not reached within 5s; last '2027-01-01T23:16:49.35339Z DB instance sim2real-behav-pgaudit-db-7b2c72641718-w created with engine aurora-postgresql; status creating\n2027-01-01T23:16:49.925011Z DB instance status is now available\n'

Expected (AWS): after `SET application_name = '<token>'` is executed through the Data API against a writer whose DB parameter group has shared_preload_libraries=pgaudit and pgaudit.log=misc in-sync, the engine log read via DescribeDBLogFiles(FileLastWritten=<run start>) + DownloadDBLogFilePortion contains a line with 'AUDIT: SESSION,' ending in ",MISC,SET,,,SET application_name = '<token>',<not logged>"; the same log does NOT contain the check's `SELECT note FROM <table>`; a SET executed while pgaudit.log='none' leaves no line mentioning its token; and after pgaudit.log is set back to 'misc' a new SET's record appears while the first one is still present.
Actual (emulator): the engine log contains exactly two lines, both emulator lifecycle notices, and no audit record for any statement. The writer identifier, timestamps and the hex tokens in the quoted log are per-run values; the requirement is the presence and shape of the audit record, not those values.

Preconditions that DID hold in the same run (so the defect is the log content, not the setup): the parameter group stored pgaudit.log='misc'; the writer reported DBParameterGroups == [<that group>] with ParameterApplyStatus ['in-sync']; the cluster reached 'available' with a MasterUserSecret ARN matching arn:<p>:secretsmanager:<region>:<account>:secret:rds!cluster-<id>-<6 chars>; `SELECT current_setting('pgaudit.log')` returned 'misc'; CREATE EXTENSION, CREATE TABLE, INSERT and SELECT all succeeded through the Data API and the SELECT returned the inserted row.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1 (or just rds__rds-data.aurora-postgresql-pgaudit-log-none-withholds-the-misc-audit-record).
2. DescribeDBEngineVersions(Engine='aurora-postgresql', DefaultOnly=true) for the family; CreateDBParameterGroup in it; ModifyDBParameterGroup setting shared_preload_libraries='pgaudit' (pending-reboot) and pgaudit.log='misc' (immediate).
3. CreateDBCluster(Engine='aurora-postgresql', DatabaseName='auditdb', ManageMasterUserPassword=true, EnableHttpEndpoint=true, ServerlessV2ScalingConfiguration 0.5-1.0, StorageEncrypted=true) and CreateDBInstance(DBInstanceClass='db.serverless', DBParameterGroupName=<that group>); wait for the writer to be 'available' with ParameterApplyStatus 'in-sync'.
4. Through rds-data ExecuteStatement against the cluster ARN and its MasterUserSecret: confirm `SELECT current_setting('pgaudit.log')` reads 'misc', then run CREATE EXTENSION IF NOT EXISTS pgaudit, CREATE TABLE, INSERT, SELECT, and finally `SET application_name = '<token>'`.
5. Read the engine log: DescribeDBLogFiles(DBInstanceIdentifier=<writer>, FileLastWritten=<ms before step 4>) then DownloadDBLogFilePortion across its markers, and look for a line containing 'AUDIT: SESSION,' that ends with ",MISC,SET,,,SET application_name = '<token>',<not logged>". Against the emulator the log holds only the two lifecycle lines.
6. Then ModifyDBParameterGroup pgaudit.log='none', wait for 'in-sync' and for statements to read 'none', run another SET with a second token; set it back to 'misc', wait again, run a third SET — AWS's log then holds the first and third records and no line mentioning the second token.
