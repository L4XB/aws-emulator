Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatch-set-alarm-state-name-and-reason-length-edges
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatch-set-alarm-state-name-and-reason-length-edges cloudwatch-describe-anomaly-detectors-id-count-and-namespace-length-edges cw-disassociate-dataset-kms-key-identifier-2049-refused cw-get-dataset-identifier-2049-refused cw-put-insight-rule-name-129-and-state-33-refused
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch|SetAlarmState|4xx->4xx|$.message
Issue-Key: cloudwatch|DescribeAnomalyDetectors|4xx->4xx|$.__type
Issue-Key: cloudwatch|DescribeAnomalyDetectors|4xx->4xx|$.message
Issue-Key: cloudwatch|DescribeAnomalyDetectors|4xx->4xx|$headers.x-amzn-query-error
Issue-Key: cloudwatch|DisassociateDatasetKmsKey|4xx->4xx|$.message
Issue-Key: cloudwatch|GetDataset|4xx->4xx|$.message
Issue-Key: cloudwatch|PutInsightRule|4xx->4xx|$.__type
Issue-Key: cloudwatch|PutInsightRule|4xx->4xx|$.message
Issue-Key: cloudwatch|PutInsightRule|4xx->4xx|$headers.x-amzn-query-error
Issue-Commit: ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd

# Validation refusals on the cloudwatch endpoint carry the wrong exception type and reworded messages

> _Note: this issue was identified against the code base at commit `ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetAlarmState

## Description
These five clusters are reported by the replay under the service token 'cloudwatch' (rather than 'monitoring'), and all five are input-validation refusals whose error identity or message text diverges: the emulator picks the wrong exception class, or substitutes its generic constraint sentence for CloudWatch's own. Status is already correct in every case. 5 causes are bundled here; all 5 must be closed.

Cause 1 of 5 - SetAlarmState alarm name over the length bound.
AWS: Smithy: SetAlarmState.AlarmName targets AlarmName @length 1..255. Recorded refusal: 400 with message 'Each alarm name must be at most 255 characters long' - the whole string is fixed text and interpolates nothing, in particular not the offending name.
Emulator: the generic form "1 validation error detected: Value '<name>' at 'alarmName' failed to satisfy constraint: Member must have length less than or equal to 255".
Why: clients that classify a bad alarm name by matching the message text never match, and the emulator reflects the caller's whole name back into the error.
Fix: SetAlarmState validation - emit CloudWatch's fixed alarm-name-length sentence.
Traces: cloudwatch-set-alarm-state-name-and-reason-length-edges#task#2

Cause 2 of 5 - DescribeAnomalyDetectors raises InvalidParameterValueException where AWS raises ValidationException.
AWS: Smithy: DescribeAnomalyDetectors.AnomalyDetectorIds is a list @length 0..50 with member AnomalyDetectorId @length 1..128 @pattern ^[A-Za-z0-9_./:%()+-]+$; its modeled client errors are InvalidNextToken and InvalidParameterValueException. Recorded for an over-long id list: 400, __type 'com.amazon.coral.validate#ValidationException', header x-amzn-query-error 'ValidationError;Sender', message of the aggregated form "1 validation error detected: Value '[<the whole id list>]' at 'anomalyDetectorIds' failed to satisfy constraint: Member must satisfy constraint: [...]".
Emulator: __type 'com.amazon.coral.service#InvalidParameterValueException' with its own message and header.
Why: this is the reverse of the substitution the emulator makes elsewhere - here it upgrades a shape-constraint failure into a service parameter error, so a client that distinguishes 'my request is malformed' from 'this parameter value is unacceptable' is told the wrong one.
Fix: DescribeAnomalyDetectors validation - constraint failures on modeled members must surface as ValidationException with the ValidationError;Sender header.
Traces: cloudwatch-describe-anomaly-detectors-id-count-and-namespace-length-edges#task#2

Cause 3 of 5 - DisassociateDatasetKmsKey over-long DatasetIdentifier message does not aggregate both broken constraints.
AWS: Smithy: DatasetIdentifier @required @length 1..2048 @pattern ^(default|arn:[a-zA-Z0-9-]+:cloudwatch:[a-zA-Z0-9-]*:\d{12}:dataset/default)$. A 2049-character non-ARN value breaks BOTH, so AWS returns '2 validation errors detected: ' followed by the two clauses, separated by '; ', each quoting the complete offending value at 'datasetIdentifier'. Fixed text: the 'N validation errors detected: ' frame and the two clauses; variable part: the value from the request and the pattern/bound from the model.
Emulator: $.message is the only divergent key for this step - the emulator does not reproduce AWS's two-error aggregation over the full value.
Why: a caller is told about one violation and may 'fix' only the length, then be refused again for the pattern.
Fix: the shared ValidationException message builder as reached from DisassociateDatasetKmsKey - report every broken constraint for the member in one message.
Traces: cw-disassociate-dataset-kms-key-identifier-2049-refused#task#1

Cause 4 of 5 - GetDataset over-long DatasetIdentifier, same missing aggregation.
AWS: recorded: '2 validation errors detected: ' with both the pattern and the min/max-length clauses, quoting the complete identifier at 'datasetIdentifier'.
Emulator: $.message diverges in the same way as cause 3.
Fix: same builder, reached from GetDataset validation.
Traces: cw-get-dataset-identifier-2049-refused#task#1

Cause 5 of 5 - PutInsightRule refuses a 129-character RuleName with a length message instead of CloudWatch's INVALID_RULE_NAME refusal.
AWS: Smithy: PutInsightRule.RuleName @required @length 1..128 @pattern ^[\x20-\x7E]+$; modeled error InvalidParameterValueException (awsQueryError InvalidParameterValue, 400). Recorded: 400, __type 'com.amazon.coral.service#InvalidParameterValueException', header 'InvalidParameterValue;Sender', message INVALID_RULE_NAME: RuleName "<ruleName>" does not match the pattern: [A-Za-z0-9][A-Za-z0-9\-\_\.]{0,126}[A-Za-z0-9] . Fixed text: 'INVALID_RULE_NAME: RuleName "' and '" does not match the pattern: [A-Za-z0-9][A-Za-z0-9\-\_\.]{0,126}[A-Za-z0-9]'; variable part: the rule name from the request. AWS always attributes the refusal to the name pattern, never to a bare length bound.
Emulator: __type 'com.amazon.coral.validate#ValidationException', header 'ValidationError;Sender', message "1 validation error detected: Value '<name>' at 'ruleName' failed to satisfy constraint: Member must have length less than or equal to 128".
Why: wrong error class for SDK dispatch, and the message names the wrong rule, so a caller shortening the name can still be refused for a disallowed character with no warning.
Fix: PutInsightRule validation - one shared rule-name predicate raising InvalidParameterValueException with the INVALID_RULE_NAME text.
Traces: cw-put-insight-rule-name-129-and-state-33-refused#task#1

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 90.5%). All five clusters carry service='cloudwatch' and are 400 -> 400.

Cause 1 - cloudwatch-set-alarm-state-name-and-reason-length-edges#task#2 (cluster also covers #task#3), SetAlarmState. $.message: expected 'Each alarm name must be at most 255 characters long', got "1 validation error detected: Value 'sim2real-probe-cwsas-5006ea20-nnnn...n' at 'alarmName' failed to satisfy constraint: Member must have length less than or equal to 255".

Cause 2 - cloudwatch-describe-anomaly-detectors-id-count-and-namespace-length-edges#task#2, DescribeAnomalyDetectors, divergence_key keys=$.__type,$.message,$headers.x-amzn-query-error. $.__type: expected 'com.amazon.coral.validate#ValidationException', got 'com.amazon.coral.service#InvalidParameterValueException'. $.message: expected the aggregated "1 validation error detected: Value '[257c4d8a-f1c1-450b-91b4-3bd8aef2e9a3, sim2real-probe-cwadi-x-772b00af-01, ...]' at 'anomalyDetectorIds' ..." form.

Cause 3 - cw-disassociate-dataset-kms-key-identifier-2049-refused#task#1 (cluster also covers #task#2), DisassociateDatasetKmsKey, keys=$.message. Expected "2 validation errors detected: Value 'kkkk...k' ..." (both clauses, full 2049-char value); got a differently-shaped message.

Cause 4 - cw-get-dataset-identifier-2049-refused#task#1 (cluster also covers #task#2), GetDataset, keys=$.message. Expected "2 validation errors detected: Value 'dddd...d' ..."; got a differently-shaped message.

Cause 5 - cw-put-insight-rule-name-129-and-state-33-refused#task#1 (cluster also covers #task#5), PutInsightRule. $.__type: expected 'com.amazon.coral.service#InvalidParameterValueException', got 'com.amazon.coral.validate#ValidationException'. $.message: expected 'INVALID_RULE_NAME: RuleName "sim2real-probe-cw-irnm-0a7ecd70-rrrr...r" does not match the pattern: [A-Za-z0-9][A-Za-z0-9\-\_\.]{0,126}[A-Za-z0-9]', got "1 validation error detected: Value 'sim2real-probe-cw-irnm-0a7ecd70-rrrr...r' at 'ruleName' failed to satisfy constraint: Member must have length less than or equal to 128". $headers.x-amzn-query-error: expected 'InvalidParameterValue;Sender', got 'ValidationError;Sender'.

Model citations: smithy_query operation=PutInsightRule (RuleName @required @length 1..128 @pattern ^[\x20-\x7E]+$, error InvalidParameterValueException/InvalidParameterValue/400), DescribeAnomalyDetectors (AnomalyDetectorIds list @length 0..50, member @length 1..128 @pattern ^[A-Za-z0-9_./:%()+-]+$), GetDataset (DatasetIdentifier @required @length 1..2048 @pattern ...) on the CloudWatch model.

## Steps to Reproduce
1. Clone and boot the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 corpus and filter the divergences with service='cloudwatch'.
3. SetAlarmState with a 256-character AlarmName -> expect 400 'Each alarm name must be at most 255 characters long'.
4. DescribeAnomalyDetectors with an over-long AnomalyDetectorIds list -> expect ValidationException / 'ValidationError;Sender' with the aggregated 'anomalyDetectorIds' message.
5. DisassociateDatasetKmsKey and GetDataset with a 2049-character non-ARN DatasetIdentifier -> expect '2 validation errors detected: ' naming both the pattern and the length clause, quoting the full value.
6. PutInsightRule with a 129-character RuleName -> expect 400 InvalidParameterValueException 'INVALID_RULE_NAME: RuleName "<name>" does not match the pattern: ...'
