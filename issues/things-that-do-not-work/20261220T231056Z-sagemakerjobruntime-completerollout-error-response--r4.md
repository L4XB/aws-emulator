Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Commit: 67a187b5c7bf7c5b9daf1989a3ea895a1f50c706

# Answer the modelled ConflictException (409) for a seal that conflicts with the trajectory's current status

_Filed: 2026-12-20T23:10:56Z_
_Operation: CompleteRollout | Class: error-response_

> _Note: this issue was identified against the code base at commit `67a187b5c7bf7c5b9daf1989a3ea895a1f50c706`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

A `CompleteRollout` against a trajectory that is already in a terminal status is refused `400 ValidationException` with "Cannot transition trajectory <id> to <target> from current status: <current>". The request's syntax and parameters are entirely valid in that case — what fails is the state of the resource it names — yet it is reported through the error the model documents as "The request is not valid. Check the request syntax and parameters", while `ConflictException`, which the operation's error set declares for exactly this and which the model documents as "The request conflicts with the current state of the resource", is answered for nothing at all. The handler module admits this in so many words: "Nothing in this lifecycle answers the modelled `ConflictException`; the 409 this operation's error set declares is unreachable".

A client cannot distinguish "you sent a bad request" from "this rollout was already completed": both arrive as 400 ValidationException, so retry/branch logic keyed on the modelled 409 never fires.

## Evidence

Smithy — the documented trigger of the error the operation declares and never answers:
- `smithy_query(query="shape",shape="ConflictException")` -> `"httpError": 409`, doc: "The request conflicts with the current state of the resource."
- `smithy_query(query="shape",shape="ValidationException")` -> doc: "The request is not valid. Check the request syntax and parameters"
- `smithy_query(query="operation",operation="CompleteRollout")` lists `{"shape": "ConflictException", "errorKind": "client", "httpError": 409}` among its errors.

Handler answering the state conflict as a 400 — `src/ops/complete_rollout.rs:339-345`:
```
                if !trajectory.status.admits(target) {
                    return Err(validation(crate::state::seal_refusal_message(
                        &input.trajectory_id, target, trajectory.status,
                    )));
                }
```
where `validation` is `src/ops/complete_rollout.rs:169-171`: `CompleteRolloutErrorModeled::ValidationException(ValidationException { message })`, and the sentence is `src/state.rs:191-195`: `"Cannot transition trajectory {trajectory_id} to {} from current status: {}"` — a statement about the resource's current state, not about the request's syntax or parameters.

The crate's own comment admitting the gap — `src/ops/complete_rollout.rs:104-107`: "Nothing in this lifecycle answers the modelled `ConflictException`; the 409 this operation's error set declares is unreachable, and a conflicting re-seal is a refused TRANSITION rather than a conflict."

No recording is claimed for this sentence: the crate marks which answers come from recordings (`src/state.rs:991` "the recorded answer of the sampling pair is the 400", `src/ops/update_reward.rs:180` "the sentence is the one the service answers, observed in the recorded ... call") and says nothing of the kind for `transition_message` / `seal_refusal_message`.

Test coverage: `tests/all/trajectory_lifecycle.rs:2320-2379` asserts `(400, "ValidationException", seal_refusal_sentence(...))` for every later seal.

## Steps to Reproduce

1. POST /sample for job ARN `arn:aws:sagemaker:us-east-1:000000000000:job/<category>/run`, trajectory `traj-1` — 200.
2. POST /complete-rollout `{"TrajectoryId":"traj-1","Status":"ready","ClientToken":"tok-1"}` — 200, trajectory sealed.
3. POST /complete-rollout `{"TrajectoryId":"traj-1","Status":"failed","ClientToken":"tok-2"}` — a well-formed request that conflicts with the sealed state.
4. Observed: 400 `ValidationException` "Cannot transition trajectory traj-1 to failed from current status: ready".
5. Expected from the declared/documented error: 409 `ConflictException` ("The request conflicts with the current state of the resource"), leaving 400 ValidationException for requests whose syntax or parameters are wrong.
