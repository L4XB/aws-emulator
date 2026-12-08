Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cli-rds-describe-export-tasks-status-poll rds__s3.deploy-cfn-rds-export-task-custom-resource-positive
Issue-Key: rds__s3.cli-rds-describe-export-tasks-status-poll|_poll_until#18|Timeout|return last
Issue-Key: rds__s3.deploy-cfn-rds-export-task-custom-resource-positive|_poll_until#23|Timeout|return last
Issue-Commit: 67957d6475ed54b7694b026c4d143028468bd7e5

# rds__s3: the RDS snapshot-export-to-S3 provisioning chain also blocks the CLI status-poll and the CFN-custom-resource export checks — both are killed at the per-check cap with no assertion graded

> _Note: this issue was identified against the code base at commit `67957d6475ed54b7694b026c4d143028468bd7e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeExportTasks

## Description
One root cause, grounded in the two rds__s3 failing checks that this replay reported neither ALREADY FILED nor OWNED by any open issue.

Why this is not already covered: open issue 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md describes the same family, but its Issue-Key/Issue-Trace-Ids lines name only eight OTHER check ids (cli-rds-create-snapshot-export-to-s3-workflow, cli-rds-export-invalid-bucket-name-negative, cli-rds-export-missing-permission-negative, rds-snapshot-export-missing-iam-role-negative, rds-snapshot-export-missing-s3-permission-negative, rds-snapshot-export-nonexistent-bucket-negative, rds-snapshot-export-task-creates-s3-objects, rds-snapshot-export-task-respects-s3-prefix); open issue 20261205T200624Z-rds-s3-startexporttask-against-a-bucket-the-export--r2.md carries only rds-export-task-wrong-bucket-negative. Neither carries the two check ids in trace_ids, so both would close without either of these ever being replayed. These two checks additionally assert behaviour none of those issues states: the CLI-observed intermediate (non-COMPLETE) Status right after StartExportTask, and a Lambda-backed CloudFormation custom resource firing StartExportTask with a !Ref-resolved bucket. This is a convergence failure (no response is ever graded), not a refusal, so it is reported as a live defect and not as a reopened refusal.

Cause 1 of 1: the create-instance -> snapshot -> StartExportTask -> DescribeExportTasks chain never reaches a terminal state inside the per-check budget, so neither the CLI status progression nor the custom-resource-triggered export is observable.
AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) models StartExportTask with required input ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn, KmsKeyId and output ExportTask{Status, PercentProgress, TaskStartTime, TaskEndTime, TotalExtractedDataInGB, FailureCause, WarningMessage, SourceType}, errors DBSnapshotNotFoundFault (awsQueryError DBSnapshotNotFound, 404), InvalidS3BucketFault (awsQueryError InvalidS3BucketFault, 400), IamRoleNotFoundFault (awsQueryError IamRoleNotFound, 404), IamRoleMissingPermissionsFault (awsQueryError IamRoleMissingPermissions, 400), KMSKeyNotAccessibleFault (400), ExportTaskAlreadyExistsFault (400), InvalidExportOnlyFault (400), InvalidExportSourceStateFault (400); DescribeExportTasks returns ExportTasks (paginated Marker/MaxRecords, MaxRecords range 20-100) and errors ExportTaskNotFoundFault (awsQueryError ExportTaskNotFound, 404). Every one of those refusals is answered on the StartExportTask call itself, never after a wait. The surrounding reads are recorded behavior only: DescribeDBInstances reports DBInstanceStatus 'available' and DescribeDBSnapshots reports the snapshot Status 'available' on a caller's first read after creation; immediately after StartExportTask the task's Status is an intermediate, NON-terminal value (the recording shows a value other than COMPLETE on the first DescribeExportTasks, i.e. an export is a multi-step transition, not instantly complete), and it then reaches Status 'COMPLETE' with at least one object under the <ExportTaskIdentifier> prefix of the destination bucket. For the CloudFormation leg the recording is likewise behavior only: a Lambda-backed custom resource created in the stack calls StartExportTask with the bucket resolved from a !Ref, the stack reaches CREATE_COMPLETE, and the Output resolving the bucket ARN equals arn:aws:s3:::<the bucket the stack created>.
Emulator: both checks end with `Check timed out after 60.0s` and NOT ONE of their assertions is evaluated — no Status, no error code and no message is produced. The budget is spent inside the checks' own provisioning polls: rds__s3.cli-rds-describe-export-tasks-status-poll waits for DescribeDBInstances DBInstanceStatus == 'available' (interval_s=30, timeout_s=1800), then for DescribeDBSnapshots Status == 'available' (interval_s=30, timeout_s=1200), then CLI-polls `aws rds describe-export-tasks --export-task-identifier <id>` for a terminal Status (interval_s=30, timeout_s=1800); rds__s3.deploy-cfn-rds-export-task-custom-resource-positive waits for DBInstanceStatus in {available, failed, incompatible-parameters} (interval_s=20, timeout_s=1200), then snapshot Status in {available, failed} (interval_s=20, timeout_s=1500), then deploys the stack and polls DescribeExportTasks for a terminal Status (interval_s=30, timeout_s=2400). Hypothesis: at least one of those statuses is not already settled on the first probe, so one single poll sleep exhausts the 60 s cap and the export legs are never entered.
Why: a client cannot use the RDS snapshot-export-to-S3 surface at all through either entry point. Polling `aws rds describe-export-tasks` never yields a progression from an intermediate Status to COMPLETE (and the emulator is never even shown to avoid reporting COMPLETE on the very first probe, which AWS does not do), and a CloudFormation stack whose custom resource fires StartExportTask hangs instead of completing — so the !Ref-resolved bucket ARN in the stack Output and the objects written under the task prefix can never be confirmed.
Fix: the RDS crate's resource state machines behind DescribeDBInstances, DescribeDBSnapshots and DescribeExportTasks, plus StartExportTask's own synchronous validation — the DB instance and the snapshot must read 'available' on the first read after creation, StartExportTask must answer its modeled refusals synchronously on the start call, and the export task must report a non-COMPLETE intermediate Status on the first DescribeExportTasks after start and then reach COMPLETE promptly with objects under the ExportTaskIdentifier prefix.
Traces: rds__s3.cli-rds-describe-export-tasks-status-poll, rds__s3.deploy-cfn-rds-export-task-custom-resource-positive (both in trace_ids).

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 3014/3407 checks passed (88.5%); 323 mismatched, 70 errored, 11 unloadable. rds__s3 reported 11 failures; nine are OWNED by open issues, leaving these two.

Both report exactly, with no assertion evaluated:
  #### [mismatch] rds__s3.cli-rds-describe-export-tasks-status-poll
  Error: Check timed out after 60.0s
  #### [mismatch] rds__s3.deploy-cfn-rds-export-task-custom-resource-positive
  Error: Check timed out after 60.0s

Blocking waits read from the check sources in the replay report:
  cli-rds-describe-export-tasks-status-poll:
    _poll_until(DescribeDBInstances(...)["DBInstances"][0]["DBInstanceStatus"] == 'available', timeout_s=1800.0, interval_s=30.0)
    _poll_until(DescribeDBSnapshots(...)["DBSnapshots"][0]["Status"] == 'available', timeout_s=1200.0, interval_s=20.0)
    assert `aws --output json rds describe-export-tasks --export-task-identifier <id>`["ExportTasks"][0]["Status"] != "COMPLETE" immediately after StartExportTask
    _poll_until(same CLI Status in ("COMPLETE","FAILED","CANCELED"), timeout_s=1800.0, interval_s=30.0), then ListObjectsV2(Bucket=<bucket>, Prefix="<export id>/") KeyCount > 0 at the instant COMPLETE is observed
  deploy-cfn-rds-export-task-custom-resource-positive:
    _poll_until(DBInstanceStatus in {available, failed, incompatible-parameters}, timeout_s=1200.0, interval_s=20.0)
    _poll_until(snapshot Status in {available, failed}, timeout_s=1500.0, interval_s=20.0)
    deploy stack (timeout 600 s) whose Lambda-backed custom resource calls StartExportTask(ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn, KmsKeyId)
    assert Output ResolvedS3Arn == "arn:aws:s3:::" + Output BucketName
    _poll_until(DescribeExportTasks(ExportTaskIdentifier=<id>)["ExportTasks"][0]["Status"] in {COMPLETE, FAILED, CANCELED}, timeout_s=2400.0, interval_s=30.0), then ListObjectsV2(Prefix=<export id>) KeyCount > 0

Expected (AWS): the first DescribeDBInstances after CreateDBInstance reads DBInstanceStatus 'available'; the first DescribeDBSnapshots after CreateDBSnapshot reads Status 'available'; the first DescribeExportTasks after StartExportTask reads a Status that is NOT 'COMPLETE'; the task then reaches Status 'COMPLETE' and, at that instant, the destination bucket already lists at least one object under the ExportTaskIdentifier prefix; the custom-resource stack reaches CREATE_COMPLETE and its bucket-ARN Output equals arn:aws:s3:::<created bucket>.
Actual (emulator): no Status, no HTTP status, no error code and no message are produced for either check — each run is killed at the 60 s per-check cap inside the provisioning polls. Instance, snapshot, export-task, stack and bucket identifiers are per-run values and are not part of the requirement.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the two rds__s3 check ids in trace_ids.
2. Isolate the stalled status: CreateDBSubnetGroup over the run's subnets, then CreateDBInstance(Engine=mysql, DBInstanceClass=db.t3.micro, AllocatedStorage=20, StorageType=gp2, BackupRetentionPeriod=1, PubliclyAccessible=false, DBSubnetGroupName=<that group>). Call DescribeDBInstances ONCE and read DBInstanceStatus — AWS's recording has it 'available' on that first read.
3. CreateDBSnapshot on that instance, then call DescribeDBSnapshots ONCE and read Status — it must be 'available' on that first read, and DBSnapshotArn must be returned.
4. KMS CreateKey, and IAM CreateRole trusted by export.rds.amazonaws.com with s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on the destination bucket plus kms:CreateGrant/DescribeKey/Decrypt/GenerateDataKey* on the key.
5. StartExportTask(ExportTaskIdentifier=<id>, SourceArn=<snapshot arn>, S3BucketName=<bucket>, IamRoleArn=<role>, KmsKeyId=<key>), then immediately run `aws --output json rds describe-export-tasks --export-task-identifier <id>` ONCE: Status must be present and must NOT be COMPLETE.
6. Keep polling that CLI call: Status must reach COMPLETE, and at the instant it does, ListObjectsV2(Bucket=<bucket>, Prefix="<id>/") must already report KeyCount > 0.
7. For the CloudFormation leg, deploy a stack containing the destination bucket, the export role, the KMS key and a Lambda-backed custom resource that calls StartExportTask with the bucket taken from a !Ref, plus an Output resolving the bucket ARN: the stack must reach CREATE_COMPLETE, the Output must equal arn:aws:s3:::<the bucket the stack created>, and DescribeExportTasks on the triggered task must reach COMPLETE with objects under the task-identifier prefix.
Against the emulator both runs are killed at the 60 s per-check cap before step 5 resolves.
