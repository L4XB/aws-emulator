Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.list-map-run-children-redrive-filter-outside-enum-rejected
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.list-map-run-children-redrive-filter-outside-enum-rejected|run#26|AssertionError|assert got == expected, f"redriveFilter={_BAD_FILTER!r} was answered {got!r}, expected {expected!r}"
Issue-Commit: 7ba74aaea094ebe3bd6cddb86251483ca8e8d12c

# stepfunctions: ListExecutions renders the redriveFilter enum value set in the wrong order in its ValidationException message (1 cause)

> _Note: this issue was identified against the code base at commit `7ba74aaea094ebe3bd6cddb86251483ca8e8d12c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListExecutions

## Description
Cause 1 of 1: the `Member must satisfy enum value set` list the emulator puts in its ValidationException message for an out-of-enum `redriveFilter` is ordered differently from AWS's, so the message text diverges. Failing check: stepfunctions.list-map-run-children-redrive-filter-outside-enum-rejected.

AWS: ListExecutions models `redriveFilter` as the enum `ExecutionRedriveFilter`. Smithy declares its values in the order [REDRIVEN, NOT_REDRIVEN], but the recorded AWS refusal lists them as `[NOT_REDRIVEN, REDRIVEN]` — i.e. the rendered value set is NOT the model's declaration order (recorded behavior only; hypothesis: AWS renders the enum value set sorted ascending, which for this enum is NOT_REDRIVEN before REDRIVEN). The recorded refusal is HTTP 400, code `ValidationException`, message `1 validation error detected: Value '<value>' at 'redriveFilter' failed to satisfy constraint: Member must satisfy enum value set: [NOT_REDRIVEN, REDRIVEN]`. Fixed text: `1 validation error detected: Value '`, `' at '`, `' failed to satisfy constraint: Member must satisfy enum value set: [`, `]`. Variable parts: the rejected value as sent in the request, the member name (`redriveFilter`), and the enum's permitted values rendered in AWS's order. The single recorded value `not_redriven` fills the template and is not part of it.

Emulator: same status, same code, same member name and same rejected value, but the value set is emitted as `[REDRIVEN, NOT_REDRIVEN]` — the Smithy declaration order — so the message reads `... Member must satisfy enum value set: [REDRIVEN, NOT_REDRIVEN]`.

Why: a client (or a test, log scraper, or error-message assertion) that matches the documented refusal text, or that parses the bracketed list to enumerate the allowed values, sees a message AWS never produces. Any exact-match comparison on the refusal fails even though the rejection itself is correct, and the discrepancy is systematic for every enum member validated this way, not specific to redriveFilter.

Fix: the shared input-validation message formatter that renders `Member must satisfy enum value set: [...]` for enum-typed members (used by ListExecutions' input validation), which must order the rendered values the way AWS does rather than reusing the model's declaration order.

Traces: stepfunctions.list-map-run-children-redrive-filter-outside-enum-rejected — the rest of the check (NOT_REDRIVEN listing every child of the Map Run, REDRIVEN listing none, the unfiltered listing agreeing) is not reached because the assertion on the refusal message fires first.

## Evidence
Check: stepfunctions.list-map-run-children-redrive-filter-outside-enum-rejected
Call: ListExecutions(mapRunArn=<map run ARN>, redriveFilter='not_redriven') with client-side parameter validation disabled.

Expected (AWS), HTTP 400:
  ('ValidationException', "1 validation error detected: Value 'not_redriven' at 'redriveFilter' failed to satisfy constraint: Member must satisfy enum value set: [NOT_REDRIVEN, REDRIVEN]")

Actual (emulator):
  ('ValidationException', "1 validation error detected: Value 'not_redriven' at 'redriveFilter' failed to satisfy constraint: Member must satisfy enum value set: [REDRIVEN, NOT_REDRIVEN]")

Only the order of the bracketed enum value set differs. Smithy model (com.amazonaws.sfn#ExecutionRedriveFilter) declares values ["REDRIVEN", "NOT_REDRIVEN"], which is the order the emulator emits; AWS emits [NOT_REDRIVEN, REDRIVEN].

## Steps to Reproduce
1. iam:CreateRole trusting states.amazonaws.com, allowing states:StartExecution on the machine ARN and states:DescribeExecution/StopExecution on its executions.
2. sfn:CreateStateMachine (STANDARD) with a DISTRIBUTED Map state (Label 'fanout', ItemsPath $.items, a Pass ItemProcessor).
3. sfn:StartExecution with input {"items": [{"n":4},{"n":9},{"n":15}]} and wait for SUCCEEDED; sfn:ListMapRuns on the execution to get the mapRunArn.
4. Call ListExecutions(mapRunArn=<mapRunArn>, redriveFilter='not_redriven') with botocore parameter_validation=False so the bad value reaches the service.
5. Compare the returned (Code, Message). Expected message ends `Member must satisfy enum value set: [NOT_REDRIVEN, REDRIVEN]`; observed ends `[REDRIVEN, NOT_REDRIVEN]`.
