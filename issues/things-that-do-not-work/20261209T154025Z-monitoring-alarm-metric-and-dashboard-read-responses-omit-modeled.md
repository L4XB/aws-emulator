Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatch-log-alarm-put-replace-delete
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatch-log-alarm-put-replace-delete cw-put-log-alarm-name-256-description-1025-refused cw-log-alarm-comparison-operator-out-of-enum-refused cw-composite-alarm-description-1024-accepted-1025-refused cw-list-metrics-owning-account-20-accepted-21-refused cwedge-get-alarm-mute-rule-name-length monitoring-dashboard-tags-and-not-found-boundary cw-anomaly-detector-adaptation-speed-out-of-enum-refused cwp-delete-anomaly-detector-describe-empty cwa-range-operator-threshold-metric-id
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|DescribeAlarms|2xx->2xx|$.LogAlarms[*].CreationId
Issue-Key: monitoring|DescribeAlarms|2xx->2xx|$.LogAlarms[*].ScheduledQueryConfiguration.QueryARN
Issue-Key: monitoring|DescribeAlarms|2xx->2xx|$.CompositeAlarms[*].CreationId
Issue-Key: monitoring|DescribeAlarms|2xx->2xx|$.CompositeAlarms[*].StateReason
Issue-Key: monitoring|DescribeAlarms|2xx->2xx|$.CompositeAlarms[*].StateReasonData
Issue-Key: monitoring|ListMetrics|2xx->2xx|$.OwningAccounts
Issue-Key: monitoring|GetAlarmMuteRule|2xx->2xx|$.MuteTargets
Issue-Key: monitoring|ListDashboards|2xx->2xx|$.DashboardEntries[*].Size
Issue-Key: monitoring|PutAnomalyDetector|2xx->2xx|$.AnomalyDetectorId
Issue-Key: monitoring|DescribeAnomalyDetectors|2xx->2xx|$.AnomalyDetectors[*].AnomalyDetectorId
Issue-Commit: ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd

# Alarm, metric and dashboard read responses omit modeled fields and mis-mint generated ids

> _Note: this issue was identified against the code base at commit `ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
Several successful (HTTP 200) CloudWatch reads serve an incomplete or incorrect body: modeled output members are absent, a state-explanation string is reworded, a size is computed wrong, and generated ids are minted in a form the service does not use. These are not error-path divergences - every step matched on status and still returned the wrong document. 8 causes are bundled here; all 8 must be closed.

Cause 1 of 8 - DescribeAlarms omits LogAlarms[].CreationId and reports a ScheduledQueryConfiguration.QueryARN of the wrong form.
AWS: recorded behavior only for CreationId - this model snapshot's LogAlarm structure has no CreationId member, yet the recording shows AWS returning one on every log alarm, so the emulator's LogAlarm projection is missing a field the service serves. For QueryARN the model documents ScheduledQueryConfiguration.QueryARN (AmazonResourceName @length 1..1024) as 'the ARN of the CloudWatch Logs scheduled query that the alarm uses... populated in DescribeAlarms responses'; the recorded ARN does not have the form the emulator mints, which names the scheduled query by the bare alarm name. AWS's managed scheduled query is named 'aws/cloudwatch/<alarmName>' (see the logs-service GetScheduledQuery issue filed alongside this one), so the ARN's resource segment must carry that prefixed name, not the bare alarm name.
Emulator: no CreationId member; QueryARN of the form 'arn:aws:logs:<region>:<account>:scheduled-query:<alarmName>'.
Why: a caller cannot correlate the alarm with its backing scheduled query, because the ARN it is handed does not identify the query the logs API will serve under 'aws/cloudwatch/<alarmName>'; and a client that reads CreationId to de-duplicate repeated PutLogAlarm calls finds nothing.
Fix: the DescribeAlarms serializer / log-alarm state - populate CreationId and derive QueryARN from the managed query's real name.
Traces: cloudwatch-log-alarm-put-replace-delete#task#5

Cause 2 of 8 - DescribeAlarms omits LogAlarms[].CreationId on the post-replace read.
AWS: recorded behavior only - CreationId is present on the log alarm after a replace, as in cause 1.
Emulator: member absent.
Why: as cause 1; this is the second shape where the field is dropped, reached after a PutLogAlarm replace rather than an initial create, so fixing only the create path leaves it.
Fix: the same DescribeAlarms log-alarm projection, on the replace path.
Traces: cloudwatch-log-alarm-put-replace-delete#task#10

Cause 3 of 8 - DescribeAlarms serves the wrong CompositeAlarms[] state explanation, an extra StateReasonData key, and no CreationId.
AWS: Smithy: CompositeAlarm.StateReason (@length 0..1023, 'An explanation for the alarm state, in text format'), StateReasonData (@length 0..4000, 'in JSON format'); the structure has no CreationId member in this snapshot, so CreationId is recorded behavior only. Recorded: StateReason is '<alarmArn> was created and its alarm rule evaluates to <stateValue>' - fixed text ' was created and its alarm rule evaluates to ', variable parts the alarm's own ARN and its current state value; StateReasonData is exactly {"triggeringAlarms":[]} for a newly created composite alarm with no triggering children.
Emulator: StateReason "The composite alarm's rule evaluated to FALSE, so the alarm is in <state> state"; StateReasonData {"version":"1.0","triggeringAlarms":[]} - an extra version key the composite-alarm document does not carry; CreationId absent.
Why: StateReason is the text surfaced in consoles and notifications, and clients parse StateReasonData as a fixed-key JSON document - the extra 'version' key breaks strict deserializers, and the reworded reason loses the alarm ARN that identifies which alarm the explanation is about.
Fix: the composite-alarm state-reason builder and the DescribeAlarms composite serializer.
Traces: cw-composite-alarm-description-1024-accepted-1025-refused#task#3

Cause 4 of 8 - ListMetrics omits the OwningAccounts member.
AWS: Smithy: ListMetricsOutput has members Metrics, NextToken and OwningAccounts (list). Recorded: OwningAccounts is present as an empty list.
Emulator: the member is absent from the body.
Why: a client that reads response.OwningAccounts[i] alongside Metrics[i] to attribute a metric to a linked account dereferences a null; the modeled member must be serialized even when empty.
Fix: the ListMetrics output serializer.
Traces: cw-list-metrics-owning-account-20-accepted-21-refused#task#1

Cause 5 of 8 - GetAlarmMuteRule omits the MuteTargets member.
AWS: Smithy: GetAlarmMuteRuleOutput.MuteTargets targets MuteTargets, whose AlarmNames member is @required (@length 0..100). Recorded: MuteTargets is present as {"AlarmNames": []} when the rule targets no alarms by name.
Emulator: the member is absent.
Why: MuteTargets.AlarmNames is required inside the structure, so a client deserializing the response cannot distinguish 'rule targets no alarms' from 'field not served'; reading the mute rule to show which alarms it covers yields a null structure.
Fix: the GetAlarmMuteRule output serializer / mute-rule state - always emit MuteTargets with its AlarmNames list.
Traces: cwedge-get-alarm-mute-rule-name-length#task#2

Cause 6 of 8 - ListDashboards reports the wrong DashboardEntries[].Size.
AWS: Smithy: DashboardEntry.Size is a long documented as 'The size of the dashboard, in bytes' - i.e. the byte length of the dashboard body as stored.
Emulator: reports a markedly smaller number than the stored dashboard body (130 against an expected 323 in the recording), so it is measuring something other than the body - Hypothesis: it is sizing a re-serialized or summarised form rather than the DashboardBody string the caller supplied.
Why: Size is how callers police CloudWatch's dashboard-body size quota before a PutDashboard; an under-reported size lets a client believe it has headroom it does not have, and the write then fails in production.
Fix: the ListDashboards serializer / dashboard state - Size must be the byte length of the stored dashboard body.
Traces: monitoring-dashboard-tags-and-not-found-boundary#task#2

Cause 7 of 8 - PutAnomalyDetector mints an AnomalyDetectorId of the wrong form.
AWS: Smithy: PutAnomalyDetectorOutput.AnomalyDetectorId @length 1..128, @pattern ^[A-Za-z0-9_./:%()+-]+$. The recorded id's shape does not match the hyphenated UUIDv4 the emulator returns, and the replay's shape assertion rejects it. Hypothesis: AWS derives the id from the detector's namespace/metric/stat identity rather than minting a random UUID, which is why the recorded form is stable and non-UUID. (Only the FORM is at issue - the literal id value is per-run and is not a requirement.)
Emulator: a random hyphenated UUIDv4.
Why: callers persist and re-use the id, and clients that validate or key on its shape (for example, treating it as an opaque but stable identity derived from the detector's definition) get a value that changes on every PutAnomalyDetector for the same detector.
Fix: the PutAnomalyDetector handler's id minting in anomaly-detector state.
Traces: cw-anomaly-detector-adaptation-speed-out-of-enum-refused#task#1

Cause 8 of 8 - DescribeAnomalyDetectors serves the same wrong-form AnomalyDetectorId on read.
AWS: Smithy: AnomalyDetectorId @length 1..128 @pattern ^[A-Za-z0-9_./:%()+-]+$; recorded ids do not have the emulator's UUID form.
Emulator: echoes back the UUIDv4 minted in cause 7.
Why: the read path confirms the id form is wrong wherever it is surfaced, so the fix must be in the minting, not patched at one serializer.
Fix: as cause 7; verify through the DescribeAnomalyDetectors projection.
Traces: cwa-range-operator-threshold-metric-id#task#7

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 90.5%). All eight clusters are 200 -> 200.

Cause 1 - cloudwatch-log-alarm-put-replace-delete#task#5 (cluster also covers cw-put-log-alarm-name-256-description-1025-refused#task#8), DescribeAlarms. $.LogAlarms[0].CreationId: missing (expected a value, got None). $.LogAlarms[0].ScheduledQueryConfiguration.QueryARN: value_mismatch, got 'arn:aws:logs:us-west-2:000000000000:scheduled-query:sim2real-probe-cloudwatch-logalarm-1952f4e8'.
Cause 2 - cloudwatch-log-alarm-put-replace-delete#task#10 (cluster also covers cw-log-alarm-comparison-operator-out-of-enum-refused#task#6), DescribeAlarms. $.LogAlarms[0].CreationId: missing, got None.
Cause 3 - cw-composite-alarm-description-1024-accepted-1025-refused#task#3, DescribeAlarms. $.CompositeAlarms[0].CreationId: missing, got None. $.CompositeAlarms[0].StateReason: expected 'arn:aws:cloudwatch:us-west-2:000000000000:alarm:sim2real-probe-cw-cadesc-28cd3edd was created and its alarm rule evaluates to OK', got "The composite alarm's rule evaluated to FALSE, so the alarm is in OK state". $.CompositeAlarms[0].StateReasonData: expected '{"triggeringAlarms":[]}', got '{"version":"1.0","triggeringAlarms":[]}'.
Cause 4 - cw-list-metrics-owning-account-20-accepted-21-refused#task#1, ListMetrics. $.OwningAccounts: missing (expected [], got None).
Cause 5 - cwedge-get-alarm-mute-rule-name-length#task#2, GetAlarmMuteRule. $.MuteTargets: missing (expected {'AlarmNames': []}, got None).
Cause 6 - monitoring-dashboard-tags-and-not-found-boundary#task#2, ListDashboards. $.DashboardEntries[0].Size: expected 323, got 130.
Cause 7 - cw-anomaly-detector-adaptation-speed-out-of-enum-refused#task#1 (cluster also covers cwp-delete-anomaly-detector-describe-empty#task#1), PutAnomalyDetector. $.AnomalyDetectorId: shape assertion failed, got '7b42b257-0e2e-421b-8264-59f99746bed5' (hyphenated UUIDv4).
Cause 8 - cwa-range-operator-threshold-metric-id#task#7 (cluster also covers cwp-delete-anomaly-detector-describe-empty#task#2), DescribeAnomalyDetectors. $.AnomalyDetectors[0].AnomalyDetectorId: shape assertion failed, got '2eb7fbe7-2af9-4420-9308-d8cb8e150c44'.

Model citations: smithy_query shape=LogAlarm/CompositeAlarm/ScheduledQueryConfiguration/MuteTargets/DashboardEntry and operation=ListMetrics/GetAlarmMuteRule/PutAnomalyDetector/DescribeAnomalyDetectors on services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/com-amazonaws-cloudwatch-graniteserviceversion20100801.json. Note LogAlarm and CompositeAlarm carry no CreationId member in this snapshot - that field is grounded in the recording only.

## Steps to Reproduce
1. Clone and boot the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 corpus.
3. PutLogAlarm, then DescribeAlarms with AlarmTypes including the log-alarm type -> LogAlarms[0].CreationId must be present and ScheduledQueryConfiguration.QueryARN must name the managed query 'aws/cloudwatch/<alarmName>'. Repeat after a replacing PutLogAlarm (cause 2).
4. PutCompositeAlarm, then DescribeAlarms -> CompositeAlarms[0].CreationId present, StateReason '<alarmArn> was created and its alarm rule evaluates to <state>', StateReasonData exactly {"triggeringAlarms":[]}.
5. ListMetrics -> OwningAccounts member present (empty list when there are none). GetAlarmMuteRule -> MuteTargets present as {"AlarmNames": []}.
6. PutDashboard with a known body, then ListDashboards -> DashboardEntries[0].Size equals the body's byte length.
7. PutAnomalyDetector then DescribeAnomalyDetectors -> AnomalyDetectorId must have the service's id form, not a hyphenated UUIDv4.
