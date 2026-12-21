Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: e6192a6579e14e96aeca802cba53db5ab518e80c

# rds__s3: a CloudFormation stack holding an AWS::RDS::DBInstance plus its export role/bucket/KMS key never settles, so StartExportTask's InvalidS3BucketFault for a missing bucket is never reached

> _Note: this issue was identified against the code base at commit `e6192a6579e14e96aeca802cba53db5ab518e80c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: a CloudFormation stack that declares an AWS::RDS::DBInstance together with the S3 bucket, IAM export role and KMS key an RDS snapshot export needs never reaches a terminal stack status, so the whole snapshot-export negative scenario — StartExportTask against a nonexistent bucket — reaches no verdict. Failing check id: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

NOTE: open issues already describe this same check and symptom (most recently 20261221T005927Z-rds-s3-a-cloudformation-stack-declaring-an-rds.md, 20261220T212033Z-rds-s3-a-cloudformation-stack-holding-an-aws.md, 20261220T160812Z-rds-s3-a-cloudformation-stack-holding-an-rds.md, and the cross-cutting 20261219T205745Z-rds-s3-cloudformation-rds-stacks-containing-rds-resources-never-settle.md). The replay report bound this check to none of them (it is marked neither ALREADY FILED nor OWNED), so it is filed here with its replay key; a fixer should dedupe against those files rather than treat it as a new symptom.

AWS: a CreateStack whose template holds AWS::S3::Bucket, AWS::IAM::Role (trusting export.rds.amazonaws.com), AWS::KMS::Key and AWS::RDS::DBInstance settles at CREATE_COMPLETE and publishes its Outputs; DescribeStacks reports a terminal status. With a snapshot of that instance in hand, StartExportTask naming a bucket that does not exist is refused SYNCHRONOUSLY — Smithy: StartExportTask error InvalidS3BucketFault, errorKind client, httpError 400, awsQueryError code InvalidS3BucketFault / 400 — with the message "The S3 bucket <S3BucketName> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." Fixed text: "The S3 bucket ", " isn't valid. Either it isn't located in the current AWS Region or it doesn't exist."; the only variable part is the S3BucketName taken from the request. The refused call creates no export task (DescribeExportTasks does not know the identifier), while the identical call pointed at the bucket the stack really created is accepted and leaves STARTING without reaching FAILED.

Emulator: the stack never settles. The check polls DescribeStacks every 5 s for a status in {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED} and the status never becomes terminal; the check process was killed at the suite's 60 s budget — "the check timed out: its process outlived its 60s budget and was killed". Because the deploy never completes, StartExportTask is never called at all: the InvalidS3BucketFault code, its 400 status and its message, the absence of a phantom export task, and the positive control against the real bucket are all ungraded.

Why: a client cannot provision RDS through CloudFormation at all — CreateStack never finishes and DescribeStacks never reports a terminal status, so every stack-driven RDS workflow (and anything that waits on its Outputs) hangs. Downstream, the snapshot-export refusal contract is unverifiable: a caller that mistypes a bucket name cannot learn whether it will get InvalidS3BucketFault/400 or a phantom export task.

Fix: the CloudFormation resource provisioner for AWS::RDS::DBInstance (its create must drive the DB instance to an available state and the stack to a terminal status), and, once the stack settles, the StartExportTask handler's bucket-existence validation and its InvalidS3BucketFault refusal in the rds service crate.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative (killed at its 60 s budget with no verdict).

## Evidence
Expected (AWS): DescribeStacks reaches CREATE_COMPLETE for the template's bucket + export role + KMS key + DB instance; then StartExportTask with S3BucketName set to a nonexistent bucket is refused synchronously with HTTP 400, Error.Code "InvalidS3BucketFault" and Error.Message "The S3 bucket <nonexistent bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist."; DescribeExportTasks does not know the refused ExportTaskIdentifier; the same export against the stack's real bucket is accepted and does not end FAILED.

Actual (emulator): the stack status never becomes terminal. The 5 s DescribeStacks poll never satisfied {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED} and the harness killed the check: "Error: the check timed out: its process outlived its 60s budget and was killed". StartExportTask was never issued, so no refusal code, status or message was produced.

## Steps to Reproduce
1. CreateStack with a template declaring AWS::S3::Bucket, AWS::IAM::Role trusting export.rds.amazonaws.com with s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on that bucket, AWS::KMS::Key, and AWS::RDS::DBInstance.
2. Poll DescribeStacks every 5 s for a terminal StackStatus — it never arrives; the stack stays non-terminal until the check's 60 s budget is exhausted.
3. (Never reached) Take a DB snapshot of the instance, then call StartExportTask with S3BucketName set to a bucket that does not exist and assert HTTP 400 / InvalidS3BucketFault with the message "The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.", that DescribeExportTasks does not know the identifier, and that the same export against the stack's real bucket is accepted.
