Issue-Source: trace-sweep-divergence
Issue-Trace: stepfunctions-test-state-mocked-map-selectors-and-tolerated-failures
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: stepfunctions-test-state-mocked-map-selectors-and-tolerated-failures test-state-jsonata-decode-url-malformed-escape-rejected test-state-jsonata-eval-unavailable-where-parse-evaluates test-state-map-items-pointer-selects-nested-reader-array
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: states|TestState|2xx->2xx|$.cause
Issue-Key: states|TestState|2xx->2xx|$.error
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 1e7265ddd0f386d45f8db20df1ed6eb7081a3f7e

# states TestState reports the wrong error and cause for a failed state evaluation

> _Note: this issue was identified against the code base at commit `1e7265ddd0f386d45f8db20df1ed6eb7081a3f7e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestState

## Description
Two net-new root causes in the `error`/`cause` pair TestState returns for a state whose evaluation FAILED. In both, the HTTP status (200) and TestState's envelope are right and only the failure identification diverges. Smithy: TestState output members `error` (SensitiveError, @length 0-256) and `cause` (SensitiveCause, @length 0-32768) carry the failure identification; their text is not modelled, so the expected wording is recorded behavior only, taken from the recorded responses.

Net-new: neither cause is carried by an open issue. The nearest open issues are 20261230T021320Z-states-teststate-fails-or-refuses-states-aws-evaluates.md (TestState FAILING or refusing where AWS returns SUCCEEDED - a different defect: here the state correctly fails, it is merely mis-identified), 20261231T165133Z-states-teststate-rewords-the-jsonata-field-compatibility-refusal.md (the InvalidDefinition QueryLanguage/field-compatibility refusal message) and 20270101T013008Z-stepfunctions-2-causes-the-intrinsic-function-invalid-arguments.md (the intrinsic arity cause tail in StartExecution). None of them covers the Map tolerated-failure error code or the JSONata $decodeUrlComponent error code.

Cause 1 of 2: an inline Map state whose item evaluation fails is reported as States.ExceedToleratedFailureThreshold instead of the failing item's own error.
AWS: when a Map state is tested with mocked item results and an item's evaluation fails while the state's tolerated-failure settings (ToleratedFailureCount / ToleratedFailurePercentage, default 0) are NOT exceeded by that run, TestState returns the FAILED status with the item's own failure identification propagated verbatim - `error` is the error name the failing item raised and `cause` is that item's cause string, both passed through unchanged from the item result. States.ExceedToleratedFailureThreshold with the fixed cause `The specified tolerated failure threshold was exceeded` is AWS's answer only when the count/percentage of failed items actually crosses the configured threshold; it is never substituted for the item error otherwise. recorded behavior only - TestState's error/cause text is not in the Smithy model; the recorded response carries the item-raised error name and the item-raised cause (in the recording, error `Item.Bad` with cause `i` - those two strings are values taken from the mocked item result, not fixed text).
Emulator: replaces them with error `States.ExceedToleratedFailureThreshold` and cause `The specified tolerated failure threshold was exceeded` (that whole sentence is fixed text in the emulator's answer). Hypothesis: the Map handler treats ANY failed item as crossing the threshold, so the threshold error is raised before/instead of propagating the item's error, and the item's error and cause are discarded.
Why: `error` is the value Catch/Retry ErrorEquals and any client branching match on, and for a Map the item error is the only place the underlying failure name and cause survive. A caller that catches the specific item error (or that distinguishes "one item failed" from "the failure budget was blown") sees the wrong error name, loses the item's cause entirely, and cannot reproduce the real-service triage path; a test of the tolerated-failure feature itself also passes vacuously because the threshold error is emitted unconditionally.
Fix: the Map state's item-result aggregation in the TestState/state-interpreter path - propagate the failing item's error/cause and raise States.ExceedToleratedFailureThreshold only when the configured ToleratedFailureCount/ToleratedFailurePercentage is actually exceeded.
Traces: stepfunctions-test-state-mocked-map-selectors-and-tolerated-failures#task#7.

Cause 2 of 2: a JSONata $decodeUrlComponent() call on a malformed-escape string reports the signature-mismatch error T0410 instead of the malformed-URL error D3140.
AWS: when a JSONata expression in a state field calls $decodeUrlComponent() with a string containing a malformed percent-escape, evaluation fails with the JSONata runtime error D3140. TestState returns FAILED with the cause framed as `The JSONata expression '<expression as written>' specified for the field '<Field/Member>' threw an error during evaluation. D3140: Malformed URL passed to $decodeUrlComponent(): "<the offending argument value>"` - the frame sentence, the code `D3140` and `Malformed URL passed to $decodeUrlComponent():` are fixed text; the expression, the field path and the quoted argument are taken from the request's definition and input. T0410 (argument does not match function signature) is the JSONata error for a WRONG-TYPED argument and is not AWS's answer for a well-typed string that is not a valid escape sequence. recorded behavior only - the cause text is not modelled; the recorded response shows the D3140 sentence.
Emulator: keeps the frame sentence but substitutes `T0410: Argument 1 of function "decodeUrlComponent" does not match function signature`, dropping both the D3140 code and the offending value. Hypothesis: the emulator's $decodeUrlComponent binding validates/decodes via a helper that reports any decode failure as a signature mismatch rather than raising the malformed-URL runtime error.
Why: the JSONata error code in the cause is the machine-readable diagnosis. A client (or a human) distinguishing a bad argument TYPE from a malformed URL VALUE reads the wrong failure class, and because the quoted offending value is dropped there is nothing left in the cause identifying which input string was rejected.
Fix: the JSONata function binding for $decodeUrlComponent in the expression evaluator - raise the D3140 malformed-URL error with the offending argument quoted, instead of the generic signature-mismatch error.
Traces: test-state-jsonata-decode-url-malformed-escape-rejected#task#2, test-state-jsonata-eval-unavailable-where-parse-evaluates#task#2, test-state-map-items-pointer-selects-nested-reader-array#task#2.

## Evidence
Cause 1 - fixture stepfunctions-test-state-mocked-map-selectors-and-tolerated-failures, step task#7 (HTTP 200 both sides, TestState):
  $.error: expected 'Item.Bad' (the error name raised by the mocked item), got 'States.ExceedToleratedFailureThreshold'
  $.cause: expected 'i' (the cause string carried by the mocked item), got 'The specified tolerated failure threshold was exceeded'
Everything else in the response matched, so the state is failed on both sides - only the identification of the failure diverges.

Cause 2 - fixture test-state-jsonata-decode-url-malformed-escape-rejected, step task#2 (HTTP 200 both sides, TestState); same cluster also hit by test-state-jsonata-eval-unavailable-where-parse-evaluates#task#2 and test-state-map-items-pointer-selects-nested-reader-array#task#2:
  $.cause: expected "The JSONata expression '$decodeUrlComponent($states.input.component)' specified for the field 'Output/component' threw an error during evaluation. D3140: Malformed URL passed to $decodeUrlComponent(): \"discount-100%\""
            got      "The JSONata expression '$decodeUrlComponent($states.input.component)' specified for the field 'Output/component' threw an error during evaluation. T0410: Argument 1 of function \"decodeUrlComponent\" does not match function signature"
Fixed text: the framing sentence, `D3140: Malformed URL passed to $decodeUrlComponent():`. Variable parts taken from the request: the expression text, the field path ('Output/component') and the quoted argument value ('discount-100%') - the recording's particular expression and value fill the template, they are not themselves the requirement.

Replay summary for this run: 2579 steps, 83 mismatched, score 96.8%; these are the only two divergence clusters not already owned by an open issue.

## Steps to Reproduce
Cause 1:
1. Call TestState with inspectionLevel TRACE on a Map state (inline mode) whose items are supplied by a mock, where one mocked item result is a failure carrying its own error name and cause, and whose tolerated-failure settings are not exceeded by that run.
2. Read the response: status is FAILED on both sides, but `error` comes back as 'States.ExceedToleratedFailureThreshold' with cause 'The specified tolerated failure threshold was exceeded' instead of the item's own error name and cause.
3. Replay fixture stepfunctions-test-state-mocked-map-selectors-and-tolerated-failures step task#7 to see the mismatch.

Cause 2:
1. Call TestState on a state whose QueryLanguage is JSONata with an Output member bound to $decodeUrlComponent($states.input.component), and pass an input whose `component` contains a malformed percent-escape (a '%' not followed by two hex digits).
2. Read `cause`: the emulator reports 'T0410: Argument 1 of function "decodeUrlComponent" does not match function signature' where AWS reports 'D3140: Malformed URL passed to $decodeUrlComponent(): "<value>"'.
3. Replay fixture test-state-jsonata-decode-url-malformed-escape-rejected step task#2 (also test-state-jsonata-eval-unavailable-where-parse-evaluates#task#2, test-state-map-items-pointer-selects-nested-reader-array#task#2).
