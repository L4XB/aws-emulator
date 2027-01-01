Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 42da9ee559e36b7d1dbefba66900ea136eae401a

# rds__s3: the CloudFormation-staged snapshot-export-to-S3 leg never settles, so StartExportTask's InvalidS3BucketFault refusal and its positive control are never graded (check killed at its 60 s budget)

> _Note: this issue was identified against the code base at commit `42da9ee559e36b7d1dbefba66900ea136eae401a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
One root cause, grounded in the one rds__s3 failing check that the replay marked neither ALREADY FILED nor OWNED by an open issue, so its current replay key is unowned.

Why this is filed even though a similar issue is open: 20270101T074429Z-rds-s3-the-cloudformation-staged-rds-snapshot-export-291bf2.md describes the same symptom, and the ten sibling export failures in this service are OWNED by 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md, 20261219T011455Z-rds-s3-startexporttask-against-a-bucket-the-export--r4.md and 20261229T191021Z-rds-s3-2-causes-the-cloudformation-staged-aurora.md. The replay did NOT report this check as OWNED by any of them, so all of them could be closed without this check ever being re-replayed. This filing re-grounds the cause on the failing key; it does not claim a new defect class. This leg differs from the ten siblings in that the snapshot source is provisioned by a CloudFormation stack (AWS::S3::Bucket + AWS::IAM::Role + AWS::KMS::Key + AWS::RDS::DBInstance) instead of by direct RDS/IAM/KMS calls, so it exercises the CFN provisioning path into StartExportTask as well.

Cause 1 of 1: the CFN-provision -> CreateDBSnapshot -> StartExportTask sequence never reaches a terminal state inside the per-check budget, so NEITHER StartExportTask's modeled synchronous refusal for a bucket that does not exist NOR the accepted export to the stack's own bucket is ever observable.
Failing check: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) models StartExportTask(ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn, KmsKeyId all @required) -> ExportTask{Status, PercentProgress, TaskStartTime, TaskEndTime, FailureCause, …} with errors InvalidS3BucketFault (awsQueryError InvalidS3BucketFault, httpError 400), DBSnapshotNotFoundFault (404), IamRoleNotFoundFault (404), IamRoleMissingPermissionsFault (400), KMSKeyNotAccessibleFault (400), ExportTaskAlreadyExistsFault (400), InvalidExportOnlyFault (400) and InvalidExportSourceStateFault (400); DescribeExportTasks -> ExportTasks with ExportTaskNotFoundFault (404); CreateDBSnapshot -> DBSnapshot and DescribeDBSnapshots -> DBSnapshots{Status}. Every one of those refusals is answered ON the StartExportTask call, not after a wait. Recorded behavior for the surrounding reads: the stack converges to CREATE_COMPLETE and publishes its Outputs, DescribeDBSnapshots reports the manual snapshot Status 'available' promptly after CreateDBSnapshot, and the nonexistent-bucket leg is refused with HTTP 400, Code InvalidS3BucketFault and Message "The S3 bucket <bucket name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — the fixed text being "The S3 bucket " and " isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.", with the bucket name taken verbatim from the request's S3BucketName; no export task by the rejected identifier appears in DescribeExportTasks afterwards, and the identical export against the stack's real bucket is accepted and leaves Status STARTING without becoming FAILED.
Emulator: the replay verdict is only "the check timed out: its process outlived its 60s budget and was killed" and NOT ONE assertion is evaluated — no status, no error code and no message is produced for either the negative or the positive leg. The budget is spent inside the check's own terminal-state polls: the CFN stack poll (StackStatus in CREATE_COMPLETE/CREATE_FAILED/ROLLBACK_COMPLETE/ROLLBACK_FAILED, interval 5 s), then the snapshot poll (Status in available/failed/error, interval 10 s), then the export-task poll (Status != STARTING, interval 15 s). Hypothesis: at least one of those states is not terminal on the first probe, so the sleeps exhaust the 60 s cap before StartExportTask's refusal is ever requested.
Why: a client that provisions its export bucket, export role and KMS key with CloudFormation and then drives StartExportTask gets no answer at all — it hangs in a poll instead of receiving either an accepted export task or the modeled InvalidS3BucketFault refusal. Both the negative class (an export to a bucket that does not exist must be refused synchronously and must create no task) and the positive control (the identical export against a bucket created in the same stack must be accepted and must not FAIL) are unusable.
Fix: the RDS crate's export-task and snapshot state machines plus StartExportTask's own validation, and the CloudFormation resource handlers that provision AWS::RDS::DBInstance / AWS::S3::Bucket / AWS::IAM::Role / AWS::KMS::Key — the stack must reach CREATE_COMPLETE, DescribeDBSnapshots must report 'available' promptly after CreateDBSnapshot, StartExportTask must answer its modeled refusals synchronously on the start call, and an accepted export task must leave STARTING promptly.
Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 3614/4035 checks passed (89.6%); 358 mismatched, 63 errored. rds__s3 reported 11 failures; ten are OWNED by open issues, leaving this one unowned.

Reported verdict:
  #### [mismatch] rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
  Error: the check timed out: its process outlived its 60s budget and was killed
No assertion was evaluated.

Blocking waits read from the check source:
  _poll_until(cfn.describe_stacks(StackName=<stack>)["Stacks"][0]["StackStatus"] in {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED}, timeout_s=1800, interval_s=5)
  _poll_until(rds.describe_db_snapshots(DBSnapshotIdentifier=<snap>)["DBSnapshots"][0]["Status"] in {available, failed, error}, timeout_s=900, interval_s=10)
  _poll_until(rds.describe_export_tasks(ExportTaskIdentifier=<good task>)["ExportTasks"][0]["Status"] != "STARTING", timeout_s=1800, interval_s=15)

Expected (AWS): StartExportTask(ExportTaskIdentifier=<id>, SourceArn=<snapshot arn>, S3BucketName=<a bucket that does not exist>, IamRoleArn=<stack's export role arn>, KmsKeyId=<stack's key arn>) is refused with HTTP 400, Code "InvalidS3BucketFault" and Message "The S3 bucket <that bucket name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist."; DescribeExportTasks(ExportTaskIdentifier=<that id>) then lists no such task; and the identical call with S3BucketName set to the bucket created by the same stack is accepted and leaves STARTING with a Status other than FAILED.
Actual (emulator): no status, no error code and no message at all — the process is killed at the 60 s cap while still polling, so neither leg is graded.

Stack names, role and key ARNs, bucket names, the instance, snapshot and task identifiers and the generated master password in this run are per-run values, not requirements; the requirement is the status, the error code and the message template above.

## Steps to Reproduce
1. CreateStack with a template declaring AWS::S3::Bucket (BucketName), an AWS::IAM::Role trusted by export.rds.amazonaws.com with s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on that bucket, an AWS::KMS::Key granting that role kms:CreateGrant and kms:DescribeKey, and AWS::RDS::DBInstance, with Outputs for the role ARN, key ARN, bucket name and instance id; Capabilities CAPABILITY_IAM, CAPABILITY_NAMED_IAM.
2. Poll DescribeStacks and read StackStatus — it must converge promptly to CREATE_COMPLETE and expose the four Outputs.
3. CreateDBSnapshot on the stack's instance, then DescribeDBSnapshots and read Status — it must reach 'available' promptly, with DBSnapshotArn set.
4. StartExportTask with that snapshot ARN, the stack's role ARN and key ARN, and an S3BucketName that does not exist — expect HTTP 400, Code InvalidS3BucketFault and Message "The S3 bucket <name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." synchronously on this call.
5. DescribeExportTasks(ExportTaskIdentifier=<the rejected id>) — no task with that identifier may exist.
6. Repeat step 4 with S3BucketName set to the bucket created in the stack — the call must be accepted and the task must leave STARTING without Status FAILED.
Against the emulator the run is killed at the 60 s per-check cap before step 4 ever resolves.
7. Re-replay simparity-behavioral-aws-v1 check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative to confirm the fix.
