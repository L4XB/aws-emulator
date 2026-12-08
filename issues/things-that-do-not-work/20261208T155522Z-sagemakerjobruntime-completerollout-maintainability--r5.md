Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: e13a14d4726f910736a0d2d2ba1d66444633e059

# state.rs states twice that every operation resolves the job before reaching the store, but only the sampling path ever calls job_exists

_Filed: 2026-12-08T15:55:22Z_
_Operation: CompleteRollout | Class: maintainability_

> _Note: this issue was identified against the code base at commit `e13a14d4726f910736a0d2d2ba1d66444633e059`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` documents the trajectory keying with a crate-wide invariant it states TWICE — on `trajectory_key` and again on `job_identity` — namely that a call whose `JobArn` resolves to no job is refused "before it reaches the store, because no job can resolve for it ([`job_exists`])".

That rule is false of two of the four operations, by this same module's explicit design. `job_exists` has exactly ONE call site in the whole crate (`state.rs:1350`, inside `serve_sampling_turn`). The rollout-lifecycle resolution `CompleteRollout` and `UpdateReward` are served by, `serve_rollout_trajectory`, never calls it — its own doc says the opposite one paragraph away ("The job itself is NOT resolved here"), and the README says the pair is "served from this service's own records whatever the directory holds". So a `CompleteRollout` with `Status=failed` for a `JobArn` the control plane never minted REACHES the store through `trajectory_key`/`Trajectory::new` and inserts a record there — the exact opposite of the sentence written above `trajectory_key`.

There is no response change and no behavioural impact: the two sentences are the justification for `job_identity`'s `unwrap_or(job_arn)` fallback, which the member's `@pattern` keeps unreachable. The defect is that both copies of the justification assert a store-protection rule the code does not implement, on the two functions every per-job key and every per-job reported value is derived from — the place a maintainer reasoning about keys will read it. The fix is to correct the two copies (or state the rule once) so neither claims a resolution the rollout pair deliberately skips; every response and every existing test stays exactly as it is.

## Evidence

Side 1 — the rule, stated on `trajectory_key`, `services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/state.rs:362-368`:
```
/// A value naming no job resource has no identity to key by and is held under itself; every
/// operation refuses such a call before it reaches the store, because no job can resolve for
/// it ([`job_exists`]).
#[must_use]
pub fn trajectory_key(job_arn: &str, trajectory_id: &str) -> TrajectoryKey {
    (job_identity(job_arn).to_string(), trajectory_id.to_string())
}
```
and the second copy of the same rule, on `job_identity`, `src/state.rs:382-388`:
```
/// A value naming no job resource has no identity to key or report by and stands for
/// itself; every operation refuses such a call before it reaches the store, because no job
/// can resolve for it ([`job_exists`]).
#[must_use]
pub fn job_identity(job_arn: &str) -> &str {
    ::service_common::agentic_rft_jobs::job_identity_of_arn(job_arn).unwrap_or(job_arn)
}
```

Side 2 — the same module says the rollout pair does NOT resolve the job, `src/state.rs:1115-1118` (the `serve_rollout_trajectory` doc `CompleteRollout` is served by):
```
/// own map. The job itself is NOT resolved here: a rollout-lifecycle call routes no turn to
/// a model session and carries no inference, it moves the lifecycle status of a trajectory
/// this service owns, which is why the only absence it reports is the trajectory's and is
/// reported for the ACCOUNT the call is served for ([`trajectory_not_found_message`]).
```
and `README.md:156-161`: "`CompleteRollout` and `UpdateReward` route nothing — they move the lifecycle status of a trajectory THIS service owns — so they are served from this service's own records whatever the directory holds".

The code: `grep -n job_exists src/` gives exactly one call site — `src/state.rs:1350`, in `serve_sampling_turn`:
```
    if !job_exists(engine, request.job_arn) {
        return Err(SamplingRefusal::invalid(job_not_found_message(
            request.job_arn,
        )));
```
while `serve_rollout_trajectory` (`src/state.rs:1136-1177`) contains no such call and, for `CompleteRollout`'s `MissingTrajectory::Create` arm, writes into the store keyed by `trajectory_key` (`src/state.rs:1170-1173`):
```
            guard
                .trajectories
                .entry(key)
                .or_insert_with(|| Trajectory::new(job_arn, trajectory_id, now))
```
reached from `src/ops/complete_rollout.rs:315-320` with `crate::state::MissingTrajectory::for_seal(requested)`.

Test coverage proving the stated rule is not the implemented one: `tests/all/rollout_operations_resolve_the_job.rs:432-451` drives `CompleteRollout` with `Directory::NeverCreated` and asserts "the mark that ESTABLISHES the trajectory is served, whatever the directory holds", then reads the store and finds the record (`tests/all/rollout_operations_resolve_the_job.rs:452-470`). The sampling half of the rule is pinned by the same suite's `the_job_lookup_belongs_to_the_calls_that_route_a_turn` (lines 390-405) and by `tests/all/job_resolution.rs`.

## Steps to Reproduce

1. Read services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/state.rs:362-364 — the `trajectory_key` doc states that EVERY operation refuses a call whose job cannot resolve before it reaches the store, citing `job_exists`; read src/state.rs:382-384 for the identical second copy of that rule on `job_identity`.
2. Grep the crate for `job_exists`: the only call site is src/state.rs:1350, inside `serve_sampling_turn` (the `Sample` / `SampleWithResponseStream` path).
3. Read src/state.rs:1136-1177 (`serve_rollout_trajectory`, the one path `CompleteRollout` and `UpdateReward` are served by) — it resolves the ARN scope and then goes straight to the store; its own doc at src/state.rs:1115 says "The job itself is NOT resolved here", and README.md:156-161 says the pair is served "whatever the directory holds".
4. Run tests/all/rollout_operations_resolve_the_job.rs::the_job_lookup_belongs_to_the_calls_that_route_a_turn: with no job ever registered, POST /complete-rollout {"TrajectoryId":"traj-1","Status":"failed"} is answered 200 and a trajectory is created in the store (lines 432-470) — a call reaching the store for a `JobArn` no job resolves for.
5. Observe that the two copies of the rule above `trajectory_key` and `job_identity` — the functions every per-job key and every per-job reported value derive from — assert the opposite of what the rollout pair does.
