Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 67584d23ccbaf776d4479880791ef9cc09c98009

# rds__s3: a CloudFormation stack holding an AWS::RDS::DBInstance plus its export role/bucket/KMS key never settles, so StartExportTask against a missing bucket is never reached

> _Note: this issue was identified against the code base at commit `67584d23ccbaf776d4479880791ef9cc09c98009`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CreateStack is accepted for a template containing an AWS::RDS::DBInstance alongside an AWS::S3::Bucket, an AWS::IAM::Role trusted by export.rds.amazonaws.com and an AWS::KMS::Key, but the stack never reaches a terminal status; the check is still polling for CREATE_COMPLETE when its process is killed, so the RDS refusal it exists to assert is never exercised. Failing check: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

Note: this is the same root cause as open issue 20261219T205745Z-rds-s3-cloudformation-rds-stacks-containing-rds-resources-never-settle.md, which lists this check in its Issue-Trace-Ids but whose replay key is bound to the sibling check rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative; this failure was not reported as owned, so it is filed here against that same component and the two should be closed together.

AWS: recorded behavior only for the settling itself — CreateStack followed by a DescribeStacks poll reaches a terminal status (CREATE_COMPLETE, or CREATE_FAILED/ROLLBACK_COMPLETE) and publishes the template's Outputs (the export role ARN, the KMS key ARN, the good bucket name and the DB instance identifier). The recording then asserts the modeled RDS refusal: StartExportTask naming an S3 bucket that does not exist is refused with InvalidS3BucketFault and creates no export task. None of that is reachable while the stack is non-terminal.

Emulator: the stack never settles. The check is killed with "the check timed out: its process outlived its 60s budget and was killed" while still polling DescribeStacks, so no stack output and no RDS assertion is ever reached.

Why: a client cannot provision any RDS resource through CloudFormation — CreateStack is accepted and then hangs in a non-terminal state, so every dependent output and every downstream call (StartExportTask, DescribeDBInstances on the stack's instance, the stack delete) is unreachable and the deploy cannot be waited on at all.

Fix: CloudFormation resource provisioning for the RDS resource types (AWS::RDS::DBInstance and the S3/IAM/KMS resources deployed with it) — the stack must advance each resource to a terminal state, settle the stack status, and publish its Outputs.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected: CreateStack(TemplateBody=<GoodBucket + ExportRole + ExportKmsKey + DB instance>) reaches a terminal StackStatus and publishes its Outputs, after which StartExportTask pointed at a non-existent bucket is refused with error code InvalidS3BucketFault and no export task is created.
Actual: "Error: the check timed out: its process outlived its 60s budget and was killed" — the stack was still non-terminal when the poll was killed; no stack output and no StartExportTask response was ever observed.

## Steps to Reproduce
1. CreateStack with a template containing an AWS::S3::Bucket, an AWS::IAM::Role whose AssumeRolePolicyDocument trusts export.rds.amazonaws.com with an export-s3-access inline policy, an AWS::KMS::Key, and an AWS::RDS::DBInstance.
2. Poll DescribeStacks(StackName=<stack id>) for a terminal StackStatus — it never becomes terminal.
3. The dependent step (StartExportTask against a bucket name that was never created, expecting InvalidS3BucketFault) is never reached.
