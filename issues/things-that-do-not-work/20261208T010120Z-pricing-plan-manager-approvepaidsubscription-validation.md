Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Commit: c292da8b58046e5a07d69a447de2e1d1087c7c3f

# ApprovePaidSubscription skips the pending-scheduled-change refusal that this crate says every mutator states

_Filed: 2026-12-08T01:01:20Z_
_Operation: ApprovePaidSubscription | Class: validation_

> _Note: this issue was identified against the code base at commit `c292da8b58046e5a07d69a447de2e1d1087c7c3f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::scheduled_change_pending` is documented as the single constructor through which EVERY operation that changes a subscription refuses a record that already carries a pending change, and `CancelSubscription`'s own comment repeats that it is "the rule every mutator of a subscription states through the one shared constructor".

Four of the five mutators do state it: `CancelSubscription` and `UpdateSubscription` each test `record.scheduled_change.is_some()` directly, and `AssociateResourcesToSubscription` / `DisassociateResourcesFromSubscription` reach it through `state_admits_a_resource_change`'s `ResourceChangeRefusal::ChangePending` arm.

`ApprovePaidSubscription` states it nowhere. Its handler weighs only the record's status and then writes `record.status = Status::Active` — the word `scheduled_change` does not appear in the file at all. So the invariant the crate declares ("a change is never stacked on one the record already has pending") is not enforced on the approval path; it holds only as an accident of the status machine, because no current code path leaves a record in `PENDING_APPROVAL` while a `scheduled_change` is attached (`UpdateSubscription` requires `ACTIVE`, and `CancelSubscription`'s `PENDING_APPROVAL` branch deletes the record instead of scheduling). Any future change that schedules a change on a record awaiting approval — or that restores a record to `PENDING_APPROVAL` — makes the approval silently activate and bill a subscription whose cancellation or downgrade is pending, with no guard to stop it, while the four siblings would refuse.

## Evidence

The rule, as this crate states it:

`src/state.rs:585-593`
    /// How every operation that changes a subscription refuses one that is already applying a
    /// change of its own: the modelled `ConflictException` (HTTP 409, "The request conflicts
    /// with the current state of the resource"), whose `resourceId` is `@required` and names
    /// the subscription.
    ///
    /// A change cannot be stacked on a pending one — "You cannot update a subscription while a
    /// scheduled change is pending. To make a new change, first cancel the pending change
    /// using CancelSubscriptionChange" — so every mutator states it identically through this
    /// one constructor.

The four mutators that state it:

`src/ops/cancel_subscription.rs:231-243`
    // A change is never stacked on one the record already has pending: ... the rule every
    // mutator of a subscription states through the one shared constructor, so a record
    // already carrying a change answers this call the same conflict it answers the others with
    if record.scheduled_change.is_some() {
        return Err(CancelSubscriptionErrorModeled::ConflictException(
            crate::state::scheduled_change_pending(&arn),
        )
        .into());
    }

`src/ops/update_subscription.rs:253-258`
    if record.scheduled_change.is_some() {
        return Err(UpdateSubscriptionErrorModeled::ConflictException(
            crate::state::scheduled_change_pending(&arn),
        )
        .into());
    }

`src/state/subscription_resources.rs:338-341` (reached by Associate and Disassociate via `plan_resource_addition` / `plan_resource_removal`)
    // A subscription with a downgrade or a cancellation already scheduled is pending one.
    if record.scheduled_change.is_some() {
        return Err(ResourceChangeRefusal::ChangePending);
    }

The mutator that does not:

`src/ops/approve_paid_subscription.rs:213-228`
    if !crate::state::status_admits_change(
        crate::state::SubscriptionChange::Approval,
        record.status,
    ) {
        return Err(...status_admission_refusal(...)...);
    }

`src/ops/approve_paid_subscription.rs:227-228`
    record.status = crate::state::Status::Active;
    record.touch(now);

No `scheduled_change` check exists anywhere in `src/ops/approve_paid_subscription.rs`.

Test coverage: `tests/all/cancel_refused_while_a_change_is_pending.rs` pins the rule for `CancelSubscription`; `tests/all/resource_change_admission_rule.rs` pins it for the two resource mutators; `tests/all/approve_status_admission.rs` pins only the STATUS half for `ApprovePaidSubscription` (see its header, "a request that changes a stored subscription is weighed against the record's own STATUS"), so the pending-change half of the rule is unpinned for this operation.

## Steps to Reproduce

1. Read `src/state.rs:585-593`: `scheduled_change_pending` is documented as the refusal "every operation that changes a subscription" makes, "so every mutator states it identically through this one constructor".
2. Read `src/ops/cancel_subscription.rs:231-243` and `src/ops/update_subscription.rs:253-258`: both guard on `record.scheduled_change.is_some()` before writing.
3. Read `src/state/subscription_resources.rs:338-341`: `state_admits_a_resource_change` makes the same guard for `AssociateResourcesToSubscription` and `DisassociateResourcesFromSubscription`.
4. Read `src/ops/approve_paid_subscription.rs:154-234` in full: the handler resolves the record, checks only `status_admits_change(SubscriptionChange::Approval, record.status)`, then writes `record.status = Status::Active` at line 227. `scheduled_change` is never read.
5. Confirm the gap is unguarded rather than guarded elsewhere: `src/state/subscription_change_admission.rs:35-38` states explicitly that the pending-change question is NOT part of the status rule — "Whether a change may be STACKED on one the record already has pending is a question about the pending change rather than about the status ... [`super::scheduled_change_pending`] owns it" — so the status check at line 213 does not cover it.
6. Compare `tests/all/approve_status_admission.rs` (status only) with `tests/all/cancel_refused_while_a_change_is_pending.rs` (pending change) to see that no test exercises `ApprovePaidSubscription` against a record carrying a scheduled change.
