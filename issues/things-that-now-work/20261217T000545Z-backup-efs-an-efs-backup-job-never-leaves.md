Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup__efs.efs-recovery-point-outlives-its-deleted-source-file-system backup__efs.efs-restore-copies-source-tags-only-when-requested backup__efs.restore-from-deleted-efs-recovery-point-rejected
Issue-Key: backup__efs.efs-recovery-point-outlives-its-deleted-source-file-system|_poll#18|AssertionError|raise AssertionError(f"{what} never settled; last read was {value!r}")
Issue-Key: backup__efs.efs-restore-copies-source-tags-only-when-requested|_poll#20|AssertionError|raise AssertionError(f"{what} never settled; last read was {value!r}")
Issue-Key: backup__efs.restore-from-deleted-efs-recovery-point-rejected|_poll#18|AssertionError|raise AssertionError(f"{what} never settled; last read was {value!r}")
Issue-Finder-Service: com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Commit: 689b336570c688e311ede05a6772d3f2d0fe0a33

# backup__efs: an EFS backup job never leaves State CREATED, so no recovery point is ever completed

> _Note: this issue was identified against the code base at commit `689b336570c688e311ede05a6772d3f2d0fe0a33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeBackupJob

## Description
Cause 1 of 1: a StartBackupJob against an EFS file system is accepted and DescribeBackupJob then reports the job forever in State 'CREATED' with PercentDone '0.0' and BytesTransferred 0 — the job never transitions to a terminal state, so the recovery point it would produce never becomes COMPLETED/AVAILABLE and nothing downstream (restore, recovery-point reads, copy-tags behaviour) can be exercised. Failing checks: backup__efs.efs-recovery-point-outlives-its-deleted-source-file-system, backup__efs.efs-restore-copies-source-tags-only-when-requested, backup__efs.restore-from-deleted-efs-recovery-point-rejected.

AWS: Smithy (com.amazonaws.backup) models BackupJobState as the enum CREATED, PENDING, RUNNING, ABORTING, ABORTED, COMPLETED, FAILED, EXPIRED, PARTIAL, and DescribeBackupJob returns State plus PercentDone/BackupSizeInBytes/BytesTransferred/CompletionDate. On AWS an accepted EFS backup job advances CREATED -> RUNNING -> COMPLETED within the window implied by the job's own ExpectedCompletionDate, PercentDone climbs to '100.0', CompletionDate is set, and the recovery point named by RecoveryPointArn reaches RecoveryPointStatus COMPLETED/AVAILABLE in the vault (recorded behavior: the checks poll DescribeBackupJob until the state is one of COMPLETED/FAILED/ABORTED/EXPIRED/PARTIAL).

Emulator: the job is created (HTTP 200, BackupJobId, RecoveryPointArn, IamRoleArn, ResourceType 'EFS', an ExpectedCompletionDate 500 ms after CreationDate) and then stays exactly as created on every subsequent read: State 'CREATED', PercentDone '0.0', BackupSizeInBytes 0, BytesTransferred 0, no CompletionDate. The poll loop exhausts its budget and the check fails with "the backup job never settled; last read was {... 'State': 'CREATED', 'PercentDone': '0.0' ...}".

Why: every client that starts a backup and waits for it — the documented pattern for AWS Backup — hangs forever instead of seeing a terminal state. No recovery point ever becomes restorable, so StartRestoreJob, ListRecoveryPointsByBackupVault and DeleteRecoveryPoint can never be reached against real data, and EFS backup/restore is unusable end to end even though the control-plane calls all answer 200.

Fix: the backup job lifecycle in the backup service's state/progression component — the job record StartBackupJob creates is never advanced by the EFS resource-type backup path (DescribeBackupJob's handler only reads it back), and the recovery point it points at is never completed. The job must progress to a terminal state (and the recovery point to COMPLETED) rather than being frozen at creation.

Traces: the three failing checks listed above all fail in the same DescribeBackupJob poll with State 'CREATED'.

## Evidence
Expected (AWS): DescribeBackupJob eventually reports State 'COMPLETED' with PercentDone '100.0' and a CompletionDate, and the RecoveryPointArn it names is COMPLETED/AVAILABLE in the vault.
Actual (emulator): every DescribeBackupJob read returns 200 with State 'CREATED', PercentDone '0.0', BackupSizeInBytes 0, BytesTransferred 0, no CompletionDate, e.g. {'BackupJobId': '<uuid>', 'BackupVaultName': '<vault>', 'RecoveryPointArn': 'arn:aws:backup:<region>:<account>:recovery-point:<id>', 'ResourceArn': 'arn:aws:elasticfilesystem:<region>:<account>:file-system/<fs-id>', 'ResourceType': 'EFS', 'State': 'CREATED', 'PercentDone': '0.0'}. AssertionError: "the backup job never settled". (The ids, vault name, timestamps and account shown are per-run values, not requirements.)

## Steps to Reproduce
1. Create an EFS file system and wait for LifeCycleState 'available'.
2. Create a backup vault and an IAM role AWS Backup can assume.
3. Call StartBackupJob with that vault, the file system ARN as ResourceArn and the role as IamRoleArn.
4. Poll DescribeBackupJob(BackupJobId=<returned id>) — the State remains 'CREATED' indefinitely instead of reaching COMPLETED.
