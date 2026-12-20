Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__events.mute-rule-and-schedule-rule-cron-field-counts-cross-rejected
Issue-Key: cloudwatch__events.mute-rule-and-schedule-rule-cron-field-counts-cross-rejected|run#15|AssertionError|assert got == ("ValidationError",
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# cloudwatch__events: PutAlarmMuteRule refuses a six-field cron with 'Schedule is malformed.' instead of CloudWatch's own sentence

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutAlarmMuteRule

## Description
Cause 1 of 1: the alarm mute rule's schedule validator answers EventBridge's refusal text instead of CloudWatch's.

AWS: recorded behavior only (the message is not in the Smithy model; the code is ValidationError, HTTP 400). A mute rule accepts only the five-field cron form; given EventBridge's six-field form AWS refuses with ValidationError and the fixed text 'The Alarm Mute Rule Schedule expression provided is not valid' (no variable part), and creates nothing — a follow-up GetAlarmMuteRule is refused ResourceNotFoundException with an empty message. The complementary direction is also recorded: EventBridge PutRule accepts the six-field form and refuses the five-field one with ValidationException 'Parameter ScheduleExpression is not valid.'

Emulator: PutAlarmMuteRule answers ValidationError with the message 'Schedule is malformed.' — that is not CloudWatch's wording for this refusal.

Why: a caller that distinguishes a malformed expression from an unsupported field count by the service's message sees the wrong sentence, and matchers on CloudWatch's documented text do not fire.

Fix: the PutAlarmMuteRule handler's schedule validation (the refusal message template), in the cloudwatch crate.

Traces: the failing check below.

## Evidence
Expected: ('ValidationError', 'The Alarm Mute Rule Schedule expression provided is not valid').
Actual: AssertionError: a six-field cron mute rule was answered ('ValidationError', 'Schedule is malformed.').

## Steps to Reproduce
1. PutMetricAlarm to create an alarm.
2. PutAlarmMuteRule with Rule.Schedule.Expression set to a six-field cron expression (EventBridge's form).
3. Compare the ValidationError message with AWS's 'The Alarm Mute Rule Schedule expression provided is not valid'.
