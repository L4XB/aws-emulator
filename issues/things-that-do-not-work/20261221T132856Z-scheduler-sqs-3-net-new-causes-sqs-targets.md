Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers scheduler__sqs.universal-target-unparseable-json-input-rejected-while-parseable-twin-sends
Issue-Key: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers|_first_message#35|AssertionError|raise AssertionError(f"no message reached the FIFO queue within {budget_s:.0f}s")
Issue-Key: scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers|_await#30|AssertionError|raise AssertionError(f"the standard queue received nothing within {budget_s:.0f}s")
Issue-Key: scheduler__sqs.universal-target-unparseable-json-input-rejected-while-parseable-twin-sends|run#19|AssertionError|assert got == ("ValidationException", _BAD_JSON), (
Issue-Finder-Service: com.amazonaws.scheduler#AWSChronosService
Issue-Trace-Services: com.amazonaws.scheduler#AWSChronosService com.amazonaws.sqs#AmazonSQS
Issue-Commit: c9be2c2ed2a404780f7226d0f2bd55a93f908df6

# scheduler__sqs: 3 net-new causes — SQS targets of accepted one-time at() schedules never deliver (FIFO with MessageGroupId, and standard plain), and an unparseable universal Input is refused with a Jackson parser message instead of AWS's ValidationException text

> _Note: this issue was identified against the code base at commit `c9be2c2ed2a404780f7226d0f2bd55a93f908df6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
THREE net-new root causes, all in the scheduler/SQS target path, grounded in the three failing behavioral checks of this replay under `### scheduler__sqs` that are neither blocked by an unimplemented scaffold stub nor OWNED by an open issue (the other scheduler__sqs failure, target-without-arn-refused-while-queue-arn-twin-delivers, is OWNED by 20261219T173602Z-scheduler-sqs-an-accepted-one-time-at-schedule.md and is skipped here).

=== Cause 1 of 3: a FIFO SQS queue target carrying SqsParameters.MessageGroupId is accepted and stored, but the occurrence never performs SendMessage, so the FIFO queue stays empty. Failing check id: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers ===
AWS: Smithy (services/service-com-amazonaws-scheduler-awschronosservice/smithy-model/com-amazonaws-scheduler-awschronosservice.json, com.amazonaws.scheduler#AWSChronosService) models CreateSchedule as POST /schedules/{Name} -> HTTP 200 with required ScheduleArn (@pattern ^arn:aws[a-z-]*:scheduler:[a-z0-9\-]+:\d{12}:schedule\/[0-9a-zA-Z-_.]+\/[0-9a-zA-Z-_.]+$); required input Name, ScheduleExpression, Target, FlexibleTimeWindow; Target.SqsParameters.MessageGroupId (@length 1-128) is documented as "The templated target type for the Amazon SQS SendMessage API operation. Contains the message group ID to use when the target is a FIFO queue." The model describes no invocation behavior, so delivery itself is recorded behavior only: a schedule with ScheduleExpression at(<yyyy-MM-ddTHH:mm:ss>), ScheduleExpressionTimezone UTC, FlexibleTimeWindow {Mode: OFF}, GroupName a user schedule group, and a Target carrying the .fifo queue's ARN, a RoleArn granting sqs:SendMessage on that queue, an Input and SqsParameters {MessageGroupId: <id>} fires once and the FIFO queue receives at least one message whose Body is exactly Target.Input and whose system attribute MessageGroupId is exactly the configured MessageGroupId (delivery is at-least-once, so repeats of that same Input are allowed and nothing else is).
Emulator: every control-plane assertion of this check passes — the ungrouped twin (FIFO target with NO SqsParameters) is correctly refused with ValidationException "Parameters not valid due to the following reason: Parameters SqsParameters must be specified.", GetSchedule on that refused name answers ResourceNotFoundException "Schedule <name> does not exist.", ListSchedules in the group holds only the grouped twin, and GetSchedule reads the grouped twin's Target.SqsParameters back as {"MessageGroupId": <id>}. What fails is the occurrence: polling with ReceiveMessage(MaxNumberOfMessages=10, WaitTimeSeconds=10, MessageSystemAttributeNames=["All"]) across the whole observation window yields nothing at all — AssertionError "no message reached the FIFO queue within 30s". Not a wrong body, not a missing MessageGroupId attribute: an empty queue.
Why: a client creates a FIFO-targeted schedule, gets 200 and a well-formed ScheduleArn, reads the target back intact, and then waits forever for a message that never arrives; nothing on the API surface reports the failure, so an ordered scheduled-job pipeline silently stalls.
Fix: the Scheduler occurrence/invocation path — the component that opens a schedule's series, notices a due one-time occurrence and performs the templated SQS target call (assume Target.RoleArn, SendMessage of Target.Input to Target.Arn with MessageGroupId from Target.SqsParameters). Not the CreateSchedule handler's validation, which is already correct for both the accepted and the refused request here, and not the create/read state, which already round-trips.
Traces: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers.

=== Cause 2 of 3: a standard SQS queue target with no SqsParameters is accepted and stored, but the occurrence never performs SendMessage, so the standard queue stays empty. Failing check id: scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers ===
AWS: same CreateSchedule model surface as Cause 1; delivery is recorded behavior only: a one-time at() schedule whose Target names a standard queue's ARN plus a RoleArn granting sqs:SendMessage on that queue, with an Input and no SqsParameters, fires once and that queue receives at least one message whose Body is exactly Target.Input and which carries NO MessageGroupId system attribute.
Emulator: the negative half passes — a MessageGroupId on a standard-queue target is correctly refused with ValidationException "Parameters MessageGroupId not valid for the target.", GetSchedule on the refused name answers ResourceNotFoundException "Schedule <name> does not exist.", and ListSchedules holds only the plain twin. The plain twin's delivery then never happens: ReceiveMessage long-polling across the window yields nothing — AssertionError "the standard queue received nothing within 30s".
Why: identical client impact to Cause 1 for the plain/standard-queue target shape, which is the most common Scheduler->SQS wiring.
Fix: the same Scheduler occurrence/invocation path as Cause 1. Note this cause is the same missing invocation the OPEN issue 20261219T173602Z-scheduler-sqs-an-accepted-one-time-at-schedule.md describes, but under a DIFFERENT replay key that that issue does not carry (its Issue-Trace-Ids names only scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers), so this check is not covered by it; closing one is likely to close the other, and this check must be re-replayed to confirm. The resolved issues 20261218T095935Z / 20261213T035511Z / 20261209T100820Z claimed to close earlier forms of the non-delivery; the behavior is live again on this checkout.
Traces: scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers.

=== Cause 3 of 3: CreateSchedule refuses an unparseable universal-target Input with a Java/Jackson parser diagnostic instead of AWS's ValidationException message. Failing check id: scheduler__sqs.universal-target-unparseable-json-input-rejected-while-parseable-twin-sends ===
AWS: Smithy models Target.Input as TargetInput @length min 1 ("The text, or well-formed JSON, passed to the target") and CreateSchedule's only client-side 400 error as ValidationException (httpError 400, required member Message). Recorded behavior: a universal target (Target.Arn arn:aws:scheduler:::aws-sdk:sqs:sendMessage) whose Input is not parseable JSON is refused with HTTP 400, error code ValidationException and the message "Invalid RequestJson provided. Reason The request json provided is invalid." — that message is entirely FIXED text, it has no variable part taken from the request or from state.
Emulator: the status and the error code are right, the message is not. The emulator answers ValidationException with "JSON syntax error in input for the target: [Source: REDACTED (`StreamReadFeature.INCLUDE_SOURCE_IN_LOCATION` disabled); line: 1, column: 143]" — a parser-library diagnostic, naming a source/line/column that AWS never emits, where the only varying part is a byte offset of the submitted document.
Why: a client that branches on, logs, or asserts against the refusal message for a malformed universal request document sees text AWS never produces, and tooling that matches AWS's documented wording fails to classify the error; the leaked internal parser feature name also tells a caller nothing actionable.
Fix: the CreateSchedule handler's universal-target Input validation — replace the propagated JSON-parser error text with the fixed AWS ValidationException message for an unparseable universal request document, keeping the HTTP 400 / ValidationException code that is already correct.
Traces: scheduler__sqs.universal-target-unparseable-json-input-rejected-while-parseable-twin-sends.

All run-literal values in these checks (queue, role, group and schedule names of the form sim2real-*, the payload bodies, the MessageGroupId values 'billing' and 'tenant-a', account, region, the column offset 143) are per-run state that merely fill the template; the requirements are that Target.Input reaches the named queue under the configured MessageGroupId (or with none, for a standard queue), and that the refusal message matches AWS's fixed wording.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 334/365 passed (91.5%), 31 mismatched, 0 errored, 0 skipped, 0 unloadable, bootstrap_signal false. Service heading `### scheduler__sqs`: 9/13 passed, 4 failed — one of the four (target-without-arn-refused-while-queue-arn-twin-delivers) is marked OWNED by an open issue and is skipped; the three below are not.

[mismatch] scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers
  check_scheduler__sqs_fifo_queue_target_without_sqs_parameters_refused_while_grouped_twin_delivers.py:173 in run
    msg = _first_message(sqs, queue_url, budget)
  check_scheduler__sqs_fifo_queue_target_without_sqs_parameters_refused_while_grouped_twin_delivers.py:73 in _first_message
    AssertionError: no message reached the FIFO queue within 30s
EXPECTED (recorded behavior only; the model describes no invocation): the .fifo queue yields at least one message with Body == Target.Input and Attributes.MessageGroupId == the configured MessageGroupId.
ACTUAL (emulator): no messages at all.
Assertions that PASSED first, so they are not at issue: the FIFO target WITHOUT SqsParameters is refused with ('ValidationException', 'Parameters not valid due to the following reason: Parameters SqsParameters must be specified.'); GetSchedule on the refused name answers ('ResourceNotFoundException', 'Schedule <name> does not exist.'); ListSchedules(GroupName=<group>) holds only the grouped twin; GetSchedule's stored Target.SqsParameters == {'MessageGroupId': <id>}.

[mismatch] scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers
  check_scheduler__sqs_standard_queue_target_with_message_group_refused_while_plain_twin_delivers.py:152 in run
    msg = _await(sqs, url, 240.0 if left is None else max(30.0, min(240.0, left - 45.0)))
  check_scheduler__sqs_standard_queue_target_with_message_group_refused_while_plain_twin_delivers.py:64 in _await
    AssertionError: the standard queue received nothing within 30s
EXPECTED: the standard queue yields at least one message with Body == Target.Input and no MessageGroupId attribute.
ACTUAL (emulator): no messages at all.
Assertions that PASSED first: SqsParameters on a standard-queue target is refused with ('ValidationException', 'Parameters MessageGroupId not valid for the target.'); GetSchedule on the refused name answers ('ResourceNotFoundException', 'Schedule <name> does not exist.'); ListSchedules holds only the plain twin.

[mismatch] scheduler__sqs.universal-target-unparseable-json-input-rejected-while-parseable-twin-sends
  check_scheduler__sqs_universal_target_unparseable_json_input_rejected_while_parseable_twin_sends.py:157 in run
    assert got == ("ValidationException", _BAD_JSON)
    AssertionError: CreateSchedule with an unparseable universal Input answered ('ValidationException', 'JSON syntax error in input for the target: [Source: REDACTED (`StreamReadFeature.INCLUDE_SOURCE_IN_LOCATION` disabled); line: 1, column: 143]')
EXPECTED: ('ValidationException', 'Invalid RequestJson provided. Reason The request json provided is invalid.') at HTTP 400 — all fixed text.
ACTUAL (emulator): HTTP 400 ValidationException with the Jackson parser diagnostic quoted above.
Assertions that PASSED first: the parseable twin is accepted and GetSchedule reads Target.Arn back as arn:aws:scheduler:::aws-sdk:sqs:sendMessage with Input == the submitted request document.

Model grounding — smithy_query query="operation" operation="CreateSchedule" and query="shape" shape="Target,SqsParameters,ValidationException" on services/service-com-amazonaws-scheduler-awschronosservice/smithy-model/com-amazonaws-scheduler-awschronosservice.json: POST /schedules/{Name} -> 200 with required ScheduleArn; errors ValidationException(400), ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), ThrottlingException(429), InternalServerException(500); Target.Arn/RoleArn required, Target.Input @length min 1, Target.SqsParameters.MessageGroupId @length 1-128.

## Steps to Reproduce
1. git_clone the repo, build and boot the emulator from the checkout, then replay simparity-behavioral-aws-v1 (or just the three check ids listed in trace_ids).

Cause 1 (FIFO delivery):
2. sqs CreateQueue(QueueName="<name>.fifo", Attributes={"FifoQueue":"true","ContentBasedDeduplication":"true"}); GetQueueAttributes for its QueueArn.
3. iam CreateRole with a trust policy allowing sts:AssumeRole to Principal {"Service":"scheduler.amazonaws.com"}, then PutRolePolicy granting sqs:SendMessage on that queue ARN only.
4. scheduler CreateScheduleGroup(Name=<group>).
5. scheduler CreateSchedule(Name=<grouped>, GroupName=<group>, ScheduleExpression="at(<now+150s as %Y-%m-%dT%H:%M:%S>)", ScheduleExpressionTimezone="UTC", FlexibleTimeWindow={"Mode":"OFF"}, ActionAfterCompletion="NONE", Target={"Arn":<queue arn>,"RoleArn":<role arn>,"Input":<json payload>,"SqsParameters":{"MessageGroupId":"billing"}}) — retry only the refusal "The execution role you provide must allow AWS EventBridge Scheduler to assume the role.".
6. Negative control (already passing — keep it passing): the same CreateSchedule without SqsParameters must answer ValidationException "Parameters not valid due to the following reason: Parameters SqsParameters must be specified." and create nothing.
7. Poll sqs ReceiveMessage(QueueUrl=<fifo url>, MaxNumberOfMessages=10, WaitTimeSeconds=10, MessageSystemAttributeNames=["All"]) across the occurrence instant. EXPECTED: a message with Body == the Input and Attributes.MessageGroupId == "billing". OBSERVED: nothing.

Cause 2 (standard-queue delivery):
8. Repeat 2-5 with a standard queue and Target={"Arn":<queue arn>,"RoleArn":<role arn>,"Input":<json payload>} (no SqsParameters).
9. Negative control (already passing): adding SqsParameters={"MessageGroupId":"tenant-a"} on that standard-queue target must answer ValidationException "Parameters MessageGroupId not valid for the target." and create nothing.
10. Poll ReceiveMessage across the occurrence instant. EXPECTED: a message with Body == the Input and no MessageGroupId attribute. OBSERVED: nothing.

Cause 3 (universal Input refusal message):
11. With a standard queue and a sender role as above, scheduler CreateSchedule(Name=<ok>, ScheduleExpression="at(<now+75s>)", FlexibleTimeWindow={"Mode":"OFF"}, Target={"Arn":"arn:aws:scheduler:::aws-sdk:sqs:sendMessage","RoleArn":<role arn>,"Input":json.dumps({"QueueUrl":<url>,"MessageBody":<body>})}) — accepted today.
12. Repeat with the SAME Input truncated by its final closing brace. EXPECTED: HTTP 400 ValidationException with Message exactly "Invalid RequestJson provided. Reason The request json provided is invalid.". OBSERVED: ValidationException "JSON syntax error in input for the target: [Source: REDACTED (`StreamReadFeature.INCLUDE_SOURCE_IN_LOCATION` disabled); line: 1, column: 143]".
13. Confirm ListSchedules(NamePrefix=<prefix>) holds only the accepted schedule (already passing).
14. Re-replay all three check ids in trace_ids end to end, and also re-replay scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers (owned by 20261219T173602Z) since Causes 1-2 share its invocation path.
