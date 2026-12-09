Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 34194ee937985e87c208eeee900bb97323ac721d

# Map an operation's terminal status to an OperationEventStatus in one place

_Filed: 2026-12-08T09:01:45Z_
_Operation: ListOperationEvents | Class: maintainability_

> _Note: this issue was identified against the code base at commit `34194ee937985e87c208eeee900bb97323ac721d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The rule that turns a `StoredOperation`'s `OperationStatus` into the `OperationEventStatus` of a milestone (SUCCESS -> COMPLETED, ERROR -> FAILED, anything else -> still running) is written twice in `src/state.rs`, once for the milestone of a target resource (`OperationTarget::milestone`) and once for the operation's own terminal milestone (`StoredOperation::events`). Both copies are reached by the same call: `ListOperationEvents` projects every milestone of one record through `StoredOperation::events`, which calls `OperationTarget::milestone` for each target and then applies its own copy for the terminal milestone. Because the two readings of the one rule sit in separate `match`/`if` chains over the same `OPERATION_STATUS_*` constants, a change to what a status means for a milestone (another `OperationStatus` value, or a different event status for one) has to be made in both or the target milestones and the operation's own milestone will disagree about the same record. Unifying them is behaviour-preserving: both copies already agree, so every response and every existing test stays byte-identical.

## Evidence

Copy 1 — the target milestone, `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:1753`:
```
        match operation_status {
            OPERATION_STATUS_SUCCESS => (OPERATION_EVENT_STATUS_COMPLETED, None, operation_ended_at),
            OPERATION_STATUS_ERROR => (
                OPERATION_EVENT_STATUS_FAILED,
                operation_status_message,
                operation_ended_at,
            ),
            // Work that is still running has no status to explain.
            _ => (OPERATION_EVENT_STATUS_IN_PROGRESS, None, self.asked_at),
        }
```

Copy 2 — the operation's own terminal milestone, `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:1852`:
```
        let terminal = if self.status == OPERATION_STATUS_SUCCESS {
            Some((OPERATION_EVENT_STATUS_COMPLETED, "completed"))
        } else if self.status == OPERATION_STATUS_ERROR {
            Some((OPERATION_EVENT_STATUS_FAILED, "failed"))
        } else {
            None
        };
```

Both are reached from the one projection `ListOperationEvents` uses — `services/service-com-amazonaws-ssmsap-ssmsap/src/ops/list_operation_events.rs:207`:
```
        let matching: Vec<(String, OperationEvent)> = operation
            .events()
```
and `state.rs:1838`: `for target in &self.targets { let (status, status_message, timestamp) = target.milestone(&self.status, ended_at, self.status_message.clone());`

The crate already states this convention for its other shared rules, e.g. `state.rs:4152`: "One variant per handler that has to refuse a request because work is already under way on the application it names, so the condition AND its wording have a single construction site".

Test coverage that pins both copies and must stay unchanged:
- `services/service-com-amazonaws-ssmsap-ssmsap/tests/all/list_operation_events.rs:338` — `assert_event(label, &events[0], &settled, OPERATION_EVENT_STATUS_IN_PROGRESS, "StartTime");` / `:339` `assert_event(label, &events[1], &settled, OPERATION_EVENT_STATUS_COMPLETED, "EndTime");` and `:399` `OPERATION_EVENT_STATUS_FAILED.to_string(),` (copy 2).
- `services/service-com-amazonaws-ssmsap-ssmsap/tests/all/operation_event_resources.rs:257` — `OPERATION_EVENT_STATUS_IN_PROGRESS, "case {case}: work EC2 accepted and has not finished is IN_PROGRESS, got {event:?}"` and `:294` `OPERATION_EVENT_STATUS_COMPLETED, "case {case}: work EC2 carried out is COMPLETED once the stop is, got {event:?}"` (copy 1).

## Steps to Reproduce

1. Open `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs` and read `OperationTarget::milestone` at lines 1740-1763: it maps `OPERATION_STATUS_SUCCESS` -> `OPERATION_EVENT_STATUS_COMPLETED`, `OPERATION_STATUS_ERROR` -> `OPERATION_EVENT_STATUS_FAILED`, everything else -> `OPERATION_EVENT_STATUS_IN_PROGRESS`.
2. Read `StoredOperation::events` at lines 1852-1858 in the same file: it applies the identical mapping again with an `if`/`else if`/`else` chain over the same two constants.
3. Confirm both are on the one path `ListOperationEvents` takes: `src/ops/list_operation_events.rs:207` calls `operation.events()`, which calls `target.milestone(..)` per target (state.rs:1838) and then its own copy for the terminal milestone (state.rs:1859).
4. Note that adding a value to the model's `OperationStatus` enum, or changing which `OperationEventStatus` a status maps to, requires editing both sites or the target milestones and the operation's own milestone of one record will report different statuses for the same `OperationStatus`.
5. Fix by giving the mapping one construction site that both callers use, leaving every response and the assertions in `tests/all/list_operation_events.rs` and `tests/all/operation_event_resources.rs` unchanged.
