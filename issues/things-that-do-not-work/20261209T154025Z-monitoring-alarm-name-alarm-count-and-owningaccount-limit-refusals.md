Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatch-delete-alarms-name-255-accepted-256-rejected
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatch-delete-alarms-name-255-accepted-256-rejected cw-delete-alarms-names-100-accepted-101-refused cw-describe-alarm-contributors-name-255-accepted-256-refused cw-disable-alarm-actions-names-100-accepted-101-refused cw-enable-alarm-actions-names-100-accepted-101-refused cloudwatch-alarm-mute-rule-target-name-255-accepted-256-rejected cw-list-metrics-owning-account-20-accepted-21-refused
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|DeleteAlarms|4xx->4xx|$.message
Issue-Key: monitoring|DescribeAlarmContributors|4xx->4xx|$.message
Issue-Key: monitoring|DisableAlarmActions|4xx->4xx|$.message
Issue-Key: monitoring|EnableAlarmActions|4xx->4xx|$.message
Issue-Key: monitoring|PutAlarmMuteRule|4xx->4xx|$.message
Issue-Key: monitoring|ListMetrics|4xx->2xx|$.__type
Issue-Key: monitoring|ListMetrics|4xx->2xx|$.message
Issue-Key: monitoring|ListMetrics|4xx->2xx|$headers.x-amzn-query-error
Issue-Key: monitoring|ListMetrics|4xx->2xx|status
Issue-Commit: ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd

# Alarm-name, alarm-count and OwningAccount limit refusals diverge from CloudWatch's hand-written messages

> _Note: this issue was identified against the code base at commit `ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteAlarms

## Description
CloudWatch does not report alarm-name length, alarm-list cardinality or OwningAccount length violations through the generic Smithy constraint validator: it has short, hand-written messages for each, and for OwningAccount it has a rule the model does not express at all. The emulator substitutes its generic per-member ValidationException text, and in one case omits the check entirely and answers 200. 6 causes are bundled here; all 6 must be closed.

Cause 1 of 6 - DeleteAlarms alarm name over the length bound.
AWS: Smithy: DeleteAlarms.AlarmNames targets AlarmNames (list, @length 0..100) whose member AlarmName is @length 1..255. Recorded refusal: 400 with message 'Each alarm name must be at most 255 characters long' - the whole string is fixed text; it interpolates nothing, in particular not the offending name. __type and x-amzn-query-error match already.
Emulator: the generic form "1 validation error detected: Value '<name>' at 'alarmNames.<i>.member' failed to satisfy constraint: Member must have length less than or equal to 255".
Why: a client that matches on the error message to classify a bad name (a common pattern, since the error code is shared across every alarm parameter) never matches, and the emulator leaks a member-index path AWS never emits.
Fix: DeleteAlarms validation - emit CloudWatch's fixed alarm-name-length message.
Traces: cloudwatch-delete-alarms-name-255-accepted-256-rejected#task#2

Cause 2 of 6 - DescribeAlarmContributors alarm name over the length bound, same substitution on a single (non-list) AlarmName member.
AWS: recorded: 400, message 'Each alarm name must be at most 255 characters long' (fixed text) - AWS uses the same sentence even for the scalar AlarmName parameter.
Emulator: "1 validation error detected: Value '<name>' at 'alarmName' failed to satisfy constraint: Member must have length less than or equal to 255".
Why: as cause 1.
Fix: DescribeAlarmContributors validation.
Traces: cw-describe-alarm-contributors-name-255-accepted-256-refused#task#2

Cause 3 of 6 - DisableAlarmActions with more than 100 alarm names.
AWS: Smithy: the AlarmNames list is @length 0..100. Recorded refusal: 400 with message 'The number of alarms must be smaller or equal to 100' - entirely fixed text; AWS does NOT echo the submitted names.
Emulator: "1 validation error detected: Value '[<every submitted alarm name, comma-separated>]' at 'alarmNames' failed to satisfy constraint: ..." - a multi-kilobyte message that reflects the entire request list back.
Why: the message is both unmatchable and unbounded in size; a client logging the error writes the whole request list to its log for every over-sized batch.
Fix: DisableAlarmActions validation - cardinality check with CloudWatch's fixed message, no value echo.
Traces: cw-disable-alarm-actions-names-100-accepted-101-refused#task#2

Cause 4 of 6 - EnableAlarmActions with more than 100 alarm names, identical to cause 3 on the enable path.
AWS: recorded: 400, 'The number of alarms must be smaller or equal to 100' (fixed text).
Emulator: the same value-echoing generic message as cause 3.
Fix: EnableAlarmActions validation.
Traces: cw-enable-alarm-actions-names-100-accepted-101-refused#task#2

Cause 5 of 6 - PutAlarmMuteRule reports a bad MuteTargets.AlarmNames member at the wrong path with an incomplete constraint set.
AWS: Smithy: MuteTargets.AlarmNames is @required, targets MuteTargetAlarmNameList @length 0..100, members 1..255. Recorded refusal: 400, message "1 validation error detected: Value '[<the whole alarmNames list>]' at 'muteTargets.alarmNames' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 1, Member must not be null]". Fixed text: the 'N validation error(s) detected: Value ... at ... failed to satisfy constraint: Member must satisfy constraint: [...]' frame and the three bracketed clauses in that order. Variable part: the list value from the request and the member path.
Emulator: attributes it to 'muteTargets.alarmNames.1.member' and names only 'Member must have length less than or equal to 255'.
Why: AWS aggregates collection-member violations at the collection path and always reports the full constraint set for that member type; the emulator's per-element path and single clause make it impossible to tell which of the three rules a value broke.
Fix: PutAlarmMuteRule validation / the shared ValidationException message builder - aggregate at the collection path.
Traces: cloudwatch-alarm-mute-rule-target-name-255-accepted-256-rejected#task#3

Cause 6 of 6 - ListMetrics accepts an OwningAccount longer than 20 characters that AWS refuses.
AWS: Smithy: ListMetrics.OwningAccount targets AccountId @length 1..255, so the model does NOT state this rule - recorded behavior only. The recording shows AWS refusing a 21-character OwningAccount: 400, __type 'com.amazon.coral.service#InvalidParameterValueException', header x-amzn-query-error 'InvalidParameterValue;Sender', message 'The parameter OwningAccount must be shorter than 21 characters.' (fixed text; 21 is the documented bound, not a per-run value). Hypothesis: AWS validates OwningAccount as a 12-digit account id with slack, independently of the AccountId shape's length.
Emulator: HTTP 200 with a normal (empty) result - no validation at all.
Why: the emulator silently accepts an account id real CloudWatch rejects, so a caller with a malformed or truncated account id gets an empty metric list from the emulator and a hard 400 in production - the defect only surfaces after deployment.
Fix: ListMetrics input validation - add the OwningAccount length check raising InvalidParameterValueException.
Traces: cw-list-metrics-owning-account-20-accepted-21-refused#task#2

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 90.5%).

Cause 1 - cloudwatch-delete-alarms-name-255-accepted-256-rejected#task#2 (cluster also covers cw-delete-alarms-names-100-accepted-101-refused#task#2), DeleteAlarms, 400 -> 400. $.message: expected 'Each alarm name must be at most 255 characters long', got "1 validation error detected: Value 'sim2real-probe-cw-da-440bbfad-nnnn...x' at 'alarmNames.1.member' failed to satisfy constraint: Member must have length less than or equal to 255".

Cause 2 - cw-describe-alarm-contributors-name-255-accepted-256-refused#task#2, DescribeAlarmContributors, 400 -> 400. $.message: expected 'Each alarm name must be at most 255 characters long', got "1 validation error detected: Value 'sim2real-probe-cw-contrib-e62fc886mmmm...m' at 'alarmName' failed to satisfy constraint: Member must have length less than or equal to 255".

Cause 3 - cw-disable-alarm-actions-names-100-accepted-101-refused#task#2, DisableAlarmActions, 400 -> 400. $.message: expected 'The number of alarms must be smaller or equal to 100', got "1 validation error detected: Value '[sim2real-probe-cw-disablecount-b55b8c80, ...-absent-001, ... (all 101 names) ...]' at 'alarmNames' failed to satisfy constraint: ...".

Cause 4 - cw-enable-alarm-actions-names-100-accepted-101-refused#task#2, EnableAlarmActions, 400 -> 400, same expected/actual pair as cause 3.

Cause 5 - cloudwatch-alarm-mute-rule-target-name-255-accepted-256-rejected#task#3, PutAlarmMuteRule, 400 -> 400. $.message: expected "1 validation error detected: Value '[sim2real-probe-cw-mt-bb545c80-tttt...x]' at 'muteTargets.alarmNames' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 1, Member must not be null]", got "1 validation error detected: Value 'sim2real-probe-cw-mt-bb545c80-tttt...x' at 'muteTargets.alarmNames.1.member' failed to satisfy constraint: Member must have length less than or equal to 255".

Cause 6 - cw-list-metrics-owning-account-20-accepted-21-refused#task#2, ListMetrics. status: expected 400, got 200. $.__type: expected 'com.amazon.coral.service#InvalidParameterValueException', got None. $.message: expected 'The parameter OwningAccount must be shorter than 21 characters.', got None. $headers.x-amzn-query-error: expected 'InvalidParameterValue;Sender', got None.

Model citations: smithy_query operation=DeleteAlarms/DescribeAlarms/ListMetrics and shape=MuteTargets on the CloudWatch model (AlarmNames list @length 0..100, AlarmName @length 1..255, MuteTargets.AlarmNames @required @length 0..100, ListMetrics.OwningAccount -> AccountId @length 1..255).

## Steps to Reproduce
1. Clone and boot the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 corpus.
3. Exercise each binding:
   - DeleteAlarms / DescribeAlarmContributors with a 256-character alarm name -> expect 400 'Each alarm name must be at most 255 characters long'.
   - DisableAlarmActions / EnableAlarmActions with 101 alarm names -> expect 400 'The number of alarms must be smaller or equal to 100' with no echoed list.
   - PutAlarmMuteRule with a 256-character MuteTargets.AlarmNames member -> expect the aggregated 'muteTargets.alarmNames' message with all three constraint clauses.
   - ListMetrics with a 21-character OwningAccount -> expect 400 InvalidParameterValueException 'The parameter OwningAccount must be shorter than 21 characters.'
