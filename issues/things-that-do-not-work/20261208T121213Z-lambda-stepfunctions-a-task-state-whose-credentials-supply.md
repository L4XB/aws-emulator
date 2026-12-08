Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__stepfunctions.task-credentials-external-id-mismatch-and-too-short-rejected
Issue-Key: lambda__stepfunctions.task-credentials-external-id-mismatch-and-too-short-rejected|_run_past_assume_race#26|Timeout|return last
Issue-Commit: 8e5c6f7b43acb60e5aec6430a3a65b4d5056a6e6

# lambda__stepfunctions: a Task state whose Credentials supply a RoleArn never completes its lambda:invoke, so the ExternalId mismatch and too-short refusals are never produced (check hangs to the 60s cap)

> _Note: this issue was identified against the code base at commit `8e5c6f7b43acb60e5aec6430a3a65b4d5056a6e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSyncExecution

## Description
One root cause, grounded in one failing check.

Cause 1 of 1: an EXPRESS state machine whose single Task state carries a `Credentials` map (`RoleArn.$`) around `arn:aws:states:::lambda:invoke` never reaches a terminal graded outcome — the execution keeps answering the role-assumption refusal, so neither the success control nor either of the two documented refusals is ever observed.

AWS: recorded behavior only (Step Functions' state-machine semantics are not in the Smithy model; reference https://docs.aws.amazon.com/step-functions/latest/dg/tutorial-access-cross-acct-resources.html). Three outcomes are required of `StartSyncExecution` on such a machine:
  (a) a task role that the execution role is allowed to `sts:AssumeRole` and whose trust policy has no `sts:ExternalId` condition → `status == "SUCCEEDED"` with the function's reply under `output.Payload`;
  (b) a task role whose trust policy requires `StringEquals sts:ExternalId == <value>` the state machine never supplies → `status == "FAILED"`, `error == "States.TaskFailed"`, and `cause` exactly `The role <execution-role-arn> is not authorized to assume the task state's role, <task-role-arn>.` — fixed text "The role ", " is not authorized to assume the task state's role, " and the trailing ".", with the two role ARNs taken from the request and from the state machine's configuration; and NO `output` member;
  (c) `Credentials.ExternalId` of one character → refused before the assumption is attempted with `status == "FAILED"`, `error == "States.Runtime"` and `cause` exactly `An error occurred while executing the state '<StateName>' (entered at the event id #<id>). The Credentials '<the Credentials map as JSON>' could not be used to start the Task: ['ExternalId' must be between 2 and 1224 characters, containing only letters, numbers, plus (+), equals (=), comma (,), period (.), at (@), colon (:), forward slash (/), and hyphen (-)]` — the bracketed bound text and the surrounding sentence are fixed; the state name, the event id and the rendered Credentials map (its RoleArn and ExternalId) come from the definition and the request; and again NO `output`.

Emulator: none of the three is ever reached. The check ends `Error: Check timed out after 60.0s`. Hypothesis: the positive control (a) is retried by the check only while the response carries the trust-propagation wording — `not authorized to assume the task state's role` — or `UnrecognizedClientException`, up to 20 rounds at 3s apart, which is exactly the 60s consumed. That is, the Task-level `Credentials` role assumption never succeeds, so the control never turns SUCCEEDED and the two refusal wordings in (b) and (c) are never exercised. Everything the check does before that (IAM role creation with an IAM-ARN principal, CreateFunction, two CreateStateMachine calls, PutRolePolicy) returned, so the stall is at execution time, in the Task's credential override.

Why: the `Credentials` field — the only way to run a Task under a role other than the execution role (the cross-account access pattern) — is unusable. A caller gets neither the invoke's result nor a refusal: the execution never produces a terminal answer the caller can act on, and the two refusal causes AWS words precisely (a denied assumption vs a malformed Credentials map, which clients distinguish by `error` being States.TaskFailed vs States.Runtime) cannot be relied on at all.

Fix: Step Functions' Task-state `Credentials` handling — the role assumption performed before the `arn:aws:states:::lambda:invoke` integration call (including the `ExternalId`/`ExternalId.$` path and its 2–1224 character validation), and the two refusal causes it must emit.

Traces: lambda__stepfunctions.task-credentials-external-id-mismatch-and-too-short-rejected.

Open issue 20261102T111517Z-lambda-stepfunctions-a-one-state-lambda-invoke-machine.md reports that a one-state `lambda:invoke` machine never reaches SUCCEEDED and that its scenarios hang to the same 60s harness cap; it does not carry this check's replay key, and this check adds the `Credentials` override and the two refusal wordings it does not cover.

## Evidence
Expected (AWS), in order, from one EXPRESS machine with `"Credentials": {"RoleArn.$": "$.roleArn"}` on a `arn:aws:states:::lambda:invoke` Task:
  control → `status="SUCCEEDED"`, `json.loads(output)["Payload"]["ok"] is True`;
  mismatch → `status="FAILED"`, `error="States.TaskFailed"`, `cause="The role <exec-role-arn> is not authorized to assume the task state's role, <task-role-arn>."`, no `output`;
  too-short → `status="FAILED"`, `error="States.Runtime"`, `cause="An error occurred while executing the state 'Invoke' (entered at the event id #2). The Credentials '{\"ExternalId\":\"a\",\"RoleArn\":\"<task-role-arn>\"}' could not be used to start the Task: ['ExternalId' must be between 2 and 1224 characters, containing only letters, numbers, plus (+), equals (=), comma (,), period (.), at (@), colon (:), forward slash (/), and hyphen (-)]"`, no `output`.

Actual (emulator): `Error: Check timed out after 60.0s` — no terminal execution outcome at all. The 60s matches the control's bounded retry of StartSyncExecution (20 rounds x 3.0s) which only continues while the response's `cause` contains `not authorized to assume the task state's role` or `UnrecognizedClientException`, so the control execution kept being refused the assumption for the whole budget and the mismatch/too-short refusals were never graded. (Role ARNs, state-machine ARNs and execution names in the recording are per-run.)

## Steps to Reproduce
1. Create an execution role trusting `states.amazonaws.com`, and a python3.13 function (with its own lambda.amazonaws.com role) whose handler returns `{'ok': True}`.
2. Create an EXPRESS state machine with one Task: `Resource: arn:aws:states:::lambda:invoke`, `Credentials: {"RoleArn.$": "$.roleArn"}`, `Parameters: {FunctionName: <fn arn>, "Payload.$": "$"}`.
3. Create a task role trusting the execution role's ARN (no sts:ExternalId condition) and allowing `lambda:InvokeFunction` on the function; grant the execution role `sts:AssumeRole` on it.
4. Call StartSyncExecution with input `{"roleArn": <that task role arn>}` and observe the terminal status: the execution does not reach SUCCEEDED, it keeps answering FAILED with cause 'The role ... is not authorized to assume the task state's role, ...' indefinitely.
5. Repeat with a task role whose trust policy adds `Condition: {StringEquals: {"sts:ExternalId": <value>}}` to check outcome (b), and with a second machine using `"ExternalId.$": "$.extid"` and input `extid="a"` to check outcome (c).
6. Re-replay lambda__stepfunctions.task-credentials-external-id-mismatch-and-too-short-rejected.
