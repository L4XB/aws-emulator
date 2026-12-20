Issue-Source: trace-sweep-divergence
Issue-Trace: rds-aurora-cluster-retained-automated-backup-delete
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-aurora-cluster-retained-automated-backup-delete
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeDBClusterAutomatedBackups|2xx->2xx|$.DescribeDBClusterAutomatedBackupsResponse.DescribeDBClusterAutomatedBackupsResult.DBClusterAutomatedBackups.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn
Issue-Key: rds|DeleteDBClusterAutomatedBackup|2xx->2xx|$.DeleteDBClusterAutomatedBackupResponse.DeleteDBClusterAutomatedBackupResult.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: fcb5c9b8fdba8618ec0b6c5c91df0125c2e4120d

# rds: DB cluster automated-backup envelopes return a non-conforming DBClusterAutomatedBackupsArn

> _Note: this issue was identified against the code base at commit `fcb5c9b8fdba8618ec0b6c5c91df0125c2e4120d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBClusterAutomatedBackups

## Description
TWO net-new root causes, both in the `rds` service, both grounded in replayed wire steps of simparity-wire-aws-v1 that are blocked by no unimplemented scaffold stub and reported OWNED by no open issue. They are the SAME fault surfaced through the two operations that serialize a DBClusterAutomatedBackup envelope: the ARN the emulator mints for a retained DB cluster automated backup does not conform to the shape the recording requires for that field. A fixer must close BOTH causes (both named below, with their fixtures and steps) before submitting.

Cause 1 of 2 — DescribeDBClusterAutomatedBackups (fixture rds-aurora-cluster-retained-automated-backup-delete, step task#5).
AWS: recorded behavior only. Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json, com.amazonaws.rds#AmazonRDSv19, awsQuery) types DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn only as String — documented as "The Amazon Resource Name (ARN) for the automated backups" — and states no pattern, so the requirement is the recorded one: DescribeDBClusterAutomatedBackups answers HTTP 200 with DescribeDBClusterAutomatedBackupsResponse/DescribeDBClusterAutomatedBackupsResult/DBClusterAutomatedBackups/DBClusterAutomatedBackup carrying a DBClusterAutomatedBackupsArn whose value satisfies the ARN shape the fixture records for that member. The fixture does not assert the literal value (it is environment-specific — region, account and the backup's identifier all vary per environment), so it carries the shape token `<shaped-not-asserted>` and the replay grades the emulator's value against that shape. In the ARN's text, `arn:aws:rds:` and the resource-type segment are FIXED text; the partition-region segment, the 12-digit account segment and the trailing resource-id segment are values taken from the request's Region, the caller's account and the emulator's own state.
Emulator: the replay reports `$.DescribeDBClusterAutomatedBackupsResponse.DescribeDBClusterAutomatedBackupsResult.DBClusterAutomatedBackups.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:rds:us-west-2:000000000000:cluster-auto-backup:cluster-4WDN37YZ5M6BSZA5RR6C7MHPPR')` — status is 200->200, so only this member diverges. The emulator emits resource type `cluster-auto-backup` with the SOURCE cluster's DbClusterResourceId (`cluster-` + 26 base32 characters) verbatim as the resource-id segment; that composed string does not satisfy the shape the recording requires of this member. Hypothesis: the handler builds the ARN by concatenating the cluster's resource id onto a `cluster-auto-backup` prefix instead of rendering the automated backup's own ARN form, so the resource-id segment carries the wrong token even though every other segment is well formed. (The region `us-west-2`, the account `000000000000` and the id `cluster-4WDN37YZ5M6BSZA5RR6C7MHPPR` above are this run's values filling the template, not part of the requirement.)
Why: a client that reads a retained cluster automated backup and then uses the returned DBClusterAutomatedBackupsArn — to tag it, to reference it in an IAM policy or a Backup plan, or simply to re-identify the same backup across calls — holds an ARN that does not name the resource in AWS's vocabulary. Its policy conditions never match and any ARN round-trip it does resolves to nothing.
Fix: the DescribeDBClusterAutomatedBackups handler's serializer and, behind it, the ARN construction for DB cluster automated backups in the rds service's state — the single place that mints DBClusterAutomatedBackupsArn for a retained cluster backup.
Traces: rds-aurora-cluster-retained-automated-backup-delete#task#5.

Cause 2 of 2 — DeleteDBClusterAutomatedBackup (fixture rds-aurora-cluster-retained-automated-backup-delete, step task#6).
AWS: recorded behavior only; same model grounding. Smithy types DeleteDBClusterAutomatedBackup with required input DbClusterResourceId and output DBClusterAutomatedBackup, modelling DBClusterAutomatedBackupNotFoundFault (client, HTTP 404, awsQueryError DBClusterAutomatedBackupNotFoundFault) and InvalidDBClusterAutomatedBackupStateFault (client, HTTP 400). The recording shows the delete answering HTTP 200 with DeleteDBClusterAutomatedBackupResponse/DeleteDBClusterAutomatedBackupResult/DBClusterAutomatedBackup echoing the SAME envelope the describe returned, including a DBClusterAutomatedBackupsArn of the recorded ARN shape — i.e. the deleted backup's envelope must be ARN-identical to the one the preceding describe served.
Emulator: the replay reports `$.DeleteDBClusterAutomatedBackupResponse.DeleteDBClusterAutomatedBackupResult.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:rds:us-west-2:000000000000:cluster-auto-backup:cluster-4WDN37YZ5M6BSZA5RR6C7MHPPR')`, status 200->200. The delete path reproduces the same non-conforming ARN, which is why fixing only the describe serializer would leave this step diverging.
Why: a client that deletes a retained cluster automated backup and records the returned ARN as the audit identity of what it just removed records an identifier AWS would never have issued, so its record cannot be reconciled with the account's real resources.
Fix: the DeleteDBClusterAutomatedBackup handler's serializer, sharing the same corrected ARN construction as cause 1 rather than formatting the ARN a second time.
Traces: rds-aurora-cluster-retained-automated-backup-delete#task#6.

No open issue covers either cause: the replay reports both unowned. 20261218T091652Z-rds-the-cross-region-automated-backups-replication-lifecycle-a480d5.md is about DB INSTANCE cross-Region automated-backup replication (StartDBInstanceAutomatedBackupsReplication) timing out, a different resource and a different failure, and carries neither replay key.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: trace_set_id simparity-wire-aws-v1, emulator_up true, bootstrap_signal false, 151 fixtures replayed, 1247/1545 steps passed (80.7%), 287 mismatched, 1 errored, 10 blocked, 58 divergence clusters. These two clusters are the only ones with an empty `stub_path` and an empty `owned_by`.

[mismatch] rds / DescribeDBClusterAutomatedBackups — fixture rds-aurora-cluster-retained-automated-backup-delete, step task#5 (affected_count 1)
  divergence_key: service=rds|DescribeDBClusterAutomatedBackups|status=200->200|keys=$.DescribeDBClusterAutomatedBackupsResponse.DescribeDBClusterAutomatedBackupsResult.DBClusterAutomatedBackups.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn
  expected_status 200, actual_status 200
  detail: $.DescribeDBClusterAutomatedBackupsResponse.DescribeDBClusterAutomatedBackupsResult.DBClusterAutomatedBackups.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:rds:us-west-2:000000000000:cluster-auto-backup:cluster-4WDN37YZ5M6BSZA5RR6C7MHPPR')

[mismatch] rds / DeleteDBClusterAutomatedBackup — fixture rds-aurora-cluster-retained-automated-backup-delete, step task#6 (affected_count 1)
  divergence_key: service=rds|DeleteDBClusterAutomatedBackup|status=200->200|keys=$.DeleteDBClusterAutomatedBackupResponse.DeleteDBClusterAutomatedBackupResult.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn
  expected_status 200, actual_status 200
  detail: $.DeleteDBClusterAutomatedBackupResponse.DeleteDBClusterAutomatedBackupResult.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:rds:us-west-2:000000000000:cluster-auto-backup:cluster-4WDN37YZ5M6BSZA5RR6C7MHPPR')

EXPECTED (AWS, recorded behavior): both operations answer HTTP 200 and the DBClusterAutomatedBackup envelope carries a DBClusterAutomatedBackupsArn satisfying the ARN shape the fixture records for that member; the describe and the delete return the SAME ARN for the same backup. Fixed text: `arn:aws:rds:` and the resource-type segment. Variable: the Region from the request, the 12-digit account of the caller, and the identifier of the automated backup from service state.
ACTUAL (emulator): HTTP 200 with the status and every other member matching, but DBClusterAutomatedBackupsArn composed as `arn:aws:rds:<region>:<account>:cluster-auto-backup:<source cluster's DbClusterResourceId>`, which the replay grades as a value_mismatch against the recorded shape on both operations.

Model grounding — smithy_query query="shape" shape="DBClusterAutomatedBackup" and query="operation" operation="DescribeDBClusterAutomatedBackups,DeleteDBClusterAutomatedBackup" on services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json: DBClusterAutomatedBackupsArn targets String with no pattern/length trait; DeleteDBClusterAutomatedBackup requires DbClusterResourceId and models DBClusterAutomatedBackupNotFoundFault (404) and InvalidDBClusterAutomatedBackupStateFault (400). The ARN format itself is therefore recorded behavior only.

## Steps to Reproduce
1. git_clone, then build and boot the emulator from this checkout.
2. Replay simparity-wire-aws-v1, or just the fixture rds-aurora-cluster-retained-automated-backup-delete, and look at steps task#5 and task#6.
3. By hand: CreateDBCluster for an Aurora cluster with BackupRetentionPeriod >= 1, wait for it to become available, then DeleteDBCluster with SkipFinalSnapshot and DeleteAutomatedBackups=false so the automated backup is retained.
4. Call DescribeDBClusterAutomatedBackups (by DbClusterResourceId or DBClusterIdentifier) and read DBClusterAutomatedBackups.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn — observe the emulator returns `arn:aws:rds:<region>:<account>:cluster-auto-backup:<cluster DbClusterResourceId>`, which the replay grades as a value_mismatch against the shape recorded for that member (cause 1).
5. Call DeleteDBClusterAutomatedBackup(DbClusterResourceId=<that resource id>) and read DeleteDBClusterAutomatedBackupResult.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn — observe the same non-conforming ARN (cause 2), confirming both paths format it independently.
6. After fixing the ARN construction in both serializers, re-replay rds-aurora-cluster-retained-automated-backup-delete#task#5 AND rds-aurora-cluster-retained-automated-backup-delete#task#6 and confirm both pass before submitting.
