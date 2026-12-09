Issue-Source: trace-sweep-divergence
Issue-Trace: athena-spark-calculation-run-read-and-stop-terminal
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: athena-spark-calculation-run-read-and-stop-terminal athena-query-runtime-statistics-after-success
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena|GetCalculationExecution|2xx->2xx|$.Result.ResultS3Uri
Issue-Key: athena|GetCalculationExecution|2xx->2xx|$.Result.ResultType
Issue-Key: athena|GetCalculationExecution|2xx->2xx|$.Result.StdErrorS3Uri
Issue-Key: athena|GetCalculationExecution|2xx->2xx|$.Result.StdOutS3Uri
Issue-Key: athena|GetCalculationExecution|2xx->2xx|$.Statistics.Progress
Issue-Key: athena|GetCalculationExecutionStatus|2xx->2xx|$.Statistics.Progress
Issue-Key: athena|StartQueryExecution|2xx->4xx|$.QueryExecutionId
Issue-Key: athena|StartQueryExecution|2xx->4xx|status
Issue-Commit: ae4cf013b972e56d09d6ce5d20f2d54091f00478

# athena: query submission and Spark calculation result reporting diverge from the recorded responses

> _Note: this issue was identified against the code base at commit `ae4cf013b972e56d09d6ce5d20f2d54091f00478`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCalculationExecution

## Description
THREE causes in Athena's execution paths: the calculation-result projection emits the wrong S3 layout, the wrong result media type and no progress, and StartQueryExecution refuses a submission the recording shows AWS accepting.

Cause 1 of 3: GetCalculationExecution reports the wrong CalculationResult locations and ResultType, and omits Statistics.Progress.
AWS: Smithy: GetCalculationExecution (GET /calculations/{CalculationExecutionId}, 200) returns Status (CalculationStatus), Statistics (CalculationStatistics) and Result (CalculationResult). CalculationResult.StdOutS3Uri / StdErrorS3Uri / ResultS3Uri are S3Uri (@pattern ^(https|s3|S3)://([^/]+)/?(.*)$), documented respectively as the stdout file, the stderr messages file and "The Amazon S3 location of the folder for the calculation results"; ResultType is CalculationResultType (@pattern ^\w+\/[-+.\w]+$), "The data format of the calculation result". CalculationStatistics.Progress is "The progress of the calculation" (a string, @length 1..1024). Recorded behavior shows the layout AWS writes under the workgroup's working directory: <workingDirectory>/calc/session/<sessionId>/<calculationExecutionId>/ with the leaf names 'results' (a folder), 'stdout' and 'stderr'; ResultType is the Athena calculation media type 'application/vnd.aws.athena.v1+json'; and Progress is present as the string '0.0'.
Emulator: returns 200 but drops the '/session/' path segment (writing <workingDirectory>/calc/<sessionId>/<calculationExecutionId>/...), gives ResultS3Uri the bare execution prefix with no 'results' leaf, sets ResultType to 'text/plain', and omits Statistics.Progress entirely.
Why: a client that fetches the calculation's output from the reported URIs - which is the only way to read a Spark calculation's result - gets a prefix that does not match the layout AWS writes, so the result folder is missed; a client that dispatches on ResultType parses the Athena JSON result envelope as plain text; and a client rendering progress reads a missing member instead of a progress string.
Fix: the GetCalculationExecution handler's CalculationResult projection and the calculation working-directory layout in the athena service crate (the key prefix builder must include the session segment and point ResultS3Uri at the results folder), plus the CalculationStatistics serializer which must emit Progress.
Traces: athena-spark-calculation-run-read-and-stop-terminal#task#9.

Cause 2 of 3: GetCalculationExecutionStatus omits Statistics.Progress.
AWS: Smithy: GetCalculationExecutionStatus (GET /calculations/{CalculationExecutionId}/status, 200) returns Status and Statistics; CalculationStatistics.Progress is "The progress of the calculation". Recorded behavior: Progress present as the string '0.0'.
Emulator: returns 200 with Statistics.Progress absent.
Why: the status poll is exactly where a client reads progress while a calculation runs; a missing member means no progress can ever be reported.
Fix: the shared CalculationStatistics serializer in the athena service crate - maintain and emit Progress on the calculation record.
Traces: athena-spark-calculation-run-read-and-stop-terminal#task#8 (cluster also covers task#15 of the same fixture).

Cause 3 of 3: StartQueryExecution refuses with 400 a submission the recording shows accepted with 200.
AWS: Smithy: StartQueryExecution (POST /query-executions, 200) requires only QueryString (@length 1..262144); ClientRequestToken (idempotency token, @length 32..128), QueryExecutionContext, ResultConfiguration, WorkGroup (@pattern ^[a-zA-Z0-9._-]{1,128}$), ExecutionParameters, ResultReuseConfiguration, EngineConfiguration and EngineVersion are all optional, and its client refusals are InvalidRequestException and TooManyRequestsException (both 400). The recording shows this submission accepted: HTTP 200 carrying QueryExecutionId (@length 1..128, @pattern ^\S+$).
Emulator: answers 400 with no QueryExecutionId, so the fixture's whole runtime-statistics sequence never starts. The replayed step reports only the status divergence and the missing QueryExecutionId, so the AthenaErrorCode/Message the emulator attached to its 400 is not in the replay output - surface it first when fixing, it is the fastest localization.
Why: a client's query never runs at all: it gets a client-error refusal for a submission AWS accepts, so every downstream read (GetQueryExecution, GetQueryRuntimeStatistics, GetQueryResults) is unreachable. This is a refusal at submission time and is NOT the same thing as open issue 20261207T103848Z-athena-startqueryexecution-settles-a-select-over-a-row.md, which is about an accepted submission settling FAILED; that issue does not cover this step.
Fix: the StartQueryExecution input validation and submission path in the athena service crate - accept the submission shape the recording uses and return 200 with a QueryExecutionId; whichever optional member or statement form triggers the refusal must not be rejected.
Traces: athena-query-runtime-statistics-after-success#task#2.

## Evidence
Cause 1 - athena-spark-calculation-run-read-and-stop-terminal#task#9, GetCalculationExecution, 200 vs 200: $.Result.ResultS3Uri expected s3://<bucket>/calc/session/<sessionId>/<calcId>/results, got s3://<bucket>/calc/<sessionId>/<calcId> (no '/session/' segment, no 'results' leaf); $.Result.StdOutS3Uri expected .../calc/session/<sessionId>/<calcId>/stdout, got .../calc/<sessionId>/<calcId>/stdout; $.Result.StdErrorS3Uri likewise for 'stderr'; $.Result.ResultType expected 'application/vnd.aws.athena.v1+json', got 'text/plain'; $.Statistics.Progress missing (expected '0.0', got None). Bucket, session and calculation ids in the recording are per-run values.
Cause 2 - athena-spark-calculation-run-read-and-stop-terminal#task#8, GetCalculationExecutionStatus, 200 vs 200: $.Statistics.Progress missing (expected '0.0', got None). Cluster also covers task#15.
Cause 3 - athena-query-runtime-statistics-after-success#task#2, StartQueryExecution: status expected 200, got 400; $.QueryExecutionId missing (expected a shaped id, got None). The 400's error code and message were not captured in the replay output.

## Steps to Reproduce
1. s3:CreateBucket a results bucket; athena:CreateWorkGroup for a Spark-enabled workgroup whose working directory is in that bucket.
2. athena:StartSession, then athena:StartCalculationExecution with a code block.
3. athena:GetCalculationExecutionStatus on the returned CalculationExecutionId - observe Statistics.Progress absent (cause 2).
4. athena:GetCalculationExecution on it - observe Result.StdOutS3Uri / StdErrorS3Uri / ResultS3Uri built without the '/session/' segment, ResultS3Uri without the 'results' folder leaf, Result.ResultType 'text/plain' instead of 'application/vnd.aws.athena.v1+json', and Statistics.Progress absent (cause 1). Compare against s3:ListObjectsV2 under the working directory to see where the emulator actually wrote stdout/stderr.
5. athena:StartQueryExecution as the athena-query-runtime-statistics-after-success fixture does (SQL workgroup with a ResultConfiguration OutputLocation, then a statement submission) - observe HTTP 400 with no QueryExecutionId where AWS answers 200 (cause 3); read the returned AthenaErrorCode/Message to localize which member is being rejected.
