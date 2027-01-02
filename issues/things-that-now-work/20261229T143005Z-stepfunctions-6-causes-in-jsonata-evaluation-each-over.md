Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.jsonata-each-applies-its-function-to-every-key-value-pair-of-an-object stepfunctions.jsonata-not-with-two-arguments-fails-execution-rejected stepfunctions.jsonata-map-max-concurrency-not-non-negative-integer-fails-execution-rejected stepfunctions.jsonata-non-tail-recursion-overflows-where-tail-form-completes-rejected stepfunctions.jsonata-format-base-radix-outside-2-to-36-fails-execution-rejected stepfunctions.jsonata-power-unrepresentable-result-fails-execution-rejected
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.jsonata-each-applies-its-function-to-every-key-value-pair-of-an-object|run#13|AssertionError|assert desc["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions.jsonata-not-with-two-arguments-fails-execution-rejected|run#7|AssertionError|assert refused["status"] == "FAILED", (
Issue-Key: stepfunctions.jsonata-map-max-concurrency-not-non-negative-integer-fails-execution-rejected|run#11|AssertionError|assert bad_kinds == _EVAL_FAILED, (
Issue-Key: stepfunctions.jsonata-non-tail-recursion-overflows-where-tail-form-completes-rejected|run#16|AssertionError|assert got == want, f"the deep non-tail recursion failed with {got!r}, expected {want!r}"
Issue-Key: stepfunctions.jsonata-format-base-radix-outside-2-to-36-fails-execution-rejected|run#14|AssertionError|assert got == ("FAILED", _QUERY_ERROR, _cause(radix)), f"radix {radix} gave {got!r}"
Issue-Key: stepfunctions.jsonata-power-unrepresentable-result-fails-execution-rejected|run#13|AssertionError|assert got == ("FAILED", _QUERY_ERROR, _cause(*shown)), f"$power({base}, {exp}) gave {got!r}"
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 41df47014d9425c728e642403db1ba2d00596ecc

# stepfunctions: 6 causes in JSONata evaluation — $each over an object, $not arity, the Map MaxConcurrency failure history, and three QueryEvaluationError cause texts

> _Note: this issue was identified against the code base at commit `41df47014d9425c728e642403db1ba2d00596ecc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution

## Description
Six net-new root causes in the JSONata evaluator and its States.QueryEvaluationError reporting. Each is listed with its own failing check.

Cause 1 of 6 — `$each` over an object is not evaluated. AWS: $each(object, function) calls the function once per key of the object (passing value, key and the object) and returns the sequence of results; a one-key object collapses to the single value and an empty object yields nothing. Emulator: the execution ends FAILED with States.QueryEvaluationError and cause `... The JSONata expression '$each($states.input.record, function($v) { $type($v) })' specified for the field 'Output/kinds' returned an unsupported result type.` — the evaluator cannot represent the result $each produces. Why: a transform built on $each fails outright instead of returning its mapped sequence. Fix: the JSONata function library's $each implementation and the result-type coercion that rejects its sequence. Check: stepfunctions.jsonata-each-applies-its-function-to-every-key-value-pair-of-an-object.

Cause 2 of 6 — `$not` accepts two arguments. AWS: $not takes exactly one argument; given two it fails the execution with States.QueryEvaluationError naming the signature mismatch. Emulator: the execution ended 'SUCCEEDED' with output '{"negated":true}' — the extra argument is ignored. Why: an arity error in a workflow's expression is swallowed and the run produces a value instead of the documented failure, so the bug ships. Fix: the JSONata function library's signature checking for $not. Check: stepfunctions.jsonata-not-with-two-arguments-fails-execution-rejected.

Cause 3 of 6 — a Map whose JSONata MaxConcurrency does not evaluate to a non-negative integer omits MapStateFailed from the history. AWS: the error name States.QueryEvaluationError and the cause (`An error occurred while executing the state 'Fan' (entered at the event id #2). The MaxConcurrency field cannot be parsed as an integer: <value>` and its siblings) are correct in the emulator, but the recorded history for that failure is exactly ['ExecutionStarted','MapStateEntered','EvaluationFailed','MapStateFailed','ExecutionFailed']. Emulator: ['ExecutionStarted','MapStateEntered','EvaluationFailed','ExecutionFailed'] — the MapStateFailed event is missing. Why: a consumer of GetExecutionHistory that attributes a failure to the state that raised it (every tracing/debug tool does) cannot see which state failed. Fix: the Map state's failure-event emission when its own field evaluation fails. Check: stepfunctions.jsonata-map-max-concurrency-not-non-negative-integer-fails-execution-rejected.

Cause 4 of 6 — a deep non-tail recursion reports an emulator-authored cause instead of AWS's stack-overflow cause. AWS: the cause is `An error occurred while executing the state '<state>' (entered at the event id #<n>). The JSONata expression '<expr>' specified for the field '<field>' threw an error during evaluation: Stack overflow error: Check for non-terminating recursive function. Consider rewriting as tail-recursive` — fixed text with the state, event id, expression and field filled from the run. Emulator: `'<expr>' asked for more structure than this emulator evaluates for one expression: it nested deeper than the 128 evaluations allowed one expression, or asked one function for more values than it walks` — prose with no AWS counterpart, and it drops the state/event-id/field prefix entirely while also announcing an emulator-specific 128-evaluation limit. Fix: the JSONata evaluator's recursion-limit error mapping. Check: stepfunctions.jsonata-non-tail-recursion-overflows-where-tail-form-completes-rejected.

Cause 5 of 6 — the $formatBase D3100 cause drops a space. AWS: `... threw an error during evaluation. D3100: The radix of the formatBase function must be between 2 and 36.  It was given <radix>` — JSONata's own D3100 text has TWO spaces between 'must be between 2 and 36.' and 'It was given'. Emulator: a single space. Everything else (error name States.QueryEvaluationError, state, event id, expression, field, the radix value) matches. Fix: the D3100 message template in the JSONata error catalogue. Check: stepfunctions.jsonata-format-base-radix-outside-2-to-36-fails-execution-rejected.

Cause 6 of 6 — the $power D3061 cause renders an integer base as a float. AWS: `... D3061: The power function has resulted in a value that cannot be represented as a JSON number: base=<base>, exponent=<exponent>`, where base and exponent are rendered as the JSON numbers the request supplied — an integer base is rendered without a fractional part (base=-8, not base=-8.0). Emulator: `base=-8.0, exponent=0.5`. Fix: the number formatting used when interpolating values into JSONata evaluation-error causes. Check: stepfunctions.jsonata-power-unrepresentable-result-fails-execution-rejected.

## Evidence
Cause 1: execution ended 'FAILED' 'States.QueryEvaluationError' "... The JSONata expression '$each($states.input.record, function($v) { $type($v) })' specified for the field 'Output/kinds' returned an unsupported result type."; expected SUCCEEDED with one result per key.
Cause 2: "$not with two arguments must fail the execution, it ended 'SUCCEEDED' with output '{\"negated\":true}'".
Cause 3: expected history ['ExecutionStarted','MapStateEntered','EvaluationFailed','MapStateFailed','ExecutionFailed']; actual ['ExecutionStarted','MapStateEntered','EvaluationFailed','ExecutionFailed'].
Cause 4: actual cause "'( $f := function($n) { $n = 0 ? 0 : 1 + $f($n - 1) }; $f($states.input.depth) )' asked for more structure than this emulator evaluates for one expression: it nested deeper than the 128 evaluations allowed one expression, or asked one function for more values than it walks"; expected "An error occurred while executing the state 'Count' (entered at the event id #2). The JSONata expression '<expr>' specified for the field 'Output/count' threw an error during evaluation: Stack overflow error: Check for non-terminating recursive function. Consider rewriting as tail-recursive".
Cause 5: actual '... must be between 2 and 36. It was given 1'; expected '... must be between 2 and 36.  It was given 1' (two spaces).
Cause 6: actual '... base=-8.0, exponent=0.5'; expected '... base=-8, exponent=0.5'.

## Steps to Reproduce
Replay the six checks in trace_ids. Per cause:
1. A Pass state with Output {"kinds": "{% $each($states.input.record, function($v) { $type($v) }) %}"} over a multi-key object.
2. A JSONata field evaluating $not($states.input.value, $states.input.value).
3. An inline Map whose MaxConcurrency is a JSONata expression resolving to 'two' (also -1 and 1.5); read GetExecutionHistory event types.
4. A JSONata field evaluating '( $f := function($n) { $n = 0 ? 0 : 1 + $f($n - 1) }; $f($states.input.depth) )' with depth 100.
5. A JSONata field evaluating $formatBase($states.input.n, $states.input.radix) with radix 1 (and 37); read the cause.
6. A JSONata field evaluating $power($states.input.base, $states.input.exp) with base -8, exp 0.5 (and 10/400); read the cause.
