Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemakerjobruntime.complete-rollout-repeated-failed-mark-accepted sagemakerjobruntime.trajectory-id-bound-to-first-job-rejected
Issue-Shape-Id: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Key: sagemakerjobruntime|CompleteRollout|ValidationException
Issue-Key: sagemakerjobruntime.trajectory-id-bound-to-first-job-rejected|run#18|AssertionError|assert got == unknown(shared), (
Issue-Finder-Service: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Trace-Services: com.amazonaws.sagemakerjobruntime#AgenticRFTRuntimeService
Issue-Commit: 5bef733fa97b4c3df2e691d54985df890dc9e565

# sagemakerjobruntime: 2 net-new causes — a repeated `failed` CompleteRollout is refused instead of accepted, and a trajectory id is scoped per job instead of bound to the job that first marked it

> _Note: this issue was identified against the code base at commit `5bef733fa97b4c3df2e691d54985df890dc9e565`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteRollout

## Description
Two net-new root causes in the rollout-lifecycle pair (CompleteRollout / UpdateReward) of the AgenticRFT runtime, both grounded in failing behavioral checks of this service. Both live in the trajectory store's lifecycle rules (`services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/src/state.rs`) and the CompleteRollout handler.

=== Cause 1 of 2: re-marking an already-`failed` trajectory `failed` is refused 400 instead of accepted ===
Failing check: sagemakerjobruntime.complete-rollout-repeated-failed-mark-accepted

AWS: Smithy (`smithy_query(query="operation", operation="CompleteRollout")`) models CompleteRollout as POST /complete-rollout, `@idempotent: true`, success 200 with an EMPTY output shape (`CompleteRolloutResponse` has no members), input `JobArn` (header `X-Amzn-SageMaker-Job-Arn`), required `TrajectoryId`, `Status` (`CompletionStatus` = ready|failed) and `ClientToken` (`@idempotencyToken`). For the admission rule itself: recorded behavior only — the replayed check shows that marking a trajectory `failed` when it is ALREADY `failed` is ACCEPTED, answering 200 with an empty body (`{}` once ResponseMetadata is stripped), and that this holds whether the retry carries the SAME `ClientToken` as the first mark or a brand-new one. The trajectory stays `failed` afterwards: a subsequent `UpdateReward` on it is still refused 400 `ValidationException` with the message whose fixed text is `Cannot transition trajectory `, ` to reward_received from current status: failed` and whose only variable part is the `TrajectoryId` taken from the request (the recording's `sim2real-behav-rep-traj-...` id is that run's value filling the template, not part of it). So `failed -> failed` is a no-op the service admits, not a transition it forbids; only a transition that would make a failed rollout usable again (`failed -> ready`) is refused.

Emulator: the second and third marks are refused `400 ValidationException` with `Cannot transition trajectory <TrajectoryId> to failed from current status: failed`. `TrajectoryStatus::admits` (src/state.rs:174) matches only `(InProgress, Ready|Failed)` and `(Ready, RewardReceived)`, so a re-entry of the status already held is inadmissible by construction, and `admit_lifecycle_transition` (src/state.rs:273) turns that into the generic transition refusal for both lifecycle operations. The replay fails on the very first same-token retry and would still fail on the new-token retry.

Why: a client that loses the response to a CompleteRollout and retries — exactly what the `@idempotencyToken` member and `@idempotent` trait tell an SDK it may do — is told its rollout cannot be sealed. A trainer or orchestrator that reconciles by re-asserting the terminal status it believes a rollout reached gets a hard 400 for a mark the service already holds, and must special-case parsing the transition sentence to distinguish "already done" from a real error.

Fix: the operation's handler / the lifecycle admission in state (`TrajectoryStatus::admits` + `admit_lifecycle_transition`, and CompleteRollout's use of them in src/ops/complete_rollout.rs): a `failed` mark of a trajectory already `failed` must be admitted as a no-op answering 200 with the empty output, leaving status, completion status and rewards unchanged, independently of the `ClientToken` submitted. Note the existing OPEN issue `20261228T003916Z-sagemakerjobruntime-completerollout-wrong-behavior--r2.md` does NOT cover this: it is about honouring a RECORDED `ClientToken` on a replayed identical request, whereas this check shows AWS accepts the repeated `failed` mark under a NEW token too, so a token-comparison fix alone leaves this check failing.

Traces: sagemakerjobruntime.complete-rollout-repeated-failed-mark-accepted.

=== Cause 2 of 2: a trajectory id is keyed per job, so a second job resolves an id the first job owns ===
Failing check: sagemakerjobruntime.trajectory-id-bound-to-first-job-rejected

AWS: recorded behavior only — the model binds `JobArn` and `TrajectoryId` on all four operations but says nothing about their scoping. The replayed check shows a trajectory id belongs to the JOB that first marked it, account-wide: after job A marks id X `failed`, job B's CompleteRollout of the SAME id X is still accepted (200, empty body), yet job B subsequently finds NO such trajectory — `UpdateReward(JobArn=B, TrajectoryId=X)` and `CompleteRollout(JobArn=B, TrajectoryId=X, Status=ready)` are both refused `404 ResourceNotFoundException` whose message fixed text is `Trajectory ` ... ` not found for account ` followed by the account the call is served for, with the trajectory id taken from the request. Job B's OWN ids resolve normally (its own mark then seals, and a reward on it is refused with the `Cannot transition trajectory <id> to reward_received from current status: failed` sentence), and job A continues to see id X as its own sealed trajectory. So the later mark under another job is accepted but establishes nothing visible to that job.

Emulator: the trajectory store is keyed by `(job identity, TrajectoryId)` — `trajectory_key` (src/state.rs:425) returns `(job_identity(job_arn).to_string(), trajectory_id.to_string())` and `trajectories: HashMap<TrajectoryKey, Trajectory>` (src/state.rs:486) is read through `trajectory`/`trajectory_mut` (src/state.rs:509, 516). Job B's `failed` mark therefore CREATES a second, independent record for the same id, and the following `UpdateReward(JobArn=B, TrajectoryId=X)` resolves it and is refused `ValidationException` `Cannot transition trajectory <id> to reward_received from current status: failed` where AWS answers `ResourceNotFoundException` `Trajectory <id> not found for account <account>` — the replay reports exactly that pair (`the second job found the first job's trajectory`).

Why: trajectory ids are not a per-job namespace on AWS, so a client cannot assume one. A caller that reuses a trajectory id under a different job ARN is, on AWS, told the id is unknown to that job (404) and knows to mint a new one; against the emulator it silently gets a second live trajectory under the duplicated id, and then receives a 400 lifecycle refusal — a different status, error code and message — where it expects a 404. Any error-handling branch keyed on `ResourceNotFoundException` (retry with a fresh id, treat as unowned) never fires, and cross-job id collisions are masked instead of surfaced.

Fix: the service's state keying and the rollout-lifecycle resolution (`trajectory_key` / `TrajectoryKey` / the store lookups in src/state.rs, and the `MissingTrajectory` create arm reached from `serve_rollout_trajectory`): a trajectory id must be owned account-wide by the job that first established it; a `failed` CompleteRollout naming an id already owned by another job is still answered 200 with the empty output but must establish no record for the calling job, and every later lookup of that pair under the non-owning job must answer `ResourceNotFoundException` with the not-found sentence.

Traces: sagemakerjobruntime.trajectory-id-bound-to-first-job-rejected.

## Evidence
Behavioral suite: 20/22 passed (90.9%); sagemakerjobruntime 20/22, 2 failed. Neither failure is marked ALREADY FILED or OWNED by an open issue.

Cause 1 — [error] sagemakerjobruntime.complete-rollout-repeated-failed-mark-accepted:
  botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the CompleteRollout operation: Cannot transition trajectory sim2real-behav-rep-traj-55cdd374efdf to failed from current status: failed
  Expected: each of the three marks (first, same-token retry, new-token retry) returns 200 with body {} and leaves the trajectory failed, so a following UpdateReward is refused ('ValidationException', 'Cannot transition trajectory <id> to reward_received from current status: failed').
  Actual: the first mark succeeds; the repeated mark raises 400 ValidationException 'Cannot transition trajectory <id> to failed from current status: failed'.
  Emulator source: src/state.rs:174 `TrajectoryStatus::admits` admits only (InProgress, Ready|Failed) and (Ready, RewardReceived); src/state.rs:273 `admit_lifecycle_transition`; src/state.rs:188 `transition_message`; src/ops/complete_rollout.rs:345 applies them.

Cause 2 — [mismatch] sagemakerjobruntime.trajectory-id-bound-to-first-job-rejected:
  AssertionError: the second job found the first job's trajectory: ('ValidationException', 'Cannot transition trajectory sim2real-behav-shared-7e4ce3c0d0eb to reward_received from current status: failed'), expected ('ResourceNotFoundException', 'Trajectory sim2real-behav-shared-7e4ce3c0d0eb not found for account 000000000000')
  Expected: after job 'other' marks the id 'shared' that job 'owner' first marked (that mark itself returns {}), UpdateReward(JobArn=other, TrajectoryId=shared) and CompleteRollout(JobArn=other, TrajectoryId=shared, Status=ready) both answer ResourceNotFoundException 'Trajectory <id> not found for account <account>'.
  Actual: the second job's mark created its own record, so UpdateReward under that job resolves it and answers 400 ValidationException with the reward_received transition sentence.
  Emulator source: src/state.rs:406 `pub type TrajectoryKey = (String, String)`; src/state.rs:425 `trajectory_key` = (job_identity(job_arn), trajectory_id); src/state.rs:486 `trajectories: HashMap<TrajectoryKey, Trajectory>`; src/state.rs:509/516 `trajectory`/`trajectory_mut`; src/state.rs:466 `trajectory_not_found_message`.

Model (smithy_query query="operation" operation="CompleteRollout,UpdateReward" on services/service-com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice/smithy-model/com-amazonaws-sagemakerjobruntime-agenticrftruntimeservice.json): both are `@idempotent` POSTs with 200 success and empty output shapes; both bind `JobArn` as the `X-Amzn-SageMaker-Job-Arn` header plus required `TrajectoryId` and an `@idempotencyToken` `ClientToken`; declared errors include ValidationException (400) and ResourceNotFoundException (404). The model states no admission rule and no id-scoping rule, so both causes are pinned by the recorded behavior above.

## Steps to Reproduce
Cause 1:
1. POST /complete-rollout with header `X-Amzn-SageMaker-Job-Arn: arn:aws:sagemaker:<region>:<account>:job/AgentRFT/<job-name>` and body `{"TrajectoryId":"<id>","Status":"failed","ClientToken":"<tok1>"}` — 200, empty body.
2. Repeat the identical request (same `<tok1>`). Observed: 400 ValidationException `Cannot transition trajectory <id> to failed from current status: failed`. Expected: 200 with an empty body.
3. Repeat once more with a NEW ClientToken `<tok2>`. Observed: the same 400. Expected: 200 with an empty body.
4. After each accepted mark, POST /update-reward for the same job/trajectory with `{"Rewards":[0.5]}` and confirm it is refused 400 ValidationException `Cannot transition trajectory <id> to reward_received from current status: failed` (the trajectory must remain failed).

Cause 2:
1. POST /complete-rollout under job ARN A (`.../job/AgentRFT/<owner>`) with `{"TrajectoryId":"<shared>","Status":"failed"}` — 200.
2. POST /update-reward under job A for `<shared>` — 400 ValidationException with the reward_received transition sentence (correct today).
3. POST /complete-rollout under a DIFFERENT job ARN B (`.../job/AgentRFT/<other>`) with the same `{"TrajectoryId":"<shared>","Status":"failed"}` — 200 with an empty body (correct today), but it must establish nothing for job B.
4. POST /update-reward under job B for `<shared>` with `{"Rewards":[1.0]}`. Observed: 400 ValidationException `Cannot transition trajectory <shared> to reward_received from current status: failed`. Expected: 404 ResourceNotFoundException `Trajectory <shared> not found for account <account>`.
5. POST /complete-rollout under job B with `{"TrajectoryId":"<shared>","Status":"ready"}`. Expected the same 404 ResourceNotFoundException.
6. Confirm job B's own id resolves (mark `<own>` failed under B, then UpdateReward on it is refused with the reward_received transition sentence) and that job A still sees `<shared>` as its own sealed trajectory.
