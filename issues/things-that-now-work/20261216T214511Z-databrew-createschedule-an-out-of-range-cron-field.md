Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: databrew.schedule-cron-minute-sixty-rejected
Issue-Shape-Id: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Key: databrew.schedule-cron-minute-sixty-rejected|run#7|AssertionError|assert got == ("ValidationException", f"Invalid schedule cron expression: {past}"), (
Issue-Finder-Service: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Trace-Services: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Commit: 421aa6a1696254e339c3888bf541332a390cb40b

# databrew CreateSchedule: an out-of-range cron field is refused with the generic format sentence instead of AWS's "Invalid schedule cron expression: <expression>"

> _Note: this issue was identified against the code base at commit `421aa6a1696254e339c3888bf541332a390cb40b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
Cause 1 of 1: CreateSchedule's ValidationException message for a syntactically well-formed cron expression whose Minutes field is out of range does not use AWS's wording.
AWS: a DataBrew schedule's cron Minutes field takes 0-59, so cron(60 12 * * ? *) is refused. Smithy states only CronExpression's shape constraints (databrew CronExpression @length min 1 max 512, required on CreateScheduleRequest) and the modeled error set (ValidationException, httpError 400; ConflictException; ServiceQuotaExceededException) — the field ranges are documented prose (https://docs.aws.amazon.com/databrew/latest/dg/jobs.cron.html), so for the message this is recorded behavior only. The recording shows HTTP 400, error code ValidationException, and the message "Invalid schedule cron expression: <expression>": the fixed text is "Invalid schedule cron expression: " and the variable part is the CronExpression value copied verbatim from the request. AWS reserves the other sentence, "Invalid schedule cron expression. Expected format: Cron(CRON_EXPRESSION)", for an expression that is not in cron(...) form at all; an expression that parses but holds an out-of-range field gets the first sentence, which echoes the expression.
Emulator: the status (400) and the error code (ValidationException) are right, but every rejected expression — including a well-formed one with minute 60 — is answered with the format sentence "Invalid schedule cron expression. Expected format: Cron(CRON_EXPRESSION)". The expression is never echoed and the two refusal classes are collapsed into one. (The check's later assertions — that the refused name does not exist, and that the same name with minute 59 is accepted and listed with the expression it was given — were not reached.)
Why: a client that validates user-entered schedules surfaces the service's message to the user; it is told the expression has the wrong shape when the shape is fine and one field is out of range, and it loses the echo of the offending expression that identifies which of several submitted schedules failed. Code paths that match on the message to distinguish a malformed expression from an out-of-range field cannot tell the two apart.
Fix: the cron-expression validation in the CreateSchedule handler (services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/create_schedule.rs) — it must parse the expression and, when the form is valid but a field is outside its allowed range, raise ValidationException with "Invalid schedule cron expression: " followed by the request's CronExpression, reserving the "Expected format: Cron(CRON_EXPRESSION)" sentence for input that is not a cron(...) expression. The same rule belongs in UpdateSchedule's validation.
Traces: databrew.schedule-cron-minute-sixty-rejected.

## Evidence
Check databrew.schedule-cron-minute-sixty-rejected, CreateSchedule(Name=<name>, CronExpression="cron(60 12 * * ? *)", Tags={...}):
  Expected: ("ValidationException", "Invalid schedule cron expression: cron(60 12 * * ? *)")
  Actual:   ("ValidationException", "Invalid schedule cron expression. Expected format: Cron(CRON_EXPRESSION)")
  AssertionError: a cron with minute 60 was answered ('ValidationException', 'Invalid schedule cron expression. Expected format: Cron(CRON_EXPRESSION)')
Fixed text of the required message: "Invalid schedule cron expression: "; variable part: the CronExpression value from the request (cron(60 12 * * ? *) is this run's value, not part of the template).
Smithy: CreateSchedule errors include ValidationException (httpError 400); CronExpression is @length 1..512 with no pattern, so the field-range rule and the wording are recorded behavior.

## Steps to Reproduce
1. Call databrew CreateSchedule(Name=<unique>, CronExpression="cron(60 12 * * ? *)", Tags={"sim2real": "schedule-cron-minute-sixty-rejected"}).
2. Observe the refusal: expected HTTP 400 ValidationException "Invalid schedule cron expression: cron(60 12 * * ? *)"; the emulator answers ValidationException "Invalid schedule cron expression. Expected format: Cron(CRON_EXPRESSION)".
3. Confirm the rest of the contract once the message is fixed: DescribeSchedule(Name=<same name>) must be refused ResourceNotFoundException "Schedule <name> not found", and CreateSchedule with the same name and CronExpression="cron(59 12 * * ? *)" must be accepted and appear in ListSchedules with that exact expression.
