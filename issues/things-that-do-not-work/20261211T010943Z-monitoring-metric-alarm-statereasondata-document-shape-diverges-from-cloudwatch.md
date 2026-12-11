Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatch-alarm-firing-describe-filter-mistakes
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatch-alarm-firing-describe-filter-mistakes cloudwatch-albos-alarm-lookup-and-state-mistakes cloudwatch-sftp-traj-add-alarm-actions cloudwatch-sftp-traj-alarm-reference-reads cloudwatch-latency-alarm-history-query-mistakes
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|DescribeAlarms|2xx->2xx|$.MetricAlarms[*].StateReasonData
Issue-Key: monitoring|DescribeAlarmHistory|2xx->2xx|$.AlarmHistoryItems[*].HistoryData
Issue-Key: monitoring|DescribeAlarmsForMetric|2xx->2xx|$.MetricAlarms[*].StateReasonData
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 198835c1db3a2caec405ed9eb9f59dc14289ed5b

# Metric-alarm StateReasonData document shape diverges from CloudWatch on every alarm read path

> _Note: this issue was identified against the code base at commit `198835c1db3a2caec405ed9eb9f59dc14289ed5b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
Every CloudWatch read that surfaces a METRIC alarm's state explanation serves a state-reason JSON document whose shape is not the one CloudWatch serves, so the replay's shape assertion on that document fails. All three steps matched on status (200 -> 200) and on every other member of the alarm: only the state-reason document is wrong, and it is wrong identically wherever it is surfaced, because all three readers render the same document. 3 causes are bundled here; all 3 must be closed.

Cause 1 of 3 - DescribeAlarms serves MetricAlarms[].StateReasonData with a member CloudWatch's document does not carry.
AWS: Smithy: MetricAlarm$StateReasonData is documented only as 'An explanation for the alarm state, in JSON format' (services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/com-amazonaws-cloudwatch-graniteserviceversion20100801.json), so the document's membership is recorded behavior only. The recording asserts the SHAPE of that document - its member set and the types of its values - rather than one run's numbers, and the emulator's document does not satisfy it. CloudWatch's metric-alarm decision record states the version, the instants the evaluation queried and read the series from, the statistic it folded by, the period width, the datapoints it had, the threshold it compared against and the datapoints the verdict rests on; the unit the series was selected by is stated only when the alarm actually selects by a unit, so an alarm configured with no Unit yields a document with no unit member at all rather than one carrying a null. Hypothesis: the null `unit` member is the member the shape assertion rejects - it is the one member of the emulator's document that is not part of CloudWatch's record, and the emulator emits it unconditionally; the same class of defect is already filed one shape over for composite alarms, where the emulator adds a `version` key the composite document does not carry (see open issue 20261209T154025Z-monitoring-alarm-metric-and-dashboard-read-responses-omit-modeled.md, cause 3). That issue does NOT cover the metric-alarm document or either read path below - it carries neither this cluster's replay key nor its divergence key.
Emulator: DescribeAlarms returns StateReasonData as a document of the form {"version":"1.0","queryDate":<instant>,"startDate":<instant>,"unit":null,"statistic":<statistic>,"period":<seconds>,"recentDatapoints":[...],"threshold":<number>,"evaluatedDatapoints":[{"timestamp":<instant>},...]} - a `unit` member stated for every evaluated alarm, as JSON null when the alarm selects by no unit.
Why: StateReasonData is consumed as a fixed-shape JSON document - a client that parses it to render or alert on why an alarm fired hits a null where it expects either a unit string or an absent member, and a strict deserializer that models the document's members fails outright. The member is the record of HOW the series was selected, so a null there also misreports the selection as 'no unit measured' instead of 'the alarm did not select by unit'.
Fix: the metric-alarm state-reason document builder in alarm evaluation state (the state_reason_data document assembly in the cloudwatch service crate's alarm_evaluation module) - state `unit` only for an alarm that selects the series by a unit, instead of emitting it unconditionally.
Traces: cloudwatch-alarm-firing-describe-filter-mistakes#task#4 (cluster also covers cloudwatch-alarm-firing-describe-filter-mistakes#task#5, cloudwatch-albos-alarm-lookup-and-state-mistakes#task#4, cloudwatch-albos-alarm-lookup-and-state-mistakes#task#6, cloudwatch-sftp-traj-add-alarm-actions#task#5, cloudwatch-sftp-traj-alarm-reference-reads#task#2); state.rs / alarm_evaluation.rs around the document assembly (the `unit` insertion sits between `startDate` and `statistic`).

Cause 2 of 3 - DescribeAlarmHistory serves AlarmHistoryItems[].HistoryData whose embedded newState.stateReasonData has the same wrong shape.
AWS: recorded behavior only - the model documents AlarmHistoryItem$HistoryData as 'Data about the alarm, in JSON format' with no member list. The recording shows the history document as {"version":"1.0","oldState":{"stateValue":...,"stateReason":...},"newState":{"stateValue":...,"stateReason":...,"stateReasonData":{...}}}, i.e. it EMBEDS the very metric-alarm decision record of cause 1, so the history document's shape is only correct when that record's is. The surrounding members - the two state values and the state-reason sentences, including CloudWatch's wording 'Threshold Crossed: no datapoints were received for N periods and N missing datapoints were treated as [Breaching].' (fixed text, with the period count taken from the alarm's evaluation and the treatment name from TreatMissingData) - are not what diverges here.
Emulator: the embedded newState.stateReasonData carries the same unconditional null `unit` member as cause 1, so the whole HistoryData document fails the shape assertion even though the history envelope around it is right.
Why: a client reading alarm history to reconstruct why an alarm transitioned parses the embedded decision record with the same parser it uses on DescribeAlarms, and fails on the same member - and because the history item is persisted at transition time, a fix applied only at the DescribeAlarms serializer would leave already-written history diverging.
Fix: the same state-reason document builder, reached through the alarm-history writer that embeds it - the history document must be built from the corrected record, not patched at the DescribeAlarmHistory reader.
Traces: cloudwatch-alarm-firing-describe-filter-mistakes#task#6 (cluster also covers cloudwatch-albos-alarm-lookup-and-state-mistakes#task#8, cloudwatch-latency-alarm-history-query-mistakes#task#6, cloudwatch-sftp-traj-alarm-reference-reads#task#5).

Cause 3 of 3 - DescribeAlarmsForMetric serves the same wrong-shaped MetricAlarms[].StateReasonData.
AWS: as cause 1 - DescribeAlarmsForMetric returns the same MetricAlarm shape, so its StateReasonData must be the same document CloudWatch serves from DescribeAlarms.
Emulator: the by-metric lookup projects the alarm through the same builder and returns the same document with the null `unit` member.
Why: this is the second read path a client can reach the alarm's explanation by (looking the alarm up by its metric rather than by name), so it confirms the defect is in the document the alarm holds and not in one serializer; a client that discovers alarms by metric gets the same unparseable record.
Fix: as cause 1; verify through the DescribeAlarmsForMetric projection once the document builder is corrected.
Traces: cloudwatch-alarm-firing-describe-filter-mistakes#task#9 (cluster also covers cloudwatch-sftp-traj-alarm-reference-reads#task#8).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 1208 steps, score 90.6%). All three clusters are 200 -> 200 mismatches on a body member; no status, error code or error message is involved.

Cause 1 - cloudwatch-alarm-firing-describe-filter-mistakes#task#4, DescribeAlarms, expected 200 / actual 200. $.MetricAlarms[0].StateReasonData: value_mismatch (expected '<shaped-not-asserted>' - the recording asserts the document's shape, not a literal value - got '{"version":"1.0","queryDate":"...","startDate":"...","unit":null,"statistic":"p90","period":60,"recentDatapoints":[],"threshold":15000.0,"evaluatedDatapoints":[{"timestamp":"..."},{"timestamp":"..."},{"timestamp":"..."}]}'). Cluster size 6: also cloudwatch-alarm-firing-describe-filter-mistakes#task#5, cloudwatch-albos-alarm-lookup-and-state-mistakes#task#4 and #task#6, cloudwatch-sftp-traj-add-alarm-actions#task#5, cloudwatch-sftp-traj-alarm-reference-reads#task#2. Divergence key: monitoring|DescribeAlarms|status=200->200|keys=$.MetricAlarms[0].StateReasonData.

Cause 2 - cloudwatch-alarm-firing-describe-filter-mistakes#task#6, DescribeAlarmHistory, 200 -> 200. $.AlarmHistoryItems[0].HistoryData: value_mismatch (expected '<shaped-not-asserted>', got the history document whose newState.stateReasonData is byte-for-byte the cause-1 record, including "unit":null; the envelope's oldState/newState values and the 'Threshold Crossed: no datapoints were received for 3 periods and 3 missing datapoints were treated as [Breaching].' sentence are not the diverging part). Cluster size 4: also cloudwatch-albos-alarm-lookup-and-state-mistakes#task#8, cloudwatch-latency-alarm-history-query-mistakes#task#6, cloudwatch-sftp-traj-alarm-reference-reads#task#5. Divergence key: monitoring|DescribeAlarmHistory|status=200->200|keys=$.AlarmHistoryItems[0].HistoryData.

Cause 3 - cloudwatch-alarm-firing-describe-filter-mistakes#task#9, DescribeAlarmsForMetric, 200 -> 200. $.MetricAlarms[0].StateReasonData: value_mismatch, same document as cause 1. Cluster size 2: also cloudwatch-sftp-traj-alarm-reference-reads#task#8. Divergence key: monitoring|DescribeAlarmsForMetric|status=200->200|keys=$.MetricAlarms[0].StateReasonData.

Instants, thresholds, statistics and period counts quoted above are one run's values and are not requirements; the member SET and the value types of the document are.

Code read while diagnosing: services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/src/state/alarm_evaluation.rs, fn state_reason_data (document assembled in member order version, queryDate, startDate, unit, statistic, period, recentDatapoints, threshold, evaluatedDatapoints; the `unit` member is inserted unconditionally as Value::Null when the alarm names no unit), and services/.../src/state.rs fn composite_state_reason_data for the composite counterpart. Model citation: smithy_query query=doc shape=MetricAlarm member=StateReasonData on services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/com-amazonaws-cloudwatch-graniteserviceversion20100801.json -> 'An explanation for the alarm state, in JSON format.' (no member list, hence 'recorded behavior only' above).

## Steps to Reproduce
1. Clone this checkout and boot the emulator from it.
2. Replay the simparity-wire-aws-v1 corpus (replay_wire_corpus) and look at the three monitoring clusters keyed on $.MetricAlarms[0].StateReasonData (DescribeAlarms, DescribeAlarmsForMetric) and $.AlarmHistoryItems[0].HistoryData (DescribeAlarmHistory).
3. Manually: PutMetricAlarm for an alarm with NO Unit member, an ExtendedStatistic (e.g. a percentile), a short Period and TreatMissingData=breaching, and publish no datapoints so the alarm transitions into ALARM on missing data.
4. DescribeAlarms on that alarm -> parse MetricAlarms[0].StateReasonData: the document must carry no `unit` member at all for an alarm that selects by no unit (cause 1). Repeat with Unit set -> `unit` present with that unit's name.
5. DescribeAlarmsForMetric with the alarm's namespace/metric name -> the same document, same assertion (cause 3).
6. DescribeAlarmHistory for the alarm with HistoryItemType=StateUpdate -> parse AlarmHistoryItems[0].HistoryData and then its newState.stateReasonData: the embedded record must satisfy the same shape as step 4 (cause 2).
7. Re-replay the fixtures named under each cause's Traces and confirm all three clusters pass.
