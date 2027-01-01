Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemakerjobruntime.concurrent-failed-rollout-marks-once
Issue-Shape-Id: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Key: sagemakerjobruntime.concurrent-failed-rollout-marks-once|run#13|AssertionError|assert len(accepted) == 1, (
Issue-Finder-Service: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Trace-Services: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Commit: cabc03419fa5fddee2addacf631b9fd34e71c94d

# sagemakerjobruntime CompleteRollout: every repeat `failed` seal of an already-failed trajectory is answered 200, so N simultaneous failed marks are ALL accepted instead of exactly one

> _Note: this issue was identified against the code base at commit `cabc03419fa5fddee2addacf631b9fd34e71c94d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteRollout

## Description
Cause 1 of 1 — a CompleteRollout asking to seal a trajectory `failed` when that trajectory is ALREADY `failed` is admitted and answered the success, no matter what `ClientToken` it carries or whether it carries one at all. Because the admission is decided purely from the stored terminal status, N simultaneous marks of one rollout are ALL accepted: none of them is refused by the lifecycle, so a client cannot tell which call actually sealed the rollout. Failing check: sagemakerjobruntime.concurrent-failed-rollout-marks-once.

AWS: the model (smithy_query(query="operation", operation="CompleteRollout,UpdateReward") on services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/smithy-model/com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice.json) binds CompleteRollout to POST /complete-rollout, @idempotent, success 200 with the EMPTY CompleteRolloutResponse; input is JobArn (header X-Amzn-SageMaker-Job-Arn, required), required TrajectoryId, Status targeting the CompletionStatus enum (`ready` | `failed`, `failed` documented "Trajectory failed; terminal state, no further processing") and an @idempotencyToken ClientToken. Declared errors include ValidationException (400, single required Message) and ConflictException (409). The model states no admission rule for re-entering a status the trajectory already holds, so the rule itself is recorded behavior only: a seal of a trajectory already sealed `failed` is refused HTTP 400 with the ValidationException class and body {"Message":"Cannot transition trajectory <TrajectoryId> to failed from current status: failed"}. The FIXED text of that message is `Cannot transition trajectory `, ` to `, ` from current status: `; its VARIABLE parts are the trajectory id taken from the request's own TrajectoryId, the wire value of the CompletionStatus the call asks for, and the wire value of the status the stored trajectory is in. A trajectory id seen in any one run fills that template and is not part of it. Consequently, of N simultaneous `failed` marks of one rollout EXACTLY ONE is accepted (200, empty body) — the one that finds the trajectory in a status that admits the transition — and every other is refused with that 400. A following UpdateReward on the failed trajectory is then refused 400 ValidationException with the same template instantiated for the reward transition: `Cannot transition trajectory <TrajectoryId> to reward_received from current status: failed`.

Emulator: all five concurrent `failed` marks are accepted. The replay asserts `len(accepted) == 1` and reports "5 of 5 concurrent failed marks were accepted, expected exactly 1"; no losing mark is refused at all, so neither the 400 status, the ValidationException class nor the transition sentence is ever produced for this call. The cause is in the shared admission rather than in any race: services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/ops/complete_rollout.rs:370-383 computes `asks_for_the_seal_it_holds = trajectory.already_sealed_with(requested)` and hands it to crate::state::admit_lifecycle_call, which (src/state.rs:333-346) returns LifecycleCall::Replay for ANY call the lifecycle does not admit as long as that flag is set; the handler then returns CompleteRolloutOutput {} with the 200 success and writes nothing. `Trajectory::already_sealed_with` (src/state.rs:486-498) is `self.completion_status == Some(status)` and deliberately ignores the ClientToken ("It is the SEAL that is compared, not the call that made it"), so once the first mark has recorded completion_status = Failed every later or concurrent mark — same token, a different token, or no token — takes the Replay arm. TrajectoryStatus::admits (src/state.rs:194-199) does NOT admit failed -> failed, and seal_refusal_message/transition_message (src/state.rs:208-256) would already word the refusal correctly, but that path is never reached. The handler's own comment at complete_rollout.rs:332-338 states the opposite of what it does — "of any number of simultaneous marks of one rollout, exactly one finds a trajectory in a status that admits the transition and every other is refused by it" — so the code contradicts its documented contract.

Why: a client is told its seal succeeded when AWS rejects it. Every worker in a racing fleet, every reconciliation loop re-asserting a terminal mark, and every retry with a fresh token is told it sealed the rollout, so none of them can learn that another call already did — the single-winner signal AWS provides is gone. Error-handling branches keyed on the 400/ValidationException never fire, and callers that depend on exactly-once sealing (attributing the failure, emitting the terminal metric, releasing the rollout slot) perform that work N times. Because the refusal is never emitted, the message naming the refused transition and the status the trajectory is actually in is unavailable to any consumer.

Fix: the operation's handler together with the shared lifecycle admission in state. The `already_holds_the_effect` / Replay arm must not admit a second `failed` seal of an already-`failed` trajectory from the stored terminal status alone; such a call must be refused through the operation's ValidationException (400) carrying the transition sentence built from the request's trajectory id, the requested CompletionStatus and the stored trajectory status, leaving exactly one mark accepted. Whatever narrow idempotent-retry behaviour is kept (if any) must not be decided by the recorded terminal status, since that makes every concurrent mark a "retry".

Related already-filed issues that do NOT cover this check and must be reconciled rather than closed blind: OPEN 20270101T075009Z-sagemakerjobruntime-completerollout-a-repeated-failed-seal-is-answered.md describes the same 200-instead-of-400 outcome but attributes it to the ClientToken-matched Replay arm (`repeats_recorded_identifier`) and proposes a fix scoped to that arm; the code has since drifted so that the token is not consulted at all, so that fix as scoped would NOT make this check pass. FIXED 20261230T005913Z-sagemakerjobruntime-2-net-new-causes-a-repeated-failed.md asserts the OPPOSITE — that a repeated `failed` mark must be ACCEPTED 200 under the same token and a new token alike — and the token-blind Replay arm described above is what that fix installed; this behavioral check requires exactly one acceptance, so the two cannot both hold and the single-winner rule is the one grounded here. OPEN 20261229T170028Z-...-re-marking-an-already-failed-trajectory.md is about the WORDING of the failed -> ready refusal, and OPEN 20261226T023934Z-...-answer-409-conflictexception-instead.md about the status/class of refusals that ARE emitted; neither concerns a seal that is wrongly accepted.

Traces: behavioral check sagemakerjobruntime.concurrent-failed-rollout-marks-once.

## Evidence
Behavioral suite: 21/22 passed; the single failure is [mismatch] sagemakerjobruntime.concurrent-failed-rollout-marks-once.

Replay output:
  File "check_sagemakerjobruntime_concurrent_failed_rollout_marks_once.py", line 73, in run
    assert len(accepted) == 1, (
  AssertionError: 5 of 5 concurrent failed marks were accepted, expected exactly 1

What the check does and expects:
1. UpdateReward on an unknown (JobArn, TrajectoryId) pair -> refused ResourceNotFoundException with a message of the form `Trajectory <TrajectoryId> not found for account <account>`. This step PASSED.
2. Five threads, released together by a barrier, each call CompleteRollout(JobArn, TrajectoryId, Status="failed") with NO ClientToken.
   - Expected: exactly 1 accepted (200, empty body); the other 4 refused 400 ValidationException with Message `Cannot transition trajectory <TrajectoryId> to failed from current status: failed` (fixed text `Cannot transition trajectory `, ` to `, ` from current status: `; variables: the request's TrajectoryId, the requested CompletionStatus wire value, the stored status wire value).
   - Observed: 5 of 5 accepted, 0 refused.
3. Never reached: UpdateReward after the race -> expected 400 ValidationException `Cannot transition trajectory <TrajectoryId> to reward_received from current status: failed`.

Model: CompleteRollout POST /complete-rollout, @idempotent, success 200 with empty output; errors include ValidationException (400) and ConflictException (409); Status targets CompletionStatus = {ready, failed}; ClientToken is @idempotencyToken and optional.

Emulator code for the behavior (paths under services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice):
- src/ops/complete_rollout.rs:370-383 — `asks_for_the_seal_it_holds = trajectory.already_sealed_with(requested)` passed to admit_lifecycle_call; `if admitted == LifecycleCall::Replay { return Ok(CompleteRolloutOutput {}) }`.
- src/state.rs:333-346 — admit_lifecycle_call: `if current.admits(target) { Apply } else if already_holds_the_effect { Replay } else { Err(refusal) }`.
- src/state.rs:486-498 — Trajectory::already_sealed_with = `self.completion_status == Some(status)`, documented as deliberately ignoring the ClientToken.
- src/state.rs:194-199 — TrajectoryStatus::admits matches only (InProgress, Ready|Failed) and (Ready, RewardReceived); failed -> failed is NOT admitted.
- src/state.rs:208-218, 246-256 — transition_message / seal_refusal_message, the correct refusal sentence that is never reached for this call.
- src/ops/complete_rollout.rs:332-338 — comment asserting the single-winner rule the code does not implement.

## Steps to Reproduce
1. Replay the behavioral check sagemakerjobruntime.concurrent-failed-rollout-marks-once against the emulator.
2. By hand, with a job ARN of the form arn:aws:sagemaker:<region>:<account>:job/AgentRFT/<job-name> and a fresh <trajectory-id>:
   a. POST /update-reward with header X-Amzn-SageMaker-Job-Arn: <job-arn> and body {"TrajectoryId":"<trajectory-id>","Rewards":[0.5]} — expect 404 ResourceNotFoundException `Trajectory <trajectory-id> not found for account <account>` (this already matches).
   b. Release five simultaneous POST /complete-rollout calls for the same job/trajectory pair, each with body {"TrajectoryId":"<trajectory-id>","Status":"failed"} and NO ClientToken.
      - Observed: all five answered 200 with an empty body.
      - Expected (recorded): exactly one answered 200 with an empty body; the other four answered 400 with the ValidationException class and body {"Message":"Cannot transition trajectory <trajectory-id> to failed from current status: failed"}.
   c. Sequential variant, same defect: POST /complete-rollout once with Status="failed" (200), then repeat the identical call with a DIFFERENT ClientToken or none — observed 200, expected the same 400 transition refusal.
3. Then POST /update-reward for the pair with {"TrajectoryId":"<trajectory-id>","Rewards":[0.5]} — expect 400 ValidationException `Cannot transition trajectory <trajectory-id> to reward_received from current status: failed`.
