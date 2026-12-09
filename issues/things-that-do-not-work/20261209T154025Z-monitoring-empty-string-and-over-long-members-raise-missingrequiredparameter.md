Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatch-dataset-identifier-length-bounds
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatch-dataset-identifier-length-bounds cwad-detector-ids-128-chars-accepted-129-rejected cwae-alarm-metrics-expression-2048-accepted-2049-rejected cwmr-list-mute-rules-alarm-name-255-accepted-256-rejected cwms-include-filter-metric-name-255-accepted-256-rejected cwed-entity-metric-dimension-value-1024-accepted-1025-rejected
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|AssociateDatasetKmsKey|4xx->4xx|$.__type
Issue-Key: monitoring|AssociateDatasetKmsKey|4xx->4xx|$headers.x-amzn-query-error
Issue-Key: monitoring|DescribeAnomalyDetectors|4xx->4xx|$.__type
Issue-Key: monitoring|DescribeAnomalyDetectors|4xx->4xx|$headers.x-amzn-query-error
Issue-Key: monitoring|PutMetricAlarm|4xx->4xx|$.__type
Issue-Key: monitoring|ListAlarmMuteRules|4xx->4xx|$.__type
Issue-Key: monitoring|ListAlarmMuteRules|4xx->4xx|$.message
Issue-Key: monitoring|ListAlarmMuteRules|4xx->4xx|$headers.x-amzn-query-error
Issue-Key: monitoring|PutMetricStream|4xx->4xx|$.__type
Issue-Key: monitoring|PutMetricStream|4xx->4xx|$headers.x-amzn-query-error
Issue-Key: monitoring|PutMetricData|4xx->4xx|$.__type
Issue-Key: monitoring|PutMetricData|4xx->4xx|$.message
Issue-Key: monitoring|PutMetricData|4xx->4xx|$headers.x-amzn-query-error
Issue-Key: monitoring|GetMetricStatistics|4xx->4xx|$.__type
Issue-Key: monitoring|GetMetricStatistics|4xx->4xx|$.message
Issue-Key: monitoring|GetMetricStatistics|4xx->4xx|$headers.x-amzn-query-error
Issue-Related: 20261029T203422Z-monitoring-cloudwatch-alarm-writes-and-pagination-skip-validation-or.md
Issue-Related: 20261102T112036Z-monitoring-cloudwatch-validationexception-messages-drop-the-offending-value-and.md
Issue-Related: 20261209T154025Z-monitoring-validationexception-messages-truncate-the-offending-value-and-omit.md
Issue-Commit: ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd

# Empty-string and over-long members raise MissingRequiredParameter or ValidationException where CloudWatch raises otherwise

> _Note: this issue was identified against the code base at commit `ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateDatasetKmsKey

## Description
The emulator classifies member-level constraint violations by the wrong exception type in two opposite directions. (a) A member that is PRESENT but empty ('' or []) is reported as MissingRequiredParameterException ('MissingParameter;Sender'), where AWS reports ValidationException ('ValidationError;Sender') naming the minimum-length constraint the empty value broke. (b) A dimension Value over its length bound is reported as ValidationException, where AWS reports InvalidParameterValueException ('InvalidParameterValue;Sender') with a hand-written 'must be shorter than N characters' sentence. Status is 400 in every case, so the __type, the x-amzn-query-error header and the message are the whole divergence. 7 causes are bundled here; all 7 must be closed.

Cause 1 of 7 - AssociateDatasetKmsKey with DatasetIdentifier = ''.
AWS: Smithy: DatasetIdentifier @required, @length 1..2048, @pattern ^(default|arn:[a-zA-Z0-9-]+:cloudwatch:[a-zA-Z0-9-]*:\d{12}:dataset/default)$. An empty string is present, so it is a validation failure against BOTH constraints: __type 'com.amazon.coral.validate#ValidationException', header 'ValidationError;Sender', message "2 validation errors detected: Value '' at 'datasetIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: (default|arn:[a-zA-Z0-9-]+:cloudwatch:[a-zA-Z0-9-]*:\d{12}:dataset/default); Value '' at 'datasetIdentifier' failed to satisfy constraint: Member must have length greater than or equal to 1". Fixed text: the 'N validation errors detected: ' frame, the two clauses and their order (pattern, then min length), separated by '; '. Variable parts: the empty value, the member path, the pattern and bound from the model.
Emulator: __type 'com.amazon.coral.service#MissingRequiredParameterException', header 'MissingParameter;Sender', message 'The parameter DatasetIdentifier is required.'
Why: a client that sends an empty identifier is told the parameter is missing, so its repair path adds a parameter it already sent; and code catching ValidationException to surface field-level errors never sees one.
Fix: AssociateDatasetKmsKey validation - the required-member check must not swallow a present empty value; it must fall through to constraint validation.
Traces: cloudwatch-dataset-identifier-length-bounds#task#3

Cause 2 of 7 - DescribeAnomalyDetectors with an empty AnomalyDetectorIds member.
AWS: Smithy: AnomalyDetectorIds member AnomalyDetectorId @length 1..128 @pattern ^[A-Za-z0-9_./:%()+-]+$. Recorded: ValidationException, 'ValidationError;Sender', "1 validation error detected: Value '[]' at 'anomalyDetectorIds' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [A-Za-z0-9_./:%()+-]+]".
Emulator: MissingRequiredParameterException / 'MissingParameter;Sender' / 'The parameter AnomalyDetectorIds.member.1 is required.'
Fix: DescribeAnomalyDetectors validation - same required-vs-empty confusion, plus the collection-path aggregation.
Traces: cwad-detector-ids-128-chars-accepted-129-rejected#task#5

Cause 3 of 7 - PutMetricAlarm with Metrics[2].Expression = ''.
AWS: recorded: ValidationException, 'ValidationError;Sender', "1 validation error detected: Value '' at 'metrics.2.member.expression' failed to satisfy constraint: Member must have length greater than or equal to 1" - fixed frame and clause, variable member path and empty value.
Emulator: MissingRequiredParameterException / 'MissingParameter;Sender' / 'The parameter Metrics.member.2.Expression is required.'
Why: Expression is optional on a MetricDataQuery (it is the metric-math alternative to Metric), so 'is required' is doubly wrong - the member is not required, it merely may not be empty.
Fix: PutMetricAlarm validation of the Metrics member.
Traces: cwae-alarm-metrics-expression-2048-accepted-2049-rejected#task#4

Cause 4 of 7 - ListAlarmMuteRules with AlarmName = ''.
AWS: recorded: ValidationException, 'ValidationError;Sender', "1 validation error detected: Value '' at 'alarmName' failed to satisfy constraint: Member must have length greater than or equal to 1".
Emulator: MissingRequiredParameterException / 'MissingParameter;Sender' / 'The parameter AlarmName is required.'
Fix: ListAlarmMuteRules validation.
Traces: cwmr-list-mute-rules-alarm-name-255-accepted-256-rejected#task#5

Cause 5 of 7 - PutMetricStream with an empty IncludeFilters[1].MetricNames member.
AWS: recorded: ValidationException, 'ValidationError;Sender', "1 validation error detected: Value '[]' at 'includeFilters.1.member.metricNames' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 1]".
Emulator: MissingRequiredParameterException / 'MissingParameter;Sender' / 'The parameter IncludeFilters.member.1.MetricNames.member.1 is required.'
Fix: PutMetricStream validation of the include-filter metric names.
Traces: cwms-include-filter-metric-name-255-accepted-256-rejected#task#11

Cause 6 of 7 - PutMetricData dimension Value over 1024 characters uses the wrong class and wording.
AWS: recorded: 400, __type 'com.amazon.coral.service#InvalidParameterValueException', header 'InvalidParameterValue;Sender', message 'The parameter EntityMetricData.member.1.MetricData.member.1.Dimensions.member.1.Value must be shorter than 1025 characters.' Fixed text: 'The parameter ' / ' must be shorter than 1025 characters.' Variable part: the fully-qualified Query-protocol member path of the offending dimension value (its indices come from the request). AWS does NOT echo the offending value here.
Emulator: ValidationException / 'ValidationError;Sender' / the generic "1 validation error detected: Value '<value, elided with ... [1025 bytes]>' at 'entityMetricData.1.member.metricData.1.member.dimensions.1.member.value' failed to satisfy constraint: Member must have length less than or equal to 1024".
Why: PutMetricData is a hot write path; clients that classify InvalidParameterValueException as a permanent, drop-the-datapoint failure and ValidationException as something else will mis-route the record, and the emulator reflects up to a kilobyte of caller data back into the error.
Fix: PutMetricData validation - raise InvalidParameterValueException with CloudWatch's 'must be shorter than 1025 characters' sentence.
Traces: cwed-entity-metric-dimension-value-1024-accepted-1025-rejected#task#2

Cause 7 of 7 - GetMetricStatistics dimension Value over 1024 characters, same substitution on the read path.
AWS: recorded: 400, InvalidParameterValueException, 'InvalidParameterValue;Sender', message 'The parameter Dimensions.member.1.Value must be shorter than 1025 characters.' (note the path is relative to this operation's own input, not the PutMetricData nesting).
Emulator: ValidationException / 'ValidationError;Sender' / the generic elided-value message at 'dimensions.1.member.value'.
Fix: GetMetricStatistics validation - share the dimension-value check with cause 6.
Traces: cwed-entity-metric-dimension-value-1024-accepted-1025-rejected#task#5

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 90.5%). Every cluster below is 400 -> 400; the divergent keys are $.__type, $.message and $headers.x-amzn-query-error.

Cause 1 - cloudwatch-dataset-identifier-length-bounds#task#3, AssociateDatasetKmsKey. __type: expected 'com.amazon.coral.validate#ValidationException', got 'com.amazon.coral.service#MissingRequiredParameterException'. message: expected "2 validation errors detected: Value '' at 'datasetIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: (default|arn:[a-zA-Z0-9-]+:cloudwatch:[a-zA-Z0-9-]*:\d{12}:dataset/default); Value '' at 'datasetIdentifier' failed to satisfy constraint: Member must have length greater than or equal to 1", got 'The parameter DatasetIdentifier is required.'. header: expected 'ValidationError;Sender', got 'MissingParameter;Sender'.
Cause 2 - cwad-detector-ids-128-chars-accepted-129-rejected#task#5, DescribeAnomalyDetectors. expected "1 validation error detected: Value '[]' at 'anomalyDetectorIds' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [A-Za-z0-9_./:%()+-]+]", got 'The parameter AnomalyDetectorIds.member.1 is required.'; same __type/header flip.
Cause 3 - cwae-alarm-metrics-expression-2048-accepted-2049-rejected#task#4, PutMetricAlarm. expected "1 validation error detected: Value '' at 'metrics.2.member.expression' failed to satisfy constraint: Member must have length greater than or equal to 1", got 'The parameter Metrics.member.2.Expression is required.'; same flip.
Cause 4 - cwmr-list-mute-rules-alarm-name-255-accepted-256-rejected#task#5, ListAlarmMuteRules. expected "1 validation error detected: Value '' at 'alarmName' failed to satisfy constraint: Member must have length greater than or equal to 1", got 'The parameter AlarmName is required.'; same flip.
Cause 5 - cwms-include-filter-metric-name-255-accepted-256-rejected#task#11, PutMetricStream. expected "1 validation error detected: Value '[]' at 'includeFilters.1.member.metricNames' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 1]", got 'The parameter IncludeFilters.member.1.MetricNames.member.1 is required.'; same flip.
Cause 6 - cwed-entity-metric-dimension-value-1024-accepted-1025-rejected#task#2, PutMetricData. __type: expected 'com.amazon.coral.service#InvalidParameterValueException', got 'com.amazon.coral.validate#ValidationException'. message: expected 'The parameter EntityMetricData.member.1.MetricData.member.1.Dimensions.member.1.Value must be shorter than 1025 characters.', got "1 validation error detected: Value 'sim2real-probe-cwed-xxxx... [1025 bytes]' at 'entityMetricData.1.member.metricData.1.member.dimensions.1.member.value' failed to satisfy constraint: Member must have length less than or equal to 1024". header: expected 'InvalidParameterValue;Sender', got 'ValidationError;Sender'.
Cause 7 - cwed-entity-metric-dimension-value-1024-accepted-1025-rejected#task#5, GetMetricStatistics. message: expected 'The parameter Dimensions.member.1.Value must be shorter than 1025 characters.', got the generic ValidationException form at 'dimensions.1.member.value'; same __type/header flip as cause 6.

Model citations: smithy_query operation=GetDataset (DatasetIdentifier @required @length 1..2048 @pattern ...), DescribeAnomalyDetectors (AnomalyDetectorIds member @length 1..128 @pattern ^[A-Za-z0-9_./:%()+-]+$), PutAnomalyDetector/PutInsightRule error lists showing both InvalidParameterValueException (InvalidParameterValue) and MissingRequiredParameterException (MissingParameter) as modeled client errors.

## Steps to Reproduce
1. Clone and boot the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 corpus.
3. For causes 1-5, send the operation with the named member present but empty ('' for strings, [] / an empty member for lists) and compare __type, x-amzn-query-error and message: AWS returns ValidationException naming the min-length (and pattern) constraint, the emulator returns MissingRequiredParameterException.
4. For causes 6-7, send a Dimensions value of 1025 characters to PutMetricData (nested under EntityMetricData) and to GetMetricStatistics: AWS returns InvalidParameterValueException 'The parameter <path> must be shorter than 1025 characters.'
