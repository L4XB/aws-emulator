Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Commit: 557e7db266743d7edd9e5ae1546edac1c284620e

# State the status-admission gate once, the way the sibling pending-change gate already is, instead of pairing admits()/refusal() in four handlers

_Filed: 2026-12-25T07:39:34Z_
_Operation: CancelSubscription | Class: maintainability_

> _Note: this issue was identified against the code base at commit `557e7db266743d7edd9e5ae1546edac1c284620e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The status half of "does this record admit this change?" is asked by every mutator as TWO separate calls that each handler must keep in agreement: `crate::state::status_admits_change(CHANGE, record.status)` for the predicate and `crate::state::status_admission_refusal(CHANGE, &arn, record.status)` for the refusal. That three-line composition — the branch, plus the re-statement of the SAME `SubscriptionChange` variant and the SAME `record.status` to a second function — is written out four times (ApprovePaidSubscription, CancelSubscription, UpdateSubscription, CancelSubscriptionChange), plus a fifth time inside `state_admits_a_resource_change` for the two resource mutators.

The crate has already settled the shape this family of gates takes: the SIBLING half of exactly the same question — whether a change may be stacked on a pending one — is one function returning the refusal (`pending_change_refusal(record, arn) -> Option<ConflictException>`), so a handler makes ONE call and cannot pass mismatched arguments; its doc says in so many words that such a rule is "stated here rather than once per handler ... instead of having to be repeated in each handler that could drift from it". The same is true of `PreconditionFailure::into_operation_error`, `ResourceChangeError::into_operation_error`, `plan_resource_addition`/`plan_resource_removal` and `plan_tier_coverage_refusal`, all of which hand the caller the refusal itself. The status gate is the one member of that family left as a predicate-plus-wording pair, so the two calls in each of the four handlers can drift from one another (a handler can ask `admits` about one `SubscriptionChange` and word the refusal with another, or weigh one status and quote a different one — neither the compiler nor any current test would catch it).

Fix: add one function beside `admits`/`refusal` in `state/subscription_change_admission.rs` — e.g. `refusal_if_not_admitted(change, arn, status) -> Option<ValidationException>` — and have the four handlers call it the way they already call `pending_change_refusal`, naming only their own `ValidationException` variant. `state_admits_a_resource_change` keeps returning its own arm. Every message, status code, `resourceId` and existing test stays byte-for-byte unchanged; this is a pure refactor with no behavioural component.

## Evidence

THE SHAPE THE CRATE ALREADY USES FOR THE SIBLING HALF — services/service-com-amazonaws-pricingplanmanager-awspricingplanmanager/src/state.rs:664-672 (doc of `pending_change_refusal`):
```
/// Both halves of that question — WHICH records carry a pending change, and which class the
/// answer is — are ONE rule, the same for every operation that changes a subscription
/// (...), so they are
/// stated here rather than once per handler: a handler names only its own conflict variant,
/// and a condition added to the gate, or a change of which class it answers with, is made in
/// a single place instead of having to be repeated in each operation that could drift from
/// it.
```
and src/state.rs:674-676 names the status half as the sibling of that same rule:
```
/// The sibling halves of the same admission question are stated once in the same spirit:
/// [`subscription_change_admission::admits`] owns the record's STATUS, and
/// [`PreconditionFailure::into_operation_error`] the precondition the call was weighed under.
```
Its one-call use, src/ops/cancel_subscription.rs:262-264:
```
        if let Some(conflict) = crate::state::pending_change_refusal(record, &arn) {
            return Err(CancelSubscriptionErrorModeled::ConflictException(conflict).into());
        }
```

THE FOUR COPIES OF THE STATUS GATE, each pairing the two calls by hand —
src/ops/cancel_subscription.rs:241-253:
```
        if !crate::state::status_admits_change(
            crate::state::SubscriptionChange::Cancellation,
            record.status,
        ) {
            return Err(CancelSubscriptionErrorModeled::ValidationException(
                crate::state::status_admission_refusal(
                    crate::state::SubscriptionChange::Cancellation,
                    &arn,
                    record.status,
                ),
            )
            .into());
        }
```
src/ops/approve_paid_subscription.rs:241-253 — the same thirteen lines with `SubscriptionChange::Approval` and `ApprovePaidSubscriptionErrorModeled`.
src/ops/update_subscription.rs:251-263 — the same, with `SubscriptionChange::PlanTier` and `UpdateSubscriptionErrorModeled`.
src/ops/cancel_subscription_change.rs:259-271 — the same, with `SubscriptionChange::PendingChange` and `CancelSubscriptionChangeErrorModeled`.
A fifth statement of the same branch lives in state, for the two resource mutators, src/state/subscription_resources.rs:350-352:
```
    if !status_admits_change(SubscriptionChange::Resources, record.status) {
        return Err(ResourceChangeRefusal::Status(record.status));
    }
```
whose arm is worded through the same constructor at src/state/subscription_resources.rs:276-280.

The single source the four copies draw on, src/state/subscription_change_admission.rs:146-148 and :157-168, already owns both the statuses and the wording — only the pairing is duplicated:
```
pub fn admits(change: SubscriptionChange, status: Status) -> bool {
    change.admitted_statuses().contains(&status)
}
```
```
pub fn refusal(change: SubscriptionChange, arn: &str, status: Status) -> ValidationException {
```

TEST COVERAGE THAT MUST STAY GREEN AND UNCHANGED: the unit tables in src/state/subscription_change_admission.rs:188-310 (`a_status_admits_a_change_exactly_when_the_model_names_a_branch_for_it`) and :314-411 (`the_refusal_states_the_standing_status_and_the_admitting_ones`); and the integration suites tests/all/approve_status_admission.rs, tests/all/cancel_subscription_status_admission.rs, tests/all/update_subscription_status_admission.rs, tests/all/cancel_change_status_admission.rs and tests/all/resource_change_admission_rule.rs, which pin the 400 class, the sentence and the `resourceId` per mutator.

## Steps to Reproduce

1. Open services/service-com-amazonaws-pricingplanmanager-awspricingplanmanager/src/ops/cancel_subscription.rs and read lines 241-253: the status gate asks `status_admits_change(SubscriptionChange::Cancellation, record.status)` and then re-states that same variant and status to `status_admission_refusal` to word the refusal.
2. Open src/ops/approve_paid_subscription.rs:241-253, src/ops/update_subscription.rs:251-263 and src/ops/cancel_subscription_change.rs:259-271: the same thirteen-line composition, differing only in the `SubscriptionChange` variant and the operation's own error-enum name.
3. Open src/state/subscription_resources.rs:350-352 for the fifth statement of the same branch, routed through `ResourceChangeRefusal::Status` to the same wording constructor at :276-280.
4. Compare with the sibling half of the same admission question, src/state.rs:677-685, which hands the caller the refusal itself so each handler makes ONE call (src/ops/cancel_subscription.rs:262-264), and read its doc at src/state.rs:664-676 stating that such a rule must not be repeated per handler.
5. Note that nothing ties the two calls together: a handler can pass one `SubscriptionChange` to `status_admits_change` and another to `status_admission_refusal`, or weigh one status and quote a different one, and both the compiler and the current tests (which only exercise matching pairs) stay green.
