Issue-Source: trace-sweep-divergence
Issue-Trace: logs-create-import-task-filter-time-bounds
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: logs-create-import-task-filter-time-bounds logs-create-delivery-tag-value-pattern logs-describe-import-tasks-filter-validation logs-log-group-query-discovery logs-test-transformer-invalid-config-error logs-transformer-dry-run-test logs-transformer-test-errors logs-test-transformer-malformed-log-message
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs|CreateImportTask|4xx->4xx|$.__type
Issue-Key: logs|CreateImportTask|4xx->4xx|$.message
Issue-Key: logs|CreateDelivery|4xx->4xx|$.message
Issue-Key: logs|DescribeImportTasks|4xx->2xx|$.__type
Issue-Key: logs|DescribeImportTasks|4xx->2xx|$.message
Issue-Key: logs|DescribeImportTasks|4xx->2xx|status
Issue-Key: logs|StartQuery|4xx->4xx|$.message
Issue-Key: logs|TestTransformer|4xx->4xx|$.message
Issue-Key: logs|TestTransformer|4xx->2xx|$.__type
Issue-Key: logs|TestTransformer|4xx->2xx|$.message
Issue-Key: logs|TestTransformer|4xx->2xx|status
Issue-Commit: ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd

# logs refusals carry the wrong error code, wording or envelope, and two validations never fire

> _Note: this issue was identified against the code base at commit `ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateImportTask

## Description
7 causes with one shared fault: the input-validation layer of these logs operations does not produce AWS's refusal. Two requests AWS refuses are accepted with 200, one refusal carries the wrong __type, and four carry a message whose FIXED text is the emulator's own wording (or AWS's text plus a client-side SDK envelope) rather than AWS's.

Cause 1 of 7 — CreateImportTask with an out-of-range importFilter.startEventTime. AWS: Smithy: CreateImportTask.importFilter: ImportFilter{startEventTime, endEventTime: Timestamp epoch-ms, range min 0}; modeled errors include InvalidParameterException (400) and ResourceNotFoundException (400). Recorded behavior: 400 __type 'InvalidParameterException', message 'StartEventTime must be after <bound>' — fixed text 'StartEventTime must be after ' plus one variable part, the earliest permitted epoch-ms bound taken from the import source's state (1615449600000 in this run). Emulator: 400 __type 'ResourceNotFoundException', message 'The specified event data store does not exist.' — it fails to resolve the import source at all and so never reaches the time-bound check. Why: a client distinguishing a bad time window (retry with a corrected filter) from a missing source (abort) takes the wrong branch, and error-code-based retry logic misclassifies the failure. Fix: the CreateImportTask handler's importSourceArn resolution and its importFilter validation. Traces: logs-create-import-task-filter-time-bounds#task#2.

Cause 2 of 7 — CreateImportTask with startEventTime after endEventTime. AWS: 400 InvalidParameterException, message 'StartEventTime must be before EndEventTime' — entirely fixed text, no variable parts. Emulator: 400 with message 'The startEventTime must be less than or equal to endEventTime.' — emulator wording, and it states a different (non-strict) rule. Why: a client asserting on or logging AWS's message text sees a message AWS never emits. Fix: the CreateImportTask handler's importFilter validation message. Traces: logs-create-import-task-filter-time-bounds#task#5.

Cause 3 of 7 — CreateDelivery tag-value pattern refusal. AWS: Smithy: CreateDelivery.tags: Tags map, length 1..50, value constrained to length 0..256 and pattern ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$. Recorded 400 message: "1 validation error detected: Value at 'tags' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$]" — fixed text with 'tags' (the top-level member name) as the only variable part; AWS reports the whole constraint set for the map value and does NOT echo the offending value or a per-entry index path. Emulator: "1 validation error detected: Value 'ops#blue' at 'content.tags.1.member.value' failed to satisfy constraint: Member must satisfy regular expression pattern: ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$" — it echoes the rejected value, uses an internal 'content.tags.<n>.member.value' path and reports one clause instead of three. Why: clients and SDK test suites that match AWS's aggregate constraint text fail, and echoing the tag value leaks the request value into a message AWS keeps value-free. Fix: the CreateDelivery request validator's constraint-violation message formatter. Traces: logs-create-delivery-tag-value-pattern#task#5. (Open issue 20261127T155721Z-logs-10-net-new-causes-where-a-documented... covers constraints that are NOT ENFORCED on CreateDelivery; this cause is an enforced constraint with the wrong message, and that issue carries no replay key for this step.)

Cause 4 of 7 — DescribeImportTasks does not validate importSourceArn. AWS: Smithy: DescribeImportTasks.importSourceArn: Arn; modeled errors include InvalidParameterException (400). Recorded: 400 __type 'InvalidParameterException', message 'The EventDataStore value must be a valid EventDataStore ARN.' — entirely fixed text. Emulator: 200 with an imports list and no error members at all. Why: a malformed ARN silently returns an empty/unrelated result set instead of being refused, so a client never learns its identifier is invalid. Fix: the DescribeImportTasks handler's input validation. Traces: logs-describe-import-tasks-filter-validation#task#5 (cluster also covers task#6).

Cause 5 of 7 — StartQuery's MalformedQueryException body carries an AWS-SDK-v1 client envelope. AWS: the wire body's message is the parser diagnostic only — fixed text 'unexpected symbol found' with the symbol, line and position as its variable parts; the '(Service: ...; Status Code: ...; Error Code: ...; Request ID: ...; Proxy: null)' suffix is composed by the Java SDK on the CLIENT side and never appears in the serialized error body. Emulator: $.message is 'unexpected symbol found | at line 1 and position 105 (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <uuid>; Proxy: null)' — the SDK envelope (and a request id) is appended INTO the wire message. The divergence reported here is the appended envelope, not the per-run request-id value inside it. Why: every client that surfaces the message re-wraps an already-wrapped string, and anything parsing the diagnostic (position offsets, symbol) must strip text AWS does not send. Fix: the StartQuery error serializer for MalformedQueryException. Traces: logs-log-group-query-discovery#task#6. (Open issues 20261127T155721Z-logs-startquery-performs-no-query-validation... and 20261207T114511Z-logs-insights-startquery-3-net-new-causes... concern refusals that do not happen and wrong-arity wording; neither carries this step's replay key.)

Cause 6 of 7 — TestTransformer first-processor refusal wording. AWS: Smithy: TestTransformer.transformerConfig: Processors (1..20), modeled error InvalidParameterException (400). Recorded 400 message, entirely fixed text: 'Transformer config should begin with parser. Allowed parsers are parsePostgres, parseWAF, parseCloudfront, parseCloudfrontOCSF, parseRoute53, parseLambda, parseVPC, parseSyslog, parseRDS, parseCiscoFTD, parseF5BigIP, parseCiscoISE, parseForescoutNac, parseInfobloxDDI, parseToOCSF, parseJSON, grok, csv, parseKeyValue'. Emulator: 'The first processor in a transformer must be a parse-type processor, one of csv, grok, parseCloudfront, parseJSON, parseKeyValue, parsePostgres, parseRoute53, parseToOCSF, parseVPC, parseWAF; this transformer begins with addKeys.' — different fixed text, a shorter parser list (it omits parseCloudfrontOCSF, parseLambda, parseSyslog, parseRDS, parseCiscoFTD, parseF5BigIP, parseCiscoISE, parseForescoutNac, parseInfobloxDDI) and an extra clause naming the offending processor. Why: the message is the only place AWS advertises the legal parser set, so a client reading it believes nine supported parsers do not exist. Fix: the TestTransformer (and PutTransformer) config validator's message. Traces: logs-test-transformer-invalid-config-error#task#1 (cluster also covers logs-transformer-dry-run-test#task#2 and logs-transformer-test-errors#task#1).

Cause 7 of 7 — TestTransformer accepts a log event its parser cannot parse. AWS: 400 InvalidParameterException, message 'Failed to parse the log event for Processor: JsonParserProcessor. Error occurred while parsing source value: null' — fixed text with the processor class name as the variable part. Emulator: 200 with transformedLogs and no __type/message. Why: a caller dry-running a transformer against a malformed sample is told the transformer works, so a transformer that will fail at ingest is put into production. Fix: the TestTransformer handler's per-processor parse-failure path. Traces: logs-test-transformer-malformed-log-message#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1.

logs-create-import-task-filter-time-bounds#task#2 (CreateImportTask, 400 -> 400): $.__type: expected 'InvalidParameterException', got 'ResourceNotFoundException'; $.message: expected 'StartEventTime must be after 1615449600000', got 'The specified event data store does not exist.'

#task#5 (CreateImportTask, 400 -> 400): $.message: expected 'StartEventTime must be before EndEventTime', got 'The startEventTime must be less than or equal to endEventTime.'

logs-create-delivery-tag-value-pattern#task#5 (CreateDelivery, 400 -> 400): $.message: expected "1 validation error detected: Value at 'tags' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$]", got "1 validation error detected: Value 'ops#blue' at 'content.tags.1.member.value' failed to satisfy constraint: Member must satisfy regular expression pattern: ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$"

logs-describe-import-tasks-filter-validation#task#5 (DescribeImportTasks): status expected 400, got 200; $.__type missing (expected 'InvalidParameterException'); $.message missing (expected 'The EventDataStore value must be a valid EventDataStore ARN.').

logs-log-group-query-discovery#task#6 (StartQuery, 400 -> 400): $.message got 'unexpected symbol found | at line 1 and position 105 (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: 594b21c5-014c-4a33-a3a6-2a46d80ebd0e; Proxy: null)' — the SDK-v1 envelope is inside the wire message; the recorded body asserts shape only for this member.

logs-test-transformer-invalid-config-error#task#1 (TestTransformer, 400 -> 400): $.message: expected 'Transformer config should begin with parser. Allowed parsers are parsePostgres, parseWAF, parseCloudfront, parseCloudfrontOCSF, parseRoute53, parseLambda, parseVPC, parseSyslog, parseRDS, parseCiscoFTD, parseF5BigIP, parseCiscoISE, parseForescoutNac, parseInfobloxDDI, parseToOCSF, parseJSON, grok, csv, parseKeyValue', got 'The first processor in a transformer must be a parse-type processor, one of csv, grok, parseCloudfront, parseJSON, parseKeyValue, parsePostgres, parseRoute53, parseToOCSF, parseVPC, parseWAF; this transformer begins with addKeys.'

logs-test-transformer-malformed-log-message#task#1 (TestTransformer): status expected 400, got 200; $.__type missing (expected 'InvalidParameterException'); $.message missing (expected 'Failed to parse the log event for Processor: JsonParserProcessor. Error occurred while parsing source value: null').

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay: logs-create-import-task-filter-time-bounds#task#2 and #task#5; logs-create-delivery-tag-value-pattern#task#5; logs-describe-import-tasks-filter-validation#task#5; logs-log-group-query-discovery#task#6; logs-test-transformer-invalid-config-error#task#1; logs-test-transformer-malformed-log-message#task#1.
3. Compare HTTP status, $.__type and $.message with the recorded AWS responses.
4. Observe: one refusal with the wrong __type, two requests accepted with 200 that AWS refuses with 400 InvalidParameterException, and four messages whose fixed text is not AWS's.
