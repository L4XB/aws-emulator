Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__s3.output-bucket-without-get-bucket-location-permission-rejected
Issue-Key: athena__s3.output-bucket-without-get-bucket-location-permission-rejected|run#29|AssertionError|assert got == {"error": expected}, (
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.s3#AmazonS3
Issue-Commit: 2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5

# athena__s3: StartQueryExecution does not verify the output bucket with the caller's identity — a role lacking s3:GetBucketLocation is accepted instead of refused with InvalidRequestException

> _Note: this issue was identified against the code base at commit `2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQueryExecution

## Description
ONE cause, grounded in one athena__s3 check the replay report left unmarked (no ALREADY-FILED and no OWNED-by marker). Both athena and s3 are bootstrapped and the positive half of the differential passes: the twin role holding both bucket actions starts the query, it settles SUCCEEDED, GetQueryResults returns the rows and the CSV result object is written under results/<id>.csv. Only the refusal half diverges. Open issue 20261228T151006Z-athena-s3-a-spark-engine-session-started-by.md owns the other two athena__s3 failures (Spark sessions stuck in CREATING); it carries neither this replay key nor this behavior.

Cause 1 of 1: a caller whose policy does not allow s3:GetBucketLocation on the workgroup's output bucket is ACCEPTED and an execution is minted, instead of being refused at submit time.
Failing check ids for this cause: athena__s3.output-bucket-without-get-bucket-location-permission-rejected
  AWS:      Smithy (services/service-com-amazonaws-athena-amazonathena/smithy-model/com-amazonaws-athena-amazonathena.json): StartQueryExecution models InvalidRequestException (400) as its input-refusal error ("Indicates that something is wrong with the input to the request"). Reference https://docs.aws.amazon.com/athena/latest/ug/s3-permissions.html: Athena verifies/creates the query-results location with the CALLER's identity before the query runs, which requires s3:GetBucketLocation on the output bucket in addition to s3:ListBucket and the object actions. Recorded behavior: a role allowed athena:StartQueryExecution/GetQueryExecution/GetQueryResults on the workgroup ARN, the object actions on arn:<partition>:s3:::<bucket>/* and only s3:ListBucket on the bucket itself is refused with HTTP 400, Error.Code "InvalidRequestException" and Error.Message "Unable to verify/create output bucket <bucket>" — the fixed text is "Unable to verify/create output bucket " and the trailing value is the BUCKET NAME taken from the effective OutputLocation (here the enforcing workgroup's Configuration.ResultConfiguration.OutputLocation s3://<bucket>/results/); no query is started, so ListQueryExecutions for that workgroup lists only the control execution and the output prefix holds only the control's objects. The twin role that also holds s3:GetBucketLocation runs the same query successfully.
  Emulator: the same submission is ACCEPTED — StartQueryExecution returns a QueryExecutionId. Replay: AssertionError: the role without s3:GetBucketLocation got {'id': '<uuid>'}, expected ('InvalidRequestException', 'Unable to verify/create output bucket <bucket>') (check line 205). So the submit path never verifies the output location against the caller's S3 permissions at all; the emulator already reaches the Glue catalog with the caller's identity (crate::state::catalog_authorization) but makes no equivalent caller-identity check of the results bucket.
  Why:      a client that builds least-privilege roles relies on this refusal to discover a missing s3:GetBucketLocation at submit time; against the emulator the call succeeds, so the misconfiguration is invisible and the query appears to have been accepted. A phantom execution AWS would never have created is minted into ListQueryExecutions, and a caller testing its IAM policy against the emulator ships a role real Athena will reject.
  Fix:      StartQueryExecution's submit-time output-location verification in the athena service crate (services/service-com-amazonaws-athena-amazonathena/src/ops/start_query_execution.rs, beside the workgroup authorization at lines 219-230 and the catalog-identity path it already uses): resolve the effective ResultConfiguration.OutputLocation, verify the bucket with the CALLER's identity (the s3:GetBucketLocation action on arn:<partition>:s3:::<bucket>), and when that is not allowed refuse with 400 InvalidRequestException carrying "Unable to verify/create output bucket <bucket>" and mint no execution.
  Traces:   athena__s3.output-bucket-without-get-bucket-location-permission-rejected

## Evidence
Check: athena__s3.output-bucket-without-get-bucket-location-permission-rejected (verdict: mismatch)
Setup: s3:CreateBucket <bucket>; athena:CreateWorkGroup(Name=<wg>, Configuration={ResultConfiguration:{OutputLocation:"s3://<bucket>/results/"}, EnforceWorkGroupConfiguration:true, PublishCloudWatchMetricsEnabled:false}); two assumable roles, both allowed athena:StartQueryExecution/GetQueryExecution/GetQueryResults on the workgroup ARN and the object actions on <bucket>/*, one also allowed [s3:GetBucketLocation, s3:ListBucket] on the bucket ("full") and one allowed only [s3:ListBucket] ("nolocation").
Control (passes): as "full", StartQueryExecution("SELECT 'reached' AS outcome", WorkGroup=<wg>) → SUCCEEDED, GetQueryResults [["outcome"],["reached"]], and s3://<bucket>/results/<id>.csv holds '"outcome"' / '"reached"'.
Expected (AWS), as "nolocation": ClientError HTTP 400, Error.Code "InvalidRequestException", Error.Message "Unable to verify/create output bucket <bucket>" (fixed prefix + the bucket name from the effective OutputLocation), no execution minted.
Actual (emulator): the call returns {'id': '<uuid>'} — HTTP 200 with a QueryExecutionId and no error. The bucket name and execution id in the replay output are per-run values filling the template.

## Steps to Reproduce
1. s3:CreateBucket <bucket> (LocationConstraint for non us-east-1).
2. athena:CreateWorkGroup(Name=<wg>, Configuration={ResultConfiguration:{OutputLocation:"s3://<bucket>/results/"}, EnforceWorkGroupConfiguration:true, PublishCloudWatchMetricsEnabled:false}).
3. iam:CreateRole <full> trusting arn:<partition>:iam::<account>:root, with an inline policy allowing athena:StartQueryExecution/GetQueryExecution/GetQueryResults on arn:<partition>:athena:<region>:<account>:workgroup/<wg>, [s3:GetObject, s3:PutObject, s3:AbortMultipartUpload, s3:ListMultipartUploadParts] on arn:<partition>:s3:::<bucket>/*, and [s3:GetBucketLocation, s3:ListBucket] on arn:<partition>:s3:::<bucket>.
4. iam:CreateRole <noloc> identically but allowing only [s3:ListBucket] on the bucket itself.
5. sts:AssumeRole each role and build an Athena client from the returned credentials.
6. As <full>: athena:StartQueryExecution(QueryString="SELECT 'reached' AS outcome", WorkGroup=<wg>) — accepted, settles SUCCEEDED, results object written (control).
7. As <noloc>: the same StartQueryExecution — observe HTTP 200 and a QueryExecutionId; AWS answers 400 InvalidRequestException "Unable to verify/create output bucket <bucket>" and starts nothing.
8. athena:ListQueryExecutions(WorkGroup=<wg>) and s3:ListObjectsV2(Bucket=<bucket>, Prefix="results/") — only the control execution and its objects should exist.
