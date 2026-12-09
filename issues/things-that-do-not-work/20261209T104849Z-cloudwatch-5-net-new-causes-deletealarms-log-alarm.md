Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch.delete-alarms-batch-with-log-alarm-rejected cloudwatch.delete-alarms-mixing-log-and-metric-alarm-rejected cloudwatch.describe-alarm-history-rejects-altered-and-foreign-next-tokens cloudwatch.get-metric-data-lambda-source-past-time-limit-reports-internal-error cloudwatch.list-managed-insight-rules-ignores-max-results-for-endpoint-service cloudwatch.alarm-actions-disabled-suppresses-state-triggered-action
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch.delete-alarms-batch-with-log-alarm-rejected|run#24|AssertionError|assert mixed == (
Issue-Key: cloudwatch.delete-alarms-mixing-log-and-metric-alarm-rejected|run#25|AssertionError|assert got == (
Issue-Key: cloudwatch.describe-alarm-history-rejects-altered-and-foreign-next-tokens|_refusal#19|AssertionError|raise AssertionError(f"expected the NextToken to be refused, but the call succeeded: {answer!r}")
Issue-Key: cloudwatch.get-metric-data-lambda-source-past-time-limit-reports-internal-error|run#33|AssertionError|assert failed["StatusCode"] == "InternalError", (
Issue-Key: cloudwatch.list-managed-insight-rules-ignores-max-results-for-endpoint-service|run#30|AssertionError|assert sorted(got) == sorted(names), (
Issue-Key: cloudwatch.alarm-actions-disabled-suppresses-state-triggered-action|_receive#27|Timeout|resp = sqs.receive_message(QueueUrl=queue_url, MaxNumberOfMessages=10, WaitTimeSeconds=2)
Issue-Commit: 87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74

# cloudwatch: 5 net-new causes — DeleteAlarms log-alarm batch refusals are emulator-authored, DescribeAlarmHistory accepts tokens it never issued, a timed-out LAMBDA() data source reads Complete, ListManagedInsightRules truncates built-in templates, and SetAlarmState delivers no alarm action

> _Note: this issue was identified against the code base at commit `87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteAlarms

## Description
Five net-new root causes in the CloudWatch control/data plane. Each cause below is independent and must be closed on its own; re-replay the check ids listed with it.

Cause 1 of 5: DeleteAlarms refusing a batch that mixes a log alarm with a metric/composite alarm answers an emulator-authored message.
AWS:      Smithy (cloudwatch 2010-08-01): DeleteAlarms takes AlarmNames (@length min 0 max 100, required) and models ResourceConflict/409 and ResourceNotFound/404; the mixed-batch refusal is the awsQuery common ValidationError, HTTP 400, code `ValidationError`. Recorded behavior for the message: the whole batch is refused, nothing is deleted, and the message is the fixed sentence `Cannot delete log alarms together with metric or composite alarms in the same request` — it is fixed text end to end, with NO variable parts (no count, no alarm names).
Emulator: HTTP 400 and code `ValidationError` are right, but the message is its own prose `AlarmNames names 2 alarms including a log alarm, and a log alarm cannot be deleted in a batch`. The leading `2` is the submitted AlarmNames count interpolated by the emulator — AWS's message carries no such value at all.
Why:      a client (or SDK error mapper, or CLI user) that matches AWS's sentence for this error class never recognizes the refusal, and tooling that treats an unmatched ValidationError as retryable or fatal takes the wrong branch. The refusal is otherwise correct, so the only divergence a caller sees is the text.
Fix:      DeleteAlarms' batch-composition validation in the CloudWatch crate, specifically the message it renders for the mixed-alarm-type class.
Traces:   cloudwatch.delete-alarms-batch-with-log-alarm-rejected, cloudwatch.delete-alarms-mixing-log-and-metric-alarm-rejected (both reached this assertion with the alarms correctly left in place).

Cause 2 of 5: DescribeAlarmHistory accepts a NextToken it never issued and answers 200 with a page, instead of refusing it.
AWS:      Smithy: DescribeAlarmHistory is @paginated(inputToken NextToken, outputToken NextToken, items AlarmHistoryItems, pageSize MaxRecords) and models exactly one error, InvalidNextToken (errorKind client, httpError 400, awsQueryError code InvalidNextToken). Recorded behavior for the message: `Invalid NextToken : <token>` — fixed text `Invalid NextToken : ` plus the offending token taken verbatim from the request. A token the service did not issue for THIS operation and listing is refused: both a token DescribeAlarmHistory issued with one character altered, and a token GetMetricData issued, are refused.
Emulator: both the altered history token and the foreign GetMetricData token are ACCEPTED. The call returns HTTP 200 with an AlarmHistoryItems page and a further NextToken (the recorded answer carried one StateUpdate item and a hex NextToken). No InvalidNextToken is ever raised.
Why:      a pagination token is an opaque cursor whose integrity the service owns. Accepting a mutated or foreign cursor silently restarts or mis-positions the walk, so a client that corrupts, truncates or cross-wires a token (a very common bug) gets a plausible-looking but wrong history page instead of a hard 400, and can loop or lose items without ever learning. Open issue 20261029T203422Z-monitoring-cloudwatch-alarm-writes-and-pagination-skip-validation-or.md records a RELATED but different defect (DescribeAlarmHistory's wording when a non-token string is refused); it does not cover a token being accepted.
Fix:      DescribeAlarmHistory's pagination-token issue/validate round trip — the token must be authenticated and bound to the issuing operation and query, and an unrecognized one must raise InvalidNextToken.
Traces:   cloudwatch.describe-alarm-history-rejects-altered-and-foreign-next-tokens.

Cause 3 of 5: a LAMBDA() custom data source that answers past CloudWatch's integration time limit is reported as a successful series.
AWS:      Smithy: GetMetricData returns MetricDataResult with StatusCode (enum; `InternalError` documented as "an error occurred") and Messages (list of MessageData{Code,Value}). Recorded behavior: CloudWatch waits a bounded time (~10 s) for a Lambda metrics connector; a connector that answers after that window — even while still inside its own function timeout — is abandoned, and that query's MetricDataResult comes back with StatusCode `InternalError`, EMPTY Timestamps and Values, and exactly one message whose Code is `Lambda` and whose Value is the fixed text `The integration with Lambda timed out`. A connector that raises gets the same shape with Value `The Lambda function returned an error`. Queries in the same request that answered in time are unaffected.
Emulator: the lagging query is served as StatusCode `Complete` with the connector's full series (the recorded run returned four timestamps and values), so no time limit is enforced and no Messages entry is produced.
Why:      a dashboard or alarm built on a custom data source cannot distinguish data CloudWatch actually obtained in time from data that arrived too late. A caller gets late/stale values presented as complete, and the documented retry signal (InternalError plus the Lambda message) never appears, so error handling and alarm INSUFFICIENT_DATA paths around slow connectors are never taken.
Fix:      the GetMetricData LAMBDA() data-source invoker — the per-query integration deadline, and the MetricDataResult it builds on deadline expiry (StatusCode, empty series, Messages).
Traces:   cloudwatch.get-metric-data-lambda-source-past-time-limit-reports-internal-error.

Cause 4 of 5: ListManagedInsightRules truncates an endpoint service's built-in rule templates when MaxResults asks for fewer than exist.
AWS:      Smithy: ListManagedInsightRules takes ResourceARN (required) plus NextToken and MaxResults (@range min 1 max 500) and is @paginated. Recorded behavior: for a VPC endpoint-service ARN the answer is the complete set of built-in managed-rule templates AWS PrivateLink documents for that resource type — ActiveConnectionsByEndpointId, BytesByEndpointId, NewConnectionsByEndpointId and RstPacketsByEndpointId (-v1) — returned in ONE answer with NO NextToken, even when MaxResults is smaller than the number of templates. MaxResults does not bound the template listing for this resource type.
Emulator: with MaxResults=1 it returns a single ManagedRules entry (`VpcEndpointService-ActiveConnectionsByEndpointId-v1`) out of the four it lists when MaxResults is omitted.
Why:      a client that passes a MaxResults it chose for its own display size silently receives an incomplete picture of which managed Contributor Insights rules a resource can enable, with no NextToken to tell it more exist, so templates become permanently invisible and PutManagedInsightRules is never offered them.
Fix:      ListManagedInsightRules' paging in the CloudWatch crate — the managed-rule template listing must not apply MaxResults (and must not emit a NextToken) for this resource class.
Traces:   cloudwatch.list-managed-insight-rules-ignores-max-results-for-endpoint-service.

Cause 5 of 5: a state transition forced with SetAlarmState delivers no AlarmAction at all, so the ActionsEnabled suppression scenario never reaches a verdict.
AWS:      Recorded behavior: SetAlarmState(StateValue=ALARM) on a metric alarm whose AlarmActions name an SNS topic publishes the alarm notification to that topic immediately; the SQS subscriber receives one message whose Message payload carries AlarmName, NewStateValue and NewStateReason. DisableAlarmActions then withholds delivery for a fresh transition, and EnableAlarmActions restores it. The positive control is the FIRST thing the scenario does, before ActionsEnabled is ever touched.
Emulator: the check never completes and is killed at its 60 s budget with no assertion result. Hypothesis: it blocks in the opening positive control, waiting for the baseline notification that an alarm-action publish would have produced — the emulator's alarm-action delivery path to SNS does not fire on SetAlarmState, so the wait burns the whole budget. Open issues 20261024T030130Z-cloudwatch-rds-cloudwatch-metric-alarms-never-evaluate-or-fire-their.md and 20261208T020347Z-cloudwatch-sns-a-cfn-deployed-alarm-s-alarmactions.md report the same missing delivery from other entry points (natural evaluation and a CFN-deployed alarm) and name neither this check nor the SetAlarmState + DisableAlarmActions/EnableAlarmActions path.
Why:      alarm actions are the entire point of an alarm. With no delivery, neither the positive path nor the ActionsEnabled suppression that customers rely on to mute an alarm during maintenance can be observed or trusted, and DisableAlarmActions appears to work only because nothing is ever delivered either way.
Fix:      the alarm action-delivery path invoked on a state transition (including a transition forced by SetAlarmState) and its ActionsEnabled gate, in the CloudWatch alarm-state component.
Traces:   cloudwatch.alarm-actions-disabled-suppresses-state-triggered-action.

## Evidence
Cause 1 — cloudwatch.delete-alarms-batch-with-log-alarm-rejected [mismatch]
expected: ('ValidationError', 'Cannot delete log alarms together with metric or composite alarms in the same request', 400)
actual:   ('ValidationError', 'AlarmNames names 2 alarms including a log alarm, and a log alarm cannot be deleted in a batch', 400)
cloudwatch.delete-alarms-mixing-log-and-metric-alarm-rejected [mismatch] — same divergence, asserted on (code, message):
AssertionError: DeleteAlarms naming a log alarm and a metric alarm answered ('ValidationError', 'AlarmNames names 2 alarms including a log alarm, and a log alarm cannot be deleted in a batch')
The status (400) and code (ValidationError) match; only the message text diverges. Fixed text required: 'Cannot delete log alarms together with metric or composite alarms in the same request'. No part of it is request- or state-derived.

Cause 2 — cloudwatch.describe-alarm-history-rejects-altered-and-foreign-next-tokens [mismatch]
expected: for an issued token with its middle character altered, and for a NextToken issued by GetMetricData: code 'InvalidNextToken', message 'Invalid NextToken : <token>' (token masked for grading), HTTP 400.
actual:   AssertionError: expected the NextToken to be refused, but the call succeeded: {'AlarmHistoryItems': [{...'HistoryItemType': 'StateUpdate', 'HistorySummary': 'Alarm updated from OK to ALARM'...}], 'NextToken': '313739363831323531362e333933303030233030303030303030303030303030303030303032', 'ResponseMetadata': {..., 'HTTPStatusCode': 200, ...}}
(The token/alarm/timestamp values are per-run; the divergence is 200-with-a-page where AWS answers 400 InvalidNextToken.)

Cause 3 — cloudwatch.get-metric-data-lambda-source-past-time-limit-reports-internal-error [mismatch]
expected: the lagging connector's result = StatusCode 'InternalError', Timestamps [] and Values [], Messages [('Lambda', 'The integration with Lambda timed out')].
actual:   AssertionError: lagging connector query reported 'Complete', expected 'InternalError': {'Id': 'lagging', 'Label': 'lag-<marker>', 'Timestamps': [<4 minute marks>], 'Values': [531.0, 530.0, 529.0, 528.0], 'StatusCode': 'Complete', 'Messages': []}
The connector sleeps 14 s (past CloudWatch's ~10 s integration wait) inside a 25 s function timeout; the on-time query in the same request is served correctly.

Cause 4 — cloudwatch.list-managed-insight-rules-ignores-max-results-for-endpoint-service [mismatch]
expected: MaxResults=1 (and MaxResults=3) each return all four templates with no NextToken.
actual:   AssertionError: MaxResults=1 returned ['VpcEndpointService-ActiveConnectionsByEndpointId-v1'], not every template ['VpcEndpointService-ActiveConnectionsByEndpointId-v1', 'VpcEndpointService-BytesByEndpointId-v1', 'VpcEndpointService-NewConnectionsByEndpointId-v1', 'VpcEndpointService-RstPacketsByEndpointId-v1']

Cause 5 — cloudwatch.alarm-actions-disabled-suppresses-state-triggered-action [mismatch]
expected: SetAlarmState(ALARM) on an alarm with AlarmActions=[topic] delivers one SNS->SQS notification naming the alarm (positive control), DisableAlarmActions then withholds a fresh transition's notification, EnableAlarmActions restores it and only the restored transition's notification arrives.
actual:   Error: Check timed out after 60.0s — no assertion was reached; the scenario produces no verdict at all.

## Steps to Reproduce
Cause 1: create one metric alarm (PutMetricAlarm) and one log alarm (PutLogAlarm over a log group, with a logs.amazonaws.com query role), then call DeleteAlarms(AlarmNames=[<metric alarm>, <log alarm>]). Compare the refusal's Message against 'Cannot delete log alarms together with metric or composite alarms in the same request'.
Cause 2: PutMetricAlarm, force three SetAlarmState transitions, then DescribeAlarmHistory(AlarmName=..., HistoryItemType='StateUpdate', MaxRecords=1) to obtain a NextToken. Re-send it (a) with its middle character replaced and (b) replaced by a NextToken obtained from GetMetricData(MaxDatapoints=1). Both should answer 400 InvalidNextToken 'Invalid NextToken : <token>'; observe HTTP 200 with a history page instead.
Cause 3: deploy a Python Lambda metrics connector that sleeps 14 s before returning MetricDataResults (function Timeout 25 s), grant lambda:InvokeFunction to lambda.datasource.cloudwatch.amazonaws.com, then GetMetricData with three LAMBDA() expression queries (prompt / lagging / throwing). Read the lagging query's StatusCode, Timestamps, Values and Messages.
Cause 4: create a VPC, subnet, internal network load balancer and a VPC endpoint-service configuration; once Available, call ListManagedInsightRules(ResourceARN=<endpoint-service ARN>) with no MaxResults to see the four templates, then with MaxResults=1 and MaxResults=3 and compare the returned template sets and the presence of NextToken.
Cause 5: create an SNS topic subscribed by an SQS queue (with the sqs:SendMessage policy for sns.amazonaws.com), PutMetricAlarm with AlarmActions=[topic], then SetAlarmState(StateValue='ALARM') and receive from the queue. Observe that no notification ever arrives, so the subsequent DisableAlarmActions / EnableAlarmActions contrast cannot be evaluated.
