Issue-Source: trace-sweep-divergence
Issue-Trace: cancel-pending-step-behind-running-step
Issue-Step: task#21
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cancel-pending-step-behind-running-step
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: elasticmapreduce|DescribeStep|2xx->2xx|$.Step.Status.StateChangeReason.Message
Issue-Key: elasticmapreduce|ListSteps|2xx->2xx|$.Steps[*].Status.StateChangeReason.Message
Issue-Key: elasticmapreduce|CancelSteps|2xx->2xx|$.CancelStepsInfoList[*].Reason
Issue-Commit: a13a75f09820eb6ccd8cb7fc3559c3b9fcad6955

# EMR step cancellation records no StateChangeReason and CancelSteps authors its own refusal reason

> _Note: this issue was identified against the code base at commit `a13a75f09820eb6ccd8cb7fc3559c3b9fcad6955`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStep

## Description
This issue bundles 3 net-new root causes in the EMR crate (service token `elasticmapreduce`) that share ONE fault: the step plane does not carry the human-readable reason text AWS attaches to step outcomes — it omits the reason on a cancelled step (on both the single-step and the list read) and, where it does produce reason text, it writes its own sentence instead of the service's. Every status matched (200->200); only body text diverges.

Cause 1 of 3: DescribeStep on a cancelled step omits the state-change reason message.
AWS: Smithy (com.amazonaws.emr#ElasticMapReduce) DescribeStep -> Step.Status: StepStatus{State, StateChangeReason: StepStateChangeReason{Code, Message}, FailureDetails, Timeline}; `StateChangeReason` is "The reason for the step execution status change" and its `Message` is "The descriptive message for the state change reason". Recorded behavior: a step cancelled through CancelSteps reports `Step.Status.StateChangeReason.Message` = `Cancelled by user` — wholly fixed text for that transition (no variable part, and no `Code` member).
Emulator: the member is absent (None) — the step reaches the cancelled state with no reason recorded.
Why: `StateChangeReason.Message` is how a client or operator distinguishes a user cancellation from a system-initiated one; with it absent, cancellation auditing and any runbook that reports why a step stopped gets null.
Fix: the step state machine in the EMR crate must stamp the state-change reason when CancelSteps transitions a step, and DescribeStep's projection must serialize it.
Traces: cancel-pending-step-behind-running-step#task#21.

Cause 2 of 3: ListSteps shows the same omission on the summary projection.
AWS: ListSteps -> Steps: StepSummaryList, each summary carrying the same StepStatus structure. Recorded behavior: `Steps[0].Status.StateChangeReason.Message` = `Cancelled by user`.
Emulator: absent (None), consistent with cause 1 — the reason is missing from state, so both projections lack it. It is listed separately because a fixer must re-replay the list read too: a fix applied only in DescribeStep's projection leaves ListSteps diverging.
Fix: ListSteps' step-summary projection in the EMR crate (plus the state fix of cause 1).
Traces: cancel-pending-step-behind-running-step#task#24.

Cause 3 of 3: CancelSteps' per-step failure reason is emulator-authored prose.
AWS: Smithy: CancelSteps(ClusterId required, StepIds required, StepCancellationOption) -> CancelStepsInfoList of CancelStepsInfo{StepId, Status (SUBMITTED|FAILED), Reason: "The reason for the failure if the CancelSteps request fails"}. Recorded behavior: cancelling a step that has already finished yields `CancelStepsInfoList[0].Reason` = `Cannot cancel the step. It is already COMPLETED.` — fixed text `Cannot cancel the step. It is already ` + the step's current state from emulator state + `.`
Emulator: `Reason` = `Step <stepId> is in state <STATE> and can no longer be cancelled` — a different sentence, naming the step id and omitting the trailing period form AWS uses.
Why: `Reason` is the only explanation of a per-step FAILED entry in a batch cancel; clients and operators that match or display it do not recognise the emulator's wording, and a wrapper that parses the state out of the sentence reads the wrong position.
Fix: CancelSteps' handler in the EMR crate — render AWS's sentence with the step's current state interpolated.
Traces: cancel-pending-step-behind-running-step#task#23.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the booted emulator (759 steps, 705 passed, 53 mismatched, score 92.9%, emulator_up true, bootstrap_signal false). All 3 clusters are net-new: empty `stub_path`, empty `owned_by`; all are 200->200 body divergences in fixture cancel-pending-step-behind-running-step.

1. task#21 DescribeStep: `$.Step.Status.StateChangeReason.Message: missing (expected 'Cancelled by user', got None)`; divergence_key service=elasticmapreduce|DescribeStep|status=200->200|keys=$.Step.Status.StateChangeReason.Message.
2. task#24 ListSteps: `$.Steps[0].Status.StateChangeReason.Message: missing (expected 'Cancelled by user', got None)`; divergence_key service=elasticmapreduce|ListSteps|status=200->200|keys=$.Steps[0].Status.StateChangeReason.Message.
3. task#23 CancelSteps: `$.CancelStepsInfoList[0].Reason: value_mismatch (expected 'Cannot cancel the step. It is already COMPLETED.', got 'Step s-0000000000001 is in state COMPLETED and can no longer be cancelled')`; divergence_key service=elasticmapreduce|CancelSteps|status=200->200|keys=$.CancelStepsInfoList[0].Reason. `s-0000000000001` is this run's generated step id and is not part of the requirement; `COMPLETED` is the variable part of AWS's sentence, read from the step's state.

## Steps to Reproduce
Boot the emulator and replay these steps from wire trace set simparity-wire-aws-v1 (service token `elasticmapreduce`), fixture cancel-pending-step-behind-running-step:
1. task#21 — after cancelling a pending step, call DescribeStep and assert `Step.Status.StateChangeReason.Message` == `Cancelled by user`.
2. task#24 — call ListSteps for the same cluster and assert the cancelled step's summary carries the same `Status.StateChangeReason.Message`.
3. task#23 — call CancelSteps for a step already in COMPLETED and assert `CancelStepsInfoList[0].Reason` == `Cannot cancel the step. It is already COMPLETED.` (fixed sentence with the step's current state interpolated; the step id must not appear in it).
