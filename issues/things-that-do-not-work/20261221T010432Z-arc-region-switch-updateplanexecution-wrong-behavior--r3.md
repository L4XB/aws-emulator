Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: e91a7ae5e51f4b99f7dd22d6461da0789d604bd3

# resume of a pausedByFailedStep execution silently steps over the failed step, through a fallback the code comments call unreachable

_Filed: 2026-12-21T01:04:32Z_
_Operation: UpdatePlanExecution | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e91a7ae5e51f4b99f7dd22d6461da0789d604bd3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdatePlanExecution(action="resume")` is admitted for every state in `PAUSED_EXECUTION_STATES`, which includes `pausedByFailedStep`. For such an execution the crate itself always clears `resumes_to`/`owed_on_resume` when it parks the execution on the failed step, so the resume always lands in the `unwrap_or_else`/`unwrap_or` fallback — the one the comment directly above it describes as belonging to "a step the service paused, which nothing here produces".

The effect is that `resume` becomes a second, undocumented way past a failed step: the execution goes to `inProgress`, the clock is owed `EXECUTION_START_SPAN`, and `advance_execution` then picks `next_unreached_step()`, which skips over the `failed` step entirely. The step is never marked `skipped` and no `stepSkipped` event is appended, so none of the accounting that `UpdatePlanExecutionStep(skip)` performs happens — even though the crate documents that skip as the way an operator gets past a `pausedByFailedStep`.

So three statements in this crate are mutually inconsistent with the code: (a) the fallback is reachable, not unreachable; (b) `resume` does not put the execution "back where it stood" — it moves it past where it stood; (c) `UpdatePlanExecutionStep(skip)` is not the way past the failed step, `resume` is also one, minus the step status and the event.

## Evidence

The state that makes the fallback reachable — `services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:2116`-`2122` (`Advance::ApprovalWindowClosed`):
```
            let name = self.mark_step(key, index, STEP_FAILED, at, true);
            if let Some(execution) = self.executions.get_mut(key) {
                execution.execution_state = PAUSED_BY_FAILED_STEP.to_string();
                execution.updated_at = at;
                execution.resumes_to = None;
                execution.owed_on_resume = None;
            }
```

The comment that denies it can happen — `state.rs:2341`-`2346`:
```
            ExecutionUpdate::Resume if execution.is_paused() => {
                // A state the pause did not record (a step the service paused, which
                // nothing here produces) resumes as an execution between steps, with the
                // clock owing it the next one.
                let resumed = execution
                    .resumes_to
                    .clone()
                    .unwrap_or_else(|| IN_PROGRESS.to_string());
                let owed = execution.owed_on_resume.unwrap_or(EXECUTION_START_SPAN);
```

`pausedByFailedStep` IS resumable — `state.rs:106` and `state.rs:1330`-`1332`:
```
pub const PAUSED_EXECUTION_STATES: &[&str] = &[PAUSED_BY_OPERATOR, PAUSED_BY_FAILED_STEP];
...
    pub fn is_paused(&self) -> bool {
        PAUSED_EXECUTION_STATES.contains(&self.execution_state.as_str())
    }
```

The handler doc the behaviour breaks — `src/ops/update_plan_execution.rs:9`:
```
//! Each action is admitted while the execution is still running, which is what this
//! operation updates: `pause` stops it, `resume` puts a paused one back where it stood,
```
and `state.rs:2290`-`2293`: "[`ExecutionUpdate::Resume`] puts a paused one ([`PAUSED_EXECUTION_STATES`]) back into the state the pause interrupted, with the clock owing it the remainder it had left, measured from this call."

The sibling path this one bypasses — `state.rs:2491`-`2496`: "[`StepUpdate::Skip`] takes the step out of the execution's way: it reports [`STEP_SKIPPED`] without having been performed, the execution is between steps again and the clock owes it the next one after [`EXECUTION_START_SPAN`] — which is how an operator gets a switch past the step that [`PAUSED_BY_FAILED_STEP`] stopped it on." That path writes the status and pushes `EVENT_STEP_SKIPPED` (`state.rs:2547`, `state.rs:2564`); the resume path writes neither.

Test coverage: the exits from `pausedByFailedStep` that ARE pinned are cancel and skip only — `tests/all/paused_step_operator_exits.rs:8`-`13` ("`CancelPlanExecution` ends it `canceled` ... taking the failed step out of the way with `UpdatePlanExecutionStep(skip)` lets the workflow run on"). `tests/all/plan_execution_update.rs:733`-`738` drives an execution to `pausedByFailedStep` and stops there without resuming, so no test pins what `resume` does from that state.

## Steps to Reproduce

1. CreatePlan with two workflows steps for `activate`: a `ManualApproval` step "Gate" with `timeoutMinutes: 1`, followed by any second step.
2. StartPlanExecution (action `activate`, targetRegion = the plan's other Region) and let the clock reach the gate, so the execution reports `pendingManualApproval` with "Gate" at `pendingApproval`.
3. Let the approval window close undecided: the execution reaches `pausedByFailedStep` and "Gate" reports `failed` (per `tests/all/approval_window_closure.rs:134`).
4. Call UpdatePlanExecution with `action: "resume"`. It answers 200 and appends `executionStarted`.
5. GetPlanExecution: the execution has moved on to the step behind "Gate" (or ended `completedWithExceptions`), while "Gate" still reports `failed` and ListPlanExecutionEvents carries no `stepSkipped` event for it — i.e. the workflow got past the failed step without the skip the crate documents as the way past it, and through the fallback `state.rs:2342`-`2344` says cannot be produced.
