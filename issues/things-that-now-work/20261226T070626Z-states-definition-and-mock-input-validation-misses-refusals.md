Issue-Source: trace-sweep-divergence
Issue-Trace: stepfunctions-validate-definition-field-value-diagnostics
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: stepfunctions-validate-definition-field-value-diagnostics stepfunctions-validate-definition-structural-field-diagnostics test-state-map-item-batcher-refusals
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: states|ValidateStateMachineDefinition|2xx->2xx|$.diagnostics[*]
Issue-Key: states|ValidateStateMachineDefinition|2xx->2xx|$.result
Issue-Key: states|ValidateStateMachineDefinition|2xx->2xx|$.diagnostics[*].message
Issue-Key: states|TestState|4xx->2xx|$.__type
Issue-Key: states|TestState|4xx->2xx|$.message
Issue-Key: states|TestState|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 1eeb3cc0acd9fe34c56bca4907ce1dbab0204a6d

# states: definition and mock-input validation misses refusals and rewords diagnostics

> _Note: this issue was identified against the code base at commit `1eeb3cc0acd9fe34c56bca4907ce1dbab0204a6d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ValidateStateMachineDefinition

## Description
The emulator's validation of state-machine definitions and of TestState mock input is incomplete: definitions AWS rejects are reported clean, and a TestState request AWS refuses is answered 200. Where a diagnostic IS produced, its message is reworded. 3 causes, all on service `states`.

Cause 1 of 3 — ValidateStateMachineDefinition reports `result: OK` with no diagnostics for definitions AWS fails (fixture stepfunctions-validate-definition-field-value-diagnostics, step task#8; cluster affected_count 7, also covering that fixture's task#10 and task#12 and stepfunctions-validate-definition-structural-field-diagnostics task#2/task#6/task#8/task#9).
AWS: Smithy: ValidateStateMachineDefinitionOutput requires `result` (enum ValidateStateMachineDefinitionResultCode = OK | FAIL) and `diagnostics` (ValidateStateMachineDefinitionDiagnosticList). Each diagnostic requires `severity` (ERROR | WARNING), `code` and `message`, with optional `location` documented as `/States/<StateName>/<FieldName>`; the shape doc lists `SCHEMA_VALIDATION_FAILED` — "Schema validation reported errors" — among the ERROR codes, and ERROR severity means "you cannot create or update a state machine with this definition". A definition whose field value is structurally illegal for its field kind therefore yields HTTP 200 with `result` = `FAIL` and at least one ERROR diagnostic. Fixed parts of the recorded diagnostic: `severity` = `ERROR`, `code` = `SCHEMA_VALIDATION_FAILED`, message prefix `Value is not a Reference Path: ` plus the reason for the rejection; variable parts: the `location` path, which names the offending state and field from the submitted definition, and the illegal token quoted in the message, taken from the definition's field value.
Emulator: HTTP 200 with `result` = `OK` and `diagnostics` empty — `$.diagnostics[0]` missing where the recording has the SCHEMA_VALIDATION_FAILED/ERROR entry.
Why: this is a validation API whose entire purpose is to pre-flight a definition. A client that calls it in CI and gates on `result` is told a definition is valid and then has CreateStateMachine reject it, so the emulator cannot be used to exercise the gate at all. The model explicitly tells clients to rely on `result`, which is the field that is wrong here.
Fix: the ValidateStateMachineDefinition handler's definition validator — the field-value and structural-field checks that emit SCHEMA_VALIDATION_FAILED diagnostics, plus the result-code roll-up (any ERROR diagnostic forces FAIL).
Traces: stepfunctions-validate-definition-field-value-diagnostics#task#8, #task#10, #task#12; stepfunctions-validate-definition-structural-field-diagnostics#task#2, #task#6, #task#8, #task#9.

Cause 2 of 3 — the query-language/field-compatibility diagnostic message is reworded (fixture stepfunctions-validate-definition-field-value-diagnostics, step task#2).
AWS: recorded behavior only for the exact text (the model documents codes, not message strings). Recorded 200 response diagnostic message: `The QueryLanguage is set to 'JSONPath', but field 'Output' is only supported for the 'JSONata' QueryLanguage`. Fixed text: `The QueryLanguage is set to '` ... `', but field '` ... `' is only supported for the '` ... `' QueryLanguage`; variable parts: the QueryLanguage in effect for the state (from the definition), the offending field name, and the QueryLanguage that field requires. The emulator must state both languages and the field, not just the field.
Emulator: HTTP 400/200 status matches (200 both sides) but the message is `Field 'Output' is not supported` — it drops the QueryLanguage context entirely and keeps only the field name.
Why: a developer reading the emulator's diagnostic cannot tell WHY the field was rejected — the field is supported, just not under the state's QueryLanguage — so the actionable half of AWS's message is gone, and any assertion or log scrape on the AWS text fails.
Fix: the ValidateStateMachineDefinition diagnostic-message construction for the JSONata/JSONPath field-compatibility check.
Traces: stepfunctions-validate-definition-field-value-diagnostics#task#2.

Cause 3 of 3 — TestState accepts a mock whose result array size does not match the input array instead of refusing it (fixture test-state-map-item-batcher-refusals, step task#3).
AWS: Smithy: TestState declares `ValidationException` (@httpError 400, "The input does not satisfy the constraints specified by an Amazon Web Services service") among its errors; recorded behavior supplies the wording. Recorded response: HTTP 400 with `__type` = `com.amazonaws.swf.service.v2.model#ValidationException` and message `Input array does not equal the mocked result array's size` — the whole sentence is fixed text with no variable parts. The rule: when a Map state is tested with a mocked result, the mocked result array's length must equal the state's input array length.
Emulator: HTTP 200 with a success body — no `__type`, no `message`, the mismatched mock is simply honoured.
Why: a client using TestState to validate its Map mocks gets a green result for a mock that AWS refuses, so a malformed test harness looks correct on the emulator and fails against AWS; it also never sees the 400/ValidationException pair its error handling is written against.
Fix: the TestState input validation for MockInput (the input-array vs mocked-result-array size check) and the ValidationException serializer on that path.
Traces: test-state-map-item-batcher-refusals#task#3.

Not covered by any open issue. The open issue 20261218T052731Z-states-step-functions-jsonpath-and-intrinsic-evaluation-wrong-in owns other steps of the test-state-map-item-batcher-refusals fixture (task#2, the *Path runtime typing), but its replay keys do not cover task#3's missing 400 ValidationException, and it says nothing about ValidateStateMachineDefinition.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 1485 steps total, 1466 passed, 19 mismatched, score 98.7%).

Cause 1 — ValidateStateMachineDefinition, stepfunctions-validate-definition-field-value-diagnostics#task#8: status 200 expected and actual; `$.result` value_mismatch (expected 'FAIL', got 'OK'); `$.diagnostics[0]` missing (expected {'code': 'SCHEMA_VALIDATION_FAILED', 'location': '/States/S/ResultPath', 'message': "Value is not a Reference Path: Illegal '..'", 'severity': 'ERROR'}, got None). divergence_key service=states|ValidateStateMachineDefinition|status=200->200|keys=$.diagnostics[0],$.result; affected_count 7 — also stepfunctions-validate-definition-field-value-diagnostics#task#10 and #task#12, and stepfunctions-validate-definition-structural-field-diagnostics #task#2, #task#6, #task#8, #task#9.

Cause 2 — ValidateStateMachineDefinition, stepfunctions-validate-definition-field-value-diagnostics#task#2: status 200 expected and actual; `$.diagnostics[0].message` value_mismatch — expected "The QueryLanguage is set to 'JSONPath', but field 'Output' is only supported for the 'JSONata' QueryLanguage", got "Field 'Output' is not supported".

Cause 3 — TestState, test-state-map-item-batcher-refusals#task#3: status expected 400, got 200; `$.__type` missing (expected 'com.amazonaws.swf.service.v2.model#ValidationException'); `$.message` missing (expected "Input array does not equal the mocked result array's size").

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay stepfunctions-validate-definition-field-value-diagnostics steps task#8, task#10, task#12 and stepfunctions-validate-definition-structural-field-diagnostics steps task#2, task#6, task#8, task#9 — ValidateStateMachineDefinition on definitions with illegal field values / structural field errors; check `result` and `diagnostics`.
3. Cause 2: replay stepfunctions-validate-definition-field-value-diagnostics step task#2 — validate a definition using a JSONata-only field under QueryLanguage JSONPath and compare `diagnostics[0].message`.
4. Cause 3: replay test-state-map-item-batcher-refusals step task#3 — TestState on a Map state with a mock whose result array length differs from the input array length; expect HTTP 400 ValidationException, observe 200.
