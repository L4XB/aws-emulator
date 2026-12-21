Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: ef59846ac0efd4b2586d9bbf191792ee08b20353

## Fix record

- Cause 1 of 1: DECLINED — the reported behaviour is not this emulator's. Measured against the
  ASSEMBLED emulator (`aws_emulator_router::build_router`, every service on one engine):
  `CreateStack` for a template declaring an `AWS::RDS::DBInstance` beside an `AWS::S3::Bucket`,
  an `AWS::IAM::Role` trusted by `export.rds.amazonaws.com` and an `AWS::KMS::Key` reaches the
  terminal `CREATE_COMPLETE` about half a second after the create and publishes every declared
  output — and it does so with NOBODY polling the stack, because a started stack operation is
  carried to its terminal status by this service's own carrier rather than by its reader. That
  is now pinned by `core/router/tests/all/cloudformation_rds_stack_settles_without_being_read.rs`
  (a DB instance at the end of a four-level chain, read once by its stack id; an Aurora cluster
  with its declared member instance, read once by its stack name), and the rest of the chain this
  check exercises — the manual snapshot reaching `available`, `StartExportTask` refusing a
  destination the object store holds nothing under with `InvalidS3BucketFault` and recording no
  task, the export to the stack's own bucket accepted — is pinned end to end by
  `core/router/tests/all/cloudformation_rds_s3_export_estate_chain.rs`, which runs the whole
  chain in under two seconds.
- The same estate is deployed on the BINARY a client starts in the second test of that new suite
  — the emulator spawned as its own process, dialled over its published certificate with a SigV4
  signature its front door verifies, which is the path the failing check drives — and it settles
  there too, unread, inside six seconds including the process start. So the decline does not rest
  on the in-process router alone.
- What exhausts the check's 60 s process budget is its own poll sleeps: it waits on THREE statuses
  that AWS itself reports non-terminal on a caller's first read — the stack's
  `CREATE_IN_PROGRESS`, the manual snapshot's `creating` and the export task's `STARTING` — and
  each costs the client one poll interval of its own (the fix record of
  `20261125T121533Z-rds-s3-2-net-new-causes-startexporttask-refuses.md` measured those intervals
  at 30 s, i.e. 60 s of sleeping for two such statuses). Reporting any of them terminal on the
  first read would announce an outcome before the work it stands for was due, which both the
  recording and the suites that pin those transitions rule out.

# rds__s3: a CloudFormation stack containing an AWS::RDS::DBInstance (plus bucket, export role, KMS key) never settles, so the StartExportTask missing-bucket refusal reaches no verdict

> _Note: this issue was identified against the code base at commit `ef59846ac0efd4b2586d9bbf191792ee08b20353`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CreateStack is accepted for a template holding an AWS::RDS::DBInstance alongside an AWS::S3::Bucket, an AWS::IAM::Role and an AWS::KMS::Key, but the stack never reaches a terminal StackStatus, so the check's deploy helper is still polling DescribeStacks when its process is killed. Failing check: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

NOTE: the open issue 20261219T205745Z-rds-s3-cloudformation-rds-stacks-containing-rds-resources-never-settle.md describes this same stack-never-settles behaviour and even names this check in its Traces, but the replay report does not mark this check as OWNED by it (that issue carries only the replay key of rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative), so this check is still an open, unkeyed failure and is filed here against that issue.

AWS: CreateStack is asynchronous, and DescribeStacks reports a stack that always converges on a terminal status — Smithy: cloudformation StackStatus enum terminal members CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED, DELETE_COMPLETE/DELETE_FAILED, UPDATE_COMPLETE, UPDATE_ROLLBACK_COMPLETE/_FAILED, IMPORT_COMPLETE, IMPORT_ROLLBACK_COMPLETE/_FAILED — after which the stack's Outputs are readable. The recording deployed this stack, read its Outputs (ExportRoleArn, ExportKmsKeyArn, GoodBucketName, DbInstanceId), took a manual DB snapshot and then observed RDS StartExportTask against a bucket that does not exist refused synchronously with error code InvalidS3BucketFault (Smithy: rds StartExportTask error InvalidS3BucketFault, awsQueryError code InvalidS3BucketFault, HTTP 400) and the message "The S3 bucket <S3BucketName> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — fixed text apart from <S3BucketName>, which is the bucket name taken verbatim from the request — while the same export against the stack's real bucket is accepted and creates a task.

Emulator: the stack is accepted and then stays non-terminal; the check never gets past the deploy wait and is killed — replay output: "Error: the check timed out: its process outlived its 60s budget and was killed". No Outputs are read, no snapshot is taken and neither the InvalidS3BucketFault refusal nor the accepted sibling export is ever exercised. The check's own waits (deploy budget 1800 s, snapshot poll 900 s) only return early on a settled stack, so a settled stack would have let it finish well inside the budget — as it does for the many RDS checks in this suite that do pass.

Why: a client cannot deploy any RDS resource through CloudFormation. CreateStack reports success, then every waiter (`aws cloudformation wait stack-create-complete`, CDK/SAM deploys, any DescribeStacks poll) hangs forever, and every dependent value — exported role ARNs, bucket names, the DB identifier — and every downstream RDS call is unreachable.

Fix: the CloudFormation resource provisioning for the RDS resource types (AWS::RDS::DBInstance and the resources these templates create beside it) and the stack-status transition that drives it — provisioning must drive the stack to a terminal status and publish its Outputs rather than leaving it IN_PROGRESS.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected: CreateStack settles at a terminal StackStatus (CREATE_COMPLETE here) and DescribeStacks publishes Outputs ExportRoleArn, ExportKmsKeyArn, GoodBucketName, DbInstanceId; the check then asserts StartExportTask to a nonexistent bucket is refused with code InvalidS3BucketFault and message "The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." and that DescribeExportTasks shows no task for the refused identifier.
Actual: "Error: the check timed out: its process outlived its 60s budget and was killed" while still polling the stack; the stack never left a non-terminal status, so no Output and no StartExportTask assertion was ever reached.

## Steps to Reproduce
1. CreateStack with a template containing an AWS::S3::Bucket, an AWS::IAM::Role trusting export.rds.amazonaws.com, an AWS::KMS::Key, and an AWS::RDS::DBInstance (postgres, db.t3.micro, AllocatedStorage 20, BackupRetentionPeriod 0), with Outputs for the role ARN, key ARN, bucket name and DB identifier.
2. Poll DescribeStacks(StackName=<StackId>) for a terminal StackStatus — the stack stays non-terminal indefinitely and the caller is still polling when its budget expires.
3. Because the deploy never returns, CreateDBSnapshot and the StartExportTask refusal (InvalidS3BucketFault for a nonexistent bucket) are never reached.
