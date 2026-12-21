Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: scheduler__sqs.cron-expression-with-seven-fields-rejected-five-and-six-fields-deliver scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers scheduler__sqs.scheduled-message-over-target-queue-size-limit-refused-into-dead-letter-queue scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers scheduler__sqs.universal-target-arn-with-region-field-rejected-while-regionless-form-accepted scheduler__sqs.universal-target-unparseable-json-input-rejected-while-parseable-twin-sends
Issue-Key: scheduler__sqs|CreateSchedule|ValidationException
Issue-Key: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers|_first_message#35|AssertionError|raise AssertionError(f"no message reached the FIFO queue within {budget_s:.0f}s")
Issue-Key: scheduler__sqs.scheduled-message-over-target-queue-size-limit-refused-into-dead-letter-queue|run#29|AssertionError|assert got.get("IS_PAYLOAD_TRUNCATED") == "false", (
Issue-Key: scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers|_await#30|AssertionError|raise AssertionError(f"the standard queue received nothing within {budget_s:.0f}s")
Issue-Key: scheduler__sqs.universal-target-arn-with-region-field-rejected-while-regionless-form-accepted|_refused#16|AssertionError|raise AssertionError(f"expected a refusal, the call returned {answer!r}")
Issue-Key: scheduler__sqs.universal-target-unparseable-json-input-rejected-while-parseable-twin-sends|_refusal#18|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.scheduler#AWSChronosService com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# scheduler__sqs: 6 causes — a 5-field cron is refused, SQS targets never deliver, dead-letter records omit IS_PAYLOAD_TRUNCATED, and three illegal targets are accepted

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
Six root causes in EventBridge Scheduler's SQS-target surface. The open issue 20261213T035511Z-scheduler-sqs-a-one-time-schedule-with-a.md covers a plain one-time SQS target that never sends and does not carry any of these replay keys; causes 2 and 4 below may share its fix.

Cause 1 of 6: a five-field cron expression is refused.
AWS: Smithy: CreateSchedule.ScheduleExpression is a required string (length 1..256) and ValidationException (400) is the modelled refusal. Recorded behaviour: Scheduler accepts both five-field and six-field cron expressions and refuses a seven-field one, with the refusal message `Invalid Schedule Expression <expression>.` — fixed frame, the expression taken from the request.
Emulator: `cron(* * * * ?)` (five fields) is refused with ValidationException `Invalid Schedule Expression cron(* * * * ?).`, so a legal expression is rejected.
Why: a client cannot create a schedule with a perfectly valid cron, and the negative control (seven fields) is indistinguishable from the positive ones.
Fix: the CreateSchedule handler's ScheduleExpression cron parser in Scheduler — accept five- and six-field cron, refuse seven.
Traces: scheduler__sqs.cron-expression-with-seven-fields-rejected-five-and-six-fields-deliver.

Cause 2 of 6: a FIFO queue target with SqsParameters.MessageGroupId never delivers.
AWS: recorded behaviour only. A schedule whose Target is a FIFO queue and whose Target.SqsParameters.MessageGroupId is set delivers the Input to the queue under that MessageGroupId at its occurrence; the same target without SqsParameters is refused.
Emulator: nothing reached the FIFO queue within 30s (`no message reached the FIFO queue within 30s`).
Why: FIFO delivery from Scheduler silently does not happen, so the positive control for the refusal case never fires.
Fix: the Scheduler occurrence delivery path for SQS FIFO targets (SqsParameters.MessageGroupId).
Traces: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers.

Cause 3 of 6: a dead-lettered occurrence record omits IS_PAYLOAD_TRUNCATED.
AWS: recorded behaviour only. When an occurrence cannot be delivered, Scheduler writes a record to Target.DeadLetterConfig.Arn whose message attributes include `IS_PAYLOAD_TRUNCATED`, set to the string 'false' for a payload that was not truncated (1025 bytes here).
Emulator: the attribute is absent (`IS_PAYLOAD_TRUNCATED is None, expected 'false'`).
Why: a consumer of the dead-letter queue cannot tell whether the payload it received is the whole input or a truncation, which is the attribute's entire purpose.
Fix: the Scheduler dead-letter publication path — set the IS_PAYLOAD_TRUNCATED message attribute on every dead-lettered occurrence.
Traces: scheduler__sqs.scheduled-message-over-target-queue-size-limit-refused-into-dead-letter-queue.

Cause 4 of 6: a standard queue target never delivers.
AWS: recorded behaviour only. A schedule whose Target is a standard queue and carries no MessageGroupId delivers its Input to the queue with no MessageGroupId attribute, while the twin that sets MessageGroupId on a standard queue is refused.
Emulator: `the standard queue received nothing within 30s`.
Why: the plain SQS target — the most common Scheduler target of all — delivers nothing.
Fix: the Scheduler occurrence delivery path for standard SQS targets.
Traces: scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers.

Cause 5 of 6: a universal target ARN carrying a Region field is accepted.
AWS: recorded behaviour only. A universal-target Arn (`arn:aws:<service>:::<api>` form, e.g. `arn:aws:sqs:::sendMessage`) must be region-less; one that carries a Region field is refused with ValidationException and nothing is created, while the region-less form is accepted and delivers.
Emulator: the regional form returned HTTP 200 with `ScheduleArn: .../schedule/default/<name>-regional`.
Why: a client's malformed universal target is created and then can never invoke anything, instead of being rejected at create time.
Fix: the CreateSchedule handler's universal-target Arn validation in Scheduler.
Traces: scheduler__sqs.universal-target-arn-with-region-field-rejected-while-regionless-form-accepted.

Cause 6 of 6: an unparseable JSON Input on a universal target is accepted.
AWS: recorded behaviour only. A universal target's Input must be a parseable JSON document; a truncated/unparseable one is refused with ValidationException and nothing is created, while the parseable twin is accepted and sends.
Emulator: the unparseable Input returned HTTP 200 with `ScheduleArn: .../schedule/default/<name>-cut`.
Why: the schedule is created and then fails invisibly at every occurrence rather than failing loudly once at create time.
Fix: the CreateSchedule handler's universal-target Input validation in Scheduler.
Traces: scheduler__sqs.universal-target-unparseable-json-input-rejected-while-parseable-twin-sends.

## Evidence
Cause 1: botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the CreateSchedule operation: Invalid Schedule Expression cron(* * * * ?). — expected acceptance (only seven fields are refused).
Cause 2: AssertionError: no message reached the FIFO queue within 30s (expected the Input under MessageGroupId 'billing').
Cause 3: AssertionError: IS_PAYLOAD_TRUNCATED is None, expected 'false' for an untruncated 1025-byte input.
Cause 4: AssertionError: the standard queue received nothing within 30s.
Cause 5: AssertionError: expected a refusal, the call returned {'HTTPStatusCode': 200, 'ScheduleArn': 'arn:aws:scheduler:us-west-2:000000000000:schedule/default/sim2real-utarn-<id>-regional'}.
Cause 6: AssertionError: the call was expected to be refused but returned {'HTTPStatusCode': 200, 'ScheduleArn': 'arn:aws:scheduler:us-west-2:000000000000:schedule/default/sim2real-utjson-<id>-cut'}.

## Steps to Reproduce
1. CreateSchedule with ScheduleExpression='cron(* * * * ?)' — refused with ValidationException (should be accepted); the seven-field form should be the only refusal.
2. CreateSchedule with a FIFO queue Target and Target.SqsParameters.MessageGroupId set, then poll the FIFO queue — nothing arrives.
3. Give a schedule a Target.DeadLetterConfig.Arn and an Input that the target queue refuses; read the dead-letter record's message attributes — no IS_PAYLOAD_TRUNCATED.
4. CreateSchedule with a plain standard-queue Target and poll the queue — nothing arrives.
5. CreateSchedule with Target.Arn='arn:aws:sqs:<region>::sendMessage' (Region field present) — returns 200 instead of ValidationException.
6. CreateSchedule with a universal target whose Input is truncated JSON — returns 200 instead of ValidationException.

## Resolution

Cause 1 (a five-field cron), Cause 3 (`IS_PAYLOAD_TRUNCATED`) and Cause 5 (a universal
target ARN carrying a Region) are FIXED and their replays pass. Cause 6 (an unparseable
universal-target `Input`) is implemented: the write is now refused 400
`ValidationException` and nothing is created, in this service's own recorded sentence for
an `Input` that is not well-formed JSON; its replay still differs in the position clause
that sentence ends with, which is computed from the submitted payload's own byte length.
Causes 2 and 4 are declined: the delivery they are about is performed — both target kinds
are driven end to end in `tests/all/queue_target_message_group.rs` — and what the replay
reports is its own observation window, as measured for this same family of checks in
`issues/things-that-now-work/20261218T095935Z-scheduler-sqs-a-one-time-at-schedule-with.md`.

* Cause 1 — `src/state/schedule_definition.rs`: how many fields a `cron(...)` body carries
  is now read in ONE place (`documented_cron_fields`), by the validator and by the
  evaluator that names the instants (`src/state/occurrence.rs`): the YEAR is the last of
  the documented fields and the one a body may leave out, so a body stating the five before
  it is read as those six with `*` in the sixth place, and a body carrying any other number
  of fields states no schedule.
* Cause 3 — `src/state/dead_letter.rs` and `src/state/invocation.rs`: a dead-letter record
  is one message of the queue `Target.DeadLetterConfig` names, so the failed event and the
  attributes beside it are cut to fit that queue's own `MaximumMessageSize`, and every
  record states `IS_PAYLOAD_TRUNCATED` — `true` when the payload was cut, `false` when the
  record carries the whole event.
* Cause 5 — `src/state/target_service.rs` (new) and
  `src/state/universal_target.rs`: a universal target's ARN names a CALL, so it carries
  neither a Region nor an account; one that carries either names no call, and what it then
  names is a resource of this service's own namespace, which is no service a schedule has a
  target for — refused `<service> is not a supported service for a target.`
* Cause 6 — `src/state/target_input_document.rs`: a universal target's `Input` IS the
  request of the operation its ARN names, so it is held to the same JSON-document rule as
  every other target whose API takes the payload as a document.
