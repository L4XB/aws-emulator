Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Commit: d674d53f7514a09407c5057492e6cd302bf9b150

# Date the write with a clock read taken inside the guard it lands in, as the crate's other writers do

_Filed: 2026-12-08T07:10:45Z_
_Operation: UpdateSubscription | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d674d53f7514a09407c5057492e6cd302bf9b150`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states — and tests — one rule about how a write is dated: the instant a handler stamps a record with, and brings the store up to, is read INSIDE the store guard the write lands in. `CreateSubscription` and `AssociateResourcesToSubscription` follow it (they re-read the clock after taking the write guard and hand that instant to both `apply_due_changes` and the write). Five sibling mutators — `UpdateSubscription`, `CancelSubscription`, `CancelSubscriptionChange`, `ApprovePaidSubscription` and `DisassociateResourcesFromSubscription` — instead read `crate::state::now()` BEFORE `state.lock()` and then use that pre-guard instant for everything: `store.apply_due_changes(now)`, `record.touch(now)`, `ScheduledChangeRecord::pending_downgrade(now, ..)` / `pending_cancellation(now)` (whose `takes_effect_at`/`confirm_at`/`due_at` are derived from it and whose `effectiveDate` is published on the wire) and `record.begin_sync(now)`.

Two consequences follow from the gap between that read and the lock acquisition (the handler can wait arbitrarily long for the guard — the crate's own test holds the guard while the clock runs on):

1. the store is brought up to a stale instant, so a scheduled change the clock has already made due is NOT materialised before the record is weighed. `UpdateSubscription`/`CancelSubscription` then answer the `ConflictException` "the subscription has a scheduled change pending" for a change that was due before the guard was taken, and `DisassociateResourcesFromSubscription` likewise refuses on a record the clock had already moved past;
2. `updatedAt`, the pending change's `takes_effect_at`/`confirm_at`/`due_at` and the `SYNC_IN_PROGRESS` completion instant all name a moment before the state the write actually lands in, i.e. the record is dated by a clock read the call had already left behind — exactly what the crate's rule exists to prevent.

The fix is to move the `crate::state::now()` read below `state.lock()` in those five handlers, as `CreateSubscription`/`AssociateResourcesToSubscription` already do; no response any existing test asserts changes.

## Evidence

The rule, stated without qualification by this crate's own test module header — `tests/all/a_write_is_dated_inside_its_own_guard.rs:3-11`:

    //! A write is dated by a clock read taken INSIDE the guard that performs it.
    //!
    //! RULE: the instants a subscription publishes name when the record was written, so a
    //! handler that gives up the store guard in the middle of a call ... reads the clock again in the guard it writes under, and dates the
    //! record it stores by that instant rather than by one read before it suspended. The store
    //! is brought up to the same instant, so one call never advances the store to one instant
    //! and stamps the record it inserts with another.

The two writers that follow it — `src/ops/create_subscription.rs:326-333`:

    // ... The instant is read HERE and is the one the
    // mint below is dated by, so the subscription this call stores is dated from the
    // state it lands in rather than from an instant the gate has since left behind,
    // exactly as `AssociateResourcesToSubscription` dates the change it starts.
    let applied_at = crate::state::now();
    store.apply_due_changes(applied_at);

and `src/ops/associate_resources_to_subscription.rs:265-271`:

    // ... The instant is read
    // HERE and is the one the write below is dated by, so the change this call starts
    // is owed its span from the state it lands in rather than from an instant the gate
    // has since left behind.
    let applied_at = crate::state::now();
    store.apply_due_changes(applied_at);

The five that break it, each reading the clock before the guard and dating the write with it:

* `src/ops/update_subscription.rs:198-200` `let now = crate::state::now();` / `let mut store = state.lock();` / `store.apply_due_changes(now);` — then `src/ops/update_subscription.rs:296-301` `record.scheduled_change = Some(crate::state::ScheduledChangeRecord::pending_downgrade(now, plan_tier, usage_level)); record.touch(now);` and `:316` `record.touch(now);`
* `src/ops/cancel_subscription.rs:192-194`, then `:263-266` `record.scheduled_change = Some(crate::state::ScheduledChangeRecord::pending_cancellation(now)); record.touch(now);`
* `src/ops/cancel_subscription_change.rs:188-190`, then `:248` `record.touch(now);`
* `src/ops/approve_paid_subscription.rs:185-187`, then `:227-228` `record.status = crate::state::Status::Active; record.touch(now);`
* `src/ops/disassociate_resources_from_subscription.rs:220-222`, then `:258-261` `record.resource_arns = retained; record.begin_sync(now);`

That the pre-guard instant really decides published values: `src/state.rs:287-298` `pending_cancellation` derives `takes_effect_at: end_of_billing_period(now)`, `confirm_at: confirmation_due(now)`, `due_at: cancellation_due(now)` from it, and `src/state.rs:483-486` `pub fn touch(&mut self, now: DateTime) { self.updated_at = now; ... }` writes it straight into the wire member documented as "The date and time when the subscription was last modified" (`smithy_query(query="shape", shape="Subscription")`, member `updatedAt`).

Test coverage: `tests/all/a_write_is_dated_inside_its_own_guard.rs` drives only the two gate-suspending writers (`enum Writer { Create, Associate { .. } }`, `:132-141`), so the five handlers above are not held to the rule the same file states; `tests/all/subscription_lifecycle.rs`, `tests/all/scheduled_change_confirmation.rs` and `tests/all/update_subscription_status_admission.rs` exercise them without asserting which guard their instant came from.

## Steps to Reproduce

1. Read `tests/all/a_write_is_dated_inside_its_own_guard.rs:3-11`: the crate's rule is that a write is dated by a clock read taken inside the guard that performs it, and that the store is brought up to that same instant.
2. Read `src/ops/create_subscription.rs:332-333` and `src/ops/associate_resources_to_subscription.rs:270-271`: both take `let applied_at = crate::state::now();` AFTER `state.lock()` and use it for `apply_due_changes` and for the write.
3. Read `src/ops/update_subscription.rs:198-200` (and the identical pattern at `cancel_subscription.rs:192-194`, `cancel_subscription_change.rs:188-190`, `approve_paid_subscription.rs:185-187`, `disassociate_resources_from_subscription.rs:220-222`): `crate::state::now()` is read BEFORE `state.lock()`.
4. Follow that `now` into the write: `update_subscription.rs:296-301` dates the pending `DOWNGRADE` (and `updatedAt`) with it, `cancel_subscription.rs:263-266` dates the pending `CANCELLATION` with it, `disassociate_resources_from_subscription.rs:260` starts the `SYNC_IN_PROGRESS` span from it, `approve_paid_subscription.rs:228` and `cancel_subscription_change.rs:248` stamp `updatedAt` with it.
5. Hold the store guard the way `write_while_the_store_is_held` in `tests/all/a_write_is_dated_inside_its_own_guard.rs:94-130` does, let the clock advance, then release it while one of those five calls is blocked: the record it writes is dated before the instant observed while the guard was still held, and `apply_due_changes` ran against that same stale instant, so a change that fell due in the meantime was not materialised before the record was weighed.
