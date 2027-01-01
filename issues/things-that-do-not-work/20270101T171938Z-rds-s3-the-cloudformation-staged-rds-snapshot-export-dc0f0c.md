Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 63f1fe8684441aa67e6d292985d4991bfa8c9bc3

# rds__s3: the CloudFormation-staged RDS snapshot-export estate never settles, so StartExportTask's missing-destination-bucket refusal is never reached (check killed at its 60 s budget)

> _Note: this issue was identified against the code base at commit `63f1fe8684441aa67e6d292985d4991bfa8c9bc3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
One root cause, grounded in the failing check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative. The suite did not mark this check as covered by any open issue, so its current replay key is unowned; several open issues describe the same symptom without carrying it — most recently 20270101T095817Z-rds-s3-the-cloudformation-staged-rds-export-estate.md and 20270101T074429Z-rds-s3-the-cloudformation-staged-rds-snapshot-export-291bf2.md, and the broader 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md (which owns the other nine export checks in this suite run). This filing re-grounds the cause on the failing key rather than describing a new defect.

Cause 1 of 1: the CloudFormation stack that stages the export estate (an AWS::S3::Bucket, an AWS::IAM::Role trusting export.rds.amazonaws.com with the s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation grants, and an AWS::RDS::DBInstance) never reaches a terminal stack status and the DB instance never becomes usable, so the negative arm the check exists to grade — StartExportTask naming a destination bucket that does not exist must be refused — is never reached. The check's process outlived its 60 s budget and was killed.
Failing check: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
AWS: Smithy (the rds model): StartExportTask declares InvalidS3BucketFault among its errors, which is what AWS answers when S3Bucket names a bucket RDS cannot write the export to; the happy path requires the DB instance to be available and a snapshot to exist first. The check grades exactly that refusal against an otherwise-valid export role and snapshot, so the stack must converge (CREATE_COMPLETE, DB instance available) before the refusal can be observed.
Emulator: nothing settles inside the budget. The process was killed while still waiting on the staged estate, so no StartExportTask response — neither the expected refusal nor a wrong one — was ever produced, and the error code, status and message the check compares are ungraded.
Why: a client cannot provision an RDS export estate through CloudFormation at all: the stack it waits on never finishes, so every downstream call (CreateDBSnapshot, StartExportTask, DescribeExportTasks) is unreachable, and a negative test for a bad destination bucket can never be run. Callers block indefinitely rather than receiving a resource that either converges or fails.
Fix: the stack/DB-instance lifecycle progression behind this estate — the CloudFormation handler's resource provisioning for AWS::RDS::DBInstance (and the rds crate's DB-instance state machine it drives) must advance the instance to 'available' and the stack to a terminal CREATE_COMPLETE/ROLLBACK_COMPLETE, so StartExportTask can then be reached and answer InvalidS3BucketFault for a destination bucket that does not exist.
Traces: the failing check id above.

## Evidence
Failing check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative (verdict: mismatch).

  Error: the check timed out: its process outlived its 60s budget and was killed

The check deploys one template holding GoodBucket (AWS::S3::Bucket), ExportRole (AWS::IAM::Role trusting export.rds.amazonaws.com with s3:PutObject*, s3:GetObject*, s3:ListBucket, s3:DeleteObject*, s3:GetBucketLocation on the bucket) and a DB instance, then waits for the stack and the instance before taking a snapshot and calling StartExportTask with a destination bucket that was never created.

Expected (AWS): the stack reaches CREATE_COMPLETE, the DB instance reaches 'available', CreateDBSnapshot succeeds, and StartExportTask against the nonexistent bucket is refused with the modeled InvalidS3BucketFault (HTTP 400) — fixed text per AWS's wording for that error class, with the bucket name taken from the request.
Actual (emulator): no terminal stack status and no usable DB instance inside the budget; the process was killed before any StartExportTask was issued, so the refusal's status, error code and message are never produced. The stack name, bucket names and DB identifier in this run are generated per run and are not part of the requirement.

## Steps to Reproduce
1. cloudformation.CreateStack with a template declaring: AWS::S3::Bucket (GoodBucketName), AWS::IAM::Role trusting export.rds.amazonaws.com with s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on that bucket and its objects, and an AWS::RDS::DBInstance (DbInstanceId, MasterUserPassword).
2. Wait for the stack to reach a terminal status and the DB instance to report 'available' -> neither happens; the waiter runs until the caller gives up (here, the check's 60 s budget).
3. (Unreached) rds.CreateDBSnapshot on the instance; wait for it to become available.
4. (Unreached) rds.StartExportTask(ExportTaskIdentifier=..., SourceArn=<snapshot arn>, S3BucketName=<a bucket that was never created>, IamRoleArn=<ExportRole arn>, KmsKeyId=...).
Expected at step 4: HTTP 400 with the modeled InvalidS3BucketFault naming the missing destination bucket. Observed: the scenario never gets there.
