Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: e94056a0c4e7bdc41fb7c8ba1b3eed26bea6b30c

# rds__s3: a CloudFormation stack declaring an RDS snapshot-export role and bucket never settles, so the missing-export-bucket negative reaches no verdict

> _Note: this issue was identified against the code base at commit `e94056a0c4e7bdc41fb7c8ba1b3eed26bea6b30c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: the CloudFormation deployment that sets up an RDS snapshot export (bucket, export role and DB instance) never reaches a terminal stack status, so the missing-bucket refusal is never exercised.
  AWS: recorded behavior only (stack settling time is not expressed in the CloudFormation or RDS models). The recording shows CreateStack for a template declaring an AWS::S3::Bucket, an AWS::IAM::Role trusted by export.rds.amazonaws.com with an export-s3-access policy, and an RDS DB instance; the stack reaches CREATE_COMPLETE, after which StartExportTask against a bucket that does NOT exist is refused while the export to the declared bucket is accepted.
  Emulator: the check never completes — `the check timed out: its process outlived its 60s budget and was killed`. The stack never settles, so neither the positive (export into the stack-created bucket) nor the negative (export into a bucket that does not exist is refused) is ever reached, and no status, code or message for the refusal can be observed.
  Why: a client deploying RDS export infrastructure by CloudFormation polls DescribeStacks forever; it never learns whether the role and bucket were created, and it never sees how an export to a missing bucket is refused, so error handling for that case cannot be written or tested.
  Fix: the CloudFormation stack-execution path for RDS resources (resource provisioning and status advancement) plus the RDS StartExportTask destination-bucket validation that the settled stack is supposed to exercise. The open issue 20261219T205745Z-rds-s3-cloudformation-rds-stacks-containing-rds-resources-never-settle.md covers the sibling cfn-deploy-rds-cluster-missing-iam-trust-negative check and does not carry this check's replay key.
  Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative

## Evidence
Check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
  expected: CreateStack for the template (AWS::S3::Bucket + AWS::IAM::Role trusting export.rds.amazonaws.com with an export-s3-access policy + a DB instance) reaches CREATE_COMPLETE, after which an export to a nonexistent bucket is refused and an export to the declared bucket is accepted.
  actual:   Error: the check timed out: its process outlived its 60s budget and was killed — the stack never settled and the export refusal was never observed.

## Steps to Reproduce
1. CreateStack with a template declaring an AWS::S3::Bucket, an AWS::IAM::Role whose trust policy names export.rds.amazonaws.com with an export-s3-access inline policy, and an RDS DB instance.
2. Poll DescribeStacks for a terminal stack status — it never arrives.
3. (Unreached) Snapshot the instance and StartExportTask with S3BucketName set to a bucket that does not exist, then with the stack-created bucket, and compare the refusal and the acceptance.
