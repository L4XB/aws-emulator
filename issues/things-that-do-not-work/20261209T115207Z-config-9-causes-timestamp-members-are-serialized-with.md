Issue-Source: trace-sweep-divergence
Issue-Trace: config-aggregation-authorization-tag-key-length
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: config-aggregation-authorization-tag-key-length config-aggregator-listing-unissued-next-token config-compliance-summary-resource-type-count-bound config-compliance-summary-resource-type-names config-conformance-pack-compliance-score-listing config-process-check-external-evaluation-and-result-deletion config-custom-lambda-rule-evaluation-results-deletion config-delivery-channel-put-status-and-delete
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config|PutAggregationAuthorization|2xx->2xx|$.AggregationAuthorization.CreationTime
Issue-Key: config|PutConfigurationAggregator|2xx->2xx|$.ConfigurationAggregator.CreationTime
Issue-Key: config|PutConfigurationAggregator|2xx->2xx|$.ConfigurationAggregator.LastUpdatedTime
Issue-Key: config|DescribeConfigurationAggregators|2xx->2xx|$.ConfigurationAggregators[*].CreationTime
Issue-Key: config|DescribeConfigurationAggregators|2xx->2xx|$.ConfigurationAggregators[*].LastUpdatedTime
Issue-Key: config|GetComplianceSummaryByResourceType|2xx->2xx|$.ComplianceSummariesByResourceType[*]
Issue-Key: config|GetComplianceSummaryByResourceType|2xx->2xx|$.ComplianceSummariesByResourceType[*].ComplianceSummary.ComplianceSummaryTimestamp
Issue-Key: config|DescribeConformancePackStatus|2xx->2xx|$.ConformancePackStatusDetails[*].LastUpdateCompletedTime
Issue-Key: config|DescribeConformancePackStatus|2xx->2xx|$.ConformancePackStatusDetails[*].LastUpdateRequestedTime
Issue-Key: config|GetComplianceDetailsByConfigRule|2xx->2xx|$.EvaluationResults[*].ConfigRuleInvokedTime
Issue-Key: config|GetComplianceDetailsByConfigRule|2xx->2xx|$.EvaluationResults[*].ResultRecordedTime
Issue-Key: config|DescribeDeliveryChannelStatus|2xx->2xx|$.DeliveryChannelsStatus[*].configSnapshotDeliveryInfo.nextDeliveryTime
Issue-Key: config|DescribeDeliveryChannelStatus|2xx->2xx|$.DeliveryChannelsStatus[*].configStreamDeliveryInfo.lastStatus
Issue-Key: config|DescribeDeliveryChannelStatus|2xx->2xx|$.DeliveryChannelsStatus[*].configStreamDeliveryInfo.lastStatusChangeTime
Issue-Commit: dd178cfefd033fb2abfbb5e5385601d1d190e8a2

# config: 9 causes — timestamp members are serialized with microsecond precision, and delivery-status enum casing diverges

> _Note: this issue was identified against the code base at commit `dd178cfefd033fb2abfbb5e5385601d1d190e8a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutAggregationAuthorization

## Description
Nine net-new causes, all of them in how AWS Config's awsJson1_1 responses render modelled `timestamp` members (and, in cause 9, one enum value alongside them). Every Config response timestamp the corpus touches is served with a resolution AWS never emits, so a fixture that asserts the SHAPE of the instant (value not asserted) fails on every one of them.

Shared root fault: Smithy shape `com.amazonaws.configservice#Date` (and the other timestamp targets: `OrderingTimestamp`, the conformance-pack `LastUpdate*` instants, `ComplianceSummary$ComplianceSummaryTimestamp`, `EvaluationResult` instants) is a `timestamp`. The service protocol is awsJson1_1 with no `@timestampFormat` override, so timestamps go on the wire as epoch-seconds numbers. Recorded AWS responses carry those numbers at most at millisecond resolution; the emulator emits six fractional digits (microseconds), e.g. `1796816783.157335`, which is not a shape AWS ever produces. Hypothesis: the clock/state layer stores an f64 of seconds taken from a microsecond-resolution clock and the serializer writes it unrounded instead of truncating to milliseconds.

Cause 1 of 9: PutAggregationAuthorization — AggregationAuthorization.CreationTime.
  AWS: Smithy AggregationAuthorization$CreationTime -> Date (@timestamp); awsJson1_1 epoch-seconds. The recording asserts the instant's shape, not its value.
  Emulator: serves `1796816783.157335` — microsecond precision — and the shape assertion fails.
  Why: a client that parses the instant (or a recorded-shape contract test) sees a number AWS does not produce; ms-vs-us resolution changes round-tripped values and digest/ETag-style comparisons over the response.
  Fix: the shared timestamp serializer for this service's awsJson1_1 output (and the clock helper that stamps CreationTime in PutAggregationAuthorization's handler/state).
  Traces: config-aggregation-authorization-tag-key-length#task#1.

Cause 2 of 9: PutConfigurationAggregator — ConfigurationAggregator.CreationTime and .LastUpdatedTime.
  AWS: Smithy ConfigurationAggregator$CreationTime / $LastUpdatedTime -> Date (@timestamp), epoch-seconds, ms resolution in the recording.
  Emulator: both members serialized as `1796816695.8606372`.
  Why: same as cause 1, on the create response a client stores as the aggregator's creation instant.
  Fix: same serializer; the aggregator state record's stamping in PutConfigurationAggregator.
  Traces: config-aggregator-listing-unissued-next-token#setup#1.

Cause 3 of 9: DescribeConfigurationAggregators — ConfigurationAggregators[].CreationTime/.LastUpdatedTime.
  AWS: same two modelled timestamps, read back on the list path.
  Emulator: `1796816695.8606372` for both.
  Why: the read path reproduces the same unserializable-by-AWS resolution, so even a client that only lists aggregators sees it.
  Fix: same serializer; the read path of DescribeConfigurationAggregators.
  Traces: config-aggregator-listing-unissued-next-token#task#2.

Cause 4 of 9: GetComplianceSummaryByResourceType — every ComplianceSummariesByResourceType entry diverges.
  AWS: Smithy ComplianceSummaryByResourceType$ComplianceSummary -> ComplianceSummary, whose ComplianceSummaryTimestamp -> Date (@timestamp). The recording asserts each entry's shape with CompliantResourceCount/NonCompliantResourceCount capped counts and a shaped timestamp.
  Emulator: all 20 entries mismatch; within each entry the only differing field is ComplianceSummary.ComplianceSummaryTimestamp (`1796816729.5141852`), so the whole list element fails to match.
  Why: a client reading per-resource-type compliance gets no entry that matches AWS's shape, which also makes the entire list unusable for recorded-shape comparison.
  Fix: same serializer; the summary builder in GetComplianceSummaryByResourceType.
  Traces: config-compliance-summary-resource-type-count-bound#task#1.

Cause 5 of 9: GetComplianceSummaryByResourceType — single-entry read, same timestamp.
  AWS: as cause 4.
  Emulator: `$.ComplianceSummariesByResourceType[0].ComplianceSummary.ComplianceSummaryTimestamp` = `1796816758.4661124`.
  Why: as cause 4.
  Fix: as cause 4.
  Traces: config-compliance-summary-resource-type-names#task#1.

Cause 6 of 9: DescribeConformancePackStatus — ConformancePackStatusDetails[].LastUpdateRequestedTime/.LastUpdateCompletedTime.
  AWS: Smithy ConformancePackStatusDetail$LastUpdateRequestedTime / $LastUpdateCompletedTime -> Date (@timestamp), epoch-seconds.
  Emulator: `1796816713.1676536` and `1796816713.6676536`.
  Why: a poll-until-updated client parsing these instants reads a value AWS never serves; the pair is also what callers diff to measure deployment duration.
  Fix: same serializer; the status record stamping in the conformance-pack state.
  Traces: config-conformance-pack-compliance-score-listing#task#5 (cluster also covers config-process-check-external-evaluation-and-result-deletion#task#4).

Cause 7 of 9: GetComplianceDetailsByConfigRule — EvaluationResults[].ConfigRuleInvokedTime and .ResultRecordedTime.
  AWS: Smithy EvaluationResult$ConfigRuleInvokedTime / $ResultRecordedTime -> Date (@timestamp).
  Emulator: `1796816788.7068806` / `1796816790.2485023`.
  Why: evaluation-result instants are what a client uses to decide whether an evaluation is fresher than its trigger; the resolution AWS emits is not reproduced.
  Fix: same serializer; the evaluation-result record in the Config-rule evaluation state.
  Traces: config-custom-lambda-rule-evaluation-results-deletion#task#10.

Cause 8 of 9: GetComplianceDetailsByConfigRule — ResultRecordedTime on the external-evaluation path.
  AWS: as cause 7.
  Emulator: `1796816696.1532862`.
  Why: as cause 7; this is the path a PutExternalEvaluation caller reads back.
  Fix: as cause 7, on the external-evaluation result writer.
  Traces: config-process-check-external-evaluation-and-result-deletion#task#7 (cluster also covers #task#9 and #task#13).

Cause 9 of 9: DescribeDeliveryChannelStatus — timestamps AND configStreamDeliveryInfo.lastStatus casing.
  AWS: Smithy ConfigExportDeliveryInfo$nextDeliveryTime and ConfigStreamDeliveryInfo$lastStatusChangeTime -> Date (@timestamp). For the status token, recorded behavior only: the recording serves `configStreamDeliveryInfo.lastStatus` = `NOT_APPLICABLE` (upper snake case). Note the on-disk model's `DeliveryStatus` enum lists `Success`/`Failure`/`Not_Applicable`, i.e. the model's casing disagrees with what the service actually sent; the recording is the requirement.
  Emulator: nextDeliveryTime `1796903156.219962` and lastStatusChangeTime `1796816756.219962` (microsecond precision, cause-1 fault), and lastStatus `Not_Applicable` instead of `NOT_APPLICABLE`.
  Why: a client switching on the delivery status string compares against the token AWS sends; `Not_Applicable` matches no branch, so a 'stream delivery not applicable' channel is read as an unknown status.
  Fix: same timestamp serializer, plus the DeliveryStatus value rendered by the delivery-channel status serializer.
  Traces: config-delivery-channel-put-status-and-delete#task#8.

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 89.5%, 55 mismatched steps). Per cause, expected vs actual:
1. PutAggregationAuthorization 200->200: $.AggregationAuthorization.CreationTime expected <shaped-not-asserted>, got 1796816783.157335.
2. PutConfigurationAggregator 200->200: $.ConfigurationAggregator.CreationTime / .LastUpdatedTime expected <shaped-not-asserted>, got 1796816695.8606372.
3. DescribeConfigurationAggregators 200->200: $.ConfigurationAggregators[0].CreationTime / .LastUpdatedTime expected <shaped-not-asserted>, got 1796816695.8606372.
4. GetComplianceSummaryByResourceType 200->200: $.ComplianceSummariesByResourceType[0..19] all mismatch; e.g. expected {'ResourceType':'AWS::S3::Bucket','ComplianceSummary':{...,'ComplianceSummaryTimestamp':'<shaped-not-asserted>'}} vs got the same entry with ComplianceSummaryTimestamp 1796816729.5141852.
5. GetComplianceSummaryByResourceType 200->200: $.ComplianceSummariesByResourceType[0].ComplianceSummary.ComplianceSummaryTimestamp expected <shaped-not-asserted>, got 1796816758.4661124.
6. DescribeConformancePackStatus 200->200: $.ConformancePackStatusDetails[0].LastUpdateCompletedTime got 1796816713.6676536, .LastUpdateRequestedTime got 1796816713.1676536, both expected <shaped-not-asserted>.
7. GetComplianceDetailsByConfigRule 200->200: $.EvaluationResults[0].ConfigRuleInvokedTime got 1796816788.7068806, .ResultRecordedTime got 1796816790.2485023.
8. GetComplianceDetailsByConfigRule 200->200: $.EvaluationResults[0].ResultRecordedTime got 1796816696.1532862 (3 steps affected).
9. DescribeDeliveryChannelStatus 200->200: $.DeliveryChannelsStatus[0].configStreamDeliveryInfo.lastStatus expected 'NOT_APPLICABLE', got 'Not_Applicable'; .configSnapshotDeliveryInfo.nextDeliveryTime got 1796903156.219962; .configStreamDeliveryInfo.lastStatusChangeTime got 1796816756.219962.

Model evidence: smithy_query shape ConfigurationAggregator -> CreationTime/LastUpdatedTime target Date (timestamp); shape ComplianceSummary -> ComplianceSummaryTimestamp target Date (timestamp); service_info -> protocols ['awsJson1_1'], no timestampFormat override; shape DeliveryStatus -> values ['Success','Failure','Not_Applicable'] (disagrees with the recorded NOT_APPLICABLE).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: PutAggregationAuthorization and inspect AggregationAuthorization.CreationTime in the JSON body — it carries 6 fractional digits.
3. Causes 2-3: PutConfigurationAggregator, then DescribeConfigurationAggregators (fixture config-aggregator-listing-unissued-next-token, steps setup#1 and task#2).
4. Causes 4-5: GetComplianceSummaryByResourceType (fixtures config-compliance-summary-resource-type-count-bound#task#1, config-compliance-summary-resource-type-names#task#1).
5. Cause 6: PutConformancePack then DescribeConformancePackStatus (config-conformance-pack-compliance-score-listing#task#5).
6. Causes 7-8: evaluate a rule, then GetComplianceDetailsByConfigRule (config-custom-lambda-rule-evaluation-results-deletion#task#10; config-process-check-external-evaluation-and-result-deletion#task#7).
7. Cause 9: PutDeliveryChannel then DescribeDeliveryChannelStatus (config-delivery-channel-put-status-and-delete#task#8) and compare configStreamDeliveryInfo.lastStatus against 'NOT_APPLICABLE'.
