Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: e8126d994f14f9f59384acf2cea5d9f87069b9e2

# Skipping an already-failed earlier step destroys the approval a later step is waiting on, reporting its window as closed

_Filed: 2026-12-20T15:50:32Z_
_Operation: UpdatePlanExecutionStep | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e8126d994f14f9f59384acf2cea5d9f87069b9e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`apply_step_update`'s `Skip` arm decides what to do from the named step's STATUS alone; it never checks that the step it resolved is the step the execution is actually standing on. Because `SETTLED_STEP_STATUSES` deliberately excludes `failed` (so an operator can get a switch past the step a failure paused it on), a skip aimed at a step that failed EARLIER — one the execution has already been resumed past — is accepted, and its side effects are applied to the whole execution: `execution_state` is overwritten with `inProgress` and `schedule(key, Some(now + EXECUTION_START_SPAN))` REPLACES whatever deadline the clock was holding.

When the execution is at that moment `pendingManualApproval` on a LATER step, the deadline being replaced is that step's approval window (`schedule(key, Some(due + window))`). The 60-minute window is therefore cut to `EXECUTION_START_SPAN` (500 ms). At the next settle, `advance_execution` sees `step_awaiting_approval()` still pointing at that later step and takes the `ApprovalWindowClosed` branch: the step is written `failed` with `APPROVAL_TIMEOUT_REASON` ("was neither approved nor declined inside the approval window its execution block configures") and the execution drops to `pausedByFailedStep` — even though the window had barely opened and nobody declined anything.

Two defects fall out of the one write: (1) a step that was waiting for `ApprovePlanExecutionStep` is silently failed and the pending decision is lost, with an event whose stated reason did not happen; (2) between the skip and the settle the record is self-contradictory — `executionState: inProgress` while `stepStates[i].status` is still `pendingApproval` — a combination `advance_execution` itself never produces.

The crate states the intended scope of the action and the code under it does not hold to it: the method's own doc says the skip is "how an operator gets a switch past the step that [`PAUSED_BY_FAILED_STEP`] stopped it on", and the `SETTLED_STEP_STATUSES` doc justifies excluding `failed` by exactly that case ("the step an execution stops ON"). Here the execution is not stopped on the named step at all.

## Evidence

The `Skip` arm, which branches on the step's status and nothing about where the execution stands — services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:2539-2570:
```
        match update {
            StepUpdate::Skip => {
                if status == STEP_NOT_STARTED {
                    return StepUpdateOutcome::StepNotStarted;
                }
                if SETTLED_STEP_STATUSES.contains(&status.as_str()) {
                    return StepUpdateOutcome::StepEnded { status };
                }
                let name = self.mark_step(key, index, STEP_SKIPPED, at, true);
...
                    } else {
                        execution.execution_state = IN_PROGRESS.to_string();   // state.rs:2559
...
                if !held_by_operator {
                    // The step is out of the way: the clock owes the execution the next
                    // one, so a caller reading straight after the skip still sees the
                    // execution between steps.
                    self.schedule(key, Some(now + EXECUTION_START_SPAN));       // state.rs:2569
                }
```

The method's own doc, which scopes the action to the step the execution is stopped on — state.rs:2491-2496:
```
    /// * [`StepUpdate::Skip`] takes the step out of the execution's way: it reports
    ///   [`STEP_SKIPPED`] without having been performed, the execution is between steps
    ///   again and the clock owes it the next one after [`EXECUTION_START_SPAN`] — which
    ///   is how an operator gets a switch past the step that [`PAUSED_BY_FAILED_STEP`]
    ///   stopped it on. A step the clock has NOT reached has nothing to take out of the
    ///   way yet ([`StepUpdateOutcome::StepNotStarted`]).
```

Why `failed` is not treated as settled — state.rs:217-225:
```
/// The `StepStatus` values an operator call can no longer move a step out of: ...
/// [`STEP_FAILED`] is deliberately NOT one of them: a step that reached a negative outcome
/// of its own is the step an execution stops ON ([`PAUSED_BY_FAILED_STEP`]), and taking it
/// out of the way is how an operator gets the switch past it.
pub const SETTLED_STEP_STATUSES: &[&str] = &[STEP_COMPLETED, STEP_SKIPPED, STEP_CANCELED];
```

The lookup that hands the skip an occurrence the execution is NOT standing on — state.rs:1407-1415 (second fallback of `step_named`):
```
            .or_else(|| {
                occurrences()
                    .find(|(_, step)| {
                        step.status
                            .as_deref()
                            .is_none_or(|status| !SETTLED_STEP_STATUSES.contains(&status))
                    })
                    .map(|(index, _)| index)
            })
```

The deadline it overwrites, and what that deadline means — state.rs:2024-2026:
```
                // The clock owes the window's end, not the outcome: until then this is a
                // call (`ApprovePlanExecutionStep`) the execution is waiting for.
                self.schedule(key, Some(due + window));
```
and `schedule` drops the previous one — state.rs:2640-2648:
```
    fn schedule(&mut self, key: &(String, String), due: Option<SystemTime>) {
        let previous = self
            .executions
            .get(key)
            .and_then(|execution| execution.outcome_due_at);
        if let Some(previous) = previous {
            self.due_transitions
                .remove(&(previous, key.0.clone(), key.1.clone()));
        }
```

What then fires on the later step — state.rs:1983-1984 and state.rs:2110-2134:
```
        } else if let Some(index) = execution.step_awaiting_approval() {
            Advance::ApprovalWindowClosed(index)
```
```
            Advance::ApprovalWindowClosed(index) => {
                // The window the step's own execution block configures closed with no
                // decision in it: ...
                let name = self.mark_step(key, index, STEP_FAILED, at, true);
                if let Some(execution) = self.executions.get_mut(key) {
                    execution.execution_state = PAUSED_BY_FAILED_STEP.to_string();
...
                    Some(APPROVAL_TIMEOUT_REASON.to_string()),
```

The state that makes it reachable — a `resume` lifts `pausedByFailedStep` and the failed step keeps its status: state.rs:106 `pub const PAUSED_EXECUTION_STATES: &[&str] = &[PAUSED_BY_OPERATOR, PAUSED_BY_FAILED_STEP];` and state.rs:2341-2356 (`ExecutionUpdate::Resume if execution.is_paused()` → `IN_PROGRESS` + `schedule(key, Some(now + owed))`), with state.rs:99-102 naming `UpdatePlanExecution`'s `resume` as one of the operator calls that move such an execution on.

The entry point — src/ops/update_plan_execution_step.rs:179 `match store.apply_step_update(&key, update, &input.step_name, comment, now)` with `StepUpdateOutcome::Applied => Ok(UpdatePlanExecutionStepOutput {})` at line 180 (HTTP 200).

Test coverage: tests/all/approval_window_closure.rs:205-343 ("RULE 2: the operator can skip the failed step and the switch carries on") only skips the failed step while the execution is still standing on it (`paused_on_an_undecided_gate`), and tests/all/duplicate_step_names.rs:244-361 only skips the occurrence the execution is paused on. No test exercises a skip aimed at a failed step the execution has been resumed PAST, so nothing pins the behaviour or states a reason for it.

## Steps to Reproduce

1. CreatePlan with two distinct Regions and one `activate` workflow holding two manual-approval steps, "First" (timeoutMinutes 60) then "Second" (timeoutMinutes 60).
2. StartPlanExecution(planArn, targetRegion, action="activate"); wait past EXECUTION_START_SPAN so "First" reports `pendingApproval`.
3. Let "First"'s 60-minute approval window close undecided: GetPlanExecution reports `executionState: pausedByFailedStep` and `stepStates[0].status: failed`.
4. UpdatePlanExecution(planArn, executionId, action="resume") — 200. The clock moves on: GetPlanExecution now reports `executionState: pendingManualApproval`, `stepStates[0].status: failed`, `stepStates[1].status: pendingApproval`, and "Second" has a fresh 60-minute window.
5. UpdatePlanExecutionStep(planArn, executionId, stepName="First", actionToTake="skip", comment="x") — answers 200.
6. Read GetPlanExecution immediately: `executionState` is `inProgress` while `stepStates[1].status` is still `pendingApproval` — a combination no clock transition produces.
7. Wait ~EXECUTION_START_SPAN (500 ms) and read again. Expected (per state.rs:2491-2496, the skip takes out of the way the step the execution is stopped on, and per state.rs:2024-2026 the clock owes "Second"'s window its full end): "Second" is still `pendingApproval` with its window intact. Actual: `stepStates[1].status: failed` and `executionState: pausedByFailedStep`, with a `stepFailed` event carrying APPROVAL_TIMEOUT_REASON ("neither approved nor declined inside the approval window its execution block configures") although the window had run for under a second.
8. ApprovePlanExecutionStep(planArn, executionId, stepName="Second", approval="approve") now refuses — the decision the execution was waiting for is gone.
