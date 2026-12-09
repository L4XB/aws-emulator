Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.default-request-model-rejects-invalid-body-for-any-content-type apigateway.default-request-model-validates-every-content-type-rejected apigateway.exact-content-type-model-overrides-default-model apigateway.test-invoke-method-content-type-uses-json-template apigateway.test-invoke-selects-the-json-request-template-whatever-content-type-is-sent apigateway.body-validator-rejects-price-above-model-maximum
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.default-request-model-rejects-invalid-body-for-any-content-type|run#16|AssertionError|assert got == _REFUSED, f"a text/plain body breaking the $default model got {got!r}"
Issue-Key: apigateway.default-request-model-validates-every-content-type-rejected|run#17|AssertionError|assert got == (400, _INVALID_BODY), (
Issue-Key: apigateway.exact-content-type-model-overrides-default-model|run#21|AssertionError|assert got == want, f"{ctype} body {body} answered {got!r}, expected {want!r}"
Issue-Key: apigateway.test-invoke-method-content-type-uses-json-template|run#11|AssertionError|assert plain["status"] == 200, (
Issue-Key: apigateway.test-invoke-selects-the-json-request-template-whatever-content-type-is-sent|run#17|AssertionError|assert tested_plain["status"] == 200, (
Issue-Key: apigateway.body-validator-rejects-price-above-model-maximum|run#19|AssertionError|assert reached not in above.get("log", ""), (
Issue-Commit: 705d5fe561c2f06521cffa74ee4daa096a6ecf9b

# apigateway request validation: 3 causes — a $default/exact-content-type request model is never enforced at invoke, TestInvokeMethod selects the template by Content-Type, and a refused test invoke still reaches the integration

> _Note: this issue was identified against the code base at commit `705d5fe561c2f06521cffa74ee4daa096a6ecf9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestInvokeMethod

## Description
THREE net-new causes in request-body validation and TestInvokeMethod template selection. All three must be closed before this issue is submitted.

Cause 1 of 3: a method with a request validator and a request model is served without validating the body, whatever the content type.
AWS: a method whose requestValidatorId validates the body and whose requestModels map carries a model under '$default' validates EVERY request body against that model — including content types with no exact entry (text/plain as well as application/json) — and refuses a body that breaks the schema with 400 and the fixed body {"message": "Invalid request body"}; an exact content-type entry takes precedence over '$default' for that content type. A body that satisfies the model is passed to the integration.
Emulator: serves the integration's 200 for bodies that break the model — a text/plain body against '$default' answered (200, '{"accepted": "/orders"}'), an invalid application/json body under '$default' answered (200, '{"ok": true}'), and a text/plain body under an exact-content-type model answered (200, '{"accepted": 1}'). No validation happens at all.
Why: request validation is the gate that keeps malformed input out of the backend and is the documented way to return a uniform 400. With it absent, a client sees malformed payloads reach the integration on the emulator and get 400 on AWS, and every negative test of a schema passes wrongly.
Fix: the execute-api request pipeline's body-validation stage — resolve the method's requestModels by exact content type then '$default', validate the body against the resolved JSON schema when the validator has body validation enabled, and refuse with 400 {"message": "Invalid request body"}.
Traces: apigateway.default-request-model-rejects-invalid-body-for-any-content-type, apigateway.default-request-model-validates-every-content-type-rejected, apigateway.exact-content-type-model-overrides-default-model.

Cause 2 of 3: TestInvokeMethod picks the request template by the Content-Type passed in the test request instead of always using the application/json template.
AWS: TestInvokeMethod always applies the integration's application/json request template regardless of the Content-Type given in the test invocation, so a text/plain test invoke is answered by the application/json mapping (status 200 and that template's body in these recordings).
Emulator: selects the template matching the supplied Content-Type — a text/plain test invocation answered status 202 with the text/plain template's body instead of the application/json template's 200.
Why: TestInvokeMethod is a console/debug path whose whole point is reproducible output; selecting a different template changes both status and body, so a developer debugging a method sees a mapping that the deployed stage would not use for that call.
Fix: the TestInvokeMethod handler's template selection — pin it to the integration's application/json requestTemplates entry instead of resolving on the request's Content-Type.
Traces: apigateway.test-invoke-method-content-type-uses-json-template, apigateway.test-invoke-selects-the-json-request-template-whatever-content-type-is-sent.

Cause 3 of 3: a test invoke refused by body validation still runs the integration.
AWS: when TestInvokeMethod's body fails the method's request validator, the execution log shows the request refused with BadRequestException / 'Invalid request body' and method completion with status 400, and the INTEGRATION IS NOT INVOKED — no integration-request/response lines appear for it.
Emulator: answers the 400 refusal but the execution log shows the integration was reached before the method completed with status 400 (the check reports 'the refused test invoke still reached the integration').
Why: the backend sees traffic it must never see. For a non-idempotent integration the refused call still performs a write, and the log a developer reads to confirm 'validation blocked it' says the opposite.
Fix: the TestInvokeMethod path's ordering — run request-body validation before the integration call and short-circuit on failure, emitting only the refusal lines in the returned log.
Traces: apigateway.body-validator-rejects-price-above-model-maximum.

## Evidence
Behavioral suite, all under '### apigateway', none 'ALREADY FILED' or 'OWNED by'.

Cause 1:
  [mismatch] apigateway.default-request-model-rejects-invalid-body-for-any-content-type — 'a text/plain body breaking the $default model got (200, \'{"accepted": "/orders"}\')'
  [mismatch] apigateway.default-request-model-validates-every-content-type-rejected — 'an invalid application/json body under $default answered (200, \'{"ok": true}\'), expected 400 {"message": "Invalid request body"}'
  [mismatch] apigateway.exact-content-type-model-overrides-default-model — 'text/plain body {"unit": "kg"} answered (200, \'{"accepted": 1}\'), expected (400, \'{"message": "Invalid request body"}\')'

Cause 2:
  [mismatch] apigateway.test-invoke-method-content-type-uses-json-template — 'a test invocation with Content-Type text/plain gave status 202, expected the application/json template\'s 200; body \'{"via": "202"}\''
  [mismatch] apigateway.test-invoke-selects-the-json-request-template-whatever-content-type-is-sent — 'a text/plain test invocation answered 202 \'{"template": "plain"}\', not the application/json template\'s 200'

Cause 3:
  [mismatch] apigateway.body-validator-rejects-price-above-model-maximum — 'the refused test invoke still reached the integration', with the returned log tail showing the integration lines then 'Method response headers: {... x-amzn-ErrorType=BadRequestException}' and 'Method completed with status: 400'. Timestamps, trace ids and the generated bodies in the log are per-run values.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite().
2. Cause 1: create a REST API with a MOCK method, a request validator that validates the body, and requestModels {'$default': <model>} (then additionally an exact 'application/json' entry). Deploy and POST bodies that break the schema as application/json and as text/plain. Expect 400 {"message": "Invalid request body"}; actual 200 from the integration.
3. Cause 2: give the integration both an application/json and a text/plain request template that produce different statuses, then TestInvokeMethod with Content-Type text/plain. Expect the application/json template's result; actual the text/plain template's.
4. Cause 3: TestInvokeMethod with a body that breaks the model. Expect the log to show only the refusal and status 400 with no integration lines; actual the integration is invoked first.
