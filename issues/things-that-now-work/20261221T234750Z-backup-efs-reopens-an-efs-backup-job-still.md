Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup__efs.efs-recovery-point-outlives-its-deleted-source-file-system backup__efs.efs-restore-copies-source-tags-only-when-requested backup__efs.restore-from-deleted-efs-recovery-point-rejected
Issue-Key: backup__efs.efs-recovery-point-outlives-its-deleted-source-file-system|_poll#18|AssertionError|raise AssertionError(f"{what} never settled; last read was {value!r}")
Issue-Key: backup__efs.efs-restore-copies-source-tags-only-when-requested|_poll#20|AssertionError|raise AssertionError(f"{what} never settled; last read was {value!r}")
Issue-Key: backup__efs.restore-from-deleted-efs-recovery-point-rejected|_poll#18|AssertionError|raise AssertionError(f"{what} never settled; last read was {value!r}")
Issue-Finder-Service: com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Commit: 7a312b5afb995269d6ffdc14076b60f8394fffbc

# backup__efs: REOPENS — an EFS backup job still never leaves State CREATED, so no recovery point is ever completed

> _Note: this issue was identified against the code base at commit `7a312b5afb995269d6ffdc14076b60f8394fffbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeBackupJob

## Description
REOPENS 20261217T000545Z-backup-efs-an-efs-backup-job-never-leaves.md: its fix left the backup job frozen at creation — this is not a new defect, the same divergence is still served.

Cause 1 of 1: a StartBackupJob against an EFS file system is accepted, and every subsequent DescribeBackupJob read reports the job forever in State 'CREATED' with PercentDone '0.0', BackupSizeInBytes 0, BytesTransferred 0 and no CompletionDate. All three backup__efs checks exhaust their poll budget in that one loop. Failing checks: backup__efs.efs-recovery-point-outlives-its-deleted-source-file-system, backup__efs.efs-restore-copies-source-tags-only-when-requested, backup__efs.restore-from-deleted-efs-recovery-point-rejected.

AWS: Smithy (com.amazonaws.backup) models BackupJobState as the enum CREATED, PENDING, RUNNING, ABORTING, ABORTED, COMPLETED, FAILED, EXPIRED, PARTIAL, and DescribeBackupJob (GET /backup-jobs/{BackupJobId}, 200) returns State together with PercentDone, BackupSizeInBytes, BytesTransferred and CompletionDate. On AWS an accepted EFS backup job advances CREATED -> RUNNING -> COMPLETED within the window the job's own ExpectedCompletionDate implies, PercentDone reaches '100.0', CompletionDate is set, and the recovery point named by RecoveryPointArn reaches Status COMPLETED in the vault and is listed by ListRecoveryPointsByResource under the source file system's ARN (recorded behavior: the checks poll DescribeBackupJob until State is one of COMPLETED/FAILED/ABORTED/EXPIRED/PARTIAL, then assert State == 'COMPLETED' and DescribeRecoveryPoint Status == 'COMPLETED').

Emulator: StartBackupJob answers 200 with a BackupJobId, a RecoveryPointArn, ResourceType 'EFS' and an ExpectedCompletionDate half a second after CreationDate; DescribeBackupJob then returns 200 with exactly the as-created record on every read — State 'CREATED', PercentDone '0.0', BackupSizeInBytes 0, BytesTransferred 0, no CompletionDate — long past that ExpectedCompletionDate, so the poll never settles.

Why: every client that starts a backup and waits for it (the documented AWS Backup pattern) waits forever instead of seeing a terminal state. No recovery point ever becomes restorable, so DescribeRecoveryPoint, GetRecoveryPointRestoreMetadata, StartRestoreJob and DeleteRecoveryPoint can never be exercised against real data, and EFS backup/restore is unusable end to end even though every control-plane call answers 200.

Fix: the backup job lifecycle in the backup service's job state/progression component — the job record StartBackupJob creates for ResourceType EFS is never advanced (DescribeBackupJob's handler only reads it back), and the recovery point it points at is never completed. The job must progress to a terminal state and the recovery point to COMPLETED.

Traces: the three failing checks above, each failing in the same DescribeBackupJob poll.

## Evidence
Expected (AWS): DescribeBackupJob eventually reports State 'COMPLETED' with PercentDone '100.0' and a CompletionDate, and the recovery point it names reads Status 'COMPLETED'.
Actual (emulator): every DescribeBackupJob read is 200 with State 'CREATED', PercentDone '0.0', BackupSizeInBytes 0, BytesTransferred 0 and no CompletionDate — e.g. {'BackupJobId': '<id>', 'BackupVaultName': '<vault>', 'RecoveryPointArn': 'arn:aws:backup:<region>:<account>:recovery-point:<id>', 'ResourceArn': 'arn:aws:elasticfilesystem:<region>:<account>:file-system/<fs-id>', 'ResourceType': 'EFS', 'State': 'CREATED', 'PercentDone': '0.0', 'ExpectedCompletionDate': <CreationDate + 0.5 s>} — followed by AssertionError: "the backup job never settled; last read was {...}". The ids, vault names, account, region and timestamps shown are per-run values, not requirements; the requirement is the state progression.

## Steps to Reproduce
1. Create an EFS file system and wait for LifeCycleState 'available'.
2. Create a backup vault and an IAM role AWS Backup can assume.
3. Call StartBackupJob with that vault, the file system ARN as ResourceArn and the role as IamRoleArn.
4. Poll DescribeBackupJob(BackupJobId=<returned id>): State stays 'CREATED' with PercentDone '0.0' indefinitely instead of reaching 'COMPLETED', and DescribeRecoveryPoint on the returned RecoveryPointArn never reads Status 'COMPLETED'.
