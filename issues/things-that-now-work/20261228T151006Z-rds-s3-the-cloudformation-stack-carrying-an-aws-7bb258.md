Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: db54bb5d10200bec2fa98ae560bdaffc8387ba7d

# rds__s3: the CloudFormation stack carrying an AWS::RDS::DBInstance and a snapshot-export role never reaches a terminal status, so the missing-export-bucket refusal is never graded

> _Note: this issue was identified against the code base at commit `db54bb5d10200bec2fa98ae560bdaffc8387ba7d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack whose template declares an AWS::RDS::DBInstance alongside an export role and a bucket never reaches a terminal stack status, so the RDS snapshot-export refusal the check grades after the deploy is never exercised. Failing check: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

AWS:      recorded behavior only for the settling itself — CloudFormation's terminal statuses are not expressed as a timing contract in the Smithy model (cloudformation 2010-05-15 CreateStack/DescribeStacks), and the RDS model (rds 2014-10-31 StartExportTask) models only the refusal shapes, not how long a deployment takes. The recording shows the stack reaching a terminal StackStatus readable through DescribeStacks well inside the check's budget, after which the snapshot export whose destination bucket does not exist is refused, the stack's failing resource is rolled back, and the resource's failure reason names the missing bucket.
Emulator: the stack never settles. The check was killed with `the check timed out: its process outlived its 60s budget and was killed` while still polling DescribeStacks, so no terminal StackStatus, no failed resource and no missing-bucket failure reason is ever read.
Why:      a client deploying RDS through CloudFormation gets neither success nor failure — `aws cloudformation deploy`, `cdk deploy` and any CI pipeline waiting on the stack blocks forever instead of being told which resource was refused and why — and the refusal this stack exists to surface (an export destination bucket that does not exist) can never be reached.
Fix:      the CloudFormation stack-reconciliation path for RDS resource types (the AWS::RDS::DBInstance resource provider in the cloudformation/rds crates) must drive its resources to a terminal state and surface a refused resource's failure reason instead of leaving the stack in an in-progress status. Open issue 20261226T085721Z-rds-s3-cloudformation-stacks-carrying-rds-cluster-instance.md describes the same non-settling and lists this check among its trace ids, but the replay report does not mark this check as owned, so its replay key is carried here.
Traces:   rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative [mismatch]:
  Error: the check timed out: its process outlived its 60s budget and was killed
  (the template declares an AWS::S3::Bucket, an AWS::IAM::Role trusting export.rds.amazonaws.com with the export S3 policy, and an AWS::RDS::DBInstance; the graded refusal concerns a destination bucket that does not exist and is only reached after the deploy returns)

Expected: CreateStack reaches a terminal StackStatus readable through DescribeStacks within the check budget — a failed resource plus rollback for the missing-export-bucket template, with the resource's failure reason naming the missing bucket — after which StartExportTask against the absent destination bucket is refused.
Actual:   no terminal StackStatus is ever reported; the check process is killed while still polling, so every RDS assertion downstream of the deploy is unverified.

## Steps to Reproduce
1. CreateStack with a template declaring an AWS::S3::Bucket, an AWS::IAM::Role whose AssumeRolePolicyDocument names Principal Service export.rds.amazonaws.com with the snapshot-export S3 policy, and an AWS::RDS::DBInstance.
2. Poll DescribeStacks(StackName=<name>) for a terminal StackStatus. On the real service the stack settles; the emulator never reports a terminal status and the caller polls until killed.
3. After settling, the deployment that names a destination bucket which does not exist fails that resource and rolls the stack back, with the resource's failure reason naming the missing bucket.

## Resolution

The reported behaviour does not reproduce, and this file is moved on the evidence of the
emulator's own suites rather than on the replay, which still grades nothing: the check's process
is killed at its 60 s budget with no call, no expected value and no actual value, so it carries no
statement about any answer this emulator gave.

What was measured, with the access pattern the report describes — `CreateStack`, then
`DescribeStacks` on an interval of the client's own and nothing else in between:

* over the binary a client STARTS, behind its own TLS front door and a signature that door
  verifies, the estate (`AWS::S3::Bucket` + `AWS::IAM::Role` trusting `export.rds.amazonaws.com`
  with the inline S3 policy + `AWS::KMS::Key` naming that role + `AWS::RDS::DBInstance`, both IAM
  capabilities acknowledged, every name a template parameter) reports `CREATE_COMPLETE` with
  `ExportRoleArn`, `ExportKmsKeyArn`, `GoodBucketName` and `DbInstanceId` resolved within ONE read
  of a five-second client interval, and Amazon RDS reports the declared instance `available` on the
  first call made to it — pinned by the suite added with this resolution,
  `core/router/tests/all/rds_export_estate_polled_only_as_a_stack.rs`;
* the same deployment converges on a runtime with a SINGLE worker thread, which is what the
  emulator gets on a one-core host, for an instance declared beside the estate and for one at the
  end of its chain — pinned by
  `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/rds_export_estate_on_a_single_worker_runtime.rs`;
* the refusal the check grades after the deploy — `StartExportTask` for an `S3BucketName` the
  object store holds no bucket under, answered 400 / `InvalidS3BucketFault` with "The S3 bucket
  &lt;name&gt; isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.",
  recording no task, with the same export against the stack's own bucket accepted — and the manual
  snapshot reaching `available` before it, are already pinned by
  `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/rds_s3_export_estate_named_by_parameters.rs`
  and the started-binary leg of
  `core/router/tests/all/cloudformation_rds_stack_settles_without_being_read.rs`, both passing;
* the FAILURE path is terminal too: a declared `AWS::KMS::Key` whose policy does not name the
  account root is refused by AWS KMS, and the stack reaches `ROLLBACK_COMPLETE` carrying that
  resource's `CREATE_FAILED` reason, seen while writing the single-worker suite.

This move is on that evidence and not on the replay, which still reports the 60 s timeout, and
sibling reports under `things-that-do-not-work` still describe the same non-settling for other
check ids: what those share is a check PROCESS killed at a wall budget with nothing graded, which
no answer of this emulator is named in. So a cause outside this code base — the load the check
runs under, or the harness's own budget — is not ruled out by anything here; what is ruled out is
the deployment itself, over the access pattern those reports give, on the runtimes above.
