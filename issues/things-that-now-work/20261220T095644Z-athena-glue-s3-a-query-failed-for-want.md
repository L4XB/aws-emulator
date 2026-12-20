Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__glue__s3.athena-missing-s3-output-bucket-permission-negative
Issue-Key: athena__glue__s3.athena-missing-s3-output-bucket-permission-negative|run#10|AssertionError|assert reason == (
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.glue#AWSGlue com.amazonaws.s3#AmazonS3
Issue-Commit: b64b185052c8f09b89dbbc69a5e5c41bdbb77f7c

# athena__glue__s3: a query FAILED for want of s3:PutObject on the output bucket reports an emulator-worded StateChangeReason

> _Note: this issue was identified against the code base at commit `b64b185052c8f09b89dbbc69a5e5c41bdbb77f7c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetQueryExecution

## Description
Cause 1 of 1: the StateChangeReason Athena attaches to a query execution that FAILED because the caller's role is denied s3:PutObject on the configured ResultConfiguration.OutputLocation does not use AWS's wording.

AWS: recorded behavior only — the Athena Smithy model (com.amazonaws.athena#AmazonAthena) types QueryExecutionStatus.StateChangeReason as a free String and says nothing about its text, so the requirement is the recorded message. For an output-location write that is denied, the recording shows State=FAILED and StateChangeReason set to the fixed text "Access denied when writing to location: " followed by the resolved result object's URI, i.e. `s3://<output bucket>/<output prefix><QueryExecutionId>.csv`. The only variable parts are the bucket, the prefix taken from the request's ResultConfiguration.OutputLocation and the QueryExecutionId minted for the execution; everything else is fixed text. HTTP status and error code are not involved — GetQueryExecution answers 200 and the divergence is wholly in the status payload.

Emulator: the execution does reach State=FAILED (that part matches), but StateChangeReason reads "Access denied when writing output to url: s3://<output bucket>/<output prefix><QueryExecutionId>.csv . Please ensure you are allowed to access the S3 bucket. If specifying an expected bucket owner, confirm the bucket is owned by the expected account. If you are encrypting query results with KMS key, please ensure you are allowed to access your KMS key" — a different fixed template ("writing output to url:" instead of "writing to location:"), a stray space before the sentence break, and three appended advisory sentences AWS does not emit for this condition.

Why: StateChangeReason is the only machine-readable explanation Athena gives for a FAILED execution — GetQueryExecution returns 200 whether the failure was a syntax error, a missing table or a denied result write. Clients that classify failures by matching the reason prefix (and dashboards/runbooks that surface it) cannot recognise the denied-output-location case, so a permissions misconfiguration is reported as an unclassified query failure and the suggested remediation never fires.

Fix: the Athena query-execution handler's failure path that records the result-write denial reason (the component that formats StateChangeReason when the result object cannot be written), not the S3 authorization check itself — the denial is correctly detected and the execution correctly ends FAILED. The open issue 20261216T203440Z-athena-refusal-and-query-failure-messages-are-emulator.md reports other emulator-worded Athena refusal and query-failure messages but does not name the output-location write denial, so this reason stays wrong when that issue is closed.

Traces: athena__glue__s3.athena-missing-s3-output-bucket-permission-negative.

## Evidence
Check athena__glue__s3.athena-missing-s3-output-bucket-permission-negative, assertion at line 36 of check_athena__glue__s3_athena_missing_s3_output_bucket_permission_negative.py:

  expected (AWS): StateChangeReason == "Access denied when writing to location: s3://<deny_bucket>/results/<qid>.csv"
  actual (emulator): "Access denied when writing output to url: s3://<deny_bucket>/results/<qid>.csv . Please ensure you are allowed to access the S3 bucket. If specifying an expected bucket owner, confirm the bucket is owned by the expected account. If you are encrypting query results with KMS key, please ensure you are allowed to access your KMS key"

Fixed text of the AWS message: "Access denied when writing to location: ". Variable parts: the output bucket name, the output prefix (both from the request's ResultConfiguration.OutputLocation) and the QueryExecutionId the emulator minted, joined as "<prefix><QueryExecutionId>.csv". The preceding assertion (State == FAILED) passed, so only the reason text diverges.

## Steps to Reproduce
1. Boot the emulator and replay athena__glue__s3.athena-missing-s3-output-bucket-permission-negative.
2. Minimal repro: create two buckets; create an IAM role trusted for sts:AssumeRole that Allows s3:* on the first bucket and explicitly Denies s3:PutObject on the second; assume it.
3. With the assumed-role credentials call athena.start_query_execution(QueryString="SELECT 'x' AS marker", ResultConfiguration={'OutputLocation': 's3://<denied bucket>/results/'}) and poll athena.get_query_execution until State is terminal.
4. Read QueryExecution.Status.StateChangeReason: it must be "Access denied when writing to location: s3://<denied bucket>/results/<QueryExecutionId>.csv"; the emulator returns the "writing output to url: ... Please ensure you are allowed to access the S3 bucket ..." variant.
