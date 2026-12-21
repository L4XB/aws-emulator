Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__glue__s3.athena-missing-s3-output-bucket-permission-negative
Issue-Key: athena__glue__s3.athena-missing-s3-output-bucket-permission-negative|run#10|AssertionError|assert reason == (
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.glue#AWSGlue com.amazonaws.s3#AmazonS3
Issue-Commit: 5db253167561c46acd3cbe5622864d02cbec5197

# athena__glue__s3: the StateChangeReason for a result write denied by the caller's role is still emulator-worded (bucket-policy advisory text instead of "Access denied when writing to location:")

> _Note: this issue was identified against the code base at commit `5db253167561c46acd3cbe5622864d02cbec5197`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetQueryExecution

## Description
Cause 1 of 1: the StateChangeReason Athena attaches to a query execution that ended FAILED because the caller's role is denied s3:PutObject on the configured ResultConfiguration.OutputLocation does not use AWS's wording for that condition. The fixed issue 20261220T095644Z-athena-glue-s3-a-query-failed-for-want.md named this exact check and this exact divergence; the emulator still emits the same text, so the prior fix did not land (or regressed). Related but distinct: the open issue 20261220T212335Z-athena-s3-a-result-write-refused-by-a.md concerns the OTHER denial path (a result write refused by a BUCKET POLICY), whose recorded AWS reason is the longer "Access denied when writing output to url: ... Please ensure you are allowed to access the S3 bucket ..." sentence — the emulator appears to serve that bucket-policy template for the role-denied path too.

AWS: recorded behavior only — the Athena Smithy model (com.amazonaws.athena#AmazonAthena) types QueryExecutionStatus.StateChangeReason as a free String and documents no text, so the recording is the requirement. For a result write denied to the CALLER'S ROLE, the recording shows State=FAILED and StateChangeReason set to the fixed text "Access denied when writing to location: " followed by the resolved result-object URI, i.e. s3://<output bucket>/<output prefix><QueryExecutionId>.csv. Fixed text: "Access denied when writing to location: ". Variable parts: the bucket and prefix taken from the request's ResultConfiguration.OutputLocation and the QueryExecutionId minted for the execution. No HTTP status or error code is involved — GetQueryExecution answers 200 and the divergence is wholly in the status payload.

Emulator: the execution does reach State=FAILED (that assertion passed), but StateChangeReason reads "Access denied when writing output to url: s3://<output bucket>/<prefix><QueryExecutionId>.csv . Please ensure you are allowed to access the S3 bucket. If specifying an expected bucket owner, confirm the bucket is owned by the expected account. If you are encrypting query results with KMS key, please ensure you are allowed to access your KMS key" — a different fixed template ("writing output to url:" rather than "writing to location:"), a stray space before the sentence break, and three advisory sentences AWS does not emit for the role-denied condition.

Why: StateChangeReason is the only machine-readable explanation Athena gives for a FAILED execution, since GetQueryExecution answers 200 whether the failure was a syntax error, a missing table or a denied result write. A client that classifies failures by matching the reason prefix cannot recognise the denied-output-location case, so a permissions misconfiguration is surfaced as an unclassified query failure.

Fix: the Athena query-execution failure path that formats StateChangeReason when the result object cannot be written — specifically the branch that distinguishes an IAM-role denial from a bucket-policy denial; the denial itself is detected correctly and the execution correctly ends FAILED.

Traces: athena__glue__s3.athena-missing-s3-output-bucket-permission-negative.

## Evidence
Check athena__glue__s3.athena-missing-s3-output-bucket-permission-negative, assertion at line 36 of check_athena__glue__s3_athena_missing_s3_output_bucket_permission_negative.py (assert reason == ...):

  expected (AWS): "Access denied when writing to location: s3://<deny bucket>/results/<QueryExecutionId>.csv"
  actual (emulator): "Access denied when writing output to url: s3://<deny bucket>/results/<QueryExecutionId>.csv . Please ensure you are allowed to access the S3 bucket. If specifying an expected bucket owner, confirm the bucket is owned by the expected account. If you are encrypting query results with KMS key, please ensure you are allowed to access your KMS key"

The preceding assertion (Status.State == "FAILED") passed, so only the reason text diverges. Fixed text of the AWS message is "Access denied when writing to location: "; the bucket name, the prefix (both from ResultConfiguration.OutputLocation) and the QueryExecutionId are the request/state-derived variable parts.

## Steps to Reproduce
1. Boot the emulator and replay athena__glue__s3.athena-missing-s3-output-bucket-permission-negative.
2. Minimal repro: create two buckets; create an IAM role trusted for sts:AssumeRole that Allows s3:* on the first bucket and explicitly Denies s3:PutObject on the second; assume it.
3. With the assumed-role credentials call athena.start_query_execution(QueryString="SELECT 'x' AS marker", ResultConfiguration={'OutputLocation': 's3://<denied bucket>/results/'}) and poll athena.get_query_execution until State is terminal.
4. Read QueryExecution.Status.StateChangeReason: AWS reports "Access denied when writing to location: s3://<denied bucket>/results/<QueryExecutionId>.csv"; the emulator returns the "writing output to url: ... Please ensure you are allowed to access the S3 bucket ..." variant.
