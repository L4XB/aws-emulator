Issue-Source: trace-sweep-divergence
Issue-Trace: appsync-evaluate-template-whitespace-and-line-separator-grammar
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appsync-evaluate-template-whitespace-and-line-separator-grammar evaluate-code-whitespace-context
Issue-Shape-Id: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Key: appsync|EvaluateMappingTemplate|2xx->4xx|$.evaluationResult
Issue-Key: appsync|EvaluateMappingTemplate|2xx->4xx|$.logs
Issue-Key: appsync|EvaluateMappingTemplate|2xx->4xx|$.outErrors
Issue-Key: appsync|EvaluateMappingTemplate|2xx->4xx|$.stash
Issue-Key: appsync|EvaluateMappingTemplate|2xx->4xx|status
Issue-Key: appsync|EvaluateMappingTemplate|2xx->4xx|$.error
Issue-Key: appsync|EvaluateCode|2xx->2xx|$.error.message
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Commit: cb2cb644624ce3019c8f7e040d04c430faaf701d

# AppSync EvaluateMappingTemplate and EvaluateCode mishandle valid templates and mock-context validation

> _Note: this issue was identified against the code base at commit `cb2cb644624ce3019c8f7e040d04c430faaf701d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
EvaluateMappingTemplate

## Description
The dataplane evaluation operations refuse requests AWS evaluates, and report context-validation failures with the wrong transport and the wrong message. 3 causes.

Cause 1 of 3: EvaluateMappingTemplate refuses a template/context AWS evaluates successfully (fixture appsync-evaluate-template-whitespace-and-line-separator-grammar, step task#6).
AWS: Smithy: EvaluateMappingTemplate.template is @length(2, 65536) @pattern "^[\\s\\S]*$" and .context is @length(2, 28000) @pattern "^[\\s\\S]*$" — both patterns admit every character including exotic whitespace and line separators, so a template whose only unusual feature is its whitespace/line-separator grammar is inside the modeled input space. AWS answers HTTP 200 with the evaluated output in $.evaluationResult, $.logs = [], $.stash = '{}' and $.outErrors = '[]' (the recording's evaluationResult value is the template's own output and is an example, not a requirement).
Emulator: answers HTTP 400; the response carries none of evaluationResult/logs/stash/outErrors.
Why: a client evaluating a legitimate VTL template is told its request is malformed, so template-development and CI flows fail against the emulator on input AWS accepts.
Fix: input validation / template evaluator of services/service-com-amazonaws-appsync-awsdeepdishcontrolplaneservice/src/ops/evaluate_mapping_template.rs — stop rejecting characters the ^[\s\S]*$ patterns admit, and return the full 200 shape (evaluationResult, logs, stash, outErrors).
Traces: appsync-evaluate-template-whitespace-and-line-separator-grammar#task#6.

Cause 2 of 3: EvaluateMappingTemplate returns 400 instead of a 200 carrying the mock-context validation error (fixture appsync-evaluate-template-whitespace-and-line-separator-grammar, step task#7).
AWS: Smithy: the output shape carries `error` targeting ErrorDetail{message}; a context that parses but fails AppSync's mock-context property validation is reported IN the 200 response body, not as a 400. The recorded response is HTTP 200 with $.error = {message: 'The following properties in your mock context object failed validation: ctx.'} — fixed text ending in the dotted path of the offending property, here the root 'ctx.'; the path is taken from the request's context document, the rest is fixed.
Emulator: answers HTTP 400 with no $.error member at all.
Why: a client reads evaluation problems from response.error on a successful call; getting a transport-level 400 instead turns a reportable evaluation result into an exception, and the diagnostic text is lost.
Fix: the same handler's error channel — classify mock-context validation failures as an in-band ErrorDetail on a 200 response rather than BadRequestException, and word the message as above.
Traces: appsync-evaluate-template-whitespace-and-line-separator-grammar#task#7.

Cause 3 of 3: EvaluateCode reports a raw JSON-parser message instead of AppSync's mock-context validation message (fixture evaluate-code-whitespace-context, step task#2).
AWS: Smithy: EvaluateCode.context is @length(2, 28000) @pattern "^[\\s\\S]*$" and the output's `error` targets EvaluateCodeErrorDetail{message, codeErrors}. For a context document that fails mock-context validation AWS answers HTTP 200 with $.error.message = 'The following properties in your mock context object failed validation: ctx.' — the same fixed text plus the failing property path from the request.
Emulator: answers HTTP 200 but with $.error.message set to an internal deserializer dump: "Unexpected end-of-input: expected a value\n at [Source: REDACTED (`StreamReadFeature.INCLUDE_SOURCE_IN_LOCATION` disabled); line: 3, column: 1]". The line/column values are per-run detail; the defect is that the message is a parser diagnostic rather than AWS's wording.
Why: clients and test suites assert on AppSync's documented validation wording; a Jackson/stream-reader message leaks emulator internals and matches nothing a client can key on.
Fix: the error-message construction in services/service-com-amazonaws-appsync-awsdeepdishcontrolplaneservice/src/ops/evaluate_code.rs — map context parse/validation failures onto the mock-context validation message instead of surfacing the deserializer's text.
Traces: evaluate-code-whitespace-context#task#2.

The open issue "Implement appsync EvaluateMappingTemplate: unimplemented scaffold stub" (20261029T174359Z-appsync-evaluatemappingtemplate-stub.md) covers the operation answering 501 while scaffolded; these steps are not blocked by a stub (the replay reports no stub for them — the handler answers 400/200), so that issue does not cover this behavior.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator:
- EvaluateMappingTemplate (appsync-evaluate-template-whitespace-and-line-separator-grammar#task#6): status expected 200, got 400; $.evaluationResult missing (expected the evaluated output), $.logs missing (expected []), $.stash missing (expected '{}'), $.outErrors missing (expected '[]').
- EvaluateMappingTemplate (…#task#7): status expected 200, got 400; $.error missing (expected {'message': 'The following properties in your mock context object failed validation: ctx.'}).
- EvaluateCode (evaluate-code-whitespace-context#task#2): status 200 as expected, but $.error.message = 'Unexpected end-of-input: expected a value\n at [Source: REDACTED (`StreamReadFeature.INCLUDE_SOURCE_IN_LOCATION` disabled); line: 3, column: 1]' instead of 'The following properties in your mock context object failed validation: ctx.'.
Model: EvaluateMappingTemplate/EvaluateCode inputs accept ^[\s\S]*$; outputs carry `error` (ErrorDetail / EvaluateCodeErrorDetail) alongside evaluationResult/logs/stash/outErrors on the 200 path.

## Steps to Reproduce
1. Boot the emulator and replay fixture appsync-evaluate-template-whitespace-and-line-separator-grammar; at step task#6 EvaluateMappingTemplate is called with a template/context whose whitespace and line-separator grammar is unusual but inside ^[\s\S]*$ — observe HTTP 400 instead of 200 with evaluationResult/logs/stash/outErrors.
2. Step task#7 of the same fixture sends a context that fails mock-context property validation — observe HTTP 400 with no body error instead of HTTP 200 with error.message 'The following properties in your mock context object failed validation: ctx.'.
3. Replay fixture evaluate-code-whitespace-context; step task#2 calls EvaluateCode with a context that fails the same validation — observe error.message carrying the JSON parser's 'Unexpected end-of-input' text instead of AWS's wording.
