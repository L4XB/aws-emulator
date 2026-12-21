Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Commit: 67a187b5c7bf7c5b9daf1989a3ea895a1f50c706

# Answer the modelled ConflictException (409) for a reward submission the trajectory's status conflicts with

_Filed: 2026-12-20T23:10:56Z_
_Operation: UpdateReward | Class: error-response_

> _Note: this issue was identified against the code base at commit `67a187b5c7bf7c5b9daf1989a3ea895a1f50c706`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateReward` against a trajectory that `CompleteRollout` has not sealed, one sealed `failed`, or one already in `reward_received` under another identifier is refused `400 ValidationException` with "Cannot transition trajectory <id> to reward_received from current status: <current>". Those requests are syntactically valid and carry valid parameters; what fails is the state of the resource. The operation declares `ConflictException` (409), documented as "The request conflicts with the current state of the resource", and the handler module states that it is answered for nothing: "Nothing in this lifecycle answers the modelled `ConflictException`: the 409 this operation's error set declares is unreachable." A caller therefore cannot tell a malformed submission from "this trajectory was already scored" or "this rollout was never completed" — all three arrive as 400 ValidationException.

## Evidence

Smithy — the documented trigger of the declared-but-unanswered error:
- `smithy_query(query="shape",shape="ConflictException")` -> `"httpError": 409`, doc: "The request conflicts with the current state of the resource."
- `smithy_query(query="shape",shape="ValidationException")` -> doc: "The request is not valid. Check the request syntax and parameters"
- `smithy_query(query="operation",operation="UpdateReward")` lists `{"shape": "ConflictException", "errorKind": "client", "httpError": 409}`.

Handler answering the state conflict as a 400 — `src/ops/update_reward.rs:304-310`:
```
                if !trajectory.status.admits(target) {
                    return Err(validation(crate::state::transition_message(
                        &input.trajectory_id, target, trajectory.status,
                    )));
                }
```
with `validation` at `src/ops/update_reward.rs:155-157` constructing `UpdateRewardErrorModeled::ValidationException`, and the sentence at `src/state.rs:191-195` reporting the resource's `current status` rather than anything about the request's syntax or parameters.

The crate's own comment admitting the gap — `src/ops/update_reward.rs:97-99`: "Nothing in this lifecycle answers the modelled `ConflictException`: the 409 this operation's error set declares is unreachable."

No recording is claimed for this sentence (the crate marks the answers that come from recordings explicitly: `src/ops/update_reward.rs:180-181` does so for `EMPTY_REWARDS_MESSAGE`, and nothing of the kind is said of `transition_message`).

Test coverage: `tests/all/trajectory_lifecycle.rs:2522` `a_retried_reward_submission_is_answered_as_the_call_it_repeats` drives the `refused: true` rows (2443-2505) and asserts the 400 ValidationException transition sentence for every non-retry submission.

## Steps to Reproduce

1. POST /sample for job ARN `arn:aws:sagemaker:us-east-1:000000000000:job/<category>/run`, trajectory `traj-1` — 200, one turn captured.
2. POST /update-reward `{"TrajectoryId":"traj-1","Rewards":[1.0],"ClientToken":"tok-a"}` BEFORE any CompleteRollout — a well-formed submission conflicting with the `in_progress` state.
3. Observed: 400 `ValidationException` "Cannot transition trajectory traj-1 to reward_received from current status: in_progress". Expected: 409 `ConflictException`.
4. Now POST /complete-rollout `{"TrajectoryId":"traj-1","Status":"ready","ClientToken":"tok-1"}` (200) and POST /update-reward `{"TrajectoryId":"traj-1","Rewards":[1.0],"ClientToken":"tok-a"}` (200).
5. POST /update-reward `{"TrajectoryId":"traj-1","Rewards":[2.0],"ClientToken":"tok-b"}` — a second, different submission for an already-scored trajectory.
6. Observed: 400 `ValidationException` "Cannot transition trajectory traj-1 to reward_received from current status: reward_received". Expected: 409 `ConflictException` per the declared error's documented trigger.
