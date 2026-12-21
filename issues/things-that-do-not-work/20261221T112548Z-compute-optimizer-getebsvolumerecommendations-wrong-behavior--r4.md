Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: 36df77ee652d4023ae3fc2c09b56031a2323e4d8

# The EBS volume and RDS database sweeps hold two foreign store locks at once, against the pass-per-lock rule the other five sweeps state and follow

_Filed: 2026-12-21T11:25:48Z_
_Operation: GetEBSVolumeRecommendations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `36df77ee652d4023ae3fc2c09b56031a2323e4d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states ONE lock rule for every analysis that spans another service's store: a sweep takes exactly one store's lock at a time and releases it before locking the next, so no two stores are ever held at once and there is no lock-ordering hazard.

Five of the seven inventory sweeps implement that rule literally, with the passes named in the code:

* `ec2_inventory::analysed_instances` — "Two bounded passes, each under ONE store's lock"; pass one takes `inventory.lock()` as a temporary that dies at the end of the statement, pass two then takes `observations.lock()`.
* `auto_scaling_inventory::analysed_auto_scaling_groups` — "Pass one, under the Auto Scaling store's lock alone" / "Pass two, under the Amazon EC2 store's lock alone" (block-scoped) / "Pass three, under the metric store's lock alone".
* `lambda_inventory` — the same three named passes (Lambda store, log store, metric store).
* `license_inventory` — "Pass one, under the Application Insights store's lock alone … The lock is released before the Amazon EC2 inventory is read" / "Pass two, under the Amazon EC2 store's lock alone".
* `ecs_recommendations` — the ECS inventory is locked inside a block that ends before `observations.lock()` is taken.

Two sweeps do NOT. `ebs_inventory::observed_volumes` and `rds_inventory::analysed_databases` each bind BOTH guards on consecutive lines and then run their whole walk with both live:

    let inventory = inventory.lock();
    let observations = observations.lock();

In `observed_volumes` both guards stay alive across the entire `for record in inventory.volumes.values()` loop (which calls `observed_volume(record, &observations, …)` per record) up to the function's last statement; in `analysed_databases` both stay alive across the whole `inventory.db_instances.range(..)` walk.

Why this is a defect and not a style preference: the rule exists, by the crate's own words, "to keep the two locks free of an ordering hazard: nothing can hold one while it waits for the other". Any other holder that takes the CloudWatch store before the EC2/RDS store deadlocks against these two sweeps, which take them in the opposite order — the exact hazard the other five sweeps are written to avoid, and the hazard a previously fixed issue in this same crate (`20261211T094248Z-compute-optimizer-getec2instancerecommendations-wrong-behavior--r3`, "Recommendation readers hold this service's store lock while locking EC2/CloudWatch, contradicting the crate's own 'no two stores are held at once' rule") established as a defect here. It also means a read of this service blocks every other caller of BOTH foreign stores for the whole duration of a bounded-but-large sweep (up to `MAX_ANALYSED_VOLUMES = 2 * MAX_PAGE_SIZE` records), where the sibling sweeps block each store only for their own pass.

The operations reached: `GetEBSVolumeRecommendations` → `analysed_volumes` → `observed_volumes`; `GetIdleRecommendations` and `GetRecommendationSummaries` also reach `observed_volumes`. `GetRDSDatabaseRecommendations`, `GetRDSDatabaseRecommendationProjectedMetrics`, `GetRecommendationSummaries`, `GetIdleRecommendations` and `ExportRDSDatabaseRecommendations` all reach `analysed_databases`. The fix is the same change both sweeps need — snapshot the per-record inputs under the inventory lock, release it, then read the metric store — and it changes no response, because the rows built are a pure function of the two snapshots.

## Evidence

The rule the crate states for exactly this situation — services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/tests/all/analysis_lock_discipline.rs:3-10:
```
//! The lock discipline every read of this service that spans another service's store follows.
//!
//! The RULE under test: a read that needs another service's store copies what it needs out of
//! THIS service's store under this service's lock alone and releases that lock before it locks
//! the other store, so no two stores are ever held at once. It is the rule this crate states for
//! its export (this service's store, then the object store) and for its enrollment reader (the
//! organization roster, then this service's store), and it is what keeps the two locks free of
//! an ordering hazard: nothing can hold one while it waits for the other.
```

The sibling that follows it — src/state/ec2_inventory.rs:194-198 (doc) and :228-232 (code):
```
/// Two bounded passes, each under ONE store's lock: WHICH instances this endpoint analyses and
/// what each runs is snapshotted from the Amazon EC2 store, then what was published for each is
/// read from the metric store. What this service itself holds for the account was copied out of
/// its store before the call ([`AnalysisInputs`]), so none of those locks is taken while this
/// service's own is held.
```
```
    // Pass one, under the Amazon EC2 store's lock alone: the instances of this Region and what
    // each of them runs. The lock is released before the metric store is read.
    let candidates = analysed_candidates(&inventory.lock(), region);
    // Pass two, under the metric store's lock alone: what was published for each of them.
    let observations = observations.lock();
```

And src/state/auto_scaling_inventory.rs:137-150:
```
    // Pass one, under the Auto Scaling store's lock alone: the groups of this Region and what
    // each of them is configured to run. The lock is released before anything else is read.
    let mut candidates = analysed_candidates(&inventory.lock(), region);
    // Pass two, under the Amazon EC2 store's lock alone: what that service holds about the
    // instances those groups run ...
    if let Some(instances) = ec2::state::service_state(engine) {
        let instances = instances.lock();
        ...
    }
    // Pass three, under the metric store's lock alone: what was published for them.
    let observations = observations.lock();
```

And src/state/license_inventory.rs:203-209:
```
    // Pass one, under the Application Insights store's lock alone: the instances of this
    // Region a licensed-workload application watches ... The lock is
    // released before the Amazon EC2 inventory is read.
    let watched = watched_licenses(&watchers.lock(), region, account_id, live_instant(now));
    // Pass two, under the Amazon EC2 store's lock alone: what each of those instances runs.
    let inventory = inventory.lock();
```

The two sweeps that break it — src/state/ebs_inventory.rs:174-175, with both guards live through the loop that ends at :215:
```
    let inventory = inventory.lock();
    let observations = observations.lock();
```
```
    for record in inventory.volumes.values() {
        ...
        let Some(volume) = observed_volume(record, &observations, account_id, live, oldest, now)
```

and src/state/rds_inventory.rs:188-189, with both guards live through the `db_instances.range(..)` walk that follows:
```
    let inventory = inventory.lock();
    let observations = observations.lock();
```

Test coverage: tests/all/analysis_lock_discipline.rs exercises both of these sweeps — `volume_rows` (:78-88) and `database_rows` (:114-124) are rows of the `SWEEPS` table (:152-188) — but the only assertion made over them is `no_inventory_sweep_locks_this_services_store` (:190-227), which compares the rows answered with THIS service's store locked against the rows answered with it free. Nothing in the suite asserts anything about the two FOREIGN locks being held together, and the rows a corrected two-pass sweep answers are identical (same records, same samples, same order), so splitting the passes leaves every existing test and every response unchanged.

## Steps to Reproduce

1. Open services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state/ec2_inventory.rs and read lines 228-232: the EC2 inventory lock is a temporary (`&inventory.lock()`) that is dropped at the end of pass one, and only then is `observations.lock()` taken — with the comments naming each pass 'under ONE store's lock'.
2. Open src/state/ebs_inventory.rs and read lines 174-215: `inventory.lock()` and `observations.lock()` are bound to two locals on consecutive lines and both stay alive for the whole `for record in inventory.volumes.values()` walk, so the Amazon EC2 store and the CloudWatch store are held simultaneously.
3. Open src/state/rds_inventory.rs lines 188 onwards: the same two-locks-at-once pattern over the `inventory.db_instances.range(..)` walk (Amazon RDS store + CloudWatch store).
4. Compare both against tests/all/analysis_lock_discipline.rs:3-10, which states the rule as 'no two stores are ever held at once' and gives the reason ('nothing can hold one while it waits for the other').
5. Confirm the blast radius: GetEBSVolumeRecommendations, GetIdleRecommendations and GetRecommendationSummaries reach `observed_volumes`; GetRDSDatabaseRecommendations, GetRDSDatabaseRecommendationProjectedMetrics, GetIdleRecommendations, GetRecommendationSummaries and ExportRDSDatabaseRecommendations reach `analysed_databases`. Any concurrent caller that takes the CloudWatch store before the EC2/RDS store deadlocks against either sweep.
