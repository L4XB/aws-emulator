Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr-serverless__glue.catalog-view-over-table-without-definer-select-rejected emr-serverless__glue.unprotected-multi-dialect-view-rejected emr-serverless__glue.dq-results-withheld-without-runtime-configuration-access
Issue-Key: emr-serverless__glue|GetObject|NoSuchKey
Issue-Key: emr-serverless__glue|CreateApplication|ValidationException
Issue-Finder-Service: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Trace-Services: com.amazonaws.emrserverless#AwsToledoWebService com.amazonaws.glue#AWSGlue
Issue-Commit: cb1af06f728102bbfed03ae0d38c7c7d491922d5

# emr-serverless__glue: 2 causes — managed S3 logging never publishes a job run's SPARK_DRIVER stdout, and CreateApplication refuses the release label emr-spark-8.1.0

> _Note: this issue was identified against the code base at commit `cb1af06f728102bbfed03ae0d38c7c7d491922d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartJobRun

## Description
Two net-new root causes in this service pairing (Cause 1 of 2, Cause 2 of 2). Neither is covered by the open emr-serverless issues about the terminal state a job run settles in (20261022T154846Z / 20261024T013257Z / 20261026T072046Z / 20261130T134035Z) nor by the StopApplication-teardown ones (20261216T174618Z / 20261216T184218Z) — named here for dedup only. In both causes below the job run itself reached SUCCESS; the divergence is after that.

Cause 1 of 2 — a job run configured with monitoringConfiguration.s3MonitoringConfiguration.logUri publishes no driver log objects, so the managed log key never appears in the bucket. Failing checks: emr-serverless__glue.catalog-view-over-table-without-definer-select-rejected, emr-serverless__glue.unprotected-multi-dialect-view-rejected.
AWS: Smithy model services/service-com-amazonaws-emrserverless-awstoledowebservice/smithy-model/com-amazonaws-emrserverless-awstoledowebservice.json — StartJobRun POST /applications/{applicationId}/jobruns takes configurationOverrides (ConfigurationOverrides) whose monitoringConfiguration carries s3MonitoringConfiguration { logUri, encryptionKeyArn }; the model does not word the layout, so recorded behavior: with logUri = s3://<bucket>/logs/, a SUCCESSful Spark run's driver stdout is published to the object key <prefix>applications/<applicationId>/jobs/<jobRunId>/SPARK_DRIVER/stdout.gz (gzip-compressed text) in that bucket, within the time a polling client allows, and S3 GetObject returns it with HTTP 200.
Emulator: GetObject on that key answers HTTP 404 NoSuchKey 'The specified key does not exist.' for the whole polling window (the checks poll it for up to 180 s after the run reports SUCCESS and then surface the refusal), i.e. no managed log object is ever written for the run.
Why: the driver log is the only channel through which a client reads anything the job printed — exit diagnostics, emitted markers, application output. A client that submits a run with a logUri and then reads its SPARK_DRIVER/stdout.gz gets a permanent 404 instead of the log, so every log-driven assertion, failure triage and post-run data extraction is impossible even though the run is reported SUCCESS.
Fix: the job-run execution path of the emr-serverless state layer together with its S3 hand-off — a run whose effective monitoringConfiguration names an s3MonitoringConfiguration.logUri must publish the per-run managed log objects (at minimum SPARK_DRIVER/stdout.gz, gzip-encoded) under <logUri-prefix>applications/<applicationId>/jobs/<jobRunId>/ before/as the run reaches a terminal state.

Cause 2 of 2 — CreateApplication refuses the release label 'emr-spark-8.1.0' for type SPARK from an emulator-local allow-list. Failing check: emr-serverless__glue.dq-results-withheld-without-runtime-configuration-access.
AWS: Smithy: CreateApplication's releaseLabel targets ReleaseLabel — required, length 1-64, pattern ^[A-Za-z0-9._/-]+$ — and type targets EngineType (length 1-64). 'emr-spark-8.1.0' satisfies the modelled constraint exactly, and the model enumerates no set of valid labels or label/type pairs; recorded behavior: the call is accepted (HTTP 200 with an applicationId) and the application reaches CREATED.
Emulator: the call is refused with HTTP 400 ValidationException, message 'Type is not supported for the release label or release label does not exist' — a label/type compatibility verdict drawn from a hardcoded list that does not contain this label, so the check errors out at setup and nothing downstream of it is exercised.
Why: a client pinning a release AWS supports cannot create an application at all; the refusal is indistinguishable from a genuine typo, and any workload pinned to a label outside the emulator's list is blocked wholesale rather than at a real incompatibility.
Fix: the releaseLabel/type admission check in the CreateApplication handler of the emr-serverless ops layer — it must not reject a label that satisfies ReleaseLabel's modelled pattern merely because it is absent from a local table; the engine-type compatibility refusal belongs only where a label/type pair is genuinely incompatible.

Traces: the three failing check ids listed above, as examples.

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout: 56/77 passed (72.7%). Per-service: emr-serverless__glue 0/3 (0%) 3 failed.

### emr-serverless__glue
[error] emr-serverless__glue.catalog-view-over-table-without-definer-select-rejected
  botocore.errorfactory.NoSuchKey: An error occurred (NoSuchKey) when calling the GetObject operation: The specified key does not exist.
  Context from the replayed check: after the probe job run reports state 'SUCCESS', it polls s3.get_object(Bucket=<log bucket>, Key=f"logs/applications/{app_id}/jobs/{run['jobRunId']}/SPARK_DRIVER/stdout.gz") for up to 180 s, tolerating NoSuchKey only until that deadline; the run was submitted with configurationOverrides={'monitoringConfiguration': {'s3MonitoringConfiguration': {'logUri': f's3://{bucket}/logs/'}}}.

[error] emr-serverless__glue.unprotected-multi-dialect-view-rejected
  botocore.errorfactory.NoSuchKey: An error occurred (NoSuchKey) when calling the GetObject operation: The specified key does not exist.  (same driver-stdout key, same logUri override)

[error] emr-serverless__glue.dq-results-withheld-without-runtime-configuration-access
  botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the CreateApplication operation: Type is not supported for the release label or release label does not exist
  Request: CreateApplication(name=..., releaseLabel='emr-spark-8.1.0', type='SPARK', maximumCapacity={'cpu': '8 vCPU', 'memory': '32 GB'}, autoStopConfiguration={'enabled': True, 'idleTimeoutMinutes': 1}, tags={...})
  Expected (AWS): HTTP 200 with an applicationId matching ^[0-9a-z]{1,64}$, the application reaching CREATED.

Bucket names, application ids, job-run ids and timestamps above are per-run values; the requirements are the existence and layout of the managed log object under the configured logUri, and the acceptance of a releaseLabel that satisfies ReleaseLabel's modelled pattern.

## Steps to Reproduce
1. Boot the emulator from this checkout and point botocore at it.
2. Cause 2: emr-serverless CreateApplication(name=<name>, releaseLabel='emr-spark-8.1.0', type='SPARK', clientToken=..., maximumCapacity={'cpu': '8 vCPU', 'memory': '32 GB'}, autoStopConfiguration={'enabled': True, 'idleTimeoutMinutes': 1}). Observe HTTP 400 ValidationException 'Type is not supported for the release label or release label does not exist'. Expected: HTTP 200 with an applicationId, then GetApplication reporting CREATED.
3. Cause 1: create an S3 bucket, put a small PySpark script at script/probe.py, create an IAM role trusted by emr-serverless.amazonaws.com, and CreateApplication with a release label the emulator does accept (type='SPARK'); wait for CREATED.
4. StartJobRun(applicationId, clientToken, executionRoleArn, jobDriver={'sparkSubmit': {'entryPoint': 's3://<bucket>/script/probe.py', 'sparkSubmitParameters': '--conf spark.driver.cores=1 --conf spark.driver.memory=2g'}}, configurationOverrides={'monitoringConfiguration': {'s3MonitoringConfiguration': {'logUri': 's3://<bucket>/logs/'}}}); poll GetJobRun until state == 'SUCCESS'.
5. Poll s3 GetObject(Bucket='<bucket>', Key='logs/applications/<applicationId>/jobs/<jobRunId>/SPARK_DRIVER/stdout.gz'). Observe HTTP 404 NoSuchKey 'The specified key does not exist.' indefinitely. Expected: HTTP 200 with a gzip body whose decompressed text contains the lines the driver printed.
6. Also ListObjectsV2(Bucket='<bucket>', Prefix='logs/applications/<applicationId>/') and observe no objects at all were published for the run.
