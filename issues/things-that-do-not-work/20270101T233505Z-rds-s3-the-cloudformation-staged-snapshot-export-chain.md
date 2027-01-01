Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 878a4a21d7132b0448756bafb21eb0446e917557

# rds__s3: the CloudFormation-staged snapshot-export chain never settles — cfn-deploy-rds-s3-export-bucket-missing-negative is killed at the per-check cap with no assertion graded

> _Note: this issue was identified against the code base at commit `878a4a21d7132b0448756bafb21eb0446e917557`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
One net-new root cause, grounded in one failing check that the replay reported neither ALREADY FILED nor OWNED by an open issue.

Cause 1 of 1: the CloudFormation-staged provision-then-snapshot-then-export sequence never reaches a terminal state inside the per-check budget, so neither StartExportTask's InvalidS3BucketFault refusal for a nonexistent bucket nor the accepted export to the stack's own bucket is observable.
AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) models StartExportTask -> ExportTask{Status, PercentProgress, FailureCause, ...} with errors including InvalidS3BucketFault (errorKind client, httpError 400, awsQueryError code InvalidS3BucketFault), IamRoleNotFoundFault (404), IamRoleMissingPermissionsFault (400), KMSKeyNotAccessibleFault (400), DBSnapshotNotFoundFault (404); DescribeExportTasks returns ExportTasks and errors ExportTaskNotFoundFault (404); CancelExportTask is the task's teardown. The bucket refusal is answered SYNCHRONOUSLY on the StartExportTask call, with Error.Code 'InvalidS3BucketFault' and Error.Message 'The S3 bucket <bucket name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.' — fixed text 'The S3 bucket ' and " isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.", with the bucket name taken from the request — and the refused call creates NO task (DescribeExportTasks for that ExportTaskIdentifier lists nothing). The surrounding reads are recorded behavior: a CreateStack of the check's template (an AWS::S3::Bucket, an AWS::IAM::Role trusted by export.rds.amazonaws.com with the S3 export actions, an AWS::KMS::Key granting that role kms:CreateGrant/kms:DescribeKey, and a postgres db.t3.micro AWS::RDS::DBInstance) reaches CREATE_COMPLETE and publishes its Outputs, and the manual CreateDBSnapshot taken from that instance leaves 'creating' for 'available' promptly, so a caller's terminal-state probes resolve quickly. The identical export pointed at the stack's real bucket is ACCEPTED and leaves Status 'STARTING' without reaching FAILED.
Emulator: the check's process outlived its 60 s budget and was killed — NOT ONE assertion was evaluated. The budget is spent in the check's own terminal-state polls, which precede the export: the CloudFormation stack-status poll (interval 5 s) and then the snapshot-status poll for Status in {available, failed, error} (interval 10 s). Hypothesis: the staged stack and/or the manual snapshot is not already terminal on the first probe, so a couple of sleeps exhaust the cap and the StartExportTask leg is never entered at all.
Why: the CloudFormation-staged route onto the RDS snapshot-export surface is unusable and ungradeable. A client following the documented deploy-then-snapshot-then-export sequence hangs in a poll rather than receiving either the modeled InvalidS3BucketFault refusal (with the effect absent: no task created) or an accepted export, and the positive control against the real bucket cannot be confirmed either.
Fix: whichever state machine stalls first — the CloudFormation stack-status progression for this resource set and the RDS DB-instance/DB-snapshot status progression behind DescribeDBInstances/DescribeDBSnapshots (both must be terminal on the first read after creation) — together with StartExportTask's synchronous bucket validation in the rds crate.
Not already covered: open issue 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md carries the eight NON-CloudFormation export checks and 20261219T011455Z-rds-s3-startexporttask-against-a-bucket-the-export--r4.md carries rds__s3.rds-export-task-wrong-bucket-negative; neither carries this CloudFormation-staged check's replay key, so both could close while this scenario is still killed at the cap.
Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative, verdict mismatch:
  Error: the check timed out: its process outlived its 60s budget and was killed
No assertion was reached: no status, no error code and no message were produced.

Blocking waits read from the check source, in the order they run before StartExportTask:
  _poll_until(DescribeStacks(StackName=<stack>)["Stacks"][0]["StackStatus"] in {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED}, timeout_s=1800, interval_s=5)
  CreateDBSnapshot(DBSnapshotIdentifier=<snap>, DBInstanceIdentifier=<stack's DbInstanceId>)
  _poll_until(DescribeDBSnapshots(DBSnapshotIdentifier=<snap>)["DBSnapshots"][0]["Status"] in {available, failed, error}, timeout_s=900, interval_s=10)

Expected (AWS), once those resolve:
  StartExportTask(ExportTaskIdentifier=<bad id>, SourceArn=<snapshot arn>, S3BucketName=<a bucket that does not exist>, IamRoleArn=<stack's ExportRoleArn>, KmsKeyId=<stack's ExportKmsKeyArn>) -> Error.Code 'InvalidS3BucketFault', Error.Message "The S3 bucket <that bucket name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." (HTTP 400), and DescribeExportTasks(ExportTaskIdentifier=<bad id>) lists no task;
  the same call with S3BucketName=<the stack's GoodBucketName> is accepted, and DescribeExportTasks shows it leaving Status 'STARTING' without FAILED.
Actual (emulator): none of it is reached; the run is killed at the 60 s cap inside the stack/snapshot polls. Stack, role, bucket, instance, snapshot and task identifiers are per-run values ('sim2real-xsvc-...'), not part of the requirement.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1 (or just rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative).
2. CreateStack with CAPABILITY_IAM/CAPABILITY_NAMED_IAM over a template holding an AWS::S3::Bucket, an AWS::IAM::Role trusted by export.rds.amazonaws.com with s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on that bucket, an AWS::KMS::Key whose policy grants that role kms:CreateGrant and kms:DescribeKey, and an AWS::RDS::DBInstance (Engine postgres, db.t3.micro, AllocatedStorage 20, BackupRetentionPeriod 0, PubliclyAccessible false). Call DescribeStacks ONCE and read StackStatus — AWS's recording has the stack terminal (CREATE_COMPLETE) with its Outputs published when the caller's first probe lands.
3. CreateDBSnapshot on the stack's DB instance, then call DescribeDBSnapshots ONCE and read Status — it must reach 'available' promptly rather than sitting in 'creating' across polls.
4. StartExportTask with a bucket name that does not exist, the stack's ExportRoleArn and ExportKmsKeyArn — expect HTTP 400 InvalidS3BucketFault with "The S3 bucket <name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." synchronously, and DescribeExportTasks(ExportTaskIdentifier=<that id>) listing no task.
5. Repeat step 4 against the stack's own bucket — it must be accepted and leave Status 'STARTING' without FAILED.
Against the emulator the process is killed at the 60 s per-check cap before step 4 is ever attempted.
