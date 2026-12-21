Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.map-items-path-on-array-input-fails-reference-path-conflict-rejected
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.map-items-path-on-array-input-fails-reference-path-conflict-rejected|run#16|AssertionError|assert seen_fail == want_fail, f"the uncaught run ended {seen_fail!r}, expected {want_fail!r}"
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 11e7c268cb64f37cad81608277edc88db9c70198

# stepfunctions: a Map ItemsPath naming a field of an array input fails with States.Runtime and a path-not-found cause instead of States.ReferencePathConflict

> _Note: this issue was identified against the code base at commit `11e7c268cb64f37cad81608277edc88db9c70198`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution

## Description
Cause 1 of 1: when an inline Map state's `ItemsPath` applies a field step to an effective input that is a JSON ARRAY (so the step cannot be applied at all), the emulator fails the execution with the wrong error name and a reworded cause.

AWS: recorded behavior only for the text; the model provides DescribeExecution output members `status`, `error` and `cause` (and ExecutionFailed's `executionFailedEventDetails.error`/`cause`). AWS ends the execution `FAILED` with error `States.ReferencePathConflict` and cause `Unable to apply step "<step>" to input <input>`, where the fixed text is `Unable to apply step "` ... `" to input ` and the variable parts are the reference-path step name taken from the definition's ItemsPath and the compact JSON rendering of the value that step was applied to, taken from the state's effective input. The failure happens before any iteration starts, and the error is NOT catchable: a Catch naming States.ReferencePathConflict on the same Map state does not divert the run, which still ends FAILED with the same error and cause and a history of exactly ExecutionStarted, MapStateEntered, ExecutionFailed.

Emulator: the execution ends FAILED but with error `States.Runtime` and cause `An error occurred while executing the state '<StateName>' (entered at the event id #<n>). Invalid path '<ItemsPath>' : No results for path: <bracket form of the path>` — i.e. it classifies the un-appliable reference path as a generic runtime path-resolution miss instead of a reference-path conflict, and emits a cause sentence AWS never produces for this rule. (In the replay: error 'States.Runtime', cause "An error occurred while executing the state 'Spread' (entered at the event id #2). Invalid path '$.items' : No results for path: $['items']"; the state name, event id and path are the request's values, the sentence form is the defect.)

Why: States.ReferencePathConflict and States.Runtime are different error names with different handling. A state machine whose Catch/Retry lists States.Runtime (or States.ALL together with a reliance on which error surfaced) behaves differently on the emulator than on AWS, and an operator or client that reads `error`/`cause` off DescribeExecution or the ExecutionFailed event to classify the fault — or that asserts on AWS's message — gets a name and sentence AWS does not emit for a Map ItemsPath that cannot be applied to its input.

Fix: the Map state's ItemsPath/reference-path evaluation in the execution engine (the classification of "cannot apply this step to this input" as States.ReferencePathConflict, with the `Unable to apply step "<step>" to input <input>` cause) and the corresponding ExecutionFailed detail rendering — not the generic JSONPath "no results for path" branch.

Related but not covering: open issue 20261218T052731Z-states-step-functions-jsonpath-and-intrinsic-evaluation-wrong-in concerns TestState Map inspection members and *Path type/range checking; it does not cover the ItemsPath-on-array reference-path conflict classification. The other open stepfunctions Map issues (20261220T002937Z, 20261220T233400Z) concern DISTRIBUTED Map readers and MapRun concurrency.

Traces: stepfunctions.map-items-path-on-array-input-fails-reference-path-conflict-rejected.

## Evidence
Failing check stepfunctions.map-items-path-on-array-input-fails-reference-path-conflict-rejected:

  AssertionError: the uncaught run ended {'status': 'FAILED', 'error': 'States.Runtime', 'cause': "An error occurred while executing the state 'Spread' (entered at the event id #2). Invalid path '$.items' : No results for path: $['items']", 'output': None}, expected {'status': 'FAILED', 'error': 'States.ReferencePathConflict', 'cause': 'Unable to apply step "items" to input ["A","A"]', 'output': None}

The control run of the SAME machine with an object input (`{"input": {"items": ["A", "A"]}}`) succeeds and outputs ["A","A"], so only the array-input path diverges. `status` (FAILED) and `output` (absent) match; `error` and `cause` diverge. The check's later assertions — the ExecutionFailed detail, the ExecutionStarted/MapStateEntered/ExecutionFailed history, and that a Catch naming States.ReferencePathConflict does not catch it — were not reached, so only the error/cause divergence is asserted here.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite check stepfunctions.map-items-path-on-array-input-fails-reference-path-conflict-rejected.
2. Manually: CreateStateMachine (STANDARD) with StartAt `Spread` and one state `{"Type":"Map","InputPath":"$.input","ItemsPath":"$.items","End":true,"ItemProcessor":{"ProcessorConfig":{"Mode":"INLINE"},"StartAt":"Echo","States":{"Echo":{"Type":"Pass","End":true}}}}`.
3. StartExecution with input `{"input": {"items": ["A","A"]}}` — the control run SUCCEEDS with output ["A","A"].
4. StartExecution with input `{"input": ["A","A"]}` so ItemsPath applies the step `items` to an array. DescribeExecution reports error `States.Runtime` and a path-not-found cause; AWS reports error `States.ReferencePathConflict` and cause `Unable to apply step "items" to input ["A","A"]`.
5. Repeat step 4 on a copy of the machine whose Map carries `Catch: [{"ErrorEquals":["States.ReferencePathConflict"],"ResultPath":null,"Next":"Caught"}]` — the run must still end FAILED with the same error/cause and a history of ExecutionStarted, MapStateEntered, ExecutionFailed.
