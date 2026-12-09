Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatch-tag-resource-arn-length-edge
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatch-tag-resource-arn-length-edge cloudwatch-untag-resource-arn-length-edge cw-composite-alarm-description-1024-accepted-1025-refused cwedge-describe-alarm-history-name-and-contributor-length cloudwatch-dataset-identifier-length-bounds cloudwatch-resource-metrics-delete-arn-length-edge cloudwatch-resource-metrics-get-arn-length-edge cloudwatch-update-resource-metrics-arn-2048-and-one-selection-bounds cloudwatch-resource-metrics-configuration-metric-name-255-passes-256-rejected cwad-detector-ids-128-chars-accepted-129-rejected
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|TagResource|4xx->4xx|$.message
Issue-Key: monitoring|UntagResource|4xx->4xx|$.message
Issue-Key: monitoring|PutCompositeAlarm|4xx->4xx|$.message
Issue-Key: monitoring|DescribeAlarmHistory|2xx->2xx|$.AlarmHistoryItems[*].HistorySummary
Issue-Key: monitoring|AssociateDatasetKmsKey|4xx->4xx|$.message
Issue-Key: monitoring|DeleteResourceMetricsConfiguration|4xx->4xx|$.message
Issue-Key: monitoring|GetResourceMetricsConfiguration|4xx->4xx|$.message
Issue-Key: monitoring|UpdateResourceMetricsConfiguration|4xx->4xx|$.message
Issue-Key: monitoring|CreateResourceMetricsConfiguration|4xx->4xx|$.message
Issue-Key: monitoring|DescribeAnomalyDetectors|4xx->4xx|$.message
Issue-Commit: ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd

# ValidationException messages truncate the offending value and omit the aggregated collection constraints

> _Note: this issue was identified against the code base at commit `ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
The emulator's shared ValidationException message builder differs from AWS's in two systematic ways: (a) it ELIDES a long offending value, replacing the tail with a literal '... [<n> bytes]' marker, where AWS quotes the value in full; and (b) for a violation inside a list it reports the single failing element's path with one constraint clause, where AWS reports the containing collection's path with the member type's complete bracketed constraint set. The same builder also truncates a value that is echoed into a successful response body. The message is a requirement, so each site is a defect. 10 causes are bundled here; all 10 must be closed.

This is distinct from the open issue 20261102T112036Z-monitoring-cloudwatch-validationexception-messages-drop-the-offending-value-and.md, which covers messages that drop the value entirely and re-sort enum sets; the causes below are the elision/aggregation sites that issue's replay key does not reach.

Cause 1 of 10 - TagResource ResourceARN over the length bound.
AWS: Smithy: TagResource.ResourceARN @required, targets AmazonResourceName @length 1..1024; modeled errors include InvalidParameterValueException (400) and ResourceNotFoundException (404). Recorded refusal: 400 with "1 validation error detected: Value '<the complete offending ARN>' at 'resourceARN' failed to satisfy constraint: Member must have length less than or equal to 1024". Fixed text: the frame and the clause 'Member must have length less than or equal to 1024'; variable part: the ARN exactly as sent, in full, and the bound from the model.
Emulator: the same frame but with the value cut after roughly 250 characters and the suffix "... [1025 bytes]" appended.
Why: the message is the only place the rejected value is reported; a client that logs or re-parses it to repair the input gets a mangled value, and the '[N bytes]' marker is emulator-invented text no AWS client will ever see.
Fix: the shared ValidationException message builder - never elide the offending value.
Traces: cloudwatch-tag-resource-arn-length-edge#task#2

Cause 2 of 10 - UntagResource ResourceARN over the length bound, same elision.
AWS: recorded: the full ARN quoted at 'resourceARN' with 'Member must have length less than or equal to 1024'.
Emulator: value cut with "... [1025 bytes]".
Fix: same builder, reached from UntagResource validation.
Traces: cloudwatch-untag-resource-arn-length-edge#task#2

Cause 3 of 10 - PutCompositeAlarm AlarmDescription over the length bound, same elision.
AWS: Smithy: CompositeAlarm.AlarmDescription targets AlarmDescription @length 0..1024. Recorded refusal: 400 with the full 1025-character description quoted at 'alarmDescription' and the clause 'Member must have length less than or equal to 1024'.
Emulator: description cut after ~250 characters with "... [1025 bytes]".
Fix: same builder, reached from PutCompositeAlarm validation.
Traces: cw-composite-alarm-description-1024-accepted-1025-refused#task#2

Cause 4 of 10 - DescribeAlarmHistory truncates the alarm name inside a 200 response's HistorySummary.
AWS: Smithy: AlarmHistoryItem.HistorySummary targets HistorySummary @length 1..255, documented 'A summary of the alarm history, in text format.' Recorded: for an alarm-creation history item the summary is Alarm "<alarmName>" created - fixed text 'Alarm "' and '" created', variable part the alarm's full name from state.
Emulator: serves the summary with the alarm name cut off, so the closing '" created' is missing entirely and the text ends mid-name.
Why: this is a successful read, not an error - a client parsing HistorySummary to classify history items (the documented purpose of HistoryItemType/HistorySummary pairs) cannot find the 'created' token and sees a malformed quoted name.
Fix: the DescribeAlarmHistory serializer / history-summary formatter in alarm state - build the summary from the stored name without applying the error-message elision.
Traces: cwedge-describe-alarm-history-name-and-contributor-length#task#2

Cause 5 of 10 - AssociateDatasetKmsKey DatasetIdentifier over the length bound.
AWS: Smithy: DatasetIdentifier @required @length 1..2048 @pattern ^(default|arn:[a-zA-Z0-9-]+:cloudwatch:[a-zA-Z0-9-]*:\d{12}:dataset/default)$. Recorded refusal: 400 whose message quotes the complete offending identifier at 'datasetIdentifier'.
Emulator: $.message diverges for this step (the replay cluster flags $.message as the only mismatched key); it follows the same family as causes 1-3 - the identifier is not reproduced as AWS reproduces it.
Fix: same builder, reached from AssociateDatasetKmsKey validation.
Traces: cloudwatch-dataset-identifier-length-bounds#task#2

Cause 6 of 10 - DeleteResourceMetricsConfiguration ResourceARN over the length bound.
AWS: recorded: 400 whose message quotes the complete offending ARN at 'resourceARN' with the max-length clause.
Emulator: $.message diverges for this step, same family as causes 1-3.
Fix: same builder, reached from DeleteResourceMetricsConfiguration validation.
Traces: cloudwatch-resource-metrics-delete-arn-length-edge#task#2

Cause 7 of 10 - GetResourceMetricsConfiguration ResourceARN over the length bound, same as cause 6 on the read path.
AWS: recorded: 400 quoting the complete ARN at 'resourceARN'.
Emulator: $.message diverges, same family.
Fix: same builder, reached from GetResourceMetricsConfiguration validation.
Traces: cloudwatch-resource-metrics-get-arn-length-edge#task#2

Cause 8 of 10 - UpdateResourceMetricsConfiguration ResourceARN over the length bound, same as cause 6 on the update path.
AWS: recorded: 400 quoting the complete ARN at 'resourceARN'.
Emulator: $.message diverges, same family.
Fix: same builder, reached from UpdateResourceMetricsConfiguration validation.
Traces: cloudwatch-update-resource-metrics-arn-2048-and-one-selection-bounds#task#1

Cause 9 of 10 - CreateResourceMetricsConfiguration reports a bad MetricSelections[].IncludeMetrics member at the element path with one clause.
AWS: recorded: "1 validation error detected: Value '[<the whole includeMetrics list>]' at 'metricSelections.1.member.includeMetrics' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 1]" - the collection path, the list value, and BOTH member clauses in that order.
Emulator: '...includeMetrics.1.member' with only 'Member must have length less than or equal to 255'.
Why: a caller cannot tell whether an element was too long or empty, and the member index AWS never emits appears in the path.
Fix: the shared builder's collection handling - aggregate at the collection path with the member type's full constraint set.
Traces: cloudwatch-resource-metrics-configuration-metric-name-255-passes-256-rejected#task#2

Cause 10 of 10 - DescribeAnomalyDetectors reports a bad AnomalyDetectorIds member at the element path with one clause.
AWS: Smithy: DescribeAnomalyDetectors.AnomalyDetectorIds is a list @length 0..50 whose member AnomalyDetectorId is @length 1..128 @pattern ^[A-Za-z0-9_./:%()+-]+$. Recorded refusal: "1 validation error detected: Value '[<the whole id list>]' at 'anomalyDetectorIds' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [A-Za-z0-9_./:%()+-]+]" - all three clauses, the collection path, the full list.
Emulator: '<the one bad id>' at 'anomalyDetectorIds.2.member' with only the max-length clause.
Why: as cause 9, and the emulator's message hides the pattern rule entirely, so a caller with a space or '@' in an id is told nothing about it.
Fix: same builder; the modeled member constraints for AnomalyDetectorId must all be listed.
Traces: cwad-detector-ids-128-chars-accepted-129-rejected#task#4

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 90.5%). All ten clusters are status-matched (400 -> 400, or 200 -> 200 for cause 4); the divergence is the message/body text.

Cause 1 - cloudwatch-tag-resource-arn-length-edge#task#2, TagResource. $.message: expected "1 validation error detected: Value 'arn:aws:cloudwatch::000000000000:dashboard/sim2real-probe-cw-absent-dash-dddd...<full 1025 chars>' at 'resourceARN' failed to satisfy constraint: Member must have length less than or equal to 1024", got the same frame with "...dddd... [1025 bytes]".
Cause 2 - cloudwatch-untag-resource-arn-length-edge#task#2, UntagResource: identical expected/actual pair at 'resourceARN'.
Cause 3 - cw-composite-alarm-description-1024-accepted-1025-refused#task#2, PutCompositeAlarm. expected message quotes the full 1025-char description at 'alarmDescription'; got "Value 'Composite alarm description at the documented length limit. ... [1025 bytes]'".
Cause 4 - cwedge-describe-alarm-history-name-and-contributor-length#task#2, DescribeAlarmHistory, 200 -> 200. $.AlarmHistoryItems[0].HistorySummary: expected 'Alarm "sim2real-probe-cwedge-hist-len0edge1...len050a06f58" created', got 'Alarm "sim2real-probe-cwedge-hist-len0edge1...len05' (name cut, closing quote and ' created' absent).
Cause 5 - cloudwatch-dataset-identifier-length-bounds#task#2, AssociateDatasetKmsKey, 400 -> 400, divergence_key keys=$.message; expected message quotes the complete 'arn:aaaa...' identifier at 'datasetIdentifier'.
Cause 6 - cloudwatch-resource-metrics-delete-arn-length-edge#task#2, DeleteResourceMetricsConfiguration, 400 -> 400, keys=$.message; expected message quotes the complete 'arn:aws:ec2::000000000000:instance/i-0000...' ARN.
Cause 7 - cloudwatch-resource-metrics-get-arn-length-edge#task#2, GetResourceMetricsConfiguration, 400 -> 400, keys=$.message; same expected form.
Cause 8 - cloudwatch-update-resource-metrics-arn-2048-and-one-selection-bounds#task#1, UpdateResourceMetricsConfiguration, 400 -> 400, keys=$.message; expected message quotes the complete 'arn:aws:elasticache::000000000000:replicationgroup:...' ARN.
Cause 9 - cloudwatch-resource-metrics-configuration-metric-name-255-passes-256-rejected#task#2, CreateResourceMetricsConfiguration. expected "...Value '[Boundmmmm...x]' at 'metricSelections.1.member.includeMetrics' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 1]", got "...Value 'Boundmmmm...x' at 'metricSelections.1.member.includeMetrics.1.member' failed to satisfy constraint: Member must have length less than or equal to 255".
Cause 10 - cwad-detector-ids-128-chars-accepted-129-rejected#task#4, DescribeAnomalyDetectors. expected "...Value '[49266557-0c34-403a-8089-abdeea10b348, sim2real-probe-cwad-unknown-xxxx...f2429ac5]' at 'anomalyDetectorIds' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [A-Za-z0-9_./:%()+-]+]", got "...Value 'sim2real-probe-cwad-unknown-xxxx...f2429ac5' at 'anomalyDetectorIds.2.member' failed to satisfy constraint: Member must have length less than or equal to 255"-style single clause at the element path.

Model citations: smithy_query operation=TagResource (ResourceARN @required @length 1..1024), DescribeAnomalyDetectors (AnomalyDetectorIds list @length 0..50, member @length 1..128 @pattern ^[A-Za-z0-9_./:%()+-]+$), GetDataset (DatasetIdentifier @length 1..2048 + pattern), shape=AlarmHistoryItem (HistorySummary @length 1..255), shape=CompositeAlarm (AlarmDescription @length 0..1024).

## Steps to Reproduce
1. Clone and boot the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 corpus.
3. For causes 1-3 and 5-8, send the named operation with the member one byte over its modeled maximum and compare $.message: AWS quotes the value in full, the emulator appends '... [<n> bytes]' / otherwise reshapes it.
4. For cause 4, create an alarm with a 255-character name and read DescribeAlarmHistory: HistorySummary must be the complete 'Alarm "<name>" created'.
5. For causes 9-10, send a list whose single element violates a member constraint and compare the reported path (collection vs '.<i>.member') and the bracketed constraint set.
