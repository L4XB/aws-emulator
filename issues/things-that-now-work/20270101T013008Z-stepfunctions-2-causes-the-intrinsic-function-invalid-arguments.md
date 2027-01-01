Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.base64-encode-with-zero-or-two-arguments-rejected-at-run-time stepfunctions.intrinsic-array-get-item-with-no-arguments-fails-execution-rejected stepfunctions.intrinsic-array-length-wrong-argument-count-fails-execution stepfunctions.intrinsic-array-unique-wrong-argument-count-fails-execution stepfunctions.intrinsic-array-unique-wrong-arity-in-result-and-item-selectors-rejected stepfunctions.intrinsic-base64-decode-wrong-arity-fails-at-run-rejected stepfunctions.intrinsic-json-to-string-wrong-argument-count-rejected stepfunctions.intrinsic-math-add-wrong-argument-count-rejected stepfunctions.intrinsic-math-random-with-no-arguments-fails-execution-rejected stepfunctions.intrinsic-string-split-with-no-arguments-fails-execution-rejected stepfunctions.intrinsic-string-to-json-without-exactly-one-argument-fails-with-its-cause-rejected
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.base64-encode-with-zero-or-two-arguments-rejected-at-run-time|run#16|AssertionError|assert got == expected, f"expected {expected!r}, got {got!r}"
Issue-Key: stepfunctions.intrinsic-array-get-item-with-no-arguments-fails-execution-rejected|run#23|AssertionError|assert got == want, f"expected {want!r}, got {got!r}"
Issue-Key: stepfunctions.intrinsic-array-length-wrong-argument-count-fails-execution|run#7|AssertionError|assert (desc.get("error"), desc.get("cause")) == expected, (
Issue-Key: stepfunctions.intrinsic-array-unique-wrong-argument-count-fails-execution|_assert_refused#13|AssertionError|assert desc.get("cause") == cause, (
Issue-Key: stepfunctions.intrinsic-array-unique-wrong-arity-in-result-and-item-selectors-rejected|_assert_runtime_failure#16|AssertionError|assert desc.get("cause") == cause, f"{label}: expected cause {cause!r}, got {desc.get('cause')!r}"
Issue-Key: stepfunctions.intrinsic-base64-decode-wrong-arity-fails-at-run-rejected|run#14|AssertionError|assert expression in cause and cause.endswith("Invalid arguments in States.Base64Decode"), (
Issue-Key: stepfunctions.intrinsic-json-to-string-wrong-argument-count-rejected|_assert_refused#20|AssertionError|assert cause.endswith(tail), f"cause for {expr} should end with {tail!r}, got {cause!r}"
Issue-Key: stepfunctions.intrinsic-math-add-wrong-argument-count-rejected|run#16|AssertionError|assert (desc.get("error"), desc.get("cause")) == ("States.Runtime", cause), (
Issue-Key: stepfunctions.intrinsic-math-random-with-no-arguments-fails-execution-rejected|run#13|AssertionError|assert bad.get("cause") == cause, f"expected cause {cause!r}, got {bad.get('cause')!r}"
Issue-Key: stepfunctions.intrinsic-string-split-with-no-arguments-fails-execution-rejected|run#23|AssertionError|assert got == want, f"expected {want!r}, got {got!r}"
Issue-Key: stepfunctions.intrinsic-string-to-json-without-exactly-one-argument-fails-with-its-cause-rejected|run#15|AssertionError|assert got == want, f"{expression}: error and cause {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: ab8ebbaf7e5899c0bdb0ec43ff13181d54f90a37

# stepfunctions: 2 causes — the intrinsic-function "Invalid arguments" cause is given an extra ": arguments cannot be empty." tail, and States.JsonToString's zero-argument cause omits AWS's "only a single argument is allowed." sentence

> _Note: this issue was identified against the code base at commit `ab8ebbaf7e5899c0bdb0ec43ff13181d54f90a37`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution

## Description
Two root causes in how the execution-failure cause for an intrinsic function called with the wrong number of arguments is worded. Both surface as the `cause` of the FAILED execution (DescribeExecution / ExecutionFailed in GetExecutionHistory) under error `States.Runtime`. Net-new: no open issue carries these replay keys; the nearest open issue, 20261217T075200Z-stepfunctions-9-causes-states-datalimitexceeded-is-not-catchable.md, covers a different cause-text defect (JSON separator spacing of a quoted input), not the intrinsic arity sentence.

Cause 1 of 2: every zero-argument intrinsic call gets an invented ": arguments cannot be empty." tail.
AWS: when an intrinsic is invoked with no arguments the execution fails with error `States.Runtime` and a cause that ENDS at the function name — fixed frame `An error occurred while executing the state '<StateName>' (entered at the event id #<n>). There was an error while evaluating the intrinsic function: <Intrinsic>(<args as written>). Invalid arguments in <Intrinsic>`, with no trailing period and no explanatory clause. The variable parts are the state name, the event id of the state-entered event, and the intrinsic call text as written in the definition; `Invalid arguments in <Intrinsic>` is the terminal fixed text. Smithy: DescribeExecution returns `error`/`cause`; the cause text is not modelled, so this is recorded behavior only — the recordings show the sentence terminating at the intrinsic name for States.ArrayGetItem, States.ArrayLength, States.ArrayUnique, States.Base64Encode, States.Base64Decode, States.MathAdd, States.MathRandom, States.StringSplit and States.StringToJson.
Emulator: appends `: arguments cannot be empty.` after the intrinsic name, e.g. `... Invalid arguments in States.ArrayGetItem: arguments cannot be empty.` The error code (States.Runtime) and the rest of the frame match; only the tail diverges. The same tail is emitted on every surface that evaluates an intrinsic (Parameters, ResultSelector, ItemSelector).
Why: the cause string is the only machine-readable place the failure reason appears. A Catch/Choice handler, a log-metric filter or an assertion that matches the cause suffix — or any human comparing it with AWS's documented text — diverges on every malformed-intrinsic failure, and the emulator's extra clause also leaks a wording AWS never produces.
Fix: the intrinsic-function evaluator's argument-arity error construction in the Step Functions interpreter — emit the cause terminating at `Invalid arguments in <Intrinsic>` rather than concatenating an internal reason string.
Traces: stepfunctions.base64-encode-with-zero-or-two-arguments-rejected-at-run-time, stepfunctions.intrinsic-array-get-item-with-no-arguments-fails-execution-rejected, stepfunctions.intrinsic-array-length-wrong-argument-count-fails-execution, stepfunctions.intrinsic-array-unique-wrong-argument-count-fails-execution, stepfunctions.intrinsic-array-unique-wrong-arity-in-result-and-item-selectors-rejected, stepfunctions.intrinsic-base64-decode-wrong-arity-fails-at-run-rejected, stepfunctions.intrinsic-math-add-wrong-argument-count-rejected, stepfunctions.intrinsic-math-random-with-no-arguments-fails-execution-rejected, stepfunctions.intrinsic-string-split-with-no-arguments-fails-execution-rejected, stepfunctions.intrinsic-string-to-json-without-exactly-one-argument-fails-with-its-cause-rejected.

Cause 2 of 2: States.JsonToString called with no arguments reports the wrong reason clause.
AWS: States.JsonToString is the one intrinsic in this family whose arity failure DOES carry an explanatory clause — the cause ends `There was an error while evaluating the intrinsic function: States.JsonToString(). Invalid arguments in States.JsonToString: only a single argument is allowed.` (fixed text; the state name and event id in the leading frame are the variable parts). recorded behavior only — the cause text is not in the Smithy model.
Emulator: ends `Invalid arguments in States.JsonToString: arguments cannot be empty.`, i.e. the same generic tail as cause 1 instead of the single-argument sentence.
Why: a client that distinguishes "too many arguments" from "no arguments" by the cause clause — the only signal AWS gives — reads the wrong diagnosis, and the fix for cause 1 must not strip this clause, which is genuinely part of AWS's message for this intrinsic.
Fix: the intrinsic-function evaluator's per-intrinsic arity diagnostics for States.JsonToString.
Traces: stepfunctions.intrinsic-json-to-string-wrong-argument-count-rejected.

## Evidence
Cause 1 — replayed mismatches, error code `States.Runtime` in every case, only the cause tail differing:
• States.ArrayGetItem: expected "...There was an error while evaluating the intrinsic function: States.ArrayGetItem(). Invalid arguments in States.ArrayGetItem", got "...Invalid arguments in States.ArrayGetItem: arguments cannot be empty."
• States.ArrayLength: expected "...Invalid arguments in States.ArrayLength", got "...Invalid arguments in States.ArrayLength: arguments cannot be empty."
• States.ArrayUnique (both in a Task state and inside ResultSelector/ItemSelector): expected "...Invalid arguments in States.ArrayUnique", got "...Invalid arguments in States.ArrayUnique: arguments cannot be empty."
• States.Base64Encode: expected "...Invalid arguments in States.Base64Encode", got "...Invalid arguments in States.Base64Encode: arguments cannot be empty."
• States.Base64Decode: the check requires the cause to end with "Invalid arguments in States.Base64Decode"; got "...Invalid arguments in States.Base64Decode: arguments cannot be empty."
• States.MathAdd: expected "...Invalid arguments in States.MathAdd", got "...Invalid arguments in States.MathAdd: arguments cannot be empty."
• States.MathRandom: expected "...Invalid arguments in States.MathRandom", got "...Invalid arguments in States.MathRandom: arguments cannot be empty."
• States.StringSplit: expected "...Invalid arguments in States.StringSplit", got "...Invalid arguments in States.StringSplit: arguments cannot be empty."
• States.StringToJson: expected "...Invalid arguments in States.StringToJson", got "...Invalid arguments in States.StringToJson: arguments cannot be empty."
The leading frame "An error occurred while executing the state '<StateName>' (entered at the event id #<n>)." matched in all of them (state names and event ids in the recordings are per-run values, not requirements).

Cause 2 — States.JsonToString(): expected the cause to end with "There was an error while evaluating the intrinsic function: States.JsonToString(). Invalid arguments in States.JsonToString: only a single argument is allowed."; got "An error occurred while executing the state 'Empty' (entered at the event id #4). There was an error while evaluating the intrinsic function: States.JsonToString(). Invalid arguments in States.JsonToString: arguments cannot be empty."

## Steps to Reproduce
1. CreateStateMachine with a Pass/Task state whose Parameters contain a zero-argument intrinsic call, e.g. {"out.$": "States.ArrayGetItem()"} (repeat for States.ArrayLength(), States.ArrayUnique(), States.Base64Encode(), States.Base64Decode(), States.MathAdd(), States.MathRandom(), States.StringSplit(), States.StringToJson()).
2. StartExecution and poll DescribeExecution until the status is FAILED.
3. Read `error` and `cause`: error is States.Runtime (correct), but the cause carries the extra tail ": arguments cannot be empty." after "Invalid arguments in <Intrinsic>" — AWS's cause ends at the intrinsic name.
4. Repeat the same arity check inside a ResultSelector and an ItemSelector (States.ArrayUnique()) to see the same tail on those surfaces.
5. For cause 2, use {"out.$": "States.JsonToString()"}: the cause must end ": only a single argument is allowed.", not ": arguments cannot be empty."
