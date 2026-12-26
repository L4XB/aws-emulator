Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Commit: 0b9198b546bac0305d04da7d81707f5a3dbe2e8f

# CompleteRollout's 404 constructor is documented as reporting an unresolvable JobArn, the condition this crate states is answered by the sampling pair's 400

_Filed: 2026-12-21T17:25:27Z_
_Operation: CompleteRollout | Class: maintainability_

> _Note: this issue was identified against the code base at commit `0b9198b546bac0305d04da7d81707f5a3dbe2e8f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate states, in one place and with reasons, which modelled error answers which absence: a well-formed `JobArn` no job was ever created for is the SAMPLING pair's 400 `ValidationException`, and the 404 `ResourceNotFoundException` is reserved for the condition the rollout-lifecycle pair reports — the absence of the TRAJECTORY. `CompleteRollout`'s own `not_found` constructor is documented as the opposite: it says the 404 reports "a `JobArn` that names no job of this account", reusing verbatim the sentence `state.rs` writes over `job_not_found_message`, the SAMPLING 400 wording.

The code under that doc can never report that condition. `CompleteRollout` is served through `serve_rollout_trajectory`, which never calls `job_exists`; its only `RolloutRefusalKind::NotFound` producer is `trajectory_not_found_message`, so the `not_found` closure the handler hands to `into_modelled_error` is reached for one condition only: the pair naming no trajectory. The same handler file says so 128 lines earlier ("The JOB itself is not resolved here … so the only absence it reports is the trajectory's").

The sibling handler words the same constructor differently (`update_reward.rs:168-169`, "a `(JobArn, TrajectoryId)` pair that names no trajectory of an existing job" — which also claims a job existence this path never checks), so the two copies of one rule already disagree with each other and with the module that owns the rule. This is the same class of stale statement as the FIXED issue `20261208T155522Z-sagemakerjobruntime-completerollout-maintainability--r5` (`state.rs` claiming every operation resolves the job before reaching the store), at two locations that issue did not touch.

There is no behavioural impact: the fix is to make the two per-operation docs state the condition the code actually reports (the trajectory's absence), leaving every response and every existing test byte-for-byte unchanged.

## Evidence

Side 1 — the rule, stated once, in `services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/state.rs:981` and `:988-999` (over `job_not_found_message`):
```
/// How this service reports a `JobArn` that names no job of this account.
...
/// `JobArn` no job was ever created for, the recorded answer of the sampling pair is the
/// 400 carrying this sentence, so that is the class it is reported through (the `Invalid`
/// class of [`SamplingRefusal`], from [`serve_sampling_turn`] ...). The 404 those two operations also
/// declare is left to the condition the rollout-lifecycle pair reports it for — the
/// absence of the TRAJECTORY they are served by ([`trajectory_not_found_message`], the
/// `NotFound` class of [`RolloutRefusal`])
```

Side 2 — `CompleteRollout` documents its 404 as exactly the condition Side 1 assigns to the sampling 400, `src/ops/complete_rollout.rs:237-242`:
```
/// This operation's own modelled 404 `ResourceNotFoundException`, which is how it reports
/// a `JobArn` that names no job of this account, so the pair names no trajectory of one.
fn not_found(message: String) -> CompleteRolloutError {
    CompleteRolloutErrorModeled::ResourceNotFoundException(ResourceNotFoundException { message })
        .into()
}
```
while the SAME file states the opposite rule at `src/ops/complete_rollout.rs:109-114`:
```
//! The JOB itself is not resolved here — this call routes no turn to a model session — so the
//! only absence it reports is the trajectory's.
```

The code: the only producer of the `NotFound` class the `not_found` closure is reached through is the trajectory lookup, `src/state.rs:1258-1263`:
```
        MissingTrajectory::Refuse => {
            let Some(trajectory) = guard.trajectory_mut(job_arn, trajectory_id) else {
                return Err(RolloutRefusal::not_found(trajectory_not_found_message(
                    trajectory_id,
                )));
```
and `serve_rollout_trajectory` (`src/state.rs:1231-1282`) contains no `job_exists` call at all; `src/ops/complete_rollout.rs:353-355` hands `not_found` to `refusal.into_modelled_error(service_quota_exceeded, validation, not_found)`, whose `NotFound` arm is `src/state.rs:1184`.

The sibling copy of the same doc, `src/ops/update_reward.rs:168-169`:
```
/// This operation's own modelled 404 `ResourceNotFoundException`, which is how it reports
/// a `(JobArn, TrajectoryId)` pair that names no trajectory of an existing job.
```

Test coverage (unchanged by the fix): `tests/all/job_resolution.rs:180-185` pins the sampling sentence `"Could not find job with jobArn {arn}"`, and `tests/all/rollout_operations_resolve_the_job.rs:19-28` pins that the rollout pair "route nothing … so they are served from this service's own records and the only absence they report is the trajectory's, `404 ResourceNotFoundException` naming the trajectory and the account."

## Steps to Reproduce

1. Read services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/state.rs:981-1003 — the crate's one statement of which error answers which absence: a `JobArn` naming no created job is the sampling pair's 400, and the 404 is left to the trajectory's absence.
2. Read src/ops/complete_rollout.rs:237-242 — the operation's `not_found` constructor is documented as reporting "a `JobArn` that names no job of this account", the sampling-400 condition.
3. Grep the crate for `job_exists`: its only call site is inside `serve_sampling_turn` (src/state.rs:1469); `serve_rollout_trajectory` (src/state.rs:1231-1282), the one path `CompleteRollout` is served by, never calls it.
4. Follow `not_found` from src/ops/complete_rollout.rs:354 into `RolloutRefusal::into_modelled_error` (src/state.rs:1175-1186): its `NotFound` arm is produced only at src/state.rs:1260 from `trajectory_not_found_message`, so the documented condition is unreachable for this error.
5. Compare src/ops/update_reward.rs:168-169, which words the same constructor a third way ("no trajectory of an existing job"), and src/ops/complete_rollout.rs:109-114, which states the correct rule — three statements of one rule in one crate, two of them wrong.
