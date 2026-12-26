Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.log-sfn-sync-child-failure-cause-redacts-input-but-keeps-failed-status
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.log-sfn-sync-child-failure-cause-redacts-input-but-keeps-failed-status|run#19|AssertionError|assert "Input" not in cause and "InputDetails" not in cause, (
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: c67132b30b58b85f9afcef3a2b1ce4266bac1d17

# stepfunctions: with loggingConfiguration.includeExecutionData=false the logged TaskFailed/ExecutionFailed cause of a .sync:2 child still carries Input and InputDetails

> _Note: this issue was identified against the code base at commit `c67132b30b58b85f9afcef3a2b1ce4266bac1d17`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution

## Description
1 cause.

Cause 1 of 1: execution data is not excluded from the auto-generated child-execution cause when includeExecutionData=false. Failing check id: stepfunctions.log-sfn-sync-child-failure-cause-redacts-input-but-keeps-failed-status

AWS: Smithy (com-amazonaws-sfn-awsstepfunctions) documents LoggingConfiguration.includeExecutionData as "Determines whether execution data is included in your log. When set to false, data is excluded." A state machine created (CreateStateMachine) with loggingConfiguration {level: ALL, includeExecutionData: false, destinations: [{cloudWatchLogsLogGroup: {logGroupArn: <group>:*}}]} therefore delivers its history records to CloudWatch Logs with every execution-data member stripped. For a Task state whose Resource is arn:aws:states:::states:startExecution.sync:2, the TaskFailed record (and the resulting ExecutionFailed record) carries details.error = "States.TaskFailed" and details.cause = a JSON document shaped like the child's DescribeExecution response. When execution data is excluded, the data-bearing members of that document — Input, InputDetails (and symmetrically Output, OutputDetails) — are absent, while the non-data members survive: ExecutionArn, StateMachineArn, Name, Status ("FAILED"), StartDate, StopDate, and the child's own Error and Cause (here the child's Fail state's Error/Cause). The identically configured twin with includeExecutionData=true does carry Input verbatim and InputDetails {"Included": true}; that is the only configuration in which those members appear. Member names and the status/error strings above are the fixed part of the record; the ARNs, names, dates and the Error/Cause text are values taken from the request and from the child execution's state.

Emulator: the record delivered to the includeExecutionData=false group keeps the execution data. The replayed TaskFailed cause was {'ExecutionArn': ..., 'StateMachineArn': ..., 'Name': ..., 'Status': 'FAILED', 'StartDate': ..., 'StopDate': ..., 'Input': '{"mode":"fail","marker":"<caller marker>"}', 'InputDetails': {'Included': True}, 'Error': '<child error>', 'Cause': '<child cause>', 'RedriveCount': 0, 'RedriveStatus': 'REDRIVABLE'} — i.e. the same document the includeExecutionData=true twin should produce. Status, Error and Cause are correct; Input and InputDetails must not be there at all, and the caller's input string (including the secret marker the check plants in it) is leaked verbatim into the log group that asked for data to be excluded.

Why: a client that sets includeExecutionData=false does so to keep execution payloads out of CloudWatch Logs — that is the only control Step Functions offers for it. Against this emulator the setting is inert for the .sync integration's generated cause, so payloads a caller deliberately excluded (credentials, PII, tokens carried in a child execution's input) are written into a log group whose access controls were chosen on the assumption that it contains no execution data. Downstream consumers that key off InputDetails.Included to decide whether data is present also read the wrong answer.

Fix: the execution-logging emitter in the sfn service — the component that renders a history event into the CloudWatch Logs record must apply the state machine's loggingConfiguration.includeExecutionData when building the record, and the .sync / startExecution.sync:2 task integration's generated failure cause must be built through that same redaction so Input/InputDetails (and Output/OutputDetails) are omitted when data is excluded, instead of being emitted unconditionally.

Traces: stepfunctions.log-sfn-sync-child-failure-cause-redacts-input-but-keeps-failed-status (the assertion that fires is `"Input" not in cause and "InputDetails" not in cause` on the redacted group's TaskFailed record).

## Evidence
Check: stepfunctions.log-sfn-sync-child-failure-cause-redacts-input-but-keeps-failed-status [mismatch]

AssertionError: redacted TaskFailed.cause must drop Input/InputDetails: {'ExecutionArn': 'arn:aws:states:us-west-2:000000000000:execution:sim2real-behav-sfnsync-child-<id>:<uuid>', 'StateMachineArn': 'arn:aws:states:us-west-2:000000000000:stateMachine:sim2real-behav-sfnsync-child-<id>', 'Name': '<uuid>', 'Status': 'FAILED', 'StartDate': <ms>, 'StopDate': <ms>, 'Input': '{"mode":"fail","marker":"sim2real-secret-red-<id>"}', 'InputDetails': {'Included': True}, 'Error': 'Sim2Real.ChildBoom', 'Cause': 'child intentionally failed', 'RedriveCount': 0, 'RedriveStatus': 'REDRIVABLE'}

Expected (includeExecutionData=false group), for both the TaskFailed and the ExecutionFailed record:
  details.error == "States.TaskFailed"
  json.loads(details.cause) has NO "Input" and NO "InputDetails" member
  json.loads(details.cause)["Status"] == "FAILED"
  json.loads(details.cause)["Error"] / ["Cause"] == the child's own Fail-state Error/Cause
  the caller's input marker appears nowhere in the whole delivered log

Actual: cause contains Input (the child's input verbatim, marker included) and InputDetails {"Included": true} — the includeExecutionData=true shape — while Status/Error/Cause are as expected.

The includeExecutionData=true twin in the same check is the control: it is supposed to carry Input verbatim and InputDetails {"Included": true}, so both configurations currently produce the same record.

## Steps to Reproduce
1. Create an IAM role trusted by states.amazonaws.com with the log-delivery actions (logs:CreateLogDelivery, logs:GetLogDelivery, logs:UpdateLogDelivery, logs:DeleteLogDelivery, logs:ListLogDeliveries, logs:PutResourcePolicy, logs:DescribeResourcePolicies, logs:DescribeLogGroups, logs:CreateLogStream, logs:PutLogEvents) and the .sync actions (states:StartExecution, states:DescribeExecution, states:StopExecution, events:PutTargets, events:PutRule, events:DescribeRule).
2. CreateStateMachine a STANDARD child whose definition routes $.mode == "fail" to a Fail state with Error "Sim2Real.ChildBoom" and Cause "child intentionally failed".
3. CreateLogGroup two /aws/vendedlogs/states/... groups.
4. CreateStateMachine two STANDARD parents, each with a Task state Resource arn:aws:states:::states:startExecution.sync:2 and Parameters {StateMachineArn: <child>, Input: {"mode.$": "$.mode", "marker.$": "$.marker"}}. Give parent A loggingConfiguration {level: ALL, includeExecutionData: false, destinations: [group A ':*' ARN]} and parent B the same with includeExecutionData: true.
5. StartExecution on each parent with input {"mode": "fail", "marker": "<a unique secret marker>"} and wait for DescribeExecution status FAILED.
6. FilterLogEvents each log group until the execution's history through ExecutionFailed is delivered, and JSON-parse each record.
7. In group A's TaskFailed and ExecutionFailed records, parse details.cause: observe it still contains "Input" (the marker verbatim) and "InputDetails": {"Included": true}. AWS omits both members there; only group B's records carry them.
