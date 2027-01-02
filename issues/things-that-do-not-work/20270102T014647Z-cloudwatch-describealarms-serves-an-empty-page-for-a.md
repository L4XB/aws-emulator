Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch.describe-alarms-invalid-next-token-is-ignored cloudwatch.describe-alarms-state-filter-and-invalid-next-token-ignored cloudwatch.op-contract-describeAlarms-dup
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch.describe-alarms-invalid-next-token-is-ignored|run#10|AssertionError|assert token_names == baseline_names, (
Issue-Key: cloudwatch.describe-alarms-state-filter-and-invalid-next-token-ignored|run#18|AssertionError|assert names_token == {alarm_ok, alarm_in_alarm}, (
Issue-Key: cloudwatch.op-contract-describeAlarms-dup|run#18|AssertionError|assert names_token == {alarm_ok, alarm_in_alarm}, (
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 64b911b1aae6e61d0f454866e179f6ea9a0aa5ca

# cloudwatch: DescribeAlarms serves an empty page for a NextToken it never issued instead of ignoring the token and returning the first page

> _Note: this issue was identified against the code base at commit `64b911b1aae6e61d0f454866e179f6ea9a0aa5ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
Cause 1 of 1: DescribeAlarms decodes a NextToken it never minted into a positional offset past the end of the filtered result set and answers HTTP 200 with an empty MetricAlarms list, instead of ignoring the unrecognised token and serving the token-less first page.

Failing checks for this cause: cloudwatch.describe-alarms-invalid-next-token-is-ignored, cloudwatch.describe-alarms-state-filter-and-invalid-next-token-ignored, cloudwatch.op-contract-describeAlarms-dup.

NOTE — this is not a net-new defect: it is the exact behaviour two issues already marked FIXED claimed to have fixed, 20261218T145507Z-cloudwatch-describealarms-serves-an-empty-page-for-an-unrecognized.md and 20261228T005813Z-cloudwatch-describealarms-serves-an-empty-page-for-an-unrecognised.md. Both carry these same three check ids in Issue-Trace-Ids and both are in the resolved folder, yet the three checks still fail with the identical assertions, so the fix did not land (or regressed). A resolved issue does not cover a failing check, so the cause is re-filed here. The failure is a 200 with an empty page, not a refusal, so this is not worded as a REOPENS of a refused call.

AWS: Smithy (com.amazonaws.cloudwatch#GraniteServiceVersion20100801) models DescribeAlarms with input AlarmNames (@length 0..100), AlarmNamePrefix (@length 1..255), AlarmTypes, ChildrenOfAlarmName, ParentsOfAlarmName, StateValue (enum), ActionPrefix, MaxRecords (@range 1..100) and NextToken; output CompositeAlarms/MetricAlarms/LogAlarms + NextToken; @paginated {inputToken: NextToken, outputToken: NextToken, pageSize: MaxRecords}; and exactly one modelled error, InvalidNextToken (client, HTTP 400, awsQueryError code InvalidNextToken). Recorded behavior: a DescribeAlarms request carrying an unparseable/garbage NextToken does NOT raise InvalidNextToken — it succeeds with HTTP 200 and is served exactly as if no NextToken had been sent, i.e. the same first page still scoped by the request's AlarmNames/StateValue filters. The recordings show this both for a single-alarm request (AlarmNames=[<one alarm>], MaxRecords=5) and for a two-alarm request (AlarmNames=[<ok alarm>, <alarm alarm>], no MaxRecords): in each case the response carries exactly the alarms named in AlarmNames. Hypothesis: AWS honours only tokens it minted and falls back to the unpaged first page for anything else, reserving InvalidNextToken for tokens it did mint that have since expired or become unusable.

Emulator: the same calls answer HTTP 200 with MetricAlarms == []. No error code, no error message, no InvalidNextToken — the emulator neither ignores the token (AWS's behavior) nor refuses it with the modelled 400 InvalidNextToken; it turns the foreign string into a start offset beyond the last item and serves nothing. Every assertion preceding the token call passes in all three checks, including the StateValue=ALARM and StateValue=OK filtering and the StateValue echoed on the filtered alarm, so the filter and read paths are correct and the divergence is isolated to the unrecognised-token path.

Why: a client that replays a stale, truncated, hand-edited or externally persisted pagination token is handed a silent empty page instead of either the data or a 400 it can detect. Paged alarm-inventory walks that resume from a stored cursor conclude the account holds no alarms and skip every alarm that exists; nothing in the 200 response signals the token was bad, so the error is undetectable client-side.

Fix: the DescribeAlarms handler's pagination/NextToken decoding in the cloudwatch service crate. A NextToken that does not decode to a cursor this emulator issued must fall back to the first page (offset 0) with the request's AlarmNames/AlarmNamePrefix/AlarmTypes/StateValue/ActionPrefix filters still applied, rather than yielding an out-of-range offset; an out-of-range offset must never be derivable from an unissued token.

Traces: the three failing checks listed above are examples of the one cause.

## Evidence
Expected (AWS, from the recordings): DescribeAlarms(AlarmNames=[<alarm>], MaxRecords=5, NextToken="<garbage string>") returns HTTP 200 with MetricAlarms containing exactly <alarm> — byte-for-byte the same page as the identical call without NextToken. DescribeAlarms(AlarmNames=[<ok alarm>, <alarm alarm>], NextToken="<garbage string>") returns HTTP 200 with both named alarms. No InvalidNextToken, no 400.

Actual (emulator): HTTP 200 with MetricAlarms == [] in all three checks.
  - cloudwatch.describe-alarms-invalid-next-token-is-ignored: "expected the garbage NextToken to be ignored and the same first page returned, got set() vs baseline {'sim2real-behav-cwprobe-alarm-aa6316f60472'}" (the alarm name is a per-run generated value; the requirement is that the token-carrying page equals the token-less baseline page).
  - cloudwatch.describe-alarms-state-filter-and-invalid-next-token-ignored: "expected the garbage NextToken to be ignored and both alarms returned, got set()".
  - cloudwatch.op-contract-describeAlarms-dup: "expected the garbage NextToken to be ignored and both alarms returned, got set()".

The StateValue=ALARM and StateValue=OK filter assertions that run before the token call in two of the three checks pass, so only the unrecognised-token path diverges. There is no diverging error code or error message to quote here: the divergence is the response body of a 200, which carries an empty MetricAlarms list where AWS carries the first page.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. PutMetricAlarm for one alarm: AlarmName=<name>, Namespace=<custom namespace>, MetricName=CPUUtilization, Statistic=Average, Period=60, EvaluationPeriods=1, Threshold=80.0, ComparisonOperator=GreaterThanThreshold, ActionsEnabled=false.
3. DescribeAlarms(AlarmNames=[<name>], MaxRecords=5) — record the returned MetricAlarms as the baseline first page (it contains the alarm).
4. DescribeAlarms(AlarmNames=[<name>], MaxRecords=5, NextToken="not-a-real-token-xyz-123").
   Expected: the same page as step 3. Actual: HTTP 200 with MetricAlarms == [].
5. Variant: PutMetricAlarm two alarms in one namespace, SetAlarmState one to OK and one to ALARM, confirm DescribeAlarms(AlarmNames=[both], StateValue=ALARM/OK) filters correctly, then call DescribeAlarms(AlarmNames=[both], NextToken="garbage-not-a-real-token").
   Expected: both alarms. Actual: MetricAlarms == [].
6. Replay the three checks listed in trace_ids to confirm.
