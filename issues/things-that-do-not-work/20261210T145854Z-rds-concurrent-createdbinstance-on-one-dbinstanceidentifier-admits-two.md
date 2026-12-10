Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.concurrent-create-duplicate-instance
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds.concurrent-create-duplicate-instance|run#9|AssertionError|assert len(successes) == 1, f"expected exactly 1 winner, got {len(successes)}"
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 231044d771a14cc7eb358c6cc950cc98a618ddab

# rds: concurrent CreateDBInstance on one DBInstanceIdentifier admits two winners — the uniqueness check is not atomic, so DBInstanceAlreadyExists is only raised for part of the race

> _Note: this issue was identified against the code base at commit `231044d771a14cc7eb358c6cc950cc98a618ddab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBInstance

## Description
One root cause, grounded in one failing check that the replay reported neither ALREADY FILED nor OWNED by an open issue. No open issue covers it: list_existing_issues shows duplicate-name/race causes filed for other services (20261209T085535Z-pcs-createqueue-rejects-a-queue-with-no-node.md for PCS CreateCluster/CreateComputeNodeGroup, 20261204T210834Z-dynamodb-4-net-new-causes-413-reason-phrase.md for a DynamoDB ImportTable race, 20261209T122558Z-databrew-startjobrun-never-refuses-a-concurrent-second-start.md for DataBrew StartJobRun), and none of them carries an RDS check or the RDS instance registry.

Cause 1 of 1: CreateDBInstance does not reserve the DBInstanceIdentifier atomically, so two concurrent creates of the SAME identifier both succeed.
AWS: the DB instance identifier is unique per account and Region, and a create that collides with an existing one is refused — Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) binds CreateDBInstance -> error DBInstanceAlreadyExistsFault, awsQueryError code `DBInstanceAlreadyExists`, httpError 400, documented as "The user already has a DB instance with the given identifier." The recorded refusal is HTTP 400, Code `DBInstanceAlreadyExists`, Message `DB instance already exists` — that message is entirely fixed text for this error class; it interpolates no name, id or value from the request. The guarantee is one-of-N regardless of arrival order: when N callers race on one identifier, exactly ONE create is accepted and every other is refused with that code; the identifier is claimed by the first create to be admitted, not by the first to finish provisioning.
Emulator: three concurrent CreateDBInstance calls with one identifier (same Engine/DBInstanceClass/AllocatedStorage/DBSubnetGroupName) return TWO successes and only one refusal — the check fails `assert len(successes) == 1` with `AssertionError: expected exactly 1 winner, got 2`. The refusal is produced for the third racer only, so the collision is detected on a read of state written before the racer's own insert rather than under a lock covering the check-and-insert. Hypothesis: the handler does a describe-style existence test and then inserts the instance as two separate steps, leaving a window in which several racers all observe 'absent'.
Why: a client that relies on CreateDBInstance as the lock on an identifier gets two live instances for one name. Two concurrent deployers, or one deployer retried by its SDK, each believe they own the instance; subsequent DescribeDBInstances/ModifyDBInstance/DeleteDBInstance on that identifier are ambiguous, and the loser's documented recovery path (catch DBInstanceAlreadyExists, adopt the existing instance) never triggers, so no caller is told it lost.
Fix: CreateDBInstance's handler and the RDS crate's instance registry (services/service-com-amazonaws-rds-amazonrdsv19/src/ops/create_db_instance.rs and the shared instance state it inserts into) — the identifier lookup and the insert must happen as one atomic claim under the state lock, and every caller that loses the claim must be refused 400 / DBInstanceAlreadyExists / "DB instance already exists" before any instance is created.
Traces: rds.concurrent-create-duplicate-instance.

## Evidence
Failing check (behavioral suite replayed against the emulator built from this checkout; total 663/796 passed, rds 413/476):

  [mismatch] rds.concurrent-create-duplicate-instance
  File "check_rds_concurrent_create_duplicate_instance.py", line 63, in run
  assert len(successes) == 1, f"expected exactly 1 winner, got {len(successes)}"
  AssertionError: expected exactly 1 winner, got 2

What the check does (from its source): a DB subnet group over the run's network, then a ThreadPoolExecutor(max_workers=3) mapping three identical CreateDBInstance calls — DBInstanceIdentifier=<one generated id>, Engine=mysql, EngineVersion=8.0, DBInstanceClass=db.t3.micro, AllocatedStorage=20, MasterUsername=sim2real, BackupRetentionPeriod=0, DBSubnetGroupName=<that group> — collecting None for a success and (Code, Message) for a refusal.

Expected (AWS): successes == 1 and the other two results are each exactly ("DBInstanceAlreadyExists", "DB instance already exists") at HTTP 400 — the check asserts that pair literally, and the message carries no per-run value.
Actual (emulator): successes == 2, refusals == 1. Two of the three creates were accepted for one identifier.

The instance identifier and the subnet-group name are per-run generated values; the requirement under test is the 1-winner/N-1-refusals invariant and the refusal's status, code and message, none of which depend on them.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running rds.concurrent-create-duplicate-instance.
2. CreateDBSubnetGroup over the run's subnets.
3. Pick one DBInstanceIdentifier and fire three CreateDBInstance calls for it CONCURRENTLY (threads, not sequentially): Engine=mysql, EngineVersion=8.0, DBInstanceClass=db.t3.micro, AllocatedStorage=20, MasterUsername=sim2real, BackupRetentionPeriod=0, DBSubnetGroupName=<the group>.
4. Count outcomes: AWS accepts exactly one and refuses the other two with HTTP 400, Code DBInstanceAlreadyExists, Message "DB instance already exists". The emulator accepts two and refuses one.
5. Sequential control (must keep working): after the race settles, a fourth CreateDBInstance with the same identifier must be refused with the same status, code and message.
6. DescribeDBInstances(DBInstanceIdentifier=<that id>) must report exactly one instance.
