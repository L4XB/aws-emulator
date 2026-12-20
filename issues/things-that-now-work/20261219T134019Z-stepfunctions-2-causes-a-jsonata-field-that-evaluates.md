Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.jsonata-function-value-as-a-pass-output-field-fails-the-execution-rejected stepfunctions.update-map-run-negative-max-concurrency-rejected
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.jsonata-function-value-as-a-pass-output-field-fails-the-execution-rejected|run#18|AssertionError|assert want_cause.fullmatch(caught["Cause"]), f"cause {caught['Cause']!r}"
Issue-Key: stepfunctions.update-map-run-negative-max-concurrency-rejected|_until#33|AssertionError|raise AssertionError(f"{what} not reached within {budget_s:.0f}s; last={value!r}")
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 730cc24ffc7d60da8fd3acd120d6185223ec15e8

# stepfunctions: 2 causes — a JSONata field that evaluates to a function reports a non-AWS QueryEvaluationError cause, and a Distributed Map does not drain its remaining items after UpdateMapRun lifts maxConcurrency to 0

> _Note: this issue was identified against the code base at commit `730cc24ffc7d60da8fd3acd120d6185223ec15e8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution

## Description
Two net-new root causes in the Step Functions data plane. Neither is carried by an open issue: the open 20261217T075200Z-stepfunctions-8-causes-in-jsonata-evaluation-semantics-and.md, 20261217T075200Z-stepfunctions-8-causes-the-jsonata-function-library-is.md and 20261219T005358Z-stepfunctions-4-causes-in-the-jsonata-function-library.md carry other replay keys and name neither check id below.

Cause 1 of 2: the cause for a JSONata expression whose value is a FUNCTION (an unsupported result type) is emulator-invented text instead of AWS's wording.
AWS: when a JSONata expression in a state field evaluates to a value that is not a JSON value — here a function reference, `$distinct($uppercase)` — the state fails with error `States.QueryEvaluationError` and a cause built from AWS's fixed frame: `An error occurred while executing the state '<StateName>' (entered at the event id #<n>). The JSONata expression '<the expression source>' specified for the field '<field path, e.g. Output/held>' returned an unsupported result type.` The fixed text is the whole frame plus the trailing sentence `returned an unsupported result type.`; the variable parts are the state name, the event id, the expression source and the field path, all taken from the definition and the run. recorded behavior only (the cause string is not in the Smithy model; the model only carries the execution's `cause` member on DescribeExecution).
Emulator: the error code is right (`States.QueryEvaluationError`) and the Catch path is right, but the cause is the single phrase `'$distinct($uppercase)' produces a value that is not a JSON document` — no state name, no event id, no field path, and not AWS's sentence.
Why: a Catch handler, log filter or operator that matches AWS's cause frame (very commonly on the field path, which is the only thing telling you WHICH field failed) cannot parse the emulator's cause at all; the failing field is not even named.
Fix: the JSONata evaluator's error-to-cause renderer for the "unsupported result type" class — the same renderer the other filed JSONata cause-wording causes live in.
Traces: stepfunctions.jsonata-function-value-as-a-pass-output-field-fails-the-execution-rejected.

Cause 2 of 2: after UpdateMapRun raises the limit to 0 (unlimited), the Distributed Map's remaining items never finish, so the parent execution stays RUNNING.
AWS: UpdateMapRun on a RUNNING Map Run refuses `maxConcurrency` below 0 with ValidationException and keeps the declared limit, and accepts 0 — which means unlimited — after which the Map Run immediately dispatches every item still pending; the parent execution then reaches SUCCEEDED and DescribeMapRun reports status SUCCEEDED with itemCounts.succeeded equal to the item total and maxConcurrency 0. Smithy: UpdateMapRun.maxConcurrency is an Integer with @range min 0; DescribeMapRun returns status/itemCounts/maxConcurrency.
Emulator: the refusal of -1 and the read-back of maxConcurrency 0 are both correct, but DescribeExecution keeps reporting `RUNNING` and never reaches a terminal status for the rest of the wait window, so the Map Run never drains. Hypothesis: the new limit is stored on the Map Run record but no re-dispatch of the pending child workflows is triggered, so the items stay queued behind the original limit of 1.
Why: a workflow that unblocks a throttled Map Run by lifting maxConcurrency — the documented remedy — never completes; the parent execution hangs and the Map Run's item counts never settle.
Fix: the Map Run's concurrency bookkeeping and child-dispatch loop behind UpdateMapRun (state + the Distributed Map child scheduler), not the UpdateMapRun validation, which is already correct.
Traces: stepfunctions.update-map-run-negative-max-concurrency-rejected.

## Evidence
Cause 1 — DescribeExecution on the caught run gave Error `States.QueryEvaluationError` with Cause "'$distinct($uppercase)' produces a value that is not a JSON document"; expected a cause matching AWS's frame `An error occurred while executing the state 'Raw' (entered at the event id #<n>). The JSONata expression '$distinct($uppercase)' specified for the field 'Output/held' returned an unsupported result type.` (state name, event id, expression and field path are the variable parts; the rest is fixed text). The control run, whose field holds `$type($distinct($uppercase))`, succeeded with output {"result":"function"}, so the function value itself evaluates — only the failure wording diverges.
Cause 2 — after `update_map_run(mapRunArn=..., maxConcurrency=0)` was accepted and DescribeMapRun read back maxConcurrency 0, DescribeExecution still answered status 'RUNNING' for the whole remaining wait (AssertionError: "execution end not reached within 16s; last='RUNNING'") for a 3-item Distributed Map whose child workflow is a single 20-second Wait; expected the execution to reach SUCCEEDED and the Map Run to end SUCCEEDED with itemCounts (succeeded, failed, total) = (3, 0, 3) and maxConcurrency 0. The earlier refusal matched AWS exactly — ValidationException / "1 validation error detected: Value '-1' at 'maxConcurrency' failed to satisfy constraint: Member must have value greater than or equal to 0" — so the divergence is confined to the dispatch of the remaining items.

## Steps to Reproduce
Cause 1:
1. CreateStateMachine with QueryLanguage JSONata containing a Parallel branch with a Pass state whose `Output` is {"held": "{% $distinct($uppercase) %}"} (a function value), and a Catch on States.ALL whose Output is {"caught": "{% $states.errorOutput %}"}.
2. StartExecution and read the caught error output: the Error is States.QueryEvaluationError but the Cause is not AWS's `An error occurred while executing the state '<name>' (entered at the event id #<n>). The JSONata expression '<expr>' specified for the field 'Output/held' returned an unsupported result type.`
3. For the control, use {"held": "{% $type($distinct($uppercase)) %}"} — it succeeds with "function".

Cause 2:
1. CreateStateMachine with a Distributed Map (Label "Spread", ItemsPath $.regions, MaxConcurrency 1, ProcessorConfig Mode DISTRIBUTED / ExecutionType STANDARD) whose child state is a 20-second Wait.
2. StartExecution with {"regions": ["north","south","east"]} and ListMapRuns to get the mapRunArn.
3. UpdateMapRun(maxConcurrency=-1) — correctly refused; DescribeMapRun still shows 1.
4. UpdateMapRun(maxConcurrency=0); DescribeMapRun reports 0.
5. Poll DescribeExecution: it stays RUNNING instead of reaching SUCCEEDED, and DescribeMapRun never reports SUCCEEDED with itemCounts succeeded=3/total=3.
