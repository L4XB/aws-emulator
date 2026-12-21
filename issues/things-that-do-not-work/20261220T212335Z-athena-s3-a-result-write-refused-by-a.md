Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__s3.bucket-policy-requiring-an-encryption-header-fails-an-unencrypted-result-write
Issue-Key: athena__s3.bucket-policy-requiring-an-encryption-header-fails-an-unencrypted-result-write|run#29|AssertionError|assert reason == expected_reason, f"the refused write gave StateChangeReason {reason!r}"
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.s3#AmazonS3
Issue-Commit: 8faa7f706c8a1829a3a839a34a1bf692701934bd

# athena__s3: a result write refused by a bucket policy reports a truncated StateChangeReason instead of Athena's "Access denied when writing output to url: ..." text

> _Note: this issue was identified against the code base at commit `8faa7f706c8a1829a3a839a34a1bf692701934bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetQueryExecution

## Description
Cause 1 of 1: when the result write to the output location is denied, the terminal QueryExecution's StateChangeReason carries emulator-invented wording instead of Athena's fixed access-denied text. Failing check: athena__s3.bucket-policy-requiring-an-encryption-header-fails-an-unencrypted-result-write.

AWS: recorded behavior only for the wording — Smithy models QueryExecutionStatus.StateChangeReason as "Further detail about the status of the query" and AthenaError.ErrorCategory (range 1-3) / ErrorType (range 0-9999), without fixing any string. The recording shows that when S3 refuses the result object write (here a bucket policy with Deny on s3:PutObject under Condition Null s3:x-amz-server-side-encryption=true, against a query started with no ResultConfiguration.EncryptionConfiguration), the query ends State FAILED with AthenaError ErrorCategory 2 / ErrorType 1500 and StateChangeReason exactly:
"Access denied when writing output to url: <result object s3 uri> . Please ensure you are allowed to access the S3 bucket. If specifying an expected bucket owner, confirm the bucket is owned by the expected account. If you are encrypting query results with KMS key, please ensure you are allowed to access your KMS key"
Fixed text: the lead-in "Access denied when writing output to url: ", the space-period-space after the URI, and the three remediation sentences, verbatim and in that order. The only variable part is the result object URI, which is the request's OutputLocation prefix plus "<QueryExecutionId>.csv" (the recording's bucket name and UUID fill that slot and are not part of the template).

Emulator: the same refused write ends FAILED with the right AthenaError (2/1500 — that assertion passed) but StateChangeReason "Access denied when writing to location: s3://<bucket>/plain/<QueryExecutionId>.csv" — a different lead-in ("writing to location:" rather than "writing output to url:"), no " . " delimiter, and none of the three remediation sentences.

Why: StateChangeReason is the only machine-readable detail Athena gives for a result-write refusal; ErrorCategory/ErrorType 2/1500 covers a whole class. Clients and operators match on this text to tell a bucket-policy/ACL denial from a KMS-key denial and to surface the remediation guidance. Against the emulator those matchers never fire, so the failure is reported as an unknown error and KMS-vs-bucket diagnosis is lost.

Fix: the Athena query-execution handler's result-write path — the message it stores into QueryExecutionStatus.StateChangeReason when the output-location PutObject is denied must be Athena's fixed access-denied template, with the result object URI (OutputLocation prefix + "<QueryExecutionId>.csv") substituted into it.

Traces: athena__s3.bucket-policy-requiring-an-encryption-header-fails-an-unencrypted-result-write (assertion at line 139 of the check).

## Evidence
Expected (AWS) StateChangeReason for the refused unencrypted result write:
"Access denied when writing output to url: s3://<bucket>/plain/<QueryExecutionId>.csv . Please ensure you are allowed to access the S3 bucket. If specifying an expected bucket owner, confirm the bucket is owned by the expected account. If you are encrypting query results with KMS key, please ensure you are allowed to access your KMS key"
Actual (emulator): "Access denied when writing to location: s3://sim2real-xsvc-sseheader-ab168abf1e5e/plain/f5df94b4-5898-4cf1-bd79-3742ea221273.csv" (bucket name and UUID are per-run values filling the one variable slot; the diverging part is the fixed text around it).
State FAILED and AthenaError {ErrorCategory: 2, ErrorType: 1500} matched; only the StateChangeReason text diverged.
AssertionError from the replay: "the refused write gave StateChangeReason 'Access denied when writing to location: s3://.../plain/....csv'" (check line 139).

## Steps to Reproduce
1. Create an S3 bucket and an Athena workgroup with EnforceWorkGroupConfiguration=False.
2. s3.put_bucket_policy on the bucket with Effect Deny, Principal arn:aws:iam::<account>:root, Action s3:PutObject, Resource arn:aws:s3:::<bucket>/*, Condition {"Null": {"s3:x-amz-server-side-encryption": "true"}}.
3. Positive control: athena.start_query_execution(QueryString="SELECT 'ledger-row' AS label, 6 * 7 AS total", WorkGroup=<wg>, ResultConfiguration={OutputLocation: s3://<bucket>/sealed/, EncryptionConfiguration: {EncryptionOption: SSE_S3}}) — succeeds.
4. athena.start_query_execution with the same SQL and ResultConfiguration={OutputLocation: s3://<bucket>/plain/} and NO EncryptionConfiguration; poll get_query_execution to a terminal state.
5. Inspect QueryExecution.Status.StateChangeReason: it is the short "Access denied when writing to location: ..." string instead of Athena's "Access denied when writing output to url: <uri> . Please ensure you are allowed to access the S3 bucket. ..." text.
