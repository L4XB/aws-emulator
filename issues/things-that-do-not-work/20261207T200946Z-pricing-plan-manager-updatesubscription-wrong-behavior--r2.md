Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 2a6ec4c1df63dd04705ab9e1bedf9e1f8848bfae

# UpdateSubscription restating the subscription's current tier and usage level still writes, moving updatedAt and invalidating the caller's ETag — the no-change guard its sibling mutator applies

_Filed: 2026-12-07T20:09:46Z_
_Operation: UpdateSubscription | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `2a6ec4c1df63dd04705ab9e1bedf9e1f8848bfae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateSubscription`'s immediate (non-downgrade) branch assigns `plan_tier` and `usage_level` and then calls `record.touch(now)` unconditionally. A request that restates exactly what the subscription already holds — the same `planTier`, and the same `usageLevel` (or none, where the record already holds none) — therefore changes nothing about the record's content yet still performs a write: `updatedAt` moves to the call's instant and `revision` is incremented, and since `revision` IS the entity tag the service publishes (`SubscriptionRecord::etag`), the `ETag` the caller is holding is invalidated by a call that altered nothing.

The same crate's sibling mutator of the same record, `DisassociateResourcesFromSubscription`, applies the opposite rule explicitly and in so many words: a request whose resulting state equals the stored state is NOT written, so the record keeps its status, its modification time and the concurrency token the caller already holds, and the call is answered as a report of the record as it stands. That branch is pinned by a dedicated integration suite. `UpdateSubscription` is the only other operation in this crate that can be handed a request that resolves to no change (an `Associate` that adds nothing is refused `AlreadyAssociated`; `CancelSubscriptionChange` requires a pending change; `ApprovePaidSubscription` always moves the status), and it is the one that skips the guard. Nothing in the handler or in the crate states a reason for the divergence: the only comment on that branch quotes the model's replace-semantics sentence about `usageLevel`, which says nothing about a request that changes neither member.

Consequence: a client that re-sends an update (a retry, or an idempotent reconciliation loop that always states the desired tier) gets a fresh `updatedAt` and a new `ETag` on every call, and any `If-Match` it still holds from before — including the one the previous reconcile returned to a concurrent reader — is now stale, so unrelated concurrent mutators are refused.

## Evidence

The handler writes unconditionally — services/service-com-amazonaws-pricingplanmanager-awspricingplanmanager/src/ops/update_subscription.rs:301-307:
```
        } else {
            record.plan_tier = plan_tier;
            // "This operation replaces the plan tier value. If you omit the optional
            // usageLevel field, it is reset to the default."
            record.usage_level = usage_level;
        }
        record.touch(now);
```
and `touch` is what moves both the modification time and the published concurrency token — src/state.rs:483-486:
```
    pub fn touch(&mut self, now: DateTime) {
        self.updated_at = now;
        self.revision = self.revision.saturating_add(1);
    }
```
with src/state.rs:442-444 making the revision the ETag:
```
    pub fn etag(&self) -> String {
        self.revision.to_string()
    }
```

The sibling mutator of the same record applies the guard this one skips, and states the rule — src/ops/disassociate_resources_from_subscription.rs:252-265:
```
        // The answer carries "the details of the subscription with the specified resources
        // removed", so the removal is applied before it is reported, ...
        //
        // A request that takes nothing off the stored set has no change to apply, and an
        // unchanged record is not written: it keeps its status, its modification time and
        // the concurrency token the caller already holds, and the answer is a report of the
        // record as it stands.
        if retained != record.resource_arns {
            record.resource_arns = retained;
            record.begin_sync(now);
        }
```

That rule is pinned for the sibling by a whole suite — tests/all/disassociate_no_op_removal.rs:6-10 and :55-60:
```
//! RULE: `DisassociateResourcesFromSubscription` takes off exactly those of the named
//! resources the subscription covers, so a name the subscription does not cover takes
//! nothing off it and is no refusal — the call is answered with the resource set the removal
//! leaves behind, and a call that leaves that set equal to the stored one writes NOTHING:
//! the record keeps its status, its modification time and the concurrency token the caller
//! already holds.
```
```
/// A removal naming nothing the subscription covers is answered with the stored
/// subscription, unchanged: the same resource set, the same status, the same modification
/// time and the same entity tag — which is why the call can be repeated under that same tag
/// and a real removal still follows it.
#[tokio::test]
async fn a_removal_naming_nothing_the_subscription_covers_writes_nothing() {
```

No test pins the opposite for `UpdateSubscription`: tests/all/update_subscription_status_admission.rs covers the status admission arms, tests/all/update_tier_covers_held_resources.rs the tier/resource pairing, and tests/all/client_token_request_identity.rs:54 drives "`UpdateSubscription` that replaces the usage level within the same tier" — a request that does change a member. A grep of tests/ for a same-tier-same-usage-level update finds none.

## Steps to Reproduce

1. Create a CloudFront-family subscription at tier PRO with approvalMode IMMEDIATE and no usageLevel (e.g. the body builder in tests/all/subscription_lifecycle.rs), and note the returned `ETag` E1 and `updatedAt` T1.
2. Call `GetSubscription` and confirm it still reports `ETag` E1 and `updatedAt` T1 (a read writes nothing).
3. Call `UpdateSubscription` with `{"arn": <arn>, "planTier": "PRO"}` and `If-Match: E1` — i.e. restate the tier the subscription is already on, with no usageLevel, which is what the record already holds.
4. Observe the 200 answer: `planTier` is unchanged, `usageLevel` is still absent, `resourceArns` and `status` are unchanged — yet `updatedAt` has moved to the call's instant and the response `ETag` is E1+1 (src/ops/update_subscription.rs:307 -> src/state.rs:483-486).
5. Retry the identical call with `If-Match: E1`: it is now refused 400 `ValidationException` (`Invalid or outdated ETag`), because the call that changed nothing consumed the caller's concurrency token.
6. Contrast with the sibling: call `DisassociateResourcesFromSubscription` naming a resource the subscription does not cover under `If-Match: E`. It answers 200 with the same `updatedAt` and the SAME `ETag`, and the identical call can be repeated under that tag (tests/all/disassociate_no_op_removal.rs::a_removal_naming_nothing_the_subscription_covers_writes_nothing).
