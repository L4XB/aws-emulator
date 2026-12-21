Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Commit: f35c25bdca6e48b77357c891f1e59d2ac248aa67

# CompleteRollout records ClientToken but never treats a repeat of it as a retry, so an @idempotent re-seal answers 400

_Filed: 2026-12-20T21:52:49Z_
_Operation: CompleteRollout | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f35c25bdca6e48b77357c891f1e59d2ac248aa67`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CompleteRollout` is modelled `@idempotent` and binds `ClientToken` as an `@idempotencyToken`, documented as the identifier "you provide to ensure the idempotency of the request". The handler stores that identifier on the trajectory (`trajectory.complete_rollout_token = input.client_token.clone()`) but never reads it back: the only predicate it applies is `TrajectoryStatus::admits`, so the SAME call arriving a second time under the SAME `ClientToken` and the same `Status` — the retry-after-timeout case the token exists for — is answered `400 ValidationException` after the first attempt answered 200. `complete_rollout_token` is therefore write-only state.

This also breaks a rule this crate states for itself. `crate::state::is_retry_of` is a public helper whose own doc states the rule for BOTH rollout-lifecycle operations, and the sibling `UpdateReward` handler applies it (through `Trajectory::is_reward_retry`) to answer a repeated submission the way it was answered the first time, before the lifecycle predicate is reached. `CompleteRollout` needs the same comparison, has the recorded identifier to make it with, and never calls the helper — only the handler's own prose carves the exception out, against the helper doc and against the model trait.

The defect is the asymmetry: one of the two `@idempotent` operations honours the identifier it binds and the other merely files it away.

## Evidence

Model (contract):
- `services/.../OPERATIONS.md:29-30`: "## CompleteRollout ... **Traits:** @idempotent" and "`ClientToken` (string, @idempotencyToken)".
- `smithy_query(query="doc", shape="CompleteRolloutRequest", member="ClientToken")`: "A unique, case-sensitive identifier that you provide to ensure the\nidempotency of the request."

Crate side (both halves):
- `src/state.rs:236-251` (`is_retry_of`): "Whether a call carrying `submitted` as its `ClientToken` is a RETRY of the call whose `ClientToken` was `recorded`. / The two rollout-lifecycle operations are `@idempotent` and each binds a `@idempotencyToken` member ... so the identifier a call carries is what says whether it is a NEW call or the same one arriving again — a retry after a timeout or a retried server error — and the answer a call already got is the answer its retry gets."
- `src/ops/update_reward.rs:300-302` (the sibling that applies it): `if trajectory.is_reward_retry(&input.rewards, input.client_token.as_deref()) { return Ok(UpdateRewardOutput {}); }`, reached through `src/state.rs:375-382` which calls `is_retry_of(self.update_reward_token.as_deref(), client_token)`.
- `src/ops/complete_rollout.rs:339-348` (the path that skips it): `if !trajectory.status.admits(target) { return Err(validation(crate::state::seal_refusal_message(...))); } ... trajectory.complete_rollout_token = input.client_token.clone();` — the token is assigned and never compared; no call to `is_retry_of` exists anywhere outside `is_reward_retry` (grep for `complete_rollout_token` shows only the assignment at `complete_rollout.rs:348`, the field declaration at `state.rs:355` and test reads).

Test coverage of the current behaviour: `tests/all/trajectory_lifecycle.rs:2320-2389` (`every_later_seal_is_refused_by_the_transition_the_recorded_one_took`) drives rows including "a failed mark repeated under its own identifier" and "a ready seal repeated under its own identifier" and asserts `400 ValidationException`; its stated reason — "the identifier is recorded with the seal and does not convert a later mark into a replay of the answer the first one got" (`trajectory_lifecycle.rs:2310-2312`) — is the very reason the model's `@idempotent` trait and the quoted `ClientToken` sentence contradict, and that this crate's own `is_retry_of` doc contradicts for "the two rollout-lifecycle operations".

## Steps to Reproduce

1. POST /sample with `X-Amzn-SageMaker-Job-Arn: arn:aws:sagemaker:us-east-1:000000000000:job/AgentRFT/run-1`, `X-Amzn-SageMaker-Trajectory-Id: traj-1` and a JSON payload (the job having been created in the shared job directory) — 200, one turn captured.
2. POST /complete-rollout with the same job ARN header and body `{"TrajectoryId":"traj-1","Status":"ready","ClientToken":"tok-1"}` — 200, the trajectory sealed and `complete_rollout_token = Some("tok-1")`.
3. Replay byte-for-byte the identical /complete-rollout request (same `ClientToken: tok-1`, same `Status: ready`), as an SDK retry after a timeout does.
4. Observed: `400 ValidationException` with "Cannot transition trajectory traj-1 to ready from current status: ready" (`src/ops/complete_rollout.rs:339-344`).
5. Compare with the sibling: replay an identical /update-reward (same `ClientToken`, same `Rewards`) — 200 again, via `is_reward_retry` at `src/ops/update_reward.rs:300`.
