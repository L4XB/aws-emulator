Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cli-rds-describe-export-tasks-status-progression rds__s3.cli-rds-create-snapshot-export-to-s3-workflow
Issue-Key: rds__s3.cli-rds-describe-export-tasks-status-progression|run#25|AssertionError|assert pre_complete, "only a single observation was captured; no progression was observed"
Issue-Key: rds__s3.cli-rds-create-snapshot-export-to-s3-workflow|_poll_until#16|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 231044d771a14cc7eb358c6cc950cc98a618ddab

# rds__s3: 2 causes — a snapshot export task is already COMPLETE at 100% on its first describe so no progression is ever observable, and the CLI create-snapshot-then-export workflow still never settles

> _Note: this issue was identified against the code base at commit `231044d771a14cc7eb358c6cc950cc98a618ddab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Two net-new root causes, grounded in the two rds__s3 failures the replay reported neither ALREADY FILED nor OWNED by an open issue (the other sixteen rds__s3 failures are all marked OWNED and are skipped).

Why this is not already covered: open issue 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md describes the export chain never settling and lists rds__s3.cli-rds-create-snapshot-export-to-s3-workflow among its trace ids, but the replay did NOT mark that check OWNED — its recorded replay key (`cli-rds-create-snapshot-export-to-s3-workflow|_poll_until#19|Timeout|return last`) no longer matches this run's failure, so that issue can close without this check being re-replayed. Cause 1 below is moreover inconsistent with that issue's hypothesis — the export chain now settles fast enough for a different check to reach its final assertions — so the export-task state machine needs a second, opposite correction and is filed here as its own cause. Neither cause is a refusal, so neither is a reopened refusal.

Cause 1 of 2: the export task has no non-terminal phase — it is already Status COMPLETE with PercentProgress 100 and all S3 objects present on the FIRST DescribeExportTasks after StartExportTask.
Failing check: rds__s3.cli-rds-describe-export-tasks-status-progression.
AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) models StartExportTask -> ExportTask{Status, PercentProgress:Integer, TaskStartTime, TaskEndTime, TotalExtractedDataInGB, FailureCause, ...} and DescribeExportTasks -> ExportTasks (paginated by Marker, error ExportTaskNotFoundFault 404). The Status values a snapshot export moves through are recorded behavior: it is created in STARTING, becomes IN_PROGRESS with PercentProgress strictly below 100 while data is being extracted, and only then reaches the terminal COMPLETE with PercentProgress 100; CANCELING is the transitional counterpart of CANCELED. The export objects appear under <S3Prefix>/<ExportTaskIdentifier>/ as the extraction proceeds, so a caller polling DescribeExportTasks sees at least one observation in which the task is not COMPLETE, or PercentProgress < 100, or the target prefix still holds zero objects. Status never regresses to an earlier stage.
Emulator: the first DescribeExportTasks already answers the terminal result — the check's poll loop breaks on its very first iteration and ends with `AssertionError: only a single observation was captured; no progression was observed`. The loop's own earlier assertions passed, which pins the shape of the divergence: that single observation has Status COMPLETE, PercentProgress 100 and a non-zero object count under the task prefix. StartExportTask is therefore being completed synchronously inside the start call instead of creating a task that progresses. Hypothesis: the handler writes the export objects and stamps the task COMPLETE/100 in one step, with no STARTING or IN_PROGRESS state persisted.
Why: every client that treats a snapshot export as asynchronous is broken in the opposite direction from a hang. A poller can never observe the in-progress contract it is written against; code that waits for the STARTING -> IN_PROGRESS -> COMPLETE transition, tracks PercentProgress for a progress bar, or reads TaskStartTime/TaskEndTime as distinct instants gets a single fully-formed terminal answer, and a cancellation path (CANCELING -> CANCELED) can never be exercised at all because there is no window in which the task is still running.
Fix: StartExportTask's handler and the export-task state the RDS crate keeps behind DescribeExportTasks (services/service-com-amazonaws-rds-amazonrdsv19/src/ops/start_export_task.rs, describe_export_tasks.rs and the shared export-task state) — the start call must persist a non-terminal task (STARTING, PercentProgress < 100, no objects yet) and advance it to COMPLETE/100 only after the objects are delivered, never regressing a Status to an earlier stage.
Traces: rds__s3.cli-rds-describe-export-tasks-status-progression.

Cause 2 of 2: the CLI create-db-snapshot -> start-export-task -> describe-export-tasks workflow never reaches a terminal state inside the per-check budget, so neither the export nor any of StartExportTask's modeled refusals is observable on that path.
Failing check: rds__s3.cli-rds-create-snapshot-export-to-s3-workflow.
AWS: the same model binds StartExportTask's refusals synchronously to the start call — DBSnapshotNotFoundFault (awsQueryError DBSnapshotNotFound, 404), InvalidS3BucketFault (400), IamRoleNotFoundFault (IamRoleNotFound, 404), IamRoleMissingPermissionsFault (IamRoleMissingPermissions, 400), KMSKeyNotAccessibleFault (400), ExportTaskAlreadyExistsFault (400), InvalidExportOnlyFault (400), InvalidExportSourceStateFault (400). Recorded behavior for the surrounding reads: DescribeDBInstances reports DBInstanceStatus 'available' and DescribeDBSnapshots reports the snapshot Status 'available' promptly after creation, and a start against a granted bucket and role is ACCEPTED on the first call rather than refused with a propagation code, so a caller's `aws rds start-export-task` succeeds without a retry loop.
Emulator: the check ends `Check timed out after 60.0s` with no assertion evaluated. Its own waits cannot explain this by design — the snapshot-available poll and the export poll are deadline-bounded with no mandatory sleep window, and Cause 1's check shows the same provisioning chain settling quickly. The budget is spent inside the check's `_run_aws_retrying("rds", "start-export-task", ..., deadline_s=120, interval_s=10)`, which retries only while the start call is refused with IamRoleNotFound, IamRoleMissingPermissions or KMSKeyNotAccessibleFault. Hypothesis: StartExportTask keeps refusing the freshly created export role / KMS key with one of those three propagation codes instead of accepting it, so the caller spins to that retry deadline.
Why: the documented CLI path for exporting a snapshot to S3 is unusable — a client that creates the export role and key and then starts the export is held in a retry loop on a refusal that AWS would not return, and never learns either that the export started or that its role is genuinely wrong, because the same codes are AWS's real signal for a bad role.
Fix: StartExportTask's validation of IamRoleArn and KmsKeyId (services/service-com-amazonaws-rds-amazonrdsv19/src/ops/start_export_task.rs) — a role trusted by export.rds.amazonaws.com carrying the S3 export actions, with an accessible KMS key, must be ACCEPTED on the first start call, and IamRoleNotFound / IamRoleMissingPermissions / KMSKeyNotAccessibleFault must be reserved for roles and keys that really are absent or unauthorized.
Traces: rds__s3.cli-rds-create-snapshot-export-to-s3-workflow.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 663/796 checks passed (83.3%); 118 mismatched, 15 errored. rds__s3 scored 118/136 with 18 failures; 16 are marked OWNED by open issues and are skipped, leaving the two below.

Cause 1 — [mismatch] rds__s3.cli-rds-describe-export-tasks-status-progression
  File "check_rds__s3_cli_rds_describe_export_tasks_status_progression.py", line 84, in run
  assert pre_complete, "only a single observation was captured; no progression was observed"
  AssertionError: only a single observation was captured; no progression was observed
The check creates a bucket, a KMS key, an export role, a DB instance and a snapshot, starts the export, then polls DescribeExportTasks every 5 s to a 1200 s deadline, appending (Status, PercentProgress, len(ListObjectsV2(Bucket, Prefix=<task id>).Contents)) per iteration and breaking on COMPLETE/FAILED/CANCELED. Because the loop broke after ONE iteration and its post-loop assertions on the final observation (Status == COMPLETE, PercentProgress == 100, object count > 0) all passed, that one observation was (COMPLETE, 100, >0).
Expected (AWS): at least one observation strictly before completion in which Status != COMPLETE, or PercentProgress < 100, or the object count is still 0 — e.g. (STARTING, 0, 0) then (IN_PROGRESS, <100, 0) then (COMPLETE, 100, >0) — with Status never regressing.
Actual (emulator): exactly one observation, (COMPLETE, 100, >0), on the first describe after StartExportTask.

Cause 2 — [mismatch] rds__s3.cli-rds-create-snapshot-export-to-s3-workflow
  Error: Check timed out after 60.0s   (no assertion evaluated)
The check runs `aws rds create-db-snapshot --db-snapshot-identifier <id> --db-instance-identifier <id>` (call timeout 30 s), polls DescribeDBSnapshots for Status 'available' (interval 20 s, deadline 1200 s), then `aws rds start-export-task --export-task-identifier <id> --source-arn <snapshot arn> --s3-bucket-name <bucket> --iam-role-arn <role> --kms-key-id <key>` through a retry wrapper whose retryable set is exactly ("IamRoleNotFound", "IamRoleMissingPermissions", "KMSKeyNotAccessibleFault") with deadline_s=120, interval_s=10.
Expected (AWS): start-export-task is accepted on the first call for a correctly granted role and key, and the task then reaches a terminal Status with objects under the task prefix.
Actual (emulator): no status, no error code and no message is observable — the run is killed at the 60 s cap, which the check's deadline-bounded polls alone do not account for while the same provisioning chain settles promptly for the Cause 1 check.

Bucket names, KMS key ids, role ARNs, instance/snapshot/task identifiers and timestamps are per-run values; the requirements here are the Status/PercentProgress progression and the synchronous acceptance of a valid role and key.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running BOTH check ids in trace_ids.
2. Set up the shared fixture: CreateBucket; KMS CreateKey; IAM CreateRole trusted by export.rds.amazonaws.com with the S3 export actions on that bucket plus kms:CreateGrant/kms:DescribeKey; CreateDBSubnetGroup; CreateDBInstance(Engine=mysql, DBInstanceClass=db.t3.micro, AllocatedStorage=20) and wait for DBInstanceStatus 'available'; CreateDBSnapshot and wait for Status 'available'.
3. Cause 1: StartExportTask(ExportTaskIdentifier=<id>, SourceArn=<snapshot arn>, S3BucketName=<bucket>, IamRoleArn=<role>, KmsKeyId=<key>), then call DescribeExportTasks(ExportTaskIdentifier=<id>) IMMEDIATELY and read Status, PercentProgress, and ListObjectsV2(Bucket=<bucket>, Prefix=<id>) — AWS's first read is non-terminal (STARTING or IN_PROGRESS, PercentProgress < 100, zero objects). The emulator answers COMPLETE / 100 / objects already present.
4. Keep polling DescribeExportTasks every 5 s: AWS yields several observations ending at COMPLETE/100 with objects, never regressing to an earlier stage. The emulator yields exactly one.
5. Cause 2: run the CLI form — `aws rds create-db-snapshot ...` then ONCE `aws rds start-export-task --export-task-identifier <id> --source-arn <snapshot arn> --s3-bucket-name <bucket> --iam-role-arn <role> --kms-key-id <key>` with NO retry wrapper. AWS accepts it. Record the emulator's Code and Message: if it is IamRoleNotFound, IamRoleMissingPermissions or KMSKeyNotAccessibleFault for this correctly granted role and key, that is the stall Cause 2 describes.
6. Negative control for Cause 2 (must keep refusing): repeat step 5 with an IamRoleArn that does not exist — that call, and only that call, must be refused with Code IamRoleNotFound at HTTP 404.
