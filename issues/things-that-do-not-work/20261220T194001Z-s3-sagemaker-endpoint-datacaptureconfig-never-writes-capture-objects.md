Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative
Issue-Key: s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative|_poll_for_objects#25|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.sagemakerruntime#AmazonSageMakerRuntime
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.sagemaker#SageMaker com.amazonaws.sagemakerruntime#AmazonSageMakerRuntime
Issue-Commit: ffddfbcc0a4a5d380b93e9daa3401b6e810af242

# s3__sagemaker: endpoint DataCaptureConfig never writes capture objects to its DestinationS3Uri, so data-capture checks poll to their cap and reach no verdict

> _Note: this issue was identified against the code base at commit `ffddfbcc0a4a5d380b93e9daa3401b6e810af242`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeEndpoint

## Description
Cause 1 of 1: an endpoint created from an EndpointConfig carrying DataCaptureConfig with EnableCapture=true serves inference, but no capture object is ever written under the configured DestinationS3Uri prefix, so every consumer that waits for capture data waits forever.

AWS: Smithy (sagemaker): CreateEndpointConfig.DataCaptureConfig is a DataCaptureConfig structure — "Configuration to control how SageMaker AI captures inference data." Its members: EnableCapture (boolean, "Whether data capture should be enabled or disabled (defaults to enabled)"), InitialSamplingPercentage (required, @range 0-100, "The percentage of requests SageMaker AI will capture"), DestinationS3Uri (required, @length 0-512, @pattern ^(https|s3)://([^/])/?(.*)$, "The Amazon S3 location used to capture the data"), CaptureOptions (required, @length 1-32, "Specifies data Model Monitor will capture. You can configure whether to collect only input, only output, or both"), plus KmsKeyId and CaptureContentTypeHeader. With EnableCapture=true, InitialSamplingPercentage=100 and CaptureOptions [{Input},{Output}], AWS writes one capture record per sampled invocation as JSON-lines objects beneath DestinationS3Uri (partitioned by endpoint/variant/date/hour), so ListObjectsV2 on that prefix returns keys shortly after the invocations. Whether those writes land is additionally governed by the endpoint execution role: the write is performed with the role, so a role without s3:PutObject on the destination produces no capture objects while inference itself still answers 200 (recorded behavior: the negative arm asserts InvokeEndpoint keeps returning HTTPStatusCode 200 regardless). The positive arm — the identical role plus s3:PutObject on the capture prefix — is the one AWS must satisfy with objects appearing.

Emulator: the endpoints come up and inference is served, but no object ever appears under the capture prefix for the role that DOES hold s3:PutObject. _poll_for_objects does a ListObjectsV2 on <capture-bucket>/capture/withwrite/ every 15s for up to 240s and keeps getting an empty Contents, so the check never gets past its positive control and is killed by the harness budget: "Check timed out after 60.0s". Every other check in this group completes well inside 60s (8/9 pass), so the stall is this unbounded wait for capture objects that never arrive, not a generally tight budget. The emulator therefore accepts and stores DataCaptureConfig but implements no capture-delivery side effect on the invocation path.

Why: a client that enables data capture to drive Model Monitor, baseline/drift jobs, or its own audit pipeline sees EnableCapture accepted and the endpoint InService, then finds its destination prefix permanently empty — with no error anywhere to explain it. Anything that keys off capture objects (monitoring schedules, replay of recorded inference, capture-based debugging) silently never fires, and the permission semantics are unobservable too: with the positive control unsatisfiable, a caller cannot tell a correctly blocked write (role lacking s3:PutObject) from capture simply not existing, because both look identical — an empty prefix.

Fix: the inference data path for an endpoint whose EndpointConfig carries DataCaptureConfig — on each invocation, sample at InitialSamplingPercentage, build the capture record for the configured CaptureOptions (Input and/or Output) and write it to DestinationS3Uri through the endpoint's execution role so that an execution role lacking s3:PutObject on the destination yields no object while the invocation still answers 200. This is the same shape as the already-open ec2 delivery gap (20261219T205745Z-ec2-s3-ec2-vpc-flow-log-records-are-never-delivered.md) and is adjacent to, but not covered by, the open processing-job permission issue 20261213T135053Z-s3-sagemaker-createprocessingjob-with-an-execution-role-lacking.md.

Traces: s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative.

## Evidence
Expected (AWS): after three InvokeEndpoint calls against the endpoint whose execution role holds s3:PutObject on the capture prefix, ListObjectsV2(Bucket=<capture-bucket>, Prefix="capture/withwrite/") returns one or more capture-record keys; the sibling endpoint whose role holds no grant on that bucket still answers InvokeEndpoint with HTTPStatusCode 200 and leaves "capture/nowrite/" empty.

Actual (emulator): ListObjectsV2 on the positive-control prefix returns no Contents on every poll for the full polling window, so the assertion "positive control: capture objects never appeared even though the role has s3:PutObject" can never be evaluated and the check is cut off:
  [mismatch] s3__sagemaker.sagemaker-endpoint-data-capture-missing-s3-write-permission-negative
  Error: Check timed out after 60.0s
The stall point is _poll_for_objects(s3, capture_bucket, "capture/withwrite/", timeout_s=240), whose 240s window alone exceeds the harness budget once no object ever lands. No error is returned by any call — CreateEndpointConfig accepts the DataCaptureConfig, the endpoints report InService, and InvokeEndpoint answers 200; only the capture objects are missing.

## Steps to Reproduce
1. Create two S3 buckets: an artifact bucket (upload model/xgboost-model.tar.gz) and a capture bucket.
2. Create two IAM execution roles SageMaker can assume, both with s3:GetObject on the artifact object and logs:* — one with s3:PutObject on arn:aws:s3:::<capture-bucket>/capture/* ("withwrite") and one with no grant on the capture bucket ("nowrite").
3. For each role: CreateModel with the region's built-in XGBoost image and that ModelDataUrl; CreateEndpointConfig with one variant AllTraffic and DataCaptureConfig = {EnableCapture: true, InitialSamplingPercentage: 100, DestinationS3Uri: "s3://<capture-bucket>/capture/<label>", CaptureOptions: [{CaptureMode: Input}, {CaptureMode: Output}]}; CreateEndpoint and wait for InService.
4. Call InvokeEndpoint three times on each endpoint with ContentType "text/csv" and body "0.5,0.5,0.5,0.5\n" (all answer 200).
5. ListObjectsV2(Bucket=<capture-bucket>, Prefix="capture/withwrite/") repeatedly.
6. Observe the prefix stays empty indefinitely — no capture record is ever written for the role that is permitted to write — so the positive control never passes and the check runs out its budget.
