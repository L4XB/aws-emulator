Issue-Source: trace-sweep-divergence
Issue-Trace: cw-composite-alarm-excluded-tag-keys-50-accepted-51-refused
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cw-composite-alarm-excluded-tag-keys-50-accepted-51-refused
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|PutCompositeAlarm|4xx->2xx|$
Issue-Key: monitoring|PutCompositeAlarm|4xx->2xx|$headers.x-amzn-query-error
Issue-Key: monitoring|PutCompositeAlarm|4xx->2xx|status
Issue-Key: monitoring|DescribeAlarms|2xx->2xx|$.CompositeAlarms[*]
Issue-Related: 20261209T154025Z-monitoring-alarm-metric-and-dashboard-read-responses-omit-modeled.md
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 2fb01b606c76263b33da6d5fd5b2de87415c71e7

# PutCompositeAlarm accepts conflicting AlarmTagsPropagation tag key lists

> _Note: this issue was identified against the code base at commit `2fb01b606c76263b33da6d5fd5b2de87415c71e7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutCompositeAlarm

## Description
The monitoring (CloudWatch) emulator does not enforce the mutual exclusion between AlarmTagsPropagation.IncludedTagKeys and ExcludedTagKeys, so an invalid composite alarm is created and then shows up in reads. 2 causes.

Cause 1 of 2 — PutCompositeAlarm accepts IncludedTagKeys and ExcludedTagKeys together.
AWS: Smithy AlarmTagsPropagation documents both IncludedTagKeys and ExcludedTagKeys with "You can't specify both IncludedTagKeys and ExcludedTagKeys." A request carrying both is refused with HTTP 400, $.__type 'com.amazon.coral.validate#ValidationException', header x-amzn-query-error 'ValidationError;Sender' and the message 'IncludedTagKeys and ExcludedTagKeys cannot be specified in the same AlarmTagsPropagation' — entirely fixed text naming the two members and the structure.
Emulator: HTTP 200 with an empty body and no x-amzn-query-error header; the composite alarm is created with both lists set.
Why: a client gets a silent success for a configuration AWS rejects, so the contradictory tag-propagation config is accepted and the caller never learns its alarm is mis-specified; against real AWS the same call fails.
Fix: PutCompositeAlarm's input validation for ActionConfiguration.AlarmTagsPropagation — reject when both key lists are present, before the alarm is written to state.
Traces: cw-composite-alarm-excluded-tag-keys-50-accepted-51-refused#task#4.

Cause 2 of 2 — DescribeAlarms then returns the alarm that should not exist, with the wrong StateReason/StateReasonData and no CreationId.
AWS: after the invalid Put is refused, DescribeAlarms returns only the one valid composite alarm. For a freshly created composite alarm AWS reports StateReason as '<alarmArn> was created and its alarm rule evaluates to OK' — fixed text around the alarm's own ARN taken from state — and StateReasonData exactly '{"triggeringAlarms":[]}' (no version key), plus a CreationId member on each entry.
Emulator: DescribeAlarms returns an extra CompositeAlarms entry (the alarm created by cause 1, carrying ActionConfiguration.AlarmTagsPropagation with both IncludedTagKeys and ExcludedTagKeys), reports StateReason "The composite alarm's rule evaluated to FALSE, so the alarm is in OK state", StateReasonData '{"version":"1.0","triggeringAlarms":[]}' and omits CreationId.
Why: a client enumerating composite alarms sees an alarm AWS would never have created, and the per-alarm state fields it reads back do not match AWS's text or JSON shape, so state-reason parsing and creation-id based bookkeeping break. (The open issue 20261209T154025Z-monitoring-alarm-metric-and-dashboard-read-responses-omit-modeled.md covers the CreationId/StateReason wording for other DescribeAlarms clusters; this cluster was not marked owned and additionally carries the extra-alarm leak.)
Fix: PutCompositeAlarm validation (so the alarm is never stored) plus the DescribeAlarms composite-alarm serializer for StateReason, StateReasonData and CreationId.
Traces: cw-composite-alarm-excluded-tag-keys-50-accepted-51-refused#task#5.

## Evidence
Cause 1: expected status 400 with body {'__type': 'com.amazon.coral.validate#ValidationException', 'message': 'IncludedTagKeys and ExcludedTagKeys cannot be specified in the same AlarmTagsPropagation'} and header x-amzn-query-error 'ValidationError;Sender'; actual status 200 with body {} and no such header (cw-composite-alarm-excluded-tag-keys-50-accepted-51-refused#task#4).
Cause 2: expected $.CompositeAlarms[0].StateReason '<alarmArn> was created and its alarm rule evaluates to OK', $.CompositeAlarms[0].StateReasonData '{"triggeringAlarms":[]}', a present $.CompositeAlarms[0].CreationId and no $.CompositeAlarms[1]; actual StateReason "The composite alarm's rule evaluated to FALSE, so the alarm is in OK state", StateReasonData '{"version":"1.0","triggeringAlarms":[]}', CreationId missing, and an extra $.CompositeAlarms[1] whose ActionConfiguration.AlarmTagsPropagation carries both IncludedTagKeys and ExcludedTagKeys (same fixture, task#5).
Smithy references: PutCompositeAlarm.ActionConfiguration -> ActionConfiguration.AlarmTagsPropagation -> AlarmTagsPropagation {Enabled required, IncludedTagKeys @length 1-50, ExcludedTagKeys @length 1-50} whose docs state "You can't specify both IncludedTagKeys and ExcludedTagKeys."

## Steps to Reproduce
1. Replay fixture cw-composite-alarm-excluded-tag-keys-50-accepted-51-refused against the emulator.
2. Step task#4: PutCompositeAlarm with ActionConfiguration.AlarmTagsPropagation = {Enabled: true, IncludedTagKeys: ['keep-01'], ExcludedTagKeys: ['omit-01']} — the emulator answers 200 {} instead of 400 ValidationException.
3. Step task#5: DescribeAlarms with AlarmTypes=['CompositeAlarm'] — the emulator lists the alarm created in step 2 as a second CompositeAlarms entry and reports StateReason/StateReasonData/CreationId differently from AWS.
