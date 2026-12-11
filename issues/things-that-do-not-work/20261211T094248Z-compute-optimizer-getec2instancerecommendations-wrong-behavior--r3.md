Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: f0075947f923c7190acbc035bec27fdc79b38862

# Recommendation readers hold this service's store lock while locking EC2/CloudWatch, contradicting the crate's own "no two stores are held at once" rule

_Filed: 2026-12-11T09:42:48Z_
_Operation: GetEC2InstanceRecommendations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f0075947f923c7190acbc035bec27fdc79b38862`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetEC2InstanceRecommendations` takes this service's store lock and then, still holding it, calls `crate::state::analysed_instances(&*self.engine, &guard, ...)`, which locks the Amazon EC2 store and then the CloudWatch store. Two foreign store locks are therefore acquired while this service's lock is held — the opposite of the lock discipline the crate states for itself everywhere else, and the opposite of what the sibling reader of the same kind of data does.

The helper's own doc comment asserts the invariant the call site breaks: it says each of its two passes runs "under ONE store's lock", which is only true of the helper read in isolation; at the call site the Compute Optimizer lock is held across both passes. The same pattern repeats for every `analysed_*` helper this crate has (`analysed_volumes`, `analysed_functions`, `analysed_databases`, `analysed_idle_resources`, `analysed_ecs_service_resources`), all of which take `store: &State` derived from a held guard and then lock foreign stores. `GetECSServiceRecommendations` is the one reader that does it the way the crate says to: it clones what it needs out of its own store, drops that lock, and only then locks the ECS inventory.

The cost is a latent lock-ordering hazard that the crate elsewhere goes out of its way to rule out, and a stated invariant that no longer holds, so the next writer cannot rely on it.

## Evidence

The invariant, stated three times in this crate:

- src/state/export.rs:63-67:
    //! ## Lock order
    //!
    //! This service's store is locked, the due objects are TAKEN out of it, and the lock is
    //! released before the object store is locked: the two locks are never held at once, and the
    //! Amazon S3 service never reaches into this one, so the two cannot deadlock.

- src/ops/update_enrollment_status.rs:211-214:
    // WHICH accounts the organization holds ... is AWS Organizations' own record — read before this
    // service's store is locked, so no two stores are held at once
    // (`crate::state::organization_membership`).

- src/ops/get_ecs_service_recommendations.rs:386-389:
    // ... The look-back period of each is filled in right below,
    // from this service's OWN store, so the ECS store's lock is not held while it is
    // resolved.

The code that breaks it:

- src/ops/get_ec2_instance_recommendations.rs:276 `let guard = state.lock();`
- src/ops/get_ec2_instance_recommendations.rs:303-309 (still inside that guard's scope, dropped only at line 392):
        let analysed = crate::state::analysed_instances(
            &*self.engine, &guard, &region, &account_id, crate::state::now_secs(),
        );

- src/state/ec2_inventory.rs:192-194 claims:
    /// Two bounded passes, each under ONE store's lock: WHICH instances this endpoint analyses and
    /// what each runs is snapshotted from the Amazon EC2 store, then what was published for each is
    /// read from the metric store.
  while src/state/ec2_inventory.rs:226-228 actually does:
        let candidates = analysed_candidates(&inventory.lock(), region);
        // Pass two, under the metric store's lock alone: what was published for each of them.
        let observations = observations.lock();
  — both under the caller's Compute Optimizer guard.

Test coverage: tests/all/ec2_instance_recommendations.rs and tests/all/state_roundtrip.rs exercise these reads; nothing asserts the lock discipline, which is why the two sides could drift.

## Steps to Reproduce

1. Read src/state/export.rs:63-67 and src/ops/update_enrollment_status.rs:211-214 for the stated rule "no two stores are held at once".
2. Read src/ops/get_ec2_instance_recommendations.rs:276 (`let guard = state.lock();`) and note the guard is alive until line 392.
3. Read src/ops/get_ec2_instance_recommendations.rs:303 — `analysed_instances(&*self.engine, &guard, ...)` is called inside that scope.
4. Read src/state/ec2_inventory.rs:226 and :228 — the EC2 store and the CloudWatch store are both locked inside that call.
5. Compare with src/ops/get_ecs_service_recommendations.rs:364 (`let enrollment = state.lock().enrollment.clone();`) and :400-412, which take and release this service's lock before locking the ECS inventory.
