Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 5ccd4fcfcd3ee58c4e64a98d7b940ad659ab5434

# CloudFormation-staged RDS export workbench never converges: the snapshot/stack the export check waits on stays non-terminal

> _Note: this issue was identified against the code base at commit `5ccd4fcfcd3ee58c4e64a98d7b940ad659ab5434`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: the setup chain this negative StartExportTask check depends on (a CloudFormation stack with an AWS::RDS::DBInstance, then CreateDBSnapshot, then DescribeDBSnapshots polled for "available") never reaches a terminal state, so the check's process is killed at the suite's 60-second budget and the StartExportTask refusal is never exercised.

AWS: recorded behavior only. The recording deploys the stack (DescribeStacks reaching CREATE_COMPLETE), calls CreateDBSnapshot on the deployed instance, polls DescribeDBSnapshots until Status == "available" (bounded 900s poll), and only then calls StartExportTask against a bucket that does not exist, which AWS refuses synchronously with error code InvalidS3BucketFault and the message `The S3 bucket <bucketName> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.` — fixed text "The S3 bucket " / " isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." with the bucket name taken from the request's S3BucketName — and which creates no export task (DescribeExportTasks for that identifier finds nothing).

Emulator: the replay reports only "the check timed out: its process outlived its 60s budget and was killed". No StartExportTask response was graded at all: the run never got past the staged setup, so either DescribeStacks never reports a terminal StackStatus for the RDS-bearing stack or DescribeDBSnapshots never reports Status "available" for the manual snapshot. Every wait in the check is a bounded poll with its own message, so a converging system returns from them instead of consuming the clock. Hypothesis: the snapshot state machine leaves the snapshot in "creating" (or the stack in CREATE_IN_PROGRESS) indefinitely.

Why: any client that creates a DB snapshot and waits for it — every SDK waiter (DBSnapshotAvailable), every backup-then-export pipeline, every CloudFormation deployment of an RDS instance — hangs instead of progressing, and the downstream export refusal can never be reached or observed.

Fix: the snapshot/instance state progression in the rds service (CreateDBSnapshot and the Status its DescribeDBSnapshots reports, plus the resource-completion signalling for AWS::RDS::DBInstance in the CloudFormation provisioner) so the staged workbench reaches a terminal state. This issue is distinct from the open `20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md` (which owns the RDS snapshot-export-to-S3 checks): this check's replay key belongs to no filed issue and its failure is the setup chain never settling, not the export behavior itself.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.
Expected: the staged setup converges — DescribeStacks reaches CREATE_COMPLETE, CreateDBSnapshot's snapshot reaches Status "available" — and then StartExportTask against a non-existent bucket is refused with code InvalidS3BucketFault and message "The S3 bucket <nonexistent bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.", leaving no export task.
Actual: "Error: the check timed out: its process outlived its 60s budget and was killed" — no status, error code or body was produced; nothing after the setup poll ran.
The 60s value is the suite's per-check budget, not an AWS requirement; the requirement is that the stack and the manual snapshot reach a terminal state at all.

## Steps to Reproduce
1. CreateStack with a template containing an AWS::S3::Bucket, an AWS::IAM::Role trusted by export.rds.amazonaws.com and an AWS::RDS::DBInstance, then poll DescribeStacks for a terminal StackStatus.
2. Call CreateDBSnapshot(DBSnapshotIdentifier=<id>, DBInstanceIdentifier=<the deployed instance>).
3. Poll DescribeDBSnapshots(DBSnapshotIdentifier=<id>) for Status in {available, failed, error}: it never leaves the non-terminal state.
4. Because step 3 never returns, the intended call — StartExportTask(ExportTaskIdentifier=..., SourceArn=<snapshot arn>, S3BucketName=<a bucket that does not exist>, IamRoleArn=..., KmsKeyId=...) expecting InvalidS3BucketFault with the exact message and no export task created — is never reached.
