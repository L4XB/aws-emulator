Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: arc-zonal-shift__cloudwatch.create-practice-run-configuration-absent-alarm-rejected arc-zonal-shift__cloudwatch.create-practice-run-configuration-non-cloudwatch-type-rejected arc-zonal-shift__cloudwatch.practice-run-outcome-reads-pending-while-in-progress arc-zonal-shift__cloudwatch.practice-run-blocking-alarm-raised-mid-run-stops-shift arc-zonal-shift__cloudwatch.practice-run-outcome-alarm-breach-ends-shift-failed
Issue-Key: arc-zonal-shift__cloudwatch.create-practice-run-configuration-absent-alarm-rejected|_refusal#14|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {answer!r}")
Issue-Key: arc-zonal-shift__cloudwatch.create-practice-run-configuration-non-cloudwatch-type-rejected|run#11|AssertionError|assert got == ("ValidationException", "Invalid resource identifier."), (
Issue-Key: arc-zonal-shift__cloudwatch.practice-run-outcome-reads-pending-while-in-progress|run#21|AssertionError|assert on_resource[0].get("practiceRunOutcome") == "PENDING", (
Issue-Key: arc-zonal-shift__cloudwatch.practice-run-blocking-alarm-raised-mid-run-stops-shift|run#20|AssertionError|assert before_state == ("ACTIVE", "PENDING"), (
Issue-Key: arc-zonal-shift__cloudwatch.practice-run-outcome-alarm-breach-ends-shift-failed|run#22|AssertionError|assert before_state == ("ACTIVE", "PENDING"), (
Issue-Finder-Service: com.amazonaws.arczonalshift#PercDataPlane
Issue-Trace-Services: com.amazonaws.arczonalshift#PercDataPlane com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 010d2af7ae1110510c581d4d84df721f692c88cb

# arc-zonal-shift__cloudwatch: 3 net-new causes — practice run configuration accepts an outcome alarm that does not exist, misrefuses a non-CLOUDWATCH alarm type, and never reports practiceRunOutcome PENDING for a run in progress

> _Note: this issue was identified against the code base at commit `010d2af7ae1110510c581d4d84df721f692c88cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePracticeRunConfiguration

## Description
Three independent root causes on the ARC-to-CloudWatch surface.

Cause 1 of 3: CreatePracticeRunConfiguration accepts an outcome alarm ARN that names no CloudWatch alarm.
AWS: Smithy: ControlCondition.alarmIdentifier is a required MetricIdentifier (@length 8..1024) documented as 'The Amazon Resource Name (ARN) for an Amazon CloudWatch alarm'; CreatePracticeRunConfiguration declares ValidationException (httpError 400) and answers 201 on success. Recorded behavior: an outcomeAlarms entry whose alarmIdentifier is a well-formed CloudWatch alarm ARN for an alarm that does not exist is refused with ValidationException and the message "Invalid alarm condition: 'Provide a valid Amazon Cloudwatch alarm ARN or other valid supported alarm'" — fixed text in full, no request value interpolated — and nothing is stored (GetManagedResource afterwards has no practiceRunConfiguration member). The same request naming an alarm that exists is accepted and read back.
Emulator: the request naming the absent alarm succeeds with HTTP 201 and stores the configuration — GetManagedResource then reports practiceRunConfiguration.outcomeAlarms containing the ARN of an alarm that does not exist.
Why: the practice-run safety contract is that ARC can actually evaluate the outcome alarm. A client gets a configuration AWS would have refused, pointed at an alarm nothing will ever report on, and its 400-handling path is never exercised; a typo'd alarm ARN is accepted silently.
Fix: CreatePracticeRunConfiguration's input validation must resolve each outcomeAlarms/blockingAlarms alarmIdentifier against CloudWatch alarm state and refuse with the documented ValidationException before anything is persisted.
Traces: arc-zonal-shift__cloudwatch.create-practice-run-configuration-absent-alarm-rejected.

Cause 2 of 3: an outcome alarm whose type is not CLOUDWATCH is refused with the wrong code path and a self-contradictory message.
AWS: Smithy: ControlCondition.type is required and targets ControlConditionType, whose only modeled value is CLOUDWATCH ('You can only specify Amazon CloudWatch alarms for practice runs, so the only valid value is CLOUDWATCH'). Recorded behavior: the service-side validator also admits the type value 'CARNAVAL', so such a request passes enum validation and is then refused when the identifier is resolved: ValidationException with the message 'Invalid resource identifier.' — fixed text in full — and nothing is stored.
Emulator: refuses with ValidationException but the message "1 validation error detected: Value 'CARNAVAL' at 'outcomeAlarms.1.member.type' failed to satisfy constraint: Member must satisfy enum value set: [CARNAVAL, CLOUDWATCH]" — a message that both diverges from AWS's wording for this class and contradicts itself, since it rejects a value it lists as a member of the permitted set.
Why: the code (ValidationException) and status (400) match but the message does not, so clients asserting on or logging the documented text diverge; and the message tells an operator the value is invalid against a set that contains it, which is unactionable.
Fix: CreatePracticeRunConfiguration's validation of ControlCondition.type — admit the value set the service admits and refuse it at identifier resolution with ValidationException 'Invalid resource identifier.', rather than emitting a generic enum-constraint message whose permitted set is inconsistent with the rejection.
Traces: arc-zonal-shift__cloudwatch.create-practice-run-configuration-non-cloudwatch-type-rejected.

Cause 3 of 3: a practice run in progress carries no practiceRunOutcome, so PENDING is never observable.
AWS: Smithy: PracticeRunOutcome enum values are FAILED, INTERRUPTED, PENDING, SUCCEEDED, CAPACITY_CHECK_FAILED. Recorded behavior: while a practice run is ACTIVE, both GetManagedResource (the resource's zonalShifts entry) and ListZonalShifts report that shift with status 'ACTIVE' and practiceRunOutcome 'PENDING'; the outcome only moves to a terminal value when the run ends (FAILED when the outcome alarm breaches, INTERRUPTED when a blocking alarm is raised mid-run).
Emulator: the member is absent for a run in progress — reads return practiceRunOutcome None alongside status ACTIVE — so the PENDING state of a practice run does not exist, and the three checks that then drive the run to a terminal outcome cannot even reach their later assertions.
Why: a client polling for a practice run's result cannot distinguish 'running, no verdict yet' from 'this field is not served'; code that switches on practiceRunOutcome sees None, which is not a value of the modeled enum, and the terminal outcomes that follow PENDING (FAILED on an outcome-alarm breach, INTERRUPTED on a blocking alarm) are unverifiable.
Fix: the practice-run state and the projections that read it — GetManagedResource's zonalShifts entries and ListZonalShifts items must carry practiceRunOutcome 'PENDING' for a PRACTICE_RUN shift that is ACTIVE, and transition it when the run ends.
Traces: arc-zonal-shift__cloudwatch.practice-run-outcome-reads-pending-while-in-progress, arc-zonal-shift__cloudwatch.practice-run-blocking-alarm-raised-mid-run-stops-shift, arc-zonal-shift__cloudwatch.practice-run-outcome-alarm-breach-ends-shift-failed.

## Evidence
Cause 1: expected a refusal ('ValidationException', "Invalid alarm condition: 'Provide a valid Amazon Cloudwatch alarm ARN or other valid supported alarm'"); got HTTP 201 with {'arn': <nlb arn>, 'zonalAutoshiftStatus': 'DISABLED', 'practiceRunConfiguration': {'outcomeAlarms': [{'type': 'CLOUDWATCH', 'alarmIdentifier': 'arn:aws:cloudwatch:...:alarm:sim2real-xsvc-absent-...'}], 'blockedDates': []}} for an alarm name DescribeAlarms had just shown does not exist.
Cause 2: expected ('ValidationException', 'Invalid resource identifier.'); got ('ValidationException', "1 validation error detected: Value 'CARNAVAL' at 'outcomeAlarms.1.member.type' failed to satisfy constraint: Member must satisfy enum value set: [CARNAVAL, CLOUDWATCH]").
Cause 3: 'GetManagedResource reports outcome None for the run in progress, expected PENDING'; and in both alarm-driven checks 'the practice run reads (\'ACTIVE\', None), expected (\'ACTIVE\', \'PENDING\')'.

## Steps to Reproduce
Cause 1: PutMetricAlarm an alarm, register an internal NLB with ARC, build an alarm ARN with a name no alarm has (confirm with DescribeAlarms), then CreatePracticeRunConfiguration(resourceIdentifier=<nlb arn>, outcomeAlarms=[{'type':'CLOUDWATCH','alarmIdentifier':<absent arn>}]) and read GetManagedResource.
Cause 2: on the same managed NLB call CreatePracticeRunConfiguration(outcomeAlarms=[{'type':'CARNAVAL','alarmIdentifier':<existing alarm arn>}]) and inspect the error code and message.
Cause 3: create a practice run configuration with a quiet outcome alarm, StartPracticeRun on the managed NLB, then read GetManagedResource(resourceIdentifier=<nlb arn>) and ListZonalShifts while the run is ACTIVE and inspect practiceRunOutcome.
