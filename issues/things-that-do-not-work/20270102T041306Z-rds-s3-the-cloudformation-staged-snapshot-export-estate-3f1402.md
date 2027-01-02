Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 4bc070d4ff809a0913e1e6a30c729765babfdd27

# rds__s3: the CloudFormation-staged snapshot-export estate never settles, so StartExportTask's InvalidS3BucketFault refusal for a nonexistent destination bucket is never served

> _Note: this issue was identified against the code base at commit `4bc070d4ff809a0913e1e6a30c729765babfdd27`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1 — the RDS snapshot-export chain staged through CloudFormation (AWS::RDS::DBInstance + AWS::IAM::Role + AWS::S3::Bucket + AWS::KMS::Key, then CreateDBSnapshot, then StartExportTask) never converges, so StartExportTask's synchronous refusal of a destination bucket that does not exist is never observable.

AWS: Smithy (rds): StartExportTask requires ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn and KmsKeyId, and models InvalidS3BucketFault with httpError 400 / awsQueryError code 'InvalidS3BucketFault' (alongside DBSnapshotNotFound 404, KMSKeyNotAccessibleFault 400, IamRoleNotFound 404, ExportTaskAlreadyExists 400). Recorded behavior: the stack reaches CREATE_COMPLETE, CreateDBSnapshot on the stack's DBInstance progresses to Status 'available', and a StartExportTask naming an S3BucketName that was never created is refused synchronously HTTP 400 with error code InvalidS3BucketFault and the message "The S3 bucket <S3BucketName> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — that sentence is the fixed text and <S3BucketName> is the bucket name copied verbatim from the request (no other part of the message varies); the refused call creates no task, so DescribeExportTasks(ExportTaskIdentifier=<bad id>) returns an empty ExportTasks list. The identical export (same snapshot ARN, role and key) pointed at the bucket the stack did create is accepted and leaves Status 'STARTING' without reaching 'FAILED'.

Emulator: the replayed check never reached any of those assertions — 'Error: the check timed out: its process outlived its 60s budget and was killed'. The deploy / snapshot-to-available / StartExportTask chain never converged, so neither the InvalidS3BucketFault code and message, nor the 'no task created' effect, nor the accepted positive-control export was ever served.

Why: a client that provisions an export estate through CloudFormation and then drives RDS snapshot export to S3 hangs instead of getting an answer. A request naming a bucket that does not exist is indistinguishable from a slow one: the protective 400 InvalidS3BucketFault never arrives, waiters never terminate, and the accepted export never reports progress.

Fix: the RDS state's settling of CloudFormation-provisioned DBInstance resources and the CreateDBSnapshot status progression to 'available', plus the StartExportTask handler's destination-bucket existence validation and its InvalidS3BucketFault refusal (code, 400 status and message template) and the DescribeExportTasks read-back of a refused identifier.

Related open issue 20261229T191021Z-rds-s3-2-causes-the-cloudformation-staged-aurora.md describes this same non-convergence for the sibling check, but the replay did not mark this check as owned, so it is filed here and that issue is named for the fixer.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected: stack CREATE_COMPLETE; CreateDBSnapshot reaches Status 'available'; StartExportTask with S3BucketName set to a bucket that was never created is refused synchronously with HTTP 400, Error.Code 'InvalidS3BucketFault' and Error.Message "The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." (<bucket> = the S3BucketName from the request); DescribeExportTasks on that ExportTaskIdentifier finds no task; the same export against the stack's real bucket is accepted and leaves 'STARTING' without 'FAILED'.
Actual: 'Error: the check timed out: its process outlived its 60s budget and was killed' — no status, no error code and no message were ever produced; the chain never converged so none of the above was reached.

## Steps to Reproduce
Replay rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative: deploy the CloudFormation stack containing AWS::S3::Bucket, AWS::IAM::Role (trusting export.rds.amazonaws.com with s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on the bucket), AWS::KMS::Key and AWS::RDS::DBInstance (postgres, db.t3.micro); wait for CREATE_COMPLETE; CreateDBSnapshot on the instance and poll DescribeDBSnapshots until Status 'available'; call StartExportTask with SourceArn = the snapshot ARN, IamRoleArn = the stack role, KmsKeyId = the stack key and S3BucketName = a bucket name that was never created; then call DescribeExportTasks for that identifier; then repeat StartExportTask with S3BucketName = the stack's bucket and poll DescribeExportTasks until it leaves STARTING.
