Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.choice-variable-path-invalid-reference-rejected
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.choice-variable-path-invalid-reference-rejected|run#3|AssertionError|assert bad_desc.get("error") == _RUNTIME_ERROR, (
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: d3251b204528a79a81e841422617c5072214cb61

# stepfunctions: a Choice Variable path that cannot be applied to the input fails the execution with States.ReferencePathConflict and an emulator-authored cause instead of States.Runtime with AWS's "Invalid path ..." cause

> _Note: this issue was identified against the code base at commit `d3251b204528a79a81e841422617c5072214cb61`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeExecution

## Description
Cause 1 of 1: A Choice state whose `Variable` reference path cannot be resolved against the effective input — indexing a scalar (`$.condition[0]` over `"a-scalar-string"`), or indexing past the end of an array (`$.items[5]` over a 2-element array) — is reported by the emulator with the wrong error name and a non-AWS cause.

AWS: Step Functions fails the execution of such a Choice state. DescribeExecution returns status=FAILED, `error` = `States.Runtime`, and `cause` = `An error occurred while executing the state '<StateName>' (entered at the event id #<EventId>). Invalid path '<VariablePath>': The choice state's condition path references an invalid value.` The fixed text of that message is `An error occurred while executing the state '`, `' (entered at the event id #`, `). Invalid path '`, and `': The choice state's condition path references an invalid value.`; the variable parts are the Choice state's name, the `id` of that state's StateEntered event in the execution history, and the Choice rule's `Variable` path string — all taken from the definition and the execution's own history, never from any single run's literal values. The failed execution carries no `output`, and only the Choice state is entered (neither the matching `Next` target nor `Default`). Smithy (service-com-amazonaws-sfn-awsstepfunctions): DescribeExecutionOutput.error -> SensitiveError (@length max 256), DescribeExecutionOutput.cause -> SensitiveCause (@length max 32768); the error/cause *values* for a failed Choice are recorded behavior only — the model does not enumerate States.* names.

Emulator: for the same machine and input the execution does fail, but DescribeExecution reports `error` = `States.ReferencePathConflict` with `cause` = `Unable to apply step "0" to input "a-scalar-string"` — i.e. an error name AWS does not use for an unresolvable Choice condition path, and an emulator-authored cause that neither names the Choice state, nor its StateEntered event id, nor the `Variable` path. The replay asserted on the error name first, so the cause text and the entered-state assertions behind it are also unverified. The same check's first case (a `Variable` absent under an `InputPath` that rebases it) passes, so the divergence is specific to a path whose *step* cannot be applied to the value it lands on (index into a scalar, index beyond an array's end), not to a merely absent member.

Why: a client that catches or branches on `States.Runtime` — a `Catch`/`Retry` with `ErrorEquals: ["States.Runtime"]`, or an operator dashboard keyed on DescribeExecution.error — sees an unknown error name and does not match, so the catcher is skipped and the failure is reported as an unclassified error. A client reading `cause` to find which state and which path broke gets a message with no state name, no event id and no path, so the failure cannot be localised in the definition at all.

Fix: the Choice state's condition-path resolution in the Step Functions interpreter — the reference-path evaluator must classify a step that cannot be applied to the value it addresses as a run-time path failure of the Choice state and surface it as `States.Runtime`, and the execution-failure cause builder for Choice must render AWS's `Invalid path '<path>': The choice state's condition path references an invalid value.` sentence prefixed with the state name and its StateEntered event id, rather than returning the evaluator's internal `States.ReferencePathConflict` / `Unable to apply step ...` text.

Related (does not cover this): fixed issue 20261107T233020Z-events-lambda-stepfunctions-a-choice-rule-on-a.md covered a Choice rule on a path *absent* from the input; that sub-case now passes. Open issue 20261217T075200Z-stepfunctions-9-causes-states-datalimitexceeded-is-not-catchable.md covers other States.Runtime cause wording but does not carry this check's replay key.

Traces: stepfunctions.choice-variable-path-invalid-reference-rejected.

## Evidence
Failing check: stepfunctions.choice-variable-path-invalid-reference-rejected

  File "check_stepfunctions_choice_variable_path_invalid_reference_rejected.py", line 212, in run
    assert bad_desc.get("error") == _RUNTIME_ERROR, (
  AssertionError: [indexing a scalar] expected error 'States.Runtime', got 'States.ReferencePathConflict' (cause='Unable to apply step "0" to input "a-scalar-string"')

Expected (AWS):
  DescribeExecution -> status = FAILED
                       error  = "States.Runtime"
                       cause  = "An error occurred while executing the state 'Route' (entered at the event id #<id of Route's StateEntered event>). Invalid path '$.condition[0]': The choice state's condition path references an invalid value."
                       output = absent
                       history entered states = ["Route"]

Actual (emulator):
  DescribeExecution -> status = FAILED
                       error  = "States.ReferencePathConflict"
                       cause  = "Unable to apply step \"0\" to input \"a-scalar-string\""

Diverging requirement values: the error code (`States.ReferencePathConflict` vs `States.Runtime`) and the cause message. In the expected cause, the fixed text is "An error occurred while executing the state '" / "' (entered at the event id #" / "). Invalid path '" / "': The choice state's condition path references an invalid value."; the variable parts are the Choice state name (from the definition), the StateEntered event id (from the execution history) and the Variable path (from the definition). The emulator's cause supplies none of these three.

Positive controls in the same check pass: the identical state machine fed a resolvable value succeeds, outputs "matched" and enters ["Route", "Matched"], so the divergence is attributable to the unresolvable condition path and not to the machine or the role.

## Steps to Reproduce
1. CreateRole with a states.amazonaws.com trust policy and use its ARN as the execution role.
2. CreateStateMachine (type STANDARD) with:
   {"StartAt":"Route","States":{"Route":{"Type":"Choice","Choices":[{"Variable":"$.condition[0]","StringEquals":"x","Next":"Matched"}],"Default":"Fallback"},"Matched":{"Type":"Pass","Result":"matched","End":true},"Fallback":{"Type":"Pass","Result":"fell-back","End":true}}}
3. Control: StartExecution with input {"condition":["x"]} and poll DescribeExecution -> SUCCEEDED, output "matched" (this passes today).
4. StartExecution with input {"condition":"a-scalar-string"} (the path indexes a scalar) and poll DescribeExecution until status != RUNNING.
5. Observe error = "States.ReferencePathConflict" and cause = 'Unable to apply step "0" to input "a-scalar-string"'; AWS returns error = "States.Runtime" and the "... Invalid path '$.condition[0]': The choice state's condition path references an invalid value." cause.
6. Repeat with Variable "$.items[5]" and input {"items":["a","b"]} (index past the end of an array) for the same divergence.
