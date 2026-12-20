Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr-serverless__glue.catalog-view-over-table-without-definer-select-rejected emr-serverless__glue.unprotected-multi-dialect-view-rejected emr-serverless__glue.dq-results-withheld-without-runtime-configuration-access
Issue-Key: emr-serverless__glue.catalog-view-over-table-without-definer-select-rejected|run#28|AssertionError|assert control["ddl"] == "ok", f"view over the SELECT-granted table was refused: {control!r}"
Issue-Key: emr-serverless__glue.unprotected-multi-dialect-view-rejected|run#24|AssertionError|assert control["ddl"] == "ok", f"the PROTECTED view was refused: {control!r}"
Issue-Key: emr-serverless__glue.dq-results-withheld-without-runtime-configuration-access|run#24|AssertionError|assert job["state"] == "SUCCESS", (
Issue-Finder-Service: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Trace-Services: com.amazonaws.emrserverless#AwsToledoWebService com.amazonaws.glue#AWSGlue
Issue-Commit: 57b52a999a227e5bc642686eb416c767b25af205

# emr-serverless__glue: 2 causes — Spark SQL statements are never planned or executed (SparkException: no engine to plan and run a statement), and the emr-spark-8.1.0 runtime ships without the bundled AWS Glue Data Quality library

> _Note: this issue was identified against the code base at commit `57b52a999a227e5bc642686eb416c767b25af205`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartJobRun

## Description
Two net-new root causes in the EMR Serverless job-run execution environment, both reached through StartJobRun on a Spark application whose driver talks to the Glue Data Catalog.

Cause 1 of 2: every spark.sql(...) statement issued by a job run's driver is refused instead of planned and run. The driver gets a SparkException whose message is "this program was given no engine to plan and run a statement on, so none was run", for statements that must succeed — a CREATE VIEW over a table the job's execution role HAS glue:GetTable/SELECT on, and a PROTECTED multi-dialect catalog view. Both checks probe a refusal by comparing it against a control statement that must be accepted, and the control statement is the one that fails, so the refusal semantics under test are unreachable. Failing checks: emr-serverless__glue.catalog-view-over-table-without-definer-select-rejected, emr-serverless__glue.unprotected-multi-dialect-view-rejected.
AWS: Smithy model services/service-com-amazonaws-emrserverless-awstoledowebservice/smithy-model/com-amazonaws-emrserverless-awstoledowebservice.json — the JobRun shape is documented as "a unit of work, such as a Spark JAR, Hive query, or SparkSQL query, that you submit to an Amazon EMR Serverless application", and the job driver accepted here is sparkSubmit with a PySpark entry point. Recorded behavior otherwise: on AWS a driver built with SparkSession.builder.enableHiveSupport().getOrCreate() plans and executes SQL against the Glue Data Catalog acting as the Hive metastore; a statement either succeeds or is refused by the catalog's own authorization with a catalog-authored error (for example an AccessDeniedException naming the Glue action and the resource), never with a Spark-level "no engine to plan and run a statement on".
Emulator: the driver's very first spark.sql() call raises SparkException "this program was given no engine to plan and run a statement on, so none was run" — a message AWS never emits. The whole sentence is emulator-authored fixed text; no part of it comes from the request. No SQL is planned, so no view is created, no catalog read is authorized or refused, and the job's own result is never computed.
Why: a client's entire workload is the SQL it submits. Spark SQL DDL/DML against the Glue Data Catalog — CREATE DATABASE/TABLE/VIEW, INSERT, SELECT — is the primary EMR Serverless use case, and every one of those statements fails with an error that is neither an AWS error code nor a catalog authorization refusal. A client cannot tell a permission problem from a broken engine, and any Lake Formation / Glue-permission behavior layered on top (definer SELECT on a view's base table, PROTECTED vs unprotected view dialects) can never be exercised at all.
Fix: the Spark/SQL execution component behind a job run in the emr-serverless crate — the driver execution path must plan and run submitted SQL statements against the Glue Data Catalog as the Hive metastore and surface catalog authorization refusals as the catalog's own error, instead of answering every statement with the emulator's "no engine" SparkException.

Cause 2 of 2: the emr-spark-8.1.0 job-run runtime does not provide the AWS Glue Data Quality python library, so a job that imports it dies on import. The run that SHOULD succeed (its execution role carries both glue:PublishDataQuality and glue:AccessDataQualityRuntimeConfiguration) terminates FAILED with a Python ModuleNotFoundError instead of evaluating its rules and publishing a data-quality result, so no dqresult- id is ever published for Glue to list or GetDataQualityResultV2 to read. Failing check: emr-serverless__glue.dq-results-withheld-without-runtime-configuration-access.
AWS: recorded behavior only — the model does not describe image contents. On AWS, an application created with releaseLabel 'emr-spark-8.1.0' runs on an EMR Serverless Spark runtime image in which `from awsdataquality.transforms import EvaluateDataQuality` resolves, so a sparkSubmit entry point that evaluates Glue Data Quality rules runs and the job run settles in SUCCESS, having published one result whose ResultId matches `dqresult-` followed by 40 lowercase hex digits under its evaluation context.
Emulator: the run reaches RUNNING and then FAILED; GetJobRun.stateDetails is "Job run failed: ModuleNotFoundError: No module named 'awsdataquality'" and the published driver log ends with a Python traceback "File \"dq.py\", line 4, in <module> / ModuleNotFoundError: No module named 'awsdataquality'". The import is the fourth line of the script, so nothing of the workload runs.
Why: a client that targets a release label precisely because that image bundles the Glue Data Quality transforms gets a hard import failure that looks like its own packaging bug. Because the granted run never succeeds, no data-quality result is published, so ListDataQualityResults / GetDataQualityResultV2 see nothing and the permission-sensitive behavior the client depends on (results withheld when glue:AccessDataQualityRuntimeConfiguration is absent, published when it is present) cannot be distinguished from a run that simply failed.
Fix: the job-run runtime environment for Spark release labels in the emr-serverless crate — the emr-spark-8.x Spark runtime must provide the modules the real image bundles, including the awsdataquality transforms, so a driver importing them runs; and the Glue data-quality publish path must then record the result under its evaluation context.

Related open issue, named for dedup only and NOT coverage: 20261024T013257Z-emr-serverless-job-runs-never-execute-the-submitted.md owns the athena__emr-serverless__glue__s3 check that hits the same "no engine to plan and run a statement on" SparkException; it does not carry the two emr-serverless__glue view checks above, and it says nothing about the missing awsdataquality module.

Traces: the three failing behavioral checks listed in trace_ids.

## Evidence
Behavioral suite replay against this checkout: 62/77 checks passed; service emr-serverless__glue 0/3 (0%), all three failing.

Cause 1 — emr-serverless__glue.catalog-view-over-table-without-definer-select-rejected, verdict mismatch, at check line 348:
  AssertionError: view over the SELECT-granted table was refused: {'label': 'readable', 'ddl': 'error', 'error_type': 'SparkException', 'error': 'this program was given no engine to plan and run a statement on, so none was run'}
Cause 1 — emr-serverless__glue.unprotected-multi-dialect-view-rejected, verdict mismatch, at check line 342:
  AssertionError: the PROTECTED view was refused: {'label': 'protected', 'ddl': 'error', 'error_type': 'SparkException', 'error': 'this program was given no engine to plan and run a statement on, so none was run'}
  Expected in both: ddl == 'ok' (the control statement is planned and executed against the Glue Data Catalog). Actual: every spark.sql() statement raises SparkException with that emulator-authored sentence; the labels 'readable'/'protected' are the checks' probe names, the sentence is identical in both.

Cause 2 — emr-serverless__glue.dq-results-withheld-without-runtime-configuration-access, verdict mismatch, at check line 337:
  AssertionError: the granted job run ended 'FAILED' ("Job run failed: ModuleNotFoundError: No module named 'awsdataquality'") with driver log "... INFO Amazon EMR release emr-spark-8.1.0, application type Spark, driver sparkSubmit. ... INFO Job run is RUNNING. Job run is executing on the application. / Traceback (most recent call last): / File \"dq.py\", line 4, in <module> / ModuleNotFoundError: No module named 'awsdataquality' / ERROR Job run is FAILED. Job run failed: ModuleNotFoundError: No module named 'awsdataquality'"
  Expected: the run whose execution role has glue:PublishDataQuality AND glue:AccessDataQualityRuntimeConfiguration ends in SUCCESS and publishes exactly one result whose ResultId matches ^dqresult-[0-9a-f]{40}$ under its evaluation context. Actual: FAILED on the `from awsdataquality.transforms import EvaluateDataQuality` import, nothing published.

The application id, job run id and timestamps in the log are per-run generated values and are not part of any requirement.

## Steps to Reproduce
Cause 1:
1. Boot the emulator from this checkout and point an AWS client at its data listener.
2. Create an S3 bucket, an IAM execution role trusted by emr-serverless.amazonaws.com with glue catalog read/write actions, and upload a PySpark driver that does `spark = SparkSession.builder.enableHiveSupport().getOrCreate()` and then `spark.sql("CREATE VIEW ... AS SELECT ...")` over a Glue table the role can read.
3. emr-serverless CreateApplication(type='SPARK', releaseLabel='emr-7.9.0'); StartJobRun with a sparkSubmit entryPoint pointing at that script.
4. Read the driver's stdout. Observe every spark.sql() statement raise SparkException 'this program was given no engine to plan and run a statement on, so none was run'. Expected: the statement is planned and executed against the Glue Data Catalog, succeeding for a table the role may read and being refused by the catalog's own authorization error otherwise.
5. Or replay checks emr-serverless__glue.catalog-view-over-table-without-definer-select-rejected and emr-serverless__glue.unprotected-multi-dialect-view-rejected.

Cause 2:
6. Upload a PySpark script whose fourth line is `from awsdataquality.transforms import EvaluateDataQuality`.
7. emr-serverless CreateApplication(type='SPARK', releaseLabel='emr-spark-8.1.0', maximumCapacity={cpu:'8 vCPU',memory:'32 GB'}, autoStopConfiguration={enabled:true,idleTimeoutMinutes:1}); StartJobRun with an execution role granting glue:PublishDataQuality and glue:AccessDataQualityRuntimeConfiguration and a sparkSubmit entryPoint pointing at that script.
8. Poll GetJobRun. Observe state FAILED with stateDetails "Job run failed: ModuleNotFoundError: No module named 'awsdataquality'". Expected: SUCCESS, with one Glue data-quality result published under the job's evaluation context and listable by ListDataQualityResults / readable by GetDataQualityResultV2.
9. Or replay check emr-serverless__glue.dq-results-withheld-without-runtime-configuration-access.
