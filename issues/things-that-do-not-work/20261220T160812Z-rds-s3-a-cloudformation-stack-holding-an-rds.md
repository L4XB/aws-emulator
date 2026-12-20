Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 9706bc1c0be782a4d5f2c799d134af894c6a3151

# rds__s3: a CloudFormation stack holding an RDS DB instance plus its S3 export role/bucket/KMS key never settles, so the StartExportTask missing-bucket refusal is never reached

> _Note: this issue was identified against the code base at commit `9706bc1c0be782a4d5f2c799d134af894c6a3151`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CreateStack is accepted for a template containing an AWS::RDS::DBInstance alongside the export role, bucket and KMS key, but the stack never reaches a terminal status, so the deploy helper polls until the check's process is killed and no RDS assertion is ever made. Failing check: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

Note: this failure is the same root cause described by the OPEN issue 20261219T205745Z-rds-s3-cloudformation-rds-stacks-containing-rds-resources-never-settle.md, which even lists this check id in its Issue-Trace-Ids; the replay report did not mark this check as OWNED (its replay key matched only the sibling check rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative), so it is filed here rather than dropped. A fixer closing that issue should re-replay this check too.

AWS: recorded behavior only for the stack lifecycle — CloudFormation's resource contract is not in a Smithy model. The recording shows CreateStack settling at CREATE_COMPLETE and publishing its Outputs (the export role ARN, the KMS key ARN, the provisioned bucket name and the DB instance identifier); the check then exercises the modeled RDS behaviour it is about: StartExportTask against a bucket that does not exist is refused synchronously with the modeled error InvalidS3BucketFault (Smithy: rds StartExportTask errors include InvalidS3BucketFault) and creates no export task, while the identical export pointed at the bucket provisioned in the same stack is accepted and leaves STARTING. The error code and the "no task created" consequence are the requirement; the bucket, role, key and task identifiers are per-run values.

Emulator: the check is killed — "Error: the check timed out: its process outlived its 60s budget and was killed" — inside _deploy_cfn's poll for a terminal stack status (CREATE_COMPLETE / CREATE_FAILED / ROLLBACK_COMPLETE / ROLLBACK_FAILED, interval 5 s, budget 300 s). The stack therefore sat in a non-terminal status for the entire run: no Outputs were published and neither the negative StartExportTask nor its positive control was ever issued.

Why: a client cannot deploy any RDS resource through CloudFormation — CreateStack is accepted and then hangs, so every dependent output (role ARN, KMS key ARN, bucket name, DB identifier) and every downstream RDS call is unreachable, and the stack can only be abandoned via DeleteStack.

Fix: the CloudFormation resource provisioning for the RDS resource types in these templates (AWS::RDS::DBInstance and the IAM role, S3 bucket and KMS key provisioned alongside it) — the stack must reach a terminal status and publish its Outputs.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected: DescribeStacks reports a terminal CREATE_COMPLETE and the stack's Outputs carry ExportRoleArn, ExportKmsKeyArn, GoodBucketName and DbInstanceId; StartExportTask(S3BucketName=<nonexistent bucket>) is then refused with error code InvalidS3BucketFault and DescribeExportTasks shows no task with that identifier; the same export against the stack's own bucket is accepted and leaves STARTING.
Actual: "Error: the check timed out: its process outlived its 60s budget and was killed" — the process died inside _deploy_cfn's DescribeStacks poll for a terminal status, so the stack never settled, no Outputs were read and no StartExportTask call was made.

## Steps to Reproduce
1. CreateStack (Capabilities CAPABILITY_IAM, CAPABILITY_NAMED_IAM) with a template containing an AWS::RDS::DBInstance plus the IAM export role, an S3 bucket and a KMS key, and Outputs for the role ARN, key ARN, bucket name and DB instance identifier.
2. Poll DescribeStacks(StackName=<name>) every 5 s for a terminal status: the stack never reaches CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE or ROLLBACK_FAILED and the caller is still polling when its budget expires.
3. Because no Outputs are published, the intended StartExportTask against a nonexistent bucket (expected refusal InvalidS3BucketFault, no task created) and its positive control against the stack's bucket can never be issued.
