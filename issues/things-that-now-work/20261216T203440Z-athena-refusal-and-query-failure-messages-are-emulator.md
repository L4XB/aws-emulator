Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena.execute-using-fewer-values-than-prepared-placeholders-rejected athena.execution-parameters-count-mismatch-fails-the-query athena.execution-parameters-fewer-values-than-placeholders-rejected athena.parameterized-query-with-fewer-parameters-than-placeholders-fails athena.from-iso8601-date-out-of-range-month-rejected athena.like-escape-of-two-characters-fails-the-query athena.ctas-into-non-empty-external-location-rejected athena.get-query-results-max-results-above-1000-rejected athena.get-query-results-max-results-over-1000-rejected athena.start-calculation-code-block-over-68000-characters-rejected athena.system-table-configuration-read-refuses-a-listed-table-type-name athena.system-table-statuses-agree-with-account-configuration
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena.execute-using-fewer-values-than-prepared-placeholders-rejected|run#20|AssertionError|assert reason == want, (
Issue-Key: athena.execution-parameters-count-mismatch-fails-the-query|run#21|AssertionError|assert observed == ("FAILED", 2, 1100, reason), (
Issue-Key: athena.execution-parameters-fewer-values-than-placeholders-rejected|run#16|AssertionError|assert reason == want, (
Issue-Key: athena.parameterized-query-with-fewer-parameters-than-placeholders-fails|run#15|AssertionError|assert message.startswith(_MISMATCH_PREFIX) and message.endswith(_MISMATCH_SUFFIX), (
Issue-Key: athena.from-iso8601-date-out-of-range-month-rejected|run#13|AssertionError|assert _BAD_REASON.fullmatch(reason), f"month 13 failed with {reason!r}"
Issue-Key: athena.like-escape-of-two-characters-fails-the-query|run#14|AssertionError|assert reason == "INVALID_FUNCTION_ARGUMENT: Escape string must be a single character", (
Issue-Key: athena.ctas-into-non-empty-external-location-rejected|run#19|AssertionError|assert reason == want, f"StateChangeReason must be {want!r}, got {reason!r}"
Issue-Key: athena.get-query-results-max-results-above-1000-rejected|run#10|AssertionError|assert got == want, f"MaxResults 1001 was refused with {got!r}, expected {want!r}"
Issue-Key: athena.get-query-results-max-results-over-1000-rejected|run#23|AssertionError|assert (code, message) == (
Issue-Key: athena.start-calculation-code-block-over-68000-characters-rejected|run#19|AssertionError|assert refused == expected, (
Issue-Key: athena.system-table-configuration-read-refuses-a-listed-table-type-name|run#5|AssertionError|assert got == ("ResourceNotFoundException", "No configuration exists for table type ALL."), (
Issue-Key: athena.system-table-statuses-agree-with-account-configuration|run#3|AssertionError|assert got == ("ResourceNotFoundException", "No configuration exists for table type ALL."), (
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: cb2cb644624ce3019c8f7e040d04c430faaf701d

# athena: refusal and query-failure messages are emulator-worded — parameter-count, date-literal, LIKE ESCAPE, CTAS location, MaxResults, CodeBlock length and system-table configuration (7 causes)

> _Note: this issue was identified against the code base at commit `cb2cb644624ce3019c8f7e040d04c430faaf701d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQueryExecution

## Description
Seven net-new root causes. Each call is refused or fails for the right reason, but the HTTP status, error code or — mostly — the message text diverges from AWS's wording, so clients that match on the message mis-classify the failure.

Cause 1 of 7: parameter-count mismatch (ExecutionParameters and EXECUTE ... USING) carries the emulator's own sentence and is not classified as INVALID_PARAMETER_USAGE.
AWS: a placeholder query submitted with fewer values than placeholders fails with StateChangeReason (and AthenaError.ErrorMessage) 'INVALID_PARAMETER_USAGE: line <line>:<col>: Incorrect number of parameters: expected <N> but found <M>'. Fixed text: 'INVALID_PARAMETER_USAGE: ', the statement position, ': Incorrect number of parameters: expected ', ' but found '; the position and the two counts come from the request.
Emulator: 'Wrong number of parameters passed to query. Got 1, needed 2', with AthenaError ErrorCategory 2 / ErrorType 1000 instead of the parameter-usage classification.
Why: a client cannot tell a parameter-count error from any other generic user error.
Fix: the parameter-binding validation in the query-execution handler.
Traces: athena.execute-using-fewer-values-than-prepared-placeholders-rejected, athena.execution-parameters-fewer-values-than-placeholders-rejected, athena.execution-parameters-count-mismatch-fails-the-query, athena.parameterized-query-with-fewer-parameters-than-placeholders-fails

Cause 2 of 7: an out-of-range ISO-8601 date argument is reported as an invalid literal.
AWS: SELECT from_iso8601_date('2026-13-08') fails with 'INVALID_FUNCTION_ARGUMENT: Cannot parse "<text>": Value <n> for monthOfYear must be in the range [1,12]' — fixed text around the parsed text and the offending field value from the request.
Emulator: "INVALID_LITERAL: '2026-13-08' is not a valid date literal".
Why: the error class (INVALID_FUNCTION_ARGUMENT vs INVALID_LITERAL) is what callers branch on.
Fix: the date-parsing function's error construction.
Traces: athena.from-iso8601-date-out-of-range-month-rejected

Cause 3 of 7: a multi-character LIKE ESCAPE loses its error class.
AWS: 'INVALID_FUNCTION_ARGUMENT: Escape string must be a single character' (entirely fixed text).
Emulator: 'ESCAPE expression must be a single character' — different wording and no error-class prefix.
Fix: the LIKE/ESCAPE validation's message.
Traces: athena.like-escape-of-two-characters-fails-the-query

Cause 4 of 7: the CTAS non-empty-location message is truncated.
AWS: "HIVE_PATH_ALREADY_EXISTS: Target directory for table '<db>.<table>' already exists: <location>. You may need to manually clean the data at location '<staging-location>' before retrying. Athena will not delete data in your account." The two sentences after the location are fixed text; the table name, the occupied location and the staging location come from the request and the workgroup's result configuration.
Emulator: stops after the location — "HIVE_PATH_ALREADY_EXISTS: Target directory for table '<db>.<table>' already exists: <location>".
Why: the operator instruction AWS attaches (and the staging path to clean) is missing.
Fix: the CTAS pre-flight location check's message.
Traces: athena.ctas-into-non-empty-external-location-rejected

Cause 5 of 7: GetQueryResults MaxResults above the maximum is refused with a generic constraint sentence.
AWS (Smithy: GetQueryResults.MaxResults targets MaxQueryResults @range min 1 max 1000; error InvalidRequestException): MaxResults=1001 is refused InvalidRequestException with 'MaxResults is more than maximum allowed length 1000' — fixed text with the limit.
Emulator: InvalidRequestException "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 1000".
Fix: the GetQueryResults input validation (a service-specific message, not the generic constraint renderer).
Traces: athena.get-query-results-max-results-above-1000-rejected, athena.get-query-results-max-results-over-1000-rejected

Cause 6 of 7: StartCalculationExecution's CodeBlock length message omits the rejected value.
AWS (Smithy: StartCalculationExecution.CodeBlock @length max 68000; error InvalidRequestException): a 68001-character block is refused InvalidRequestException with "1 validation error detected: Value '<the whole code block>' at 'codeBlock' failed to satisfy constraint: Member must have length less than or equal to 68000" — the rejected value IS part of this message.
Emulator: the same sentence with "Value " dropped: a 131-character message "1 validation error detected: Value at 'codeBlock' failed to satisfy constraint: Member must have length less than or equal to 68000".
Fix: the constraint-message renderer for this operation.
Traces: athena.start-calculation-code-block-over-68000-characters-rejected

Cause 7 of 7: GetSystemTableConfiguration's not-found message names the account instead of the table type.
AWS (Smithy: GetSystemTableConfiguration.TableName is the SystemTableName enum; error ResourceNotFoundException): with no configuration set, TableName=ALL is refused ResourceNotFoundException 'No configuration exists for table type <TableName>.' — fixed text with the requested enum value.
Emulator: 'No system table configuration exists for this account.'
Why: both checks treat ALL as not even accepted, because the reply does not name the table type; the enum-rejection path for other names is then never reached.
Fix: the GetSystemTableConfiguration handler's not-found message.
Traces: athena.system-table-configuration-read-refuses-a-listed-table-type-name, athena.system-table-statuses-agree-with-account-configuration

## Evidence
1. expected 'INVALID_PARAMETER_USAGE: line 1:1: Incorrect number of parameters: expected 2 but found 1' | got 'Wrong number of parameters passed to query. Got 1, needed 2' (AthenaError category 2, type 1000).
2. expected 'INVALID_FUNCTION_ARGUMENT: Cannot parse "2026-13-08": Value 13 for monthOfYear must be in the range [1,12]' | got "INVALID_LITERAL: '2026-13-08' is not a valid date literal".
3. expected 'INVALID_FUNCTION_ARGUMENT: Escape string must be a single character' | got 'ESCAPE expression must be a single character'.
4. expected "...already exists: s3://<bucket>/occupied/. You may need to manually clean the data at location '<staging>' before retrying. Athena will not delete data in your account." | got "...already exists: s3://<bucket>/occupied/".
5. expected ('InvalidRequestException', 'MaxResults is more than maximum allowed length 1000') | got ('InvalidRequestException', "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 1000").
6. expected "1 validation error detected: Value '<68001 chars>' at 'codeBlock' failed to satisfy constraint: Member must have length less than or equal to 68000" | got the same sentence without the value (131 characters).
7. expected ('ResourceNotFoundException', 'No configuration exists for table type ALL.') | got ('ResourceNotFoundException', 'No system table configuration exists for this account.').

## Steps to Reproduce
1. StartQueryExecution(QueryString='SELECT ? AS a, ? AS b', ExecutionParameters=['1']) and PREPARE/EXECUTE ... USING with one value for two placeholders; read StateChangeReason and AthenaError from GetQueryExecution.
2. StartQueryExecution("SELECT from_iso8601_date('2026-13-08') AS d").
3. StartQueryExecution("SELECT 'a' LIKE 'a' ESCAPE '..'").
4. CREATE TABLE <db>.blocked WITH (external_location='s3://<bucket>/occupied/') AS SELECT 1, where that prefix already holds objects.
5. GetQueryResults(QueryExecutionId=<id>, MaxResults=1001).
6. StartCalculationExecution(SessionId=<idle session>, CodeBlock=<68001 characters>).
7. GetSystemTableConfiguration(TableName='ALL') on an account with no system-table configuration.
