Issue-Source: trace-sweep-divergence
Issue-Trace: redshift-cluster-audit-logging-and-catalog-registration
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: redshift-cluster-audit-logging-and-catalog-registration
Issue-Shape-Id: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Key: redshift|DescribeLoggingStatus|2xx->2xx|$.DescribeLoggingStatusResponse.DescribeLoggingStatusResult.DeprecatedBucketPolicy
Issue-Key: redshift|EnableLogging|2xx->2xx|$.EnableLoggingResponse.EnableLoggingResult.DeprecatedBucketPolicy
Issue-Key: redshift|EnableLogging|4xx->2xx|$.ErrorResponse
Issue-Key: redshift|EnableLogging|4xx->2xx|status
Issue-Key: redshift|DisableLogging|2xx->2xx|$.DisableLoggingResponse.DisableLoggingResult.DeprecatedBucketPolicy
Issue-Key: redshift|DisableLogging|2xx->2xx|$.DisableLoggingResponse.DisableLoggingResult.LogDestinationType
Issue-Key: redshift|DisableLogging|2xx->2xx|$.DisableLoggingResponse.DisableLoggingResult.LogExports
Issue-Key: redshift|DescribeLoggingStatus|2xx->2xx|$.DescribeLoggingStatusResponse.DescribeLoggingStatusResult.LogDestinationType
Issue-Key: redshift|DescribeLoggingStatus|2xx->2xx|$.DescribeLoggingStatusResponse.DescribeLoggingStatusResult.LogExports
Issue-Commit: d6f3b8e29e297cfec5604a0b816ffdda9584a2cf

# redshift: audit-logging responses omit LogExports, LogDestinationType and DeprecatedBucketPolicy, and EnableLogging accepts an invalid log export

> _Note: this issue was identified against the code base at commit `d6f3b8e29e297cfec5604a0b816ffdda9584a2cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeLoggingStatus

## Description
Five net-new causes in the Redshift audit-logging surface. All three operations share the LoggingStatus output shape, and the emulator's projection of it drops members; EnableLogging additionally performs no validation of the LogExports values it is handed.

Cause 1 of 5: DescribeLoggingStatus omits DeprecatedBucketPolicy for an S3 logging destination. AWS: Smithy redshift DescribeLoggingStatus -> output shape LoggingStatus. DeprecatedBucketPolicy is NOT in the on-disk model — recorded behavior only: AWS serializes a DeprecatedBucketPolicy boolean in DescribeLoggingStatusResult whenever logging status is reported, and the recording shows 'true' for a cluster logging to an S3 bucket whose policy is the deprecated form. Emulator: the member is absent from the response entirely. Why: a client that reads DeprecatedBucketPolicy to decide whether it must migrate a bucket policy sees an unset/absent field and cannot tell 'not deprecated' from 'not reported'. Fix: the LoggingStatus serializer must always emit DeprecatedBucketPolicy, derived from the logging destination's recorded bucket-policy form held in logging state. Traces: redshift-cluster-audit-logging-and-catalog-registration#task#3 (also task#5).

Cause 2 of 5: EnableLogging omits DeprecatedBucketPolicy. AWS: EnableLogging -> output shape LoggingStatus (same shape as cause 1); recorded behavior only — the enable response carries DeprecatedBucketPolicy, 'false' for this destination. Emulator: member absent. Why/Fix: as cause 1, in EnableLogging's response projection. Traces: redshift-cluster-audit-logging-and-catalog-registration#task#4.

Cause 3 of 5: EnableLogging accepts an invalid LogExports value and returns 200 instead of a 400. AWS: Smithy redshift EnableLogging.LogExports targets LogTypeList; a value outside the accepted log types is rejected. Recorded response: HTTP 400 with ErrorResponse.Error.Type 'Sender', Code 'InvalidParameterValue', Message "Log export 'querylog' is not valid." The fixed text of that message is "Log export '" ... "' is not valid."; the variable part is the rejected LogExports entry taken from the request. Emulator: HTTP 200, no ErrorResponse at all — the bad export is accepted. Why: a client that mistypes a log export gets a success and believes a log stream is enabled that is not, and never sees the InvalidParameterValue it is written to handle. Fix: EnableLogging's input validation must reject LogExports entries outside the accepted log-type set with a 400 InvalidParameterValue carrying that message. Traces: redshift-cluster-audit-logging-and-catalog-registration#task#6.

Cause 4 of 5: DisableLogging omits LogDestinationType, LogExports and DeprecatedBucketPolicy. AWS: Smithy redshift DisableLogging -> LoggingStatus, which models LogDestinationType (enum LogDestinationType) and LogExports (LogTypeList); recorded response reports the destination type and export list that were in effect ('cloudwatch' with connectionlog+userlog here) plus DeprecatedBucketPolicy (recorded behavior only). Emulator: all three members absent. Why: a client that disables logging and reads back what was disabled gets nothing, so it cannot confirm which destination/exports it just turned off. Fix: DisableLogging's response projection must serialize the full LoggingStatus from the cluster's logging state as it stood for this call. Traces: redshift-cluster-audit-logging-and-catalog-registration#task#8.

Cause 5 of 5: DescribeLoggingStatus omits LogDestinationType, LogExports and DeprecatedBucketPolicy for a CloudWatch destination. AWS: as cause 4 — the same LoggingStatus members are modeled and recorded ('cloudwatch', connectionlog+userlog). Emulator: all three absent even though EnableLogging was given a CloudWatch destination and that export list. Why: the audit-logging configuration is unreadable, so a client cannot verify its own EnableLogging call took effect. Fix: logging state must retain LogDestinationType and LogExports from EnableLogging and DescribeLoggingStatus must serialize them. Traces: redshift-cluster-audit-logging-and-catalog-registration#task#9.

## Evidence
Cause 1 — redshift-cluster-audit-logging-and-catalog-registration#task#3 (DescribeLoggingStatus), status 200 both sides: $.DescribeLoggingStatusResponse.DescribeLoggingStatusResult.DeprecatedBucketPolicy expected 'true', got None (cluster also affected: task#5).
Cause 2 — same fixture task#4 (EnableLogging), 200: $.EnableLoggingResponse.EnableLoggingResult.DeprecatedBucketPolicy expected 'false', got None.
Cause 3 — same fixture task#6 (EnableLogging): status expected 400, got 200; $.ErrorResponse expected {'Error': {'Type': 'Sender', 'Code': 'InvalidParameterValue', 'Message': "Log export 'querylog' is not valid."}, 'RequestId': <per-run>}, got None.
Cause 4 — same fixture task#8 (DisableLogging), 200: $.DisableLoggingResponse.DisableLoggingResult.LogDestinationType expected 'cloudwatch', got None; .LogExports expected {'member': ['connectionlog', 'userlog']}, got None; .DeprecatedBucketPolicy expected 'false', got None.
Cause 5 — same fixture task#9 (DescribeLoggingStatus), 200: $.DescribeLoggingStatusResponse.DescribeLoggingStatusResult.LogDestinationType expected 'cloudwatch', got None; .LogExports expected {'member': ['connectionlog', 'userlog']}, got None; .DeprecatedBucketPolicy expected 'false', got None.

## Steps to Reproduce
1. Replay fixture redshift-cluster-audit-logging-and-catalog-registration against the emulator.
2. Step task#3 (DescribeLoggingStatus after enabling S3 logging): the DescribeLoggingStatusResult has no DeprecatedBucketPolicy member.
3. Step task#4 (EnableLogging): the EnableLoggingResult has no DeprecatedBucketPolicy member.
4. Step task#6: call EnableLogging with a LogExports entry that is not an accepted log type ('querylog'). The emulator answers HTTP 200 and enables it; AWS answers HTTP 400 InvalidParameterValue with "Log export 'querylog' is not valid."
5. Step task#8 (DisableLogging after enabling a cloudwatch destination with connectionlog+userlog): the DisableLoggingResult carries neither LogDestinationType, LogExports nor DeprecatedBucketPolicy.
6. Step task#9 (DescribeLoggingStatus for the same cluster): same three members missing.
