Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.distributed-map-failure-count-path-negative-rejected-at-run-time stepfunctions.distributed-map-failure-percentage-path-above-100-rejected-at-run-time stepfunctions.distributed-map-retrier-on-exceeded-failure-count-starts-a-map-run-per-attempt stepfunctions.distributed-map-retry-starts-a-second-map-run stepfunctions.inline-map-nested-sync-children-report-per-item-and-child-fail-fails-parent stepfunctions.map-item-selector-failure-skips-map-state-failed-event-rejected stepfunctions.map-items-path-on-array-input-fails-reference-path-conflict-rejected stepfunctions.map-run-failure-aborts-children-still-running stepfunctions.math-add-rounds-half-way-arguments
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.distributed-map-failure-count-path-negative-rejected-at-run-time|run#21|AssertionError|assert got == want, f"an allowance of -1 should fail the execution as {want!r}, got {got!r}"
Issue-Key: stepfunctions.distributed-map-failure-percentage-path-above-100-rejected-at-run-time|run#19|AssertionError|assert (past["status"], past.get("error"), past.get("cause")) == (
Issue-Key: stepfunctions.distributed-map-retrier-on-exceeded-failure-count-starts-a-map-run-per-attempt|run#20|AssertionError|assert len(runs) == 1 + _RETRIES, (
Issue-Key: stepfunctions.distributed-map-retry-starts-a-second-map-run|run#21|AssertionError|assert len(listed) == 2 and len(set(listed)) == 2, (
Issue-Key: stepfunctions.inline-map-nested-sync-children-report-per-item-and-child-fail-fails-parent|run#15|AssertionError|assert done["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions.map-item-selector-failure-skips-map-state-failed-event-rejected|run#18|AssertionError|assert bad_types == want_bad, f"selector failure history was {bad_types!r}, want {want_bad!r}"
Issue-Key: stepfunctions.map-items-path-on-array-input-fails-reference-path-conflict-rejected|run#16|AssertionError|assert seen_fail == want_fail, f"the uncaught run ended {seen_fail!r}, expected {want_fail!r}"
Issue-Key: stepfunctions.map-run-failure-aborts-children-still-running|_poll#17|AssertionError|raise AssertionError(f"{what} not reached in {budget_s:.0f}s; last read {value!r}")
Issue-Key: stepfunctions.math-add-rounds-half-way-arguments|run#16|AssertionError|assert type(out[key]) is int and out[key] == value, (
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 51816ea51eb2129848ca81335493d1be042a636a

# stepfunctions: 8 causes in Map / Distributed Map — retried Map Runs are not created, tolerated-failure paths are mis-validated and mis-worded, .sync children inside iterations never run, a Map Run never aborts its children, and MathAdd rounds half-way values the wrong way

> _Note: this issue was identified against the code base at commit `51816ea51eb2129848ca81335493d1be042a636a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution

## Description
Eight root causes in the Map / Distributed Map runner. Net-new against the open 20261215T142002Z-stepfunctions-2-net-new-causes-a-distributed-map--r2.md (which owns the ItemReader 10 GB and UpdateMapRun keys) and against the resolved Map issues 20261211T111532Z and 20261129T145743Z; none of them carries the replay keys below.

Cause 1 of 8: the ToleratedFailureCountPath negative-value failure is re-worded.
AWS: when ToleratedFailureCountPath resolves to a negative number the execution fails with status FAILED, error `States.Runtime` and cause `An error occurred while executing the state '<StateName>' (entered at the event id #<n>). ToleratedFailureCount cannot be negative.` — the trailing sentence is fixed text; the state name and event id come from the run.
Emulator: emits `... The value referenced by ToleratedFailureCountPath must be a non-negative number, but the value was: -1` instead.
Why: operators and log filters keyed on AWS's sentence do not match.
Fix: the Distributed Map state's tolerated-failure validation messages.
Traces: stepfunctions.distributed-map-failure-count-path-negative-rejected-at-run-time.

Cause 2 of 8: a ToleratedFailurePercentagePath resolving above 100 is not validated at all.
AWS: a resolved tolerance above 100 fails the execution with error `States.Runtime`. recorded behavior only.
Emulator: the execution ends SUCCEEDED with error None and cause None.
Why: an out-of-range tolerance is silently accepted, so a Map Run that should have been refused runs and reports success.
Fix: the Distributed Map state's runtime validation of ToleratedFailurePercentage/Path.
Traces: stepfunctions.distributed-map-failure-percentage-path-above-100-rejected-at-run-time.

Cause 3 of 8: retrying a Distributed Map does not start a new Map Run.
AWS: each attempt of a retried Distributed Map state is its own Map Run — with Retry MaxAttempts 2 ListMapRuns reports 3 Map Run ARNs, and a single retry reports 2 distinct ARNs.
Emulator: ListMapRuns reports exactly 1 Map Run however many attempts ran.
Why: per-attempt observability is lost — a client cannot tell which attempt processed which items, and DescribeMapRun totals are collapsed onto one run.
Fix: the Distributed Map runner's per-attempt Map Run creation and the ListMapRuns state.
Traces: stepfunctions.distributed-map-retrier-on-exceeded-failure-count-starts-a-map-run-per-attempt, stepfunctions.distributed-map-retry-starts-a-second-map-run.

Cause 4 of 8: run-a-job (.sync) integrations inside a Map iteration are not executed.
AWS: a `states:startExecution.sync:2` Task inside a Map iteration starts the child, parks until it is terminal, reports per-item results, and a child failure fails the parent.
Emulator: the parent fails with error `States.Runtime` and the emulator-authored cause `state 'RunChild' starts a run-a-job integration inside a 'Map' iteration, which this emulator does not park at, so nothing was run for it`.
Why: the fan-out-to-child-workflows pattern — the most common Distributed Map use — cannot run at all, and the failure text is not an AWS sentence.
Fix: the Task state's run-a-job (.sync) dispatcher, so it parks inside Map/Parallel iterations.
Traces: stepfunctions.inline-map-nested-sync-children-report-per-item-and-child-fail-fails-parent.

Cause 5 of 8: an ItemSelector failure emits a MapStateFailed event AWS does not record.
AWS: when ItemSelector evaluation fails, the history is ExecutionStarted, MapStateEntered, MapStateStarted, ExecutionFailed — no MapStateFailed event. recorded behavior only.
Emulator: inserts MapStateFailed before ExecutionFailed.
Why: history consumers that count or key on MapStateFailed see an event AWS never writes.
Fix: the Map state's event emission on ItemSelector failure.
Traces: stepfunctions.map-item-selector-failure-skips-map-state-failed-event-rejected.

Cause 6 of 8: ItemsPath applied to an array input raises the wrong error.
AWS: an ItemsPath that tries to step into a non-object input fails with error `States.ReferencePathConflict` and cause `Unable to apply step "<step>" to input <input-json>` — the step name and the input come from the request; the rest is fixed text.
Emulator: fails with error `States.Runtime` and cause `An error occurred while executing the state '<StateName>' (entered at the event id #<n>). Invalid path '$.items' : No results for path: $['items']`.
Why: a Catch naming States.ReferencePathConflict never fires, so the definition's error handling is bypassed.
Fix: the reference-path resolver used for ItemsPath and its error classification.
Traces: stepfunctions.map-items-path-on-array-input-fails-reference-path-conflict-rejected.

Cause 7 of 8: a failing Map Run never aborts its still-running children, so the parent never becomes terminal.
AWS: when a Map Run fails, its in-flight child executions are aborted and the parent reaches a terminal status.
Emulator: DescribeExecution keeps answering status RUNNING past the whole wait window (30 s in the recording) — the parent never settles.
Why: a client waiting on the parent hangs forever and the orphaned children keep consuming concurrency.
Fix: the Map Run abort path — cancel children on Map Run failure and settle the parent.
Traces: stepfunctions.map-run-failure-aborts-children-still-running.

Cause 8 of 8: States.MathAdd rounds half-way arguments in the wrong direction.
AWS: MathAdd truncates/rounds half-way fractional arguments toward the higher value, so the recorded half-way case yields the integer 0. recorded behavior only.
Emulator: yields -1, i.e. it rounds half away from zero.
Why: arithmetic on fractional inputs differs by one, silently corrupting counters and indexes.
Fix: the States.MathAdd intrinsic's rounding rule.
Traces: stepfunctions.math-add-rounds-half-way-arguments.

## Evidence
Cause 1 — expected ('FAILED', 'States.Runtime', "An error occurred while executing the state 'Admit' (entered at the event id #2). ToleratedFailureCount cannot be negative."); got ('FAILED', 'States.Runtime', "An error occurred while executing the state 'Admit' (entered at the event id #2). The value referenced by ToleratedFailureCountPath must be a non-negative number, but the value was: -1").
Cause 2 — a resolved tolerance of 101 gave status='SUCCEEDED' error=None cause=None; expected FAILED with 'States.Runtime'.
Cause 3 — MaxAttempts=2 should give 3 Map Runs, ListMapRuns gave 1; a retried Map expected two distinct Map Run ARNs, got 1.
Cause 4 — parent ended 'FAILED' / 'States.Runtime' / "state 'RunChild' starts a run-a-job integration inside a 'Map' iteration, which this emulator does not park at, so nothing was run for it".
Cause 5 — history was ['ExecutionStarted', 'MapStateEntered', 'MapStateStarted', 'MapStateFailed', 'ExecutionFailed']; expected ['ExecutionStarted', 'MapStateEntered', 'MapStateStarted', 'ExecutionFailed'].
Cause 6 — got {'status': 'FAILED', 'error': 'States.Runtime', 'cause': "An error occurred while executing the state 'Spread' (entered at the event id #2). Invalid path '$.items' : No results for path: $['items']"}; expected {'status': 'FAILED', 'error': 'States.ReferencePathConflict', 'cause': 'Unable to apply step "items" to input ["A","A"]'}.
Cause 7 — parent terminal not reached in 30 s; DescribeExecution still 'RUNNING'.
Cause 8 — p3: expected the integer 0, got -1.

## Steps to Reproduce
1. Cause 1/2: a DISTRIBUTED Map with ToleratedFailureCountPath resolving to -1, and one with ToleratedFailurePercentagePath resolving to 101; StartExecution and read DescribeExecution error/cause.
2. Cause 3: a Distributed Map with Retry MaxAttempts 2 whose attempts exceed the tolerated failure count; after the run, ListMapRuns on the execution.
3. Cause 4: an inline Map whose ItemProcessor holds a Task with Resource arn:aws:states:::states:startExecution.sync:2.
4. Cause 5: a Map whose ItemSelector evaluation fails; GetExecutionHistory and list the event types.
5. Cause 6: a Map with ItemsPath '$.items' started with a top-level array input.
6. Cause 7: a Distributed Map whose Map Run fails while children are still running; poll DescribeExecution on the parent.
7. Cause 8: a Pass state with States.MathAdd over half-way fractional arguments.
