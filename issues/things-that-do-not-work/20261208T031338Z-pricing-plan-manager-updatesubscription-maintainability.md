Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: 3e7c5d492e20385fa2fa494e463fc0e0ab89155e

# State the "no change stacked on a pending change" gate once instead of in three places

_Filed: 2026-12-08T03:13:38Z_
_Operation: UpdateSubscription | Class: maintainability_

> _Note: this issue was identified against the code base at commit `3e7c5d492e20385fa2fa494e463fc0e0ab89155e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The rule "a mutator refuses a subscription that already carries a scheduled change, with ConflictException" is implemented as a branch in THREE separate places in this crate:

1. `src/ops/update_subscription.rs:253` — `if record.scheduled_change.is_some() { ... ConflictException(scheduled_change_pending(&arn)) }`
2. `src/ops/cancel_subscription.rs:238` — the byte-for-byte same branch, differing only in the operation's error-enum name.
3. `src/state/subscription_resources.rs:339` — `state_admits_a_resource_change` returns `ResourceChangeRefusal::ChangePending`, which `into_modelled` maps to the same `scheduled_change_pending(arn)` constructor, serving `AssociateResourcesToSubscription` and `DisassociateResourcesFromSubscription`.

Only the MESSAGE is shared (`crate::state::scheduled_change_pending`); the predicate and the class choice are copied. That is exactly the drift this crate factors out everywhere else: the status half of the same question is stated once in `subscription_change_admission::admits`, the precondition half once in `PreconditionFailure::into_operation_error`, and the resource-change half once in `ResourceChangeError::into_operation_error` — each with a comment saying why it must not be repeated per handler. The pending-change half is the one that was left duplicated, so a change to it (for example adding a condition, or moving the class) has to be made in three files, and copies 1 and 2 can silently diverge from copy 3.

The fix is a single shared predicate in `crate::state` (e.g. `pending_change_refusal(record, arn) -> Option<ConflictException>`) that the two handlers and `state_admits_a_resource_change` all call. Every response byte, every status code and every existing test must stay unchanged — this is a refactor with no behavioural component.

## Evidence

The crate states the principle it breaks here, in the module that owns the sibling half of the same question:

`src/state/subscription_change_admission.rs:35-38`:
```
//! Whether a change may be STACKED on one the record already has pending is a question
//! about the pending change rather than about the status, and it is the modelled conflict
//! (`ConflictException`, HTTP 409) rather than this refusal: [`super::scheduled_change_pending`]
//! owns it.
```
and `src/state.rs:532-537` for the pattern it uses for every other shared rule:
```
/// Which class each arm is answered with is ONE rule, the same for every operation that
/// resolves a subscription for a mutation ... so it is stated here rather than once per
/// handler: an operation names only its own two constructors, and an arm added to this enum,
/// or a change of which class an arm answers with, is made in a single place instead of
/// having to be repeated in each handler that could drift from it.
```

The three copies of the pending-change gate:

`src/ops/update_subscription.rs:251-258`:
```
        // "You cannot update a subscription while a scheduled change is pending. To make
        // a new change, first cancel the pending change using CancelSubscriptionChange."
        if record.scheduled_change.is_some() {
            return Err(UpdateSubscriptionErrorModeled::ConflictException(
                crate::state::scheduled_change_pending(&arn),
            )
            .into());
        }
```

`src/ops/cancel_subscription.rs:238-243`:
```
        if record.scheduled_change.is_some() {
            return Err(CancelSubscriptionErrorModeled::ConflictException(
                crate::state::scheduled_change_pending(&arn),
            )
            .into());
        }
```

`src/state/subscription_resources.rs:338-341`:
```
    // A subscription with a downgrade or a cancellation already scheduled is pending one.
    if record.scheduled_change.is_some() {
        return Err(ResourceChangeRefusal::ChangePending);
    }
```
(with `src/state/subscription_resources.rs:256-258` mapping `ChangePending` to `ResourceChangeError::Conflict(scheduled_change_pending(arn))`.)

Test coverage that must stay green and unchanged:
- `tests/all/cancel_refused_while_a_change_is_pending.rs:55-58` pins the shared sentence, and its header (lines 33-35) states "A fourth assertion compares the answers of all four mutators of one record, so no two of them can come to disagree about whether it admits another change" — i.e. a test exists precisely because these copies can drift.
- `tests/all/resource_change_admission_rule.rs:141-147` pins `(409, "ConflictException", "the subscription has a scheduled change pending; cancel it with CancelSubscriptionChange before making another change")` for the resource path.
- `tests/all/cancel_change_refusal_classification.rs:245-269` pins the 409 + `resourceId` for `UpdateSubscription` on a record with a pending downgrade.
- `tests/all/subscription_lifecycle.rs:3058` pins the same sentence end-to-end.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-pricingplanmanager-awspricingplanmanager/src/ops/update_subscription.rs` and read lines 251-258: the pending-change gate and its `ConflictException` construction.
2. Open `src/ops/cancel_subscription.rs` lines 238-243: the identical gate, only the error-enum name differs.
3. Open `src/state/subscription_resources.rs` lines 338-341 and 256-258: the same gate again, for the two resource operations, routed through `ResourceChangeRefusal::ChangePending` to the same message constructor.
4. Compare with how the crate states the sibling rules once: `src/state/subscription_change_admission.rs:126-128` (`admits`) and `src/state.rs:538-549` (`PreconditionFailure::into_operation_error`), whose doc comments (quoted above) say such a rule must not be repeated per handler.
5. Note that a change to the gate (an added condition, or a different error class) today requires editing three files; the copies in the two handlers have no shared call site with the third.
