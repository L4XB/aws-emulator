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
Issue-Commit: 2c9a07c1f4c3dc38544843ba57f7d5e0f4418bc9

# rds: DBClusterAutomatedBackupsArn carries an ab- automated-backup id instead of the recorded cluster-auto-backup resource id

> _Note: this issue was identified against the code base at commit `2c9a07c1f4c3dc38544843ba57f7d5e0f4418bc9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBClusterAutomatedBackups

## Description
Both causes are one defect seen through the two operations that publish a DB cluster automated backup: the single ARN-minting function the emulator uses for `DBClusterAutomatedBackup$DBClusterAutomatedBackupsArn` writes a resource-id segment of a form Amazon RDS does not publish for a `cluster-auto-backup` resource. The retained-backup record and the live cluster's projection both call it, so every read path that reports a cluster automated backup reports the same wrong ARN.

Cause 1 of 2 — DescribeDBClusterAutomatedBackups reports a mis-shaped DBClusterAutomatedBackupsArn (fixture rds-aurora-cluster-retained-automated-backup-delete, step task#5).
AWS: recorded behavior only. The Smithy model (`smithy_query` shape=DBClusterAutomatedBackup, member DBClusterAutomatedBackupsArn, target String) documents the member only as "The Amazon Resource Name (ARN) for the automated backups" and puts no length, pattern or format constraint on it, so the required form is the one the recording establishes. The recorded 200 response carries this member as a shaped (format-asserted, value-not-asserted) field, and the replay's shape assertion over it FAILS against what the emulator serves — i.e. the emulator's ARN is not of the recorded class. The recorded ARN is an rds ARN whose resource type is `cluster-auto-backup`; its resource-id segment is NOT the `ab-` + 64-character lowercase-base32 token the emulator writes. Hypothesis: AWS publishes the source cluster's own `DbClusterResourceId` (the `cluster-` + alphanumeric form, which `DBClusterAutomatedBackup$DbClusterResourceId` reports in the same envelope) as the resource-id segment of a `cluster-auto-backup` ARN, rather than the `ab-` automated-backup-id form used on the DB INSTANCE side's `:auto-backup:` ARNs.
Emulator: for the retained backup of a deleted Aurora cluster the emulator answers HTTP 200 with `DBClusterAutomatedBackupsArn` = `arn:aws:rds:<region>:<account>:cluster-auto-backup:ab-<64 lowercase base32 characters>` — the resource id is a derived automated-backup id, not the cluster resource id. No status or error code diverges; only this member's form.
Why: the ARN is the backup's identity. A client that stores the ARN and later matches it against `DbClusterResourceId`, parses the resource-id segment to recover the source cluster, or passes the ARN to another API/IAM policy that expects a `cluster-auto-backup` ARN of AWS's form, reads an identifier AWS would never mint — so cross-referencing a backup to its cluster, and any resource-pattern matching on the ARN, silently fails against the emulator while working against AWS.
Fix: the ARN minting for cluster automated backups in this service's state — the one function that composes the `cluster-auto-backup` resource segment — so both the retained record's projection and the live cluster's projection change together; no handler-local change.
Traces: rds-aurora-cluster-retained-automated-backup-delete#task#5.

Cause 2 of 2 — DeleteDBClusterAutomatedBackup echoes the same mis-shaped ARN in the backup it answers with (fixture rds-aurora-cluster-retained-automated-backup-delete, step task#6).
AWS: recorded behavior only; same member on the same shape, returned inside `DeleteDBClusterAutomatedBackupResult.DBClusterAutomatedBackup`. The model states no format for it (see above); the recorded 200 response asserts the member's shape, and that assertion fails.
Emulator: the delete answers HTTP 200 and projects the removed record with the identical `arn:aws:rds:<region>:<account>:cluster-auto-backup:ab-<64 lowercase base32 characters>` value, because the delete's envelope is the same projection the describe uses.
Why: a client that confirms a deletion by matching the returned ARN against the ARN it previously read from the describe, or that logs the deleted backup by ARN, carries forward an identifier of the wrong form; and because `DeleteDBClusterAutomatedBackup` also accepts "the Amazon Resource Name (ARN) of the automated backups" in place of `DbClusterResourceId`, the ARN the emulator hands out is the one a caller will send back, so the accepted-input reading has to move with the minted form or an AWS-shaped ARN stops resolving.
Fix: same component — the shared cluster automated-backup ARN minting in state, plus the inverse reading that recovers the source `DbClusterResourceId` from an ARN supplied as this operation's input, so minting and parsing stay one rule.
Traces: rds-aurora-cluster-retained-automated-backup-delete#task#6.

No existing open issue covers this member: the open rds issues touching ARNs and endpoints (e.g. "rds: an Aurora DB cluster publishes Endpoint/ReaderEndpoint on an unserved ... authority", "rds DBCluster envelopes publish the emulator listener port and an unserved rds.localhost endpoint") are about published endpoints/ports, not about the automated-backup ARN form, and the replay reported both of these clusters as unowned.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200):

Step rds-aurora-cluster-retained-automated-backup-delete#task#5, DescribeDBClusterAutomatedBackups, expected 200 / got 200:
  $.DescribeDBClusterAutomatedBackupsResponse.DescribeDBClusterAutomatedBackupsResult.DBClusterAutomatedBackups.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:rds:us-west-2:000000000000:cluster-auto-backup:ab-gbftkskfkbbvmq2mgzjvqmrykmyewskognjvqsbzimuquqql23jz7zwcn4bw6qhx')

Step rds-aurora-cluster-retained-automated-backup-delete#task#6, DeleteDBClusterAutomatedBackup, expected 200 / got 200:
  $.DeleteDBClusterAutomatedBackupResponse.DeleteDBClusterAutomatedBackupResult.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:rds:us-west-2:000000000000:cluster-auto-backup:ab-gbftkskfkbbvmq2mgzjvqmrykmyewskognjvqsbzimuquqql23jz7zwcn4bw6qhx')

Expected (AWS, recorded): an rds `cluster-auto-backup` ARN whose resource-id segment is of the recorded form; the recording's own value is shape-asserted rather than literal, and the emulator's value is outside that shape. The region, account id and the particular token above are per-environment values and are NOT the requirement — the requirement is the FORM of the resource-id segment.
Actual (emulator): resource-id segment `ab-` followed by a 64-character lowercase base32 token derived from the cluster's `DbClusterResourceId`.

Source of the behavior in the checkout:
  services/service-com-amazonaws-rds-amazonrdsv19/src/state/cluster_automated_backups.rs:230-251 — `cluster_automated_backup_arn()` composes `cluster-auto-backup:` + `automated_backup_own_id(...)`, and its own doc comment states the choice: the id is written "in the one form an automated backup's id is published in ... rather than in the `cluster-` plus digits-and-uppercase form of the cluster resource id it is derived from", by analogy with the DB instance side. The replay shows that analogy does not hold for cluster automated backups.
  services/service-com-amazonaws-rds-amazonrdsv19/src/state/instance_automated_backups.rs:694-708 — `AUTOMATED_BACKUP_ID_PREFIX = "ab-"`, `AUTOMATED_BACKUP_ID_TOKEN_LEN = 64`, lowercase base32 alphabet.
  services/service-com-amazonaws-rds-amazonrdsv19/src/state/cluster_automated_backups.rs:143-209 — `to_wire()` / `to_wire_deleted()` set `db_cluster_automated_backups_arn` from that one function, which is why the describe and the delete diverge identically.
  services/service-com-amazonaws-rds-amazonrdsv19/src/state/cluster_automated_backups.rs:255-282 — `cluster_resource_id_named_by()` is the inverse reading that must change with the minted form.

## Steps to Reproduce
1. Replay fixture rds-aurora-cluster-retained-automated-backup-delete against the emulator (replay_wire_corpus on this checkout).
2. Cause 1: at step task#5 the fixture creates an Aurora DB cluster, deletes it while keeping its automated backup, then calls DescribeDBClusterAutomatedBackups and asserts the shape of DBClusterAutomatedBackups.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn. The emulator answers 200 with `arn:aws:rds:<region>:<account>:cluster-auto-backup:ab-<64 base32 chars>`; the shape assertion fails.
3. Cause 2: at step task#6 the fixture calls DeleteDBClusterAutomatedBackup with the backup's DbClusterResourceId and asserts the shape of DeleteDBClusterAutomatedBackupResult.DBClusterAutomatedBackup.DBClusterAutomatedBackupsArn. The emulator answers 200 echoing the same `ab-`-prefixed ARN; the same assertion fails.
4. Both are value_mismatch on a shape-asserted member with matching HTTP status 200, so the divergence is purely the ARN's resource-id form.
