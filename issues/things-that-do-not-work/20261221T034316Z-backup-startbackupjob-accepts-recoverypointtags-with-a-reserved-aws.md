Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup.start-backup-job-window-lifecycle-and-tag-bounds-rejected
Issue-Shape-Id: com.amazonaws.backup#CryoControllerUserManager
Issue-Key: backup.start-backup-job-window-lifecycle-and-tag-bounds-rejected|_refused#27|AssertionError|raise AssertionError(f"expected StartBackupJob to be refused, but it started {accepted!r}")
Issue-Finder-Service: com.amazonaws.backup#CryoControllerUserManager
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager
Issue-Commit: ad7e0012550f79f39f2b2a03503a69e6c6dbe9e4

# backup: StartBackupJob accepts RecoveryPointTags with a reserved "aws:" key and starts a job AWS refuses

> _Note: this issue was identified against the code base at commit `ad7e0012550f79f39f2b2a03503a69e6c6dbe9e4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBackupJob

## Description
One net-new cause in the backup crate's StartBackupJob request validation. The three window/lifecycle bound refusals this same check exercises now answer as AWS does (a 59-minute StartWindowMinutes, a CompleteWindowMinutes less than 60 minutes past the start, and a cold-storage lifecycle with DeleteAfterDays less than 90 days past MoveToColdStorageAfterDays are all refused correctly), so the check now runs past them and fails on the fourth bound.

Cause 1 of 1: StartBackupJob accepts a RecoveryPointTags map whose key carries the reserved "aws:" prefix, and starts a backup job.
AWS: Smithy — StartBackupJob (PUT /backup-jobs, success 200) declares RecoveryPointTags targeting the Tags map (@sensitive); neither the member nor the map's key shape declares a key pattern, so the reserved-prefix rule itself is recorded behavior only (AWS reserves the "aws:" tag-key prefix for AWS-assigned tags across all taggable services). The operation models InvalidParameterValueException (client, HTTP 400) — the error used for this condition. A StartBackupJob whose RecoveryPointTags contains any key beginning with "aws:" is refused with HTTP 400, error code InvalidParameterValueException and the message 'Invalid tag key, tag keys must not contain reserved prefix "aws:"'. That message is entirely fixed text — it names no tag key, no value and no resource, and the quoting around aws: is part of it; the only requirement from the request is that the reserved key triggers it. Nothing is created: the refused request leaves no backup job (ListBackupJobs ByBackupVaultName on the target vault is empty) and no recovery point (ListRecoveryPointsByBackupVault is empty).
Emulator: answers HTTP 200 and returns a started job — BackupJobId, RecoveryPointArn, CreationDate and IsParent=false — so no Code and no Message exist at all, and the reserved tag key enters the emulator's recovery-point tag state along with a job and recovery point AWS would never have minted.
Why: a client that relies on AWS protecting the aws: namespace writes a tag AWS forbids; worse, the accepted request produces a real backup job and recovery point in the vault, so every later ListBackupJobs / ListRecoveryPointsByBackupVault / DescribeRecoveryPoint read and the vault's recovery-point accounting diverge from AWS, and a negative test asserting the refusal passes vacuously. The reserved prefix is the mechanism AWS uses to keep service-assigned tags unforgeable, so a caller can shadow an aws:-namespaced tag here.
Fix: StartBackupJob's request validation in the backup crate's start_backup_job handler — reject a RecoveryPointTags key with the reserved "aws:" prefix before any job or recovery point is minted, answering InvalidParameterValueException at HTTP 400 with the fixed message above (the same reserved-prefix gate the tagging inputs of the other backup control-plane operations need).
Related, not covering: open issue 20261217T081844Z-backup-5-net-new-causes-createframework-accepts-a.md carries this check's replay key for a DIFFERENT assertion (cause 3 there, the StartWindowMinutes below-minimum message, which now answers correctly) and its cause 2 covers the reserved aws: key on CreateFramework.FrameworkTags — a different operation and a differently worded message. Neither covers StartBackupJob.RecoveryPointTags, so this cause is filed here.
Traces: backup.start-backup-job-window-lifecycle-and-tag-bounds-rejected.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1) against the emulator built from this checkout; emulator serving, bootstrap_signal false, 141/162 checks passed.

Cause 1 — check backup.start-backup-job-window-lifecycle-and-tag-bounds-rejected, verdict mismatch:
  request: StartBackupJob BackupVaultName=<vault>, ResourceArn=<dynamodb table arn>, IamRoleArn=<role arn>, RecoveryPointTags={'aws:origin': 'check'}
  expected: HTTP 400 ClientError, Code 'InvalidParameterValueException', Message 'Invalid tag key, tag keys must not contain reserved prefix "aws:"'
  actual:   HTTP 200 {'BackupJobId': <job-id>, 'RecoveryPointArn': 'arn:aws:backup:<region>:<account>:recovery-point:<id>', 'CreationDate': <timestamp>, 'IsParent': False}
  harness: File "check_backup_start_backup_job_window_lifecycle_and_tag_bounds_rejected.py", line 64, in _refused -> "AssertionError: expected StartBackupJob to be refused, but it started {... 'HTTPStatusCode': 200 ...}"
  (The preceding three assertions in the same check — StartWindowMinutes=59, CompleteWindowMinutes=119 with StartWindowMinutes=60, and Lifecycle={'MoveToColdStorageAfterDays': 1, 'DeleteAfterDays': 90} — all passed, so only the reserved-tag-key bound diverges.)

Model evidence (services/service-com-amazonaws-backup-cryocontrollerusermanager/smithy-model/com-amazonaws-backup-cryocontrollerusermanager.json):
  StartBackupJob -> PUT /backup-jobs, success code 200, @idempotent; BackupVaultName @required, ResourceArn @required, IamRoleArn @required, RecoveryPointTags -> Tags (map, @sensitive, no key pattern); errors InvalidParameterValueException, InvalidRequestException, LimitExceededException, MissingParameterValueException, ResourceNotFoundException (all client, HTTP 400) and ServiceUnavailableException (server, 500).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the behavioral suite simparity-behavioral-aws-v1 and look at check backup.start-backup-job-window-lifecycle-and-tag-bounds-rejected.
3. Or by hand: CreateBackupVault a vault; CreateRole with a backup.amazonaws.com trust policy and attach AWSBackupServiceRolePolicyForBackup; CreateTable a PAY_PER_REQUEST DynamoDB table and wait for ACTIVE.
4. Call StartBackupJob with that vault, the table ARN, the role ARN and RecoveryPointTags={'aws:origin': 'check'}.
5. Expect HTTP 400 InvalidParameterValueException with Message 'Invalid tag key, tag keys must not contain reserved prefix "aws:"', and no job/recovery point created. Observe HTTP 200 with a BackupJobId and RecoveryPointArn.
6. Confirm the state divergence: ListBackupJobs(ByBackupVaultName=<vault>) and ListRecoveryPointsByBackupVault(BackupVaultName=<vault>) should both be empty after the refused request, but hold the wrongly started job and its recovery point.
