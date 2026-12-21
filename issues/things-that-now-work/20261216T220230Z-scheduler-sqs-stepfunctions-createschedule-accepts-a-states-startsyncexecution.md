Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: scheduler__sqs__stepfunctions.universal-target-start-sync-execution-rejected
Issue-Key: scheduler__sqs__stepfunctions.universal-target-start-sync-execution-rejected|_refused#13|AssertionError|raise AssertionError(f"CreateSchedule accepted a startSyncExecution target: {made!r}")
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.scheduler#AWSChronosService com.amazonaws.sfn#AWSStepFunctions com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# scheduler__sqs__stepfunctions: CreateSchedule accepts a states:startSyncExecution universal target

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
Cause 1 of 1: a universal target naming an API Scheduler cannot invoke is created instead of refused.

AWS: Smithy: CreateSchedule models ValidationException (400) and Target.Arn is validated against the universal-target form. Recorded behaviour: `states:startSyncExecution` is not an invokable universal target (Scheduler supports startExecution only), so CreateSchedule with that Arn is refused with ValidationException and no schedule is created; the startExecution twin is accepted and starts the execution.

Emulator: the call returned HTTP 200 with `ScheduleArn: arn:aws:scheduler:<region>:<account>:schedule/default/<name>` — the schedule exists and will silently never invoke anything.

Why: a client's unsupported target is accepted at create time and then fails invisibly at every occurrence, rather than being rejected once with a message naming the unsupported API.

Fix: the CreateSchedule handler's universal-target Arn validation in Scheduler — refuse APIs that are not invokable universal targets, creating nothing.

Traces: scheduler__sqs__stepfunctions.universal-target-start-sync-execution-rejected.

## Evidence
Expected: CreateSchedule refused (ValidationException), nothing created.
Actual: AssertionError: CreateSchedule accepted a startSyncExecution target: {'HTTPStatusCode': 200, 'ScheduleArn': 'arn:aws:scheduler:us-west-2:000000000000:schedule/default/sim2real-xsvc-sync-bad-<id>'}.

## Steps to Reproduce
1. Create an express state machine and a Scheduler execution role allowed to start it.
2. CreateSchedule with Target={'Arn': 'arn:aws:scheduler:::aws-sdk:sfn:startSyncExecution', 'RoleArn': <role>, 'Input': <request>}.
3. The call returns 200 and a ScheduleArn instead of ValidationException.
