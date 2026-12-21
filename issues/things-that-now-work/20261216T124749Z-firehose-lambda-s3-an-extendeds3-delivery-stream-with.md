Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose__lambda__s3.transform-function-error-routes-the-record-to-processing-failed firehose__lambda__s3.transform-omitting-a-record-id-routes-the-record-to-processing-failed firehose__lambda__s3.transform-repeating-a-record-id-routes-the-record-to-processing-failed
Issue-Key: firehose__lambda__s3.transform-function-error-routes-the-record-to-processing-failed|_poll_blob#9|AssertionError|raise AssertionError(f"nothing expected arrived under {prefix!r}; saw {blob[:300]!r}")
Issue-Key: firehose__lambda__s3.transform-omitting-a-record-id-routes-the-record-to-processing-failed|_poll_blob#9|AssertionError|raise AssertionError(f"nothing expected arrived under {prefix!r}; saw {blob[:300]!r}")
Issue-Key: firehose__lambda__s3.transform-repeating-a-record-id-routes-the-record-to-processing-failed|_poll_blob#9|AssertionError|raise AssertionError(f"nothing expected arrived under {prefix!r}; saw {blob[:300]!r}")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: bf088b60a4e846f0c09df75b41d1623eb238122d

# firehose__lambda__s3: an ExtendedS3 delivery stream with a Lambda ProcessingConfiguration delivers nothing at all — neither the transformed Ok record under Prefix nor the faulted record under ErrorOutputPrefix

> _Note: this issue was identified against the code base at commit `bf088b60a4e846f0c09df75b41d1623eb238122d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutRecordBatch

## Description
Cause 1 of 1: a DirectPut delivery stream whose ExtendedS3DestinationConfiguration carries an enabled Lambda ProcessingConfiguration never writes ANY object to its S3 destination, so the whole data-transformation failure-handling surface is unobservable. All three failing checks below die at their very FIRST delivery assertion — the plain "control" record, which the transform returns verbatim with result "Ok" — long before they ever get to the processing-failed record they were written to exercise.

AWS: Smithy (firehose-2015-08-04) models ProcessingConfiguration{Enabled, Processors}, Processor{Type=Lambda, Parameters=[LambdaArn, NumberOfRetries, BufferSizeInMBs, BufferIntervalInSeconds]} and ExtendedS3DestinationConfiguration.ErrorOutputPrefix, documented as "A prefix that Firehose evaluates and adds to failed records before writing them to S3". Per https://docs.aws.amazon.com/firehose/latest/dev/data-transformation-failure-handling.html Firehose invokes the processor for each buffered batch; a record the function returns with result "Ok" is delivered under the destination Prefix carrying the function's returned payload, and a record whose transform invocation raises, or that the function returns without a recordId, or returns twice under one recordId, is NOT delivered but written under the ErrorOutputPrefix with !{firehose:error-output-type} expanded to "processing-failed", as a JSON document carrying errorCode "Lambda.FunctionError", base64 rawData equal to the original record bytes, and lambdaARN naming the transform function. Delivery timing itself is recorded behavior only; the recordings complete the flow inside the suite budget with BufferingHints SizeInMBs=1/IntervalInSeconds=0.

Emulator: PutRecordBatch accepts the record (FailedPutCount 0, a RecordId is returned), but polling the destination bucket for up to 420 s returns an EMPTY concatenation — `AssertionError: nothing expected arrived under 'landed/'; saw b''` in all three checks. Nothing lands under the success Prefix, and by extension nothing lands under the ErrorOutputPrefix either, so neither the Ok path nor the processing-failed path produces an object. Hypothesis: either the Lambda processor is never invoked, or the buffered batch is never flushed to the ExtendedS3 destination when ProcessingConfiguration.Enabled is true.

Why: a client that relies on Firehose record transformation receives no data whatsoever — the pipeline silently produces nothing, and PutRecordBatch's successful RecordId falsely reports the record as accepted for delivery. A client cannot distinguish "still buffering" from "will never deliver", and the documented error-output contract (processing-failed output type, Lambda.FunctionError, rawData, lambdaARN) is entirely absent, so no consumer of the error prefix can ever recover a refused record.

Fix: the Firehose delivery/flush path for ExtendedS3DestinationConfiguration and its ProcessingConfiguration handling — the component that invokes the Lambda processor for a buffered batch, routes Ok results to the destination Prefix and non-Ok / missing-id / duplicated-id results to ErrorOutputPrefix with !{firehose:error-output-type} expanded, and writes both to S3.

Related but NOT covering this: open issue 20261129T054559Z-cloudformation-firehose-lambda-s3-firehose-delivery-stream-with-a-lambda-processingconfiguration-never.md describes the same symptom for a CloudFormation-provisioned stream under service cloudformation__firehose__lambda__s3 and carries only that check's replay key; the replay report does not mark these three checks as owned by it. Also related: 20261214T031532Z-s3-firehose-delivered-record-never-lands-in-its-extendeds3.md (ExtendedS3 delivery after a tag change).

Traces: firehose__lambda__s3.transform-function-error-routes-the-record-to-processing-failed, firehose__lambda__s3.transform-omitting-a-record-id-routes-the-record-to-processing-failed, firehose__lambda__s3.transform-repeating-a-record-id-routes-the-record-to-processing-failed.

## Evidence
Expected (AWS): after PutRecordBatch of a plain record, an object appears under the destination Prefix ("landed/") whose bytes contain that record exactly once; after PutRecordBatch of a record whose transform raises / omits its recordId / repeats its recordId, no object for it appears under "landed/" and instead an object appears under ErrorOutputPrefix expanded to "refused/processing-failed/" containing one JSON document with errorCode "Lambda.FunctionError", rawData base64-decoding to the original record bytes, and lambdaARN prefixed by the transform function's ARN.

Actual (emulator), identical in all three checks:
  File "check_firehose__lambda__s3_transform_function_error_routes_the_record_to_processing_failed.py", line 61, in run
    landed = _poll_blob(ctx, s3, bucket, _OK_PREFIX, lambda blob: control in blob)
  File "...", line 119, in _poll_blob
    raise AssertionError(f"nothing expected arrived under {prefix!r}; saw {blob[:300]!r}")
  AssertionError: nothing expected arrived under 'landed/'; saw b''

The fixed text of that assertion is the check's own; the diverging fact is that ListObjectsV2/GetObject over the destination bucket return zero bytes under BOTH the success prefix and the error prefix for the whole 420 s delivery budget, while PutRecordBatch answered 200 with FailedPutCount 0 and a RecordId. Variable parts (bucket name, stream name, function name/ARN, record payloads) are generated per run and are not part of the requirement.

## Steps to Reproduce
1. CreateBucket, and create an IAM role trusted by firehose.amazonaws.com granting s3:PutObject/GetObject/ListBucket on that bucket and lambda:InvokeFunction on the transform function.
2. CreateFunction (python3.12) whose handler returns {"records": [{"recordId": <id>, "result": "Ok", "data": <data>}]} for ordinary payloads.
3. CreateDeliveryStream with DeliveryStreamType=DirectPut and ExtendedS3DestinationConfiguration = {RoleARN, BucketARN, Prefix: "landed/", ErrorOutputPrefix: "refused/!{firehose:error-output-type}/", BufferingHints: {SizeInMBs: 1, IntervalInSeconds: 0}, ProcessingConfiguration: {Enabled: true, Processors: [{Type: "Lambda", Parameters: [LambdaArn, NumberOfRetries=0, BufferIntervalInSeconds=0, BufferSizeInMBs=1]}]}}; wait for DeliveryStreamStatus ACTIVE.
4. PutRecordBatch one plain record. It answers FailedPutCount 0 with a RecordId.
5. Poll ListObjectsV2 + GetObject under prefix "landed/": no object ever appears (empty byte string for the full 420 s budget). AWS delivers the transformed record there.
6. (Blocked by step 5) PutRecordBatch a record whose transform raises / returns no recordId / returns two entries for one recordId, then poll under "refused/": no object appears under "refused/processing-failed/" either, so the errorCode/rawData/lambdaARN error document is never produced.
