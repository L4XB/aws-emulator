Issue-Source: trace-sweep-divergence
Issue-Trace: stepfunctions-validate-definition-codes-locations-and-truncation
Issue-Step: task#13
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: stepfunctions-validate-definition-codes-locations-and-truncation stepfunctions-validate-definition-distributed-map-and-machine-fields stepfunctions-validate-definition-missing-targets-and-parse-errors stepfunctions-validate-definition-transitions-reachability-and-severity stepfunctions-validate-definition-schema-diagnostics-per-state-type
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: states|ValidateStateMachineDefinition|2xx->2xx|$.diagnostics[*]
Issue-Key: states|ValidateStateMachineDefinition|2xx->2xx|$.result
Issue-Key: states|ValidateStateMachineDefinition|2xx->2xx|$.diagnostics[*].message
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 7caacc5e884da799033ce0f6fad68837c7483583

# states ValidateStateMachineDefinition returns the wrong verdict, wording and diagnostic set

> _Note: this issue was identified against the code base at commit `7caacc5e884da799033ce0f6fad68837c7483583`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ValidateStateMachineDefinition

## Description
4 causes, all in the states service's definition validator behind ValidateStateMachineDefinition.

Cause 1 of 4 — an invalid `.$` field value is not diagnosed at all, so `result` is OK where AWS says FAIL. Fixture stepfunctions-validate-definition-codes-locations-and-truncation, step task#13 (also stepfunctions-validate-definition-distributed-map-and-machine-fields#task#6).
AWS: a Parameters member whose name ends in `.$` must hold a valid JSONPath or a valid intrinsic function call; when it does not, the validator returns `result` = FAIL and an ERROR diagnostic with code SCHEMA_VALIDATION_FAILED, `location` the JSON pointer of the owning Parameters object, and the message whose fixed text is "The value for the field '" + <member name, from the request> + "' must be a valid JSONPath or a valid intrinsic function call" (Smithy: ValidateStateMachineDefinitionOutput.result is required, enum [OK, FAIL]; ValidateStateMachineDefinitionDiagnostic.severity/code/message are required, location optional and documented as "/States/<StateName>/<FieldName>"; code SCHEMA_VALIDATION_FAILED is documented as "Schema validation reported errors").
Emulator: answers 200 with `result` = OK and an empty diagnostics list — the `.$` value check is simply absent. Replay: `$.result: value_mismatch (expected 'FAIL', got 'OK')`, `$.diagnostics[0]: missing`.
Why: `result` is the one field the API documentation tells automation to rely on. A caller gating deployment on result == OK ships a definition that CreateStateMachine will reject with InvalidDefinition, and gets no location pointing at the offending field.
Fix: the ValidateStateMachineDefinition handler's schema-validation pass — add the `.$` member-value rule (JSONPath or intrinsic call) and emit the SCHEMA_VALIDATION_FAILED diagnostic, which also drives `result`.

Cause 2 of 4 — the invalid QueryLanguage diagnostic is reworded. Fixture stepfunctions-validate-definition-distributed-map-and-machine-fields, step task#11 (also stepfunctions-validate-definition-missing-targets-and-parse-errors#task#15, stepfunctions-validate-definition-transitions-reachability-and-severity#task#17 and #task#18).
AWS: when QueryLanguage names a value outside the modelled set, the diagnostic message is the fixed enumeration sentence "Value should be one of the following: [JSONPath, JSONata]" — entirely fixed text, with no part taken from the request; the offending value is NOT echoed.
Emulator: emits "'QueryLanguage' must be one of JSONPath, JSONata, and this definition names 'SQL'" — emulator-authored wording that names the field and echoes the submitted value (the 'SQL' in the recording is the request's value, not part of any template).
Why: the diagnostic message is a requirement of the error class; a client or console surfacing the validator's text shows wording AWS never produces, and anything matching on the documented sentence sees no match.
Fix: the ValidateStateMachineDefinition diagnostic message catalogue / serializer for the states service — restore the fixed enumeration sentence for an out-of-set enum value.

Cause 3 of 4 — a spurious MISSING_END_STATE diagnostic is appended. Fixture stepfunctions-validate-definition-missing-targets-and-parse-errors, step task#17 (also #task#18, stepfunctions-validate-definition-transitions-reachability-and-severity#task#4 and #task#6).
AWS: for these definitions the validator returns exactly one diagnostic — the one the emulator also reports and which matches — and no MISSING_END_STATE. MISSING_END_STATE is documented as "The workflow does not have a terminal state", and AWS does not raise it for a workflow that does reach a terminal state (End: true, or a Succeed/Fail state).
Emulator: appends a second ERROR diagnostic {code: MISSING_END_STATE, message: 'Workflow has no terminal state'}. Replay: `$.diagnostics[1]: extra (expected None, got {'severity': 'ERROR', 'code': 'MISSING_END_STATE', 'message': 'Workflow has no terminal state'})`.
Hypothesis: the emulator's terminal-state scan only recognises an explicit `End: true` (and/or gives up once another error is recorded), so a workflow terminating in a Succeed/Fail state — or one already failing another check — is wrongly reported as having no terminal state.
Why: callers that enumerate diagnostics to drive a fix see an error condition that does not exist and chase a terminal state the definition already has; the extra ERROR also misstates how many problems must be fixed.
Fix: the validator's reachability/terminal-state check in the ValidateStateMachineDefinition handler — recognise every terminal form AWS accepts and do not emit MISSING_END_STATE when one is present.

Cause 4 of 4 — the mutually-exclusive-heartbeat-field message lists the fields in the wrong order, and a Parameters-required diagnostic AWS does not return is added. Fixture stepfunctions-validate-definition-schema-diagnostics-per-state-type, step task#13.
AWS: the diagnostic for a Task state carrying both heartbeat fields is the fixed sentence "There should only be one of the following fields: [HeartbeatSecondsPath, HeartbeatSeconds]" — the bracketed list is fixed text in that order (the Path variant first), not a set the emulator may re-order. AWS returns that single diagnostic for this definition; it does not also require Parameters for the arn:aws:states:::lambda:invoke resource.
Emulator: words it "There should only be one of the following fields: [HeartbeatSeconds, HeartbeatSecondsPath]" (list reversed) and appends a second ERROR diagnostic {code: SCHEMA_VALIDATION_FAILED, location: '/States/A/Resource', message: 'Parameters field is required for resource ARN: arn:aws:states:::lambda:invoke'} that AWS does not produce (the state name A in the location comes from the submitted definition).
Why: the message text is a requirement, so the re-ordered list is a defect in its own right; and the invented Parameters requirement makes a definition AWS accepts on that point look broken, so a caller edits a definition that needs no edit.
Fix: the same diagnostic message catalogue (field-list order) plus the Task-state resource rules in the validator, which must not demand Parameters for the optimized lambda:invoke ARN.

Traces: see the fixture/step pairs named per cause; representative = stepfunctions-validate-definition-codes-locations-and-truncation#task#13.

## Evidence
All four from replay of trace set simparity-wire-aws-v1 (service=states, operation=ValidateStateMachineDefinition, verdict=mismatch, stub_path empty, owned_by empty).

Cause 1 — stepfunctions-validate-definition-codes-locations-and-truncation#task#13 (2 affected steps), HTTP 200 both sides:
  expected $.result = 'FAIL'; actual 'OK'
  expected $.diagnostics[0] = {'code': 'SCHEMA_VALIDATION_FAILED', 'location': '/States/P/Parameters', 'message': "The value for the field 'x.$' must be a valid JSONPath or a valid intrinsic function call", 'severity': 'ERROR'}; actual: absent

Cause 2 — stepfunctions-validate-definition-distributed-map-and-machine-fields#task#11 (4 affected steps), HTTP 200 both sides:
  expected $.diagnostics[0].message = 'Value should be one of the following: [JSONPath, JSONata]'
  actual   $.diagnostics[0].message = "'QueryLanguage' must be one of JSONPath, JSONata, and this definition names 'SQL'"

Cause 3 — stepfunctions-validate-definition-missing-targets-and-parse-errors#task#17 (4 affected steps), HTTP 200 both sides:
  $.diagnostics[1]: extra (expected None, got {'severity': 'ERROR', 'code': 'MISSING_END_STATE', 'message': 'Workflow has no terminal state'})

Cause 4 — stepfunctions-validate-definition-schema-diagnostics-per-state-type#task#13 (1 affected step), HTTP 200 both sides:
  $.diagnostics[0].message: expected 'There should only be one of the following fields: [HeartbeatSecondsPath, HeartbeatSeconds]', got 'There should only be one of the following fields: [HeartbeatSeconds, HeartbeatSecondsPath]'
  $.diagnostics[1]: extra (expected None, got {'severity': 'ERROR', 'code': 'SCHEMA_VALIDATION_FAILED', 'message': 'Parameters field is required for resource ARN: arn:aws:states:::lambda:invoke', 'location': '/States/A/Resource'})

Smithy (services/service-com-amazonaws-sfn-awsstepfunctions/smithy-model/com-amazonaws-sfn-awsstepfunctions.json): ValidateStateMachineDefinitionOutput.result required, enum ValidateStateMachineDefinitionResultCode = [OK, FAIL]; diagnostics required list; ValidateStateMachineDefinitionDiagnostic.severity/code/message required, location optional ("/States/<StateName>/<FieldName>"); documented error codes include SCHEMA_VALIDATION_FAILED and MISSING_END_STATE ("The workflow does not have a terminal state").

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Cause 1: replay stepfunctions-validate-definition-codes-locations-and-truncation#task#13 — POST ValidateStateMachineDefinition with a Parameters member named `<name>.$` whose value is neither a JSONPath nor an intrinsic call; emulator answers result=OK with no diagnostics, AWS answers result=FAIL with one SCHEMA_VALIDATION_FAILED diagnostic located at the Parameters object.
3. Cause 2: replay stepfunctions-validate-definition-distributed-map-and-machine-fields#task#11 — definition with a QueryLanguage value outside [JSONPath, JSONata]; compare diagnostics[0].message against 'Value should be one of the following: [JSONPath, JSONata]'.
4. Cause 3: replay stepfunctions-validate-definition-missing-targets-and-parse-errors#task#17 — count the diagnostics; the emulator returns a second MISSING_END_STATE/'Workflow has no terminal state' entry AWS does not return.
5. Cause 4: replay stepfunctions-validate-definition-schema-diagnostics-per-state-type#task#13 — a Task state carrying both HeartbeatSeconds and HeartbeatSecondsPath plus an arn:aws:states:::lambda:invoke Resource; check the bracketed field order in diagnostics[0].message and that no Parameters-required diagnostic is appended.
6. Re-replay every fixture/step listed in trace_ids to confirm all four causes are closed.
