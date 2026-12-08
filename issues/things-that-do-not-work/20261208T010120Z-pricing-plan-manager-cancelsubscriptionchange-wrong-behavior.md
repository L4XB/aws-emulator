Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Commit: c292da8b58046e5a07d69a447de2e1d1087c7c3f

# Five mutators read the clock BEFORE taking the store guard, breaking the crate's own "a write is dated inside its own guard" rule

_Filed: 2026-12-08T01:01:20Z_
_Operation: CancelSubscriptionChange | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `c292da8b58046e5a07d69a447de2e1d1087c7c3f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states one rule about when a handler reads the clock: the instant a call brings the store up to, and dates its write by, must be read INSIDE the guard that performs the write. `AssociateResourcesToSubscription`, `CreateSubscription`, `GetSubscription` and `ListSubscriptions` all do that — `state.lock()` first, `crate::state::now()` second.

Five handlers do the opposite: `CancelSubscriptionChange`, `CancelSubscription`, `UpdateSubscription`, `ApprovePaidSubscription` and `DisassociateResourcesFromSubscription` read `crate::state::now()` on the statement BEFORE `state.lock()`, and then hand that value to `store.apply_due_changes(now)` and to the write (`record.touch(now)` / `record.begin_sync(now)` / `ScheduledChangeRecord::pending_cancellation(now)`).

Acquiring the mutex can block, so the instant these five use can precede the instant they actually hold the store. Two consequences follow, both of which the rule exists to prevent:

1. `apply_due_changes` is handed a stale instant, so a change the clock had ALREADY made due while the call waited for the guard is not materialised before the handler weighs the record. In `CancelSubscriptionChange` this bypasses a documented refusal: a change whose `confirm_at` passed during the wait is still read as unconfirmed, so `change.effective_date()` returns `None`, the processing-window branch is skipped entirely, and the change is cancelled even though the service had already dated it — the model's "You cannot cancel a scheduled change close to its effective date" is not weighed at all.
2. The record is stamped with "an instant the call had already left behind", which is the exact phrasing the test suite uses for the thing it forbids.

The fix is the one the four sibling handlers already show: take the guard, then read the clock, then `apply_due_changes` and write with that instant. No response field or existing test changes for an uncontended call.

## Evidence

The rule, stated by this crate's own test suite:

`tests/all/a_write_is_dated_inside_its_own_guard.rs:3`
    //! A write is dated by a clock read taken INSIDE the guard that performs it.

`tests/all/a_write_is_dated_inside_its_own_guard.rs:8-11`
    //! across that call — reads the clock again in the guard it writes under, and dates the
    //! record it stores by that instant rather than by one read before it suspended. The store
    //! is brought up to the same instant, so one call never advances the store to one instant
    //! and stamps the record it inserts with another.

The handlers that follow it (clock read AFTER the lock):

`src/ops/associate_resources_to_subscription.rs:264-271`
    let mut store = state.lock();
    ...
    let applied_at = crate::state::now();
    store.apply_due_changes(applied_at);
with the comment at the same site: "The instant is read HERE and is the one the write below is dated by"

`src/ops/get_subscription.rs:169-172`
    let mut store = state.lock();
    ...
    store.apply_due_changes(crate::state::now());

`src/ops/list_subscriptions.rs:180-183`
    let mut store = state.lock();
    ...
    store.apply_due_changes(crate::state::now());

The five that break it (clock read BEFORE the lock):

`src/ops/cancel_subscription_change.rs:188-190`
    let now = crate::state::now();
    let mut store = state.lock();
    store.apply_due_changes(now);

`src/ops/cancel_subscription.rs:192-194` — same three lines
`src/ops/update_subscription.rs:198-200` — same three lines
`src/ops/approve_paid_subscription.rs:185-187` — same three lines
`src/ops/disassociate_resources_from_subscription.rs:220-222` — same three lines, and the write that follows at line 260 is `record.begin_sync(now)` with that same pre-guard instant

The refusal that goes unweighed when `apply_due_changes` is handed a stale instant:

`src/ops/cancel_subscription_change.rs:226-241`
    if let Some(effective) = change.effective_date() {
        if effective.secs().saturating_sub(now.secs()) < CHANGE_PROCESSING_WINDOW_SECONDS {

`src/state.rs:268-270`
    pub fn effective_date(&self) -> Option<DateTime> {
        self.confirmed.then_some(self.takes_effect_at)
    }

`src/state.rs:788-790` — the confirmation that the stale instant misses
    if !change.confirmed && instant_key(change.confirm_at) <= instant_key(now) {
        change.confirmed = true;
    }

Test coverage: `tests/all/a_write_is_dated_inside_its_own_guard.rs` states the rule but its rows exercise only `CreateSubscription` and `AssociateResourcesToSubscription` (see its `enum Writer` at lines 132-141), so the five handlers above are unpinned by it. `tests/all/scheduled_change_confirmation.rs` drives the confirmation path but never under lock contention.

## Steps to Reproduce

1. Read `tests/all/a_write_is_dated_inside_its_own_guard.rs:3` and lines 8-11: the stated rule is that the instant a write is dated by, and the instant the store is brought up to, are read inside the guard that performs the write.
2. Read `src/ops/associate_resources_to_subscription.rs:264-271`, `src/ops/get_subscription.rs:169-172` and `src/ops/list_subscriptions.rs:180-183`: each takes `state.lock()` first and reads `crate::state::now()` afterwards.
3. Read `src/ops/cancel_subscription_change.rs:188-190`, `src/ops/cancel_subscription.rs:192-194`, `src/ops/update_subscription.rs:198-200`, `src/ops/approve_paid_subscription.rs:185-187` and `src/ops/disassociate_resources_from_subscription.rs:220-222`: each reads `crate::state::now()` on the statement before `state.lock()`.
4. Follow that stale instant into `store.apply_due_changes(now)` and into `src/state.rs:788-790`: a change whose `confirm_at` fell between the clock read and the guard acquisition is left `confirmed == false`.
5. Follow the unconfirmed change into `src/ops/cancel_subscription_change.rs:226-241`: `change.effective_date()` (src/state.rs:268-270) returns `None`, so the processing-window refusal branch is skipped for a change the service had already dated — the refusal the operation's own doc note describes is never weighed.
6. Contrast with `AssociateResourcesToSubscription`, which re-reads the clock under the guard it writes in (lines 264-271) so its `apply_due_changes` and its write name the same, post-acquisition instant.
