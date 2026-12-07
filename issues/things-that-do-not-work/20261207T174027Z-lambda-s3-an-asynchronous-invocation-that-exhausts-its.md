Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__s3.s3-object-created-failure-reaches-on-failure-bucket-and-handled-object-leaves-no-record
Issue-Key: lambda__s3.s3-object-created-failure-reaches-on-failure-bucket-and-handled-object-leaves-no-record|_poll_keys#42|AssertionError|raise AssertionError(f"no object under {prefix!r} after {cap_s:.0f}s: {what}")
Issue-Commit: 4e876b3a08b806e792bb3feaeddf3ce3575c49c0

# lambda__s3: an asynchronous invocation that exhausts its retries writes no OnFailure invocation record to the configured S3 destination bucket

> _Note: this issue was identified against the code base at commit `4e876b3a08b806e792bb3feaeddf3ce3575c49c0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutFunctionEventInvokeConfig

## Description
One net-new root cause.

Cause 1 of 1: Lambda accepts an S3 bucket as the `OnFailure` async-invocation destination and reads it back, but never writes the invocation record when the asynchronous invocation exhausts MaximumRetryAttempts. Failing check ids: lambda__s3.s3-object-created-failure-reaches-on-failure-bucket-and-handled-object-leaves-no-record.

AWS: Smithy (service-com-amazonaws-lambda-awsgirapiservice) models `PutFunctionEventInvokeConfig` (PUT /2019-09-25/functions/{FunctionName}/event-invoke-config, 200) with `MaximumRetryAttempts` @range min 0 max 2 and `DestinationConfig` -> `OnFailure.Destination` (DestinationArn, @length max 350, pattern `^$|kafka://...|arn:(aws[a-zA-Z0-9-]*):([a-zA-Z0-9\-])+:...`), whose documentation states an Amazon S3 bucket may be configured as the destination for retained records of failed invocations and points at "Retaining records of asynchronous invocations" (https://docs.aws.amazon.com/lambda/latest/dg/invocation-async-retain-records.html). Per that reference behavior, after the configured number of retries is exhausted Lambda writes one JSON invocation record object into the destination bucket under the key template `aws/lambda/async/<function-name>/<YYYY>/<MM>/<DD>/<YYYY>-<MM>-<DD>T<HH>.<MM>.<SS>-<uuid>` — the function name, date folder, timestamp and UUID are values taken from the invocation, the `aws/lambda/async/` prefix and the `/`-separated date/timestamp layout are the fixed text. The document carries `requestContext.condition` = "RetriesExhausted", `requestContext.approximateInvokeCount` = the number of attempts actually made (2 when MaximumRetryAttempts=1), `requestContext.functionArn` = the function ARN qualified with `:$LATEST`, `requestPayload` = the event the function was handed verbatim (here the S3 notification record with eventSource `aws:s3`, eventName `ObjectCreated:Put`, the source bucket name and the object size), `responseContext.functionError` = "Unhandled", `responseContext.executedVersion` = "$LATEST", `responseContext.statusCode` = 200, and `responsePayload` = the handler's error envelope (`errorType`/`errorMessage` as raised). A successfully handled asynchronous invocation produces NO object under that prefix.

Emulator: `PutFunctionEventInvokeConfig` accepts `DestinationConfig.OnFailure.Destination = arn:aws:s3:::<bucket>` and `GetFunctionEventInvokeConfig` reads the same value back (the check's read-back assertion passes). The S3 ObjectCreated notification does reach the function — the handler's own per-attempt marker objects appear for the handled object — but after 420s of polling, nothing at all exists under `aws/lambda/async/<function-name>/` in the destination bucket. The replay fails with `AssertionError: no object under 'aws/lambda/async/<function-name>/' after 420s: no invocation record for the failing object`. Because the record is never produced, every assertion downstream of it is unreachable: the key shape and its date-folder/timestamp agreement, `condition` = RetriesExhausted, `approximateInvokeCount` = 2, the `:$LATEST`-qualified `functionArn`, the echoed `requestPayload` S3 record, `responseContext.functionError` = Unhandled / `executedVersion` = $LATEST / `statusCode` = 200, the `responsePayload` errorType/errorMessage pair, and the negative control that a handled object leaves no stray record.

Why: a client that configures an on-failure destination to capture poison events has no way to observe or replay them. Failures are accepted, retried and then dropped silently; dead-letter dashboards, replay tooling and alerting built on these records see an empty bucket and conclude nothing failed. The accepted-but-inert configuration is worse than a refusal, because the operator has positive confirmation (the successful read-back) that retention is on.

Fix: the Lambda asynchronous-invocation path's destination delivery — the component that, after the async retry budget for a function is exhausted, builds the invocation record document and delivers it to the configured OnFailure destination. It needs an S3 delivery branch that mints the `aws/lambda/async/<function>/<date>/<timestamp>-<uuid>` key and PutObjects the record, alongside populating requestContext/responseContext/requestPayload/responsePayload. Note the open issue 20261109T185037Z-lambda-sqs-3-net-new-causes-dotnet-go-java-ruby.md mentions async destination records for the Node runtime over an SQS destination; it does not cover the S3 destination branch or the RetriesExhausted record for an S3-event-driven invocation, so it does not cover this check.

Traces: lambda__s3.s3-object-created-failure-reaches-on-failure-bucket-and-handled-object-leaves-no-record (verdict: mismatch).

## Evidence
Expected (AWS): after the asynchronous invocation of the function fails on every attempt allowed by MaximumRetryAttempts=1, exactly one object exists in the destination bucket, keyed `aws/lambda/async/<function-name>/YYYY/MM/DD/YYYY-MM-DDTHH.MM.SS-<uuid>`, whose JSON body has requestContext.condition == "RetriesExhausted", requestContext.approximateInvokeCount == 2, requestContext.functionArn == "<function-arn>:$LATEST", requestPayload.Records[0].eventSource == "aws:s3", requestPayload.Records[0].eventName == "ObjectCreated:Put", requestPayload.Records[0].s3.bucket.name == the source bucket, requestPayload.Records[0].s3.object.size == the uploaded body length, responseContext.functionError == "Unhandled", responseContext.executedVersion == "$LATEST", responseContext.statusCode == 200, and responsePayload.errorType/errorMessage == the exception the handler raised. No object under that prefix for the object the handler handled successfully.

Actual (emulator): PutFunctionEventInvokeConfig returns 200 and GetFunctionEventInvokeConfig echoes DestinationConfig.OnFailure.Destination == "arn:aws:s3:::<sink-bucket>", the handler's own marker objects under `attempts/<key>/` show the notification was delivered, yet ListObjectsV2 on the destination bucket with Prefix `aws/lambda/async/<function-name>/` returns no Contents for the full 420s budget. Replay failure:

  File "check_lambda__s3_s3_object_created_failure_reaches_on_failure_bucket_and_handled_object_leaves_no_record.py", line 261, in run
    records = _poll_keys(ctx, s3, sink, record_prefix, RECORD_WAIT_S, ...)
  File "...", line 137, in _poll_keys
    raise AssertionError(f"no object under {prefix!r} after {cap_s:.0f}s: {what}")
  AssertionError: no object under 'aws/lambda/async/<function-name>/' after 420s: no invocation record for the failing object

(The function name, bucket names and the 420s cap are per-run values of this recording; the requirement is the prefix layout and the record contents, not these literals.)

Smithy cited: PutFunctionEventInvokeConfig input MaximumRetryAttempts @range 0..2, DestinationConfig.OnFailure.Destination (DestinationArn, @length 0..350) — its doc names "Amazon S3 bucket" as a permitted on-failure destination and references invocation-async-retain-records.

## Steps to Reproduce
1. CreateBucket <sink> (the on-failure destination) and tag it.
2. CreateRole trusting lambda.amazonaws.com and PutRolePolicy allowing s3:PutObject and s3:ListBucket on arn:aws:s3:::<sink> and arn:aws:s3:::<sink>/*.
3. CreateFunction <fn> with Runtime=python3.13, Handler=app.handler, Timeout=20, MemorySize=128 and Environment SINK_BUCKET=<sink>. The handler writes a marker object under `attempts/<record key>/<uuid>` for every S3 record it is handed and raises RuntimeError("cannot process " + key) when the key starts with `in/fail-`. Wait for function_active_v2 and invoke once with {"warmup": true} until no FunctionError, so the role's write grant is live.
4. PutFunctionEventInvokeConfig(FunctionName=<fn>, MaximumRetryAttempts=1, DestinationConfig={OnFailure:{Destination: "arn:aws:s3:::<sink>"}}), then GetFunctionEventInvokeConfig and confirm the destination reads back.
5. CreateBucket <source>; AddPermission(FunctionName=<fn>, StatementId="s3-object-created", Action="lambda:InvokeFunction", Principal="s3.amazonaws.com", SourceArn="arn:aws:s3:::<source>", SourceAccount=<account>); PutBucketNotificationConfiguration on <source> with one LambdaFunctionConfiguration for s3:ObjectCreated:* filtered to prefix `in/`.
6. PutObject <source>/in/ok-<tag>.txt and PutObject <source>/in/fail-<tag>.txt.
7. ListObjectsV2 <sink> Prefix=`attempts/in/ok-<tag>.txt/` — a marker appears, so delivery works.
8. ListObjectsV2 <sink> Prefix=`aws/lambda/async/<fn>/` and poll. Expected: one invocation record object within the retry budget. Observed: no Contents ever; the poll exhausts its 420s cap with "no invocation record for the failing object".
