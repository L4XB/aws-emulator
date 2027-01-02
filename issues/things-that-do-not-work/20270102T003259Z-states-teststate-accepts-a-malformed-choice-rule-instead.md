Issue-Source: trace-sweep-divergence
Issue-Trace: stepfunctions-test-state-choice-rule-edges-and-malformed-rules
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: stepfunctions-test-state-choice-rule-edges-and-malformed-rules stepfunctions-test-state-error-and-cause-paths-and-unknown-intrinsics stepfunctions-test-state-intrinsic-function-edge-results stepfunctions-test-state-jsonata-variables-context-and-language-mixing stepfunctions-test-state-pass-intrinsic-functions-and-failures
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: states|TestState|4xx->2xx|$.__type
Issue-Key: states|TestState|4xx->2xx|$.message
Issue-Key: states|TestState|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 7caacc5e884da799033ce0f6fad68837c7483583

# states TestState accepts a malformed Choice rule instead of refusing InvalidDefinition

> _Note: this issue was identified against the code base at commit `7caacc5e884da799033ce0f6fad68837c7483583`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestState

## Description
1 cause.

Cause 1 of 1: TestState does not schema-validate a Choice state's rule objects, so a definition whose Choices[n] rule carries more than one (or none) of the mutually exclusive comparator fields is evaluated and answered 200 instead of being refused.

AWS: TestState validates the supplied `definition` against the Amazon States Language schema BEFORE evaluating the state, and a Choice rule object that does not carry exactly one of the mutually exclusive fields [And, Or, Not, Variable, Condition] is a schema violation. The call is refused with HTTP 400 and the modelled error InvalidDefinition (Smithy: TestState errors include InvalidDefinition, errorKind client, httpError 400, member `message`; awsJson serialises it as __type 'com.amazonaws.swf.service.v2.model#InvalidDefinition'). The message is the InvalidDefinition template for a schema violation: the fixed text `Invalid State Machine Definition: '` + `SCHEMA_VALIDATION_FAILED: ` + the violation sentence `The object must have only one of the following fields, [And, Or, Not, Variable, Condition] at ` + the JSON pointer to the offending rule + `'`. Fixed text: "Invalid State Machine Definition: '", "SCHEMA_VALIDATION_FAILED: ", "The object must have only one of the following fields, [And, Or, Not, Variable, Condition] at ". Variable parts taken from the request: the state name and rule index in the pointer (in the recorded step, /States/StateName/Choices[0] — StateName and the index 0 come from the submitted definition, they are not part of the template).

Emulator: returns HTTP 200 with a TestState result (no __type, no message at all) — it evaluates the Choice state as though the rule were well formed, so the entire refusal is absent. Replay: `status: expected 400, got 200`; `$.__type: missing`; `$.message: missing`.

Why: a client that submits a malformed Choice rule gets a successful test result from the emulator and therefore believes the definition is valid. On AWS the same definition is rejected at TestState, and also at CreateStateMachine, so the workflow cannot be deployed. Callers that use TestState as their pre-deploy definition check (its documented purpose) lose the only signal the API gives them, and SDK error handling for InvalidDefinition is never exercised. The cluster spans 7 recorded steps in 6 fixtures, so this is the general Choice-rule path and not one definition.

Fix: the TestState handler's definition-validation stage for the states service — the Amazon States Language schema check that runs before state evaluation must reject a Choice rule whose comparator-field count is not exactly one and raise InvalidDefinition with the SCHEMA_VALIDATION_FAILED wording above, rather than falling through to the Choice evaluator. The same schema rule is missing from the shared validator used by ValidateStateMachineDefinition (filed separately as the states ValidateStateMachineDefinition diagnostics bundle in this sweep).

Related but NOT covering this: open issue 20261230T021320Z-states-teststate-fails-or-refuses-states-aws-evaluates.md covers the opposite direction (TestState refusing/failing states AWS evaluates successfully); this cause is TestState succeeding where AWS refuses, and the replay reports it as unowned.

Traces: stepfunctions-test-state-choice-rule-edges-and-malformed-rules#task#9 (representative), plus stepfunctions-test-state-error-and-cause-paths-and-unknown-intrinsics#task#5, #task#6, #task#7, stepfunctions-test-state-intrinsic-function-edge-results#task#12, stepfunctions-test-state-jsonata-variables-context-and-language-mixing#task#5, stepfunctions-test-state-pass-intrinsic-functions-and-failures#task#20.

## Evidence
Fixture stepfunctions-test-state-choice-rule-edges-and-malformed-rules, step task#9 (TestState):

Expected (recorded AWS response): HTTP 400
  $.__type  = "com.amazonaws.swf.service.v2.model#InvalidDefinition"
  $.message = "Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: The object must have only one of the following fields, [And, Or, Not, Variable, Condition] at /States/StateName/Choices[0]'"

Actual (emulator): HTTP 200
  $.__type  = absent
  $.message = absent
  (a normal TestState result body is returned instead)

Replay detail verbatim: "status: expected 400, got 200 / $.__type: missing (expected 'com.amazonaws.swf.service.v2.model#InvalidDefinition', got None) / $.message: missing (expected \"Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: The object must have only one of the following fields, [And, Or, Not, Variable, Condition] at /States/StateName/Choices[0]'\", got None)"

Cluster size: 7 affected steps, verdict mismatch, stub_path empty, owned_by empty.
Smithy: TestState errors = [InvalidArn, InvalidDefinition, InvalidExecutionInput, ValidationException]; InvalidDefinition = client error, httpError 400, doc "The provided Amazon States Language definition is not valid."

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Fixture stepfunctions-test-state-choice-rule-edges-and-malformed-rules, step task#9: POST the TestState awsJson target with a `definition` containing a Choice state whose Choices[0] rule object carries more than one of [And, Or, Not, Variable, Condition] (or none of them).
3. Observe the emulator answers 200 with an evaluated TestState result.
4. Expected: HTTP 400, __type com.amazonaws.swf.service.v2.model#InvalidDefinition, message "Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: The object must have only one of the following fields, [And, Or, Not, Variable, Condition] at /States/<StateName>/Choices[<n>]'" with the state name and rule index taken from the submitted definition.
5. Re-replay the six other fixtures listed under trace_ids to confirm the whole cluster.
