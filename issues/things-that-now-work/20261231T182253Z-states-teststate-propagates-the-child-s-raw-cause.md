Issue-Source: trace-sweep-divergence
Issue-Trace: stepfunctions-test-state-mocked-inline-map-and-parallel-states
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: stepfunctions-test-state-mocked-inline-map-and-parallel-states test-state-jsonata-decode-url-malformed-escape-rejected test-state-jsonata-eval-unavailable-where-parse-evaluates test-state-map-items-pointer-selects-nested-reader-array
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: states|TestState|2xx->2xx|$.cause
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: f81b2ce27480afa584cb4016227de5694a921ff8

# states TestState propagates the child's raw cause instead of the Map/Parallel tolerated-failure-threshold cause

> _Note: this issue was identified against the code base at commit `f81b2ce27480afa584cb4016227de5694a921ff8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestState

## Description
TestState on a mocked inline Map (or Parallel) state whose child iteration/branch fails reports the FAILED state's `cause` as the child's own raw cause text, where AWS reports the containing Map/Parallel state's own aggregate failure cause. The HTTP status (200) and `status` (FAILED) agree; only the `cause` member diverges, so a caller inspecting why the composite state failed is handed the leaf's text and never sees that the state failed because its failure tolerance was exhausted.

Cause 1 of 1: a mocked inline Map/Parallel state whose child fails.

AWS: HTTP 200 with `status` = `FAILED` and `cause` = the Map/Parallel state's own aggregate cause for an exhausted failure tolerance, 'The specified tolerated failure threshold was exceeded'. That whole sentence is FIXED text for this failure class — it carries no value taken from the request or from state (no index, no child name, no count is substituted into it). Smithy (services/service-com-amazonaws-sfn-awsstepfunctions): TestState output member `cause` targets SensitiveCause @length(0, 32768), alongside `error` and `status` (enum TestExecutionStatus); the model does not word the sentence, so the wording is recorded behavior only, taken from the recorded 200 response. Hypothesis: the emulator never aggregates child failures at the Map/Parallel boundary, so there is no place for the threshold cause to be produced.

Emulator: HTTP 200 with `status` = `FAILED` but `cause` set to the failing child's own cause text verbatim (the recorded run shows the child's cause surfacing unchanged in the composite state's `cause`), i.e. the leaf cause is passed straight through instead of being replaced by the containing state's aggregate cause.

Why: a client using TestState to pre-flight a Map or Parallel state cannot tell a tolerated-failure-threshold breach from an ordinary single-child failure. Code that branches on the composite state's cause — a Catch handler written against the Map's aggregate cause, or an operator reading the inspection output — matches nothing, because the string it expects for this failure class is never emitted; it instead sees whatever text the mocked child happened to carry, which differs per definition.

Fix: the TestState handler's inline Map/Parallel evaluation — the point where child iteration/branch results are folded back into the composite state's result. It must derive the composite state's `error`/`cause` from the tolerated-failure accounting rather than copying the first failing child's cause into the TestState output.

Traces: stepfunctions-test-state-mocked-inline-map-and-parallel-states#task#5; the same cluster also covers test-state-jsonata-decode-url-malformed-escape-rejected#task#2, test-state-jsonata-eval-unavailable-where-parse-evaluates#task#2 and test-state-map-items-pointer-selects-nested-reader-array#task#2.

This cause is NOT carried by the open issues 20261230T021320Z-states-teststate-fails-or-refuses-states-aws-evaluates.md (TestState reporting FAILED/400 for states AWS evaluates to SUCCEEDED, and dropped inspectionData members) or 20261231T165133Z-states-teststate-rewords-the-jsonata-field-compatibility-refusal.md (the JSONata field-compatibility refusal wording and negative zero): here the FAILED verdict itself is correct and only the composite state's `cause` text is wrong.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, bootstrap_signal=false, 2579 steps total, 2491 passed, 88 mismatched, 20 divergence clusters. This cluster: service=states, operation=TestState, verdict=mismatch, expected_status=200, actual_status=200, stub_path empty, owned_by empty (all 19 other clusters are owned by open issues and were skipped).

divergence_key: service=states|TestState|status=200->200|keys=$.cause

Representative — stepfunctions-test-state-mocked-inline-map-and-parallel-states#task#5 (200 -> 200):
  $.cause: value_mismatch (expected 'The specified tolerated failure threshold was exceeded', got 'boom')

Expected $.cause is the Map/Parallel aggregate failure sentence; actual $.cause is the mocked child's own cause text ('boom' in this recording — that token is this fixture's mock payload, not part of any requirement).

Affected steps in the same cluster (affected_count=4):
  - stepfunctions-test-state-mocked-inline-map-and-parallel-states#task#5
  - test-state-jsonata-decode-url-malformed-escape-rejected#task#2
  - test-state-jsonata-eval-unavailable-where-parse-evaluates#task#2
  - test-state-map-items-pointer-selects-nested-reader-array#task#2

Smithy (services/service-com-amazonaws-sfn-awsstepfunctions/smithy-model/com-amazonaws-sfn-awsstepfunctions.json): TestState output = output, error, cause (SensitiveCause, @length 0..32768), inspectionData, nextState, status (TestExecutionStatus); errors = InvalidArn, InvalidDefinition, InvalidExecutionInput, ValidationException. The model does not word the cause sentence — its text is taken from the recorded AWS response.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from the checkout.
2. Run replay_wire_corpus against trace set simparity-wire-aws-v1.
3. Replay fixture stepfunctions-test-state-mocked-inline-map-and-parallel-states, step task#5: a TestState call on an inline Map/Parallel state with a mocked child result that fails.
4. Compare the response's $.cause against the recorded AWS response: AWS returns 200 with $.status = FAILED and $.cause = 'The specified tolerated failure threshold was exceeded'; the emulator returns 200 with $.status = FAILED but $.cause set to the failing child's own cause text.
5. Confirm the same divergence on test-state-jsonata-decode-url-malformed-escape-rejected#task#2, test-state-jsonata-eval-unavailable-where-parse-evaluates#task#2 and test-state-map-items-pointer-selects-nested-reader-array#task#2.
