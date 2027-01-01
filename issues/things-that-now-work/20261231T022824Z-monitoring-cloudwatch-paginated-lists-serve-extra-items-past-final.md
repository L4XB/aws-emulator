Issue-Source: trace-sweep-divergence
Issue-Trace: cwp-describe-alarms-prefix-pagination
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cwp-describe-alarms-prefix-pagination cwp-list-alarm-mute-rules-pagination
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|DescribeAlarms|2xx->2xx|$.MetricAlarms[*]
Issue-Key: monitoring|ListAlarmMuteRules|2xx->2xx|$.AlarmMuteRuleSummaries[*]
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: ad85106e5c967c3921d0572f73b0c8d2c820ce51

# CloudWatch paginated lists serve extra items past final page

> _Note: this issue was identified against the code base at commit `ad85106e5c967c3921d0572f73b0c8d2c820ce51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
TWO causes, both in the CloudWatch (monitoring) emulator: a paginated list operation driven with MaxRecords + NextToken hands back items the client has already been given instead of the empty final page. Generated names, ARNs and timestamps in the payload are per-run and are not the requirement; the requirement is WHICH items a page contains.

Cause 1 of 2: DescribeAlarms repeats already-returned alarms on the page after the last one.
AWS: Smithy: DescribeAlarms is @paginated(inputToken: NextToken, outputToken: NextToken, pageSize: MaxRecords); MaxRecords @range 1..100, AlarmNamePrefix @length 1..255; the modeled error for a bad token is InvalidNextToken (HTTP 400, awsQueryError InvalidNextToken). AWS resumes strictly after the position the token encodes: each page returns only alarms not yet returned, and when the matching set is exhausted it returns an empty MetricAlarms list and no NextToken.
Emulator: answers 200 with MetricAlarms repopulated with the SAME alarms the earlier page already returned (two alarms matching the AlarmNamePrefix, with full state), where the recording has no MetricAlarms entries at all. Hypothesis: the token is ignored (or not advanced), so paging restarts from the beginning of the prefix-filtered set.
Why: a client that loops until NextToken is empty either never terminates or double-counts alarms - a dashboard or reconciler that pages DescribeAlarms sees duplicate alarms and can act twice on the same alarm.
Fix: the DescribeAlarms handler's pagination (token encode/decode and the slice it takes from the prefix-filtered alarm set) in the CloudWatch alarm state module.
Traces: cwp-describe-alarms-prefix-pagination#task#7.

Cause 2 of 2: ListAlarmMuteRules repeats already-returned mute rules on the page after the last one.
AWS: Smithy: ListAlarmMuteRules is @paginated(inputToken: NextToken, outputToken: NextToken, items: AlarmMuteRuleSummaries, pageSize: MaxRecords); MaxRecords @range 1..100; errors InvalidNextToken (400) and ResourceNotFoundException (404). As above, the page after the last item carries an empty AlarmMuteRuleSummaries list.
Emulator: answers 200 with AlarmMuteRuleSummaries containing the same two mute-rule summaries the earlier page returned, where the recording expects none.
Why: identical to Cause 1 for mute-rule enumeration - a client paging mute rules re-processes rules it has already seen, and a loop that stops only on an empty page does not stop.
Fix: the same list/token pagination component, as used by the ListAlarmMuteRules handler; the shared helper is the likely single root cause for both operations.
Traces: cwp-list-alarm-mute-rules-pagination#task#9.

The open issue 20261029T203422Z-monitoring-cloudwatch-alarm-writes-and-pagination-skip-validation-or.md mentions alarm-write validation and pagination refusals; it does not carry these two replay keys and the replay reports them as unowned, so they are filed here.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (service=monitoring); both steps expected HTTP 200 and got HTTP 200, with extra items in the body:

1) DescribeAlarms, cwp-describe-alarms-prefix-pagination#task#7 - $.MetricAlarms[0]: extra (expected None, got {'AlarmName': 'sim2real-probe-cwp-alpg-002b89fc-a', 'StateValue': 'INSUFFICIENT_DATA', ...}) and $.MetricAlarms[1]: extra (expected None, got {'AlarmName': 'sim2real-probe-cwp-alpg-002b89fc-b', ...}). The recording's final page carries no MetricAlarms entries; the emulator returns the two alarms the prior page already delivered.
2) ListAlarmMuteRules, cwp-list-alarm-mute-rules-pagination#task#9 - $.AlarmMuteRuleSummaries[0]: extra (expected None, got {'AlarmMuteRuleArn': '...:alarm-mute-rule:sim2real-probe-cwp-mrpg-62429154-mr-a', 'Status': 'SCHEDULED', 'MuteType': 'recurring', ...}) and $.AlarmMuteRuleSummaries[1]: extra (expected None, got {... '-mr-b' ...}).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Cause 1: replay cwp-describe-alarms-prefix-pagination - create several alarms sharing an AlarmNamePrefix, call DescribeAlarms with that prefix and MaxRecords small enough to page, then call it again with the returned NextToken until the set is exhausted; at step task#7 the emulator returns alarms already returned instead of an empty MetricAlarms list.
3. Cause 2: replay cwp-list-alarm-mute-rules-pagination - create several mute rules, page ListAlarmMuteRules with MaxRecords + NextToken; at step task#9 the emulator re-serves the earlier page's AlarmMuteRuleSummaries instead of an empty list.
