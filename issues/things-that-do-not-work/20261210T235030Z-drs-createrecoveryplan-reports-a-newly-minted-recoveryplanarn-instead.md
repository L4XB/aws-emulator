Issue-Source: trace-sweep-divergence
Issue-Trace: drs-recovery-plan-lifecycle-and-tag-round-trip
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: drs-recovery-plan-lifecycle-and-tag-round-trip
Issue-Shape-Id: com.amazonaws.drs#ElasticDisasterRecoveryService
Issue-Key: drs|CreateRecoveryPlan|2xx->2xx|$.recoveryPlan.recoveryPlanArn
Issue-Finder-Service: com.amazonaws.drs#ElasticDisasterRecoveryService
Issue-Trace-Services: com.amazonaws.drs#ElasticDisasterRecoveryService
Issue-Commit: 7fb661ffa5f1c580881e499c969f66d2a1256a67

# drs CreateRecoveryPlan reports a newly minted recoveryPlanArn instead of the plan the step already identifies

> _Note: this issue was identified against the code base at commit `7fb661ffa5f1c580881e499c969f66d2a1256a67`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRecoveryPlan

## Description
One cause.

Cause 1 of 1: CreateRecoveryPlan answers 201 with a freshly minted plan ARN where the recorded step requires the ARN of the plan that step's fixture already identifies, so the create does not report the plan the client is working with. Fixture drs-recovery-plan-lifecycle-and-tag-round-trip, step task#1.

AWS: POST /CreateRecoveryPlan answers 201 with the required output member recoveryPlan (Smithy: CreateRecoveryPlan -> CreateRecoveryPlanResponse$recoveryPlan, http {method POST, uri /CreateRecoveryPlan, code 201}). RecoveryPlan$recoveryPlanArn is required and targets StrictDRSARN (@length 20..2048, @pattern ^arn:aws(-[a-z0-9]+)*:drs:[a-z0-9-]+:[0-9]{12}:[a-zA-Z0-9_/.-]+$), documented as "The ARN of the Recovery Plan", and the ARN is the only handle the rest of the API takes for a plan (GetRecoveryPlan/UpdateRecoveryPlan/DeleteRecoveryPlan and the tagging route all address a plan by recoveryPlanArn). CreateRecoveryPlanRequest$clientToken targets ClientIdempotencyToken and carries @idempotencyToken (@length 0..64), so a create that repeats a token already spent on the same request is that request repeated: AWS reports the plan that create already made -- the SAME recoveryPlanArn -- rather than minting a second plan, and refuses a token reused with other parameters with the modelled ConflictException (409). Recorded behavior for this step: status 201, and $.recoveryPlan.recoveryPlanArn is the plan ARN the fixture already holds for this plan (the expectation is the fixture's bound recovery_plan_arn value, not a free value).

Emulator: status 201 matched and every other member of the 201 matched, but $.recoveryPlan.recoveryPlanArn was a new, freshly minted plan ARN of the shape arn:aws:drs:<region>:<account>:recovery-plan/plan-<17 base-62 chars> -- a second plan id -- instead of the ARN the step identifies for this plan. Replay verdict: mismatch, divergence key service=drs|CreateRecoveryPlan|status=201->201|keys=$.recoveryPlan.recoveryPlanArn, detail "$.recoveryPlan.recoveryPlanArn: value_mismatch". (The ARN's own syntax is well formed and satisfies StrictDRSARN; what diverges is WHICH plan it names, not its format, and the particular region/account/id characters in one run are per-run values, not the requirement.)

Why: recoveryPlanArn is the plan's identity. A client that creates a plan, retries the create (the SDK sends the same @idempotencyToken on a retry) and then addresses the plan by the ARN the create returned ends up holding an ARN that names a different plan than the one it already has: the first plan is left behind, a subsequent GetRecoveryPlan/UpdateRecoveryPlan/TagResource acts on the wrong plan, the name key and the plan quota are consumed twice, and a lifecycle that deletes "the" plan leaves one plan live. Against AWS the retried create is a no-op that reports the existing plan.

Hypothesis: the emulator keeps idempotency memory ON the plan record (state/recovery_plans.rs RecoveryPlanRecord::tokened_create, read back by ComAmazonawsDrsElasticdisasterrecoveryserviceState::recovery_plan_created_with, which requires the ARN's Region to equal the request's Region and requires the stored TokenedCreate to be EXACTLY equal on token+name+description+tags), so a repeat of a create whose request differs in a member AWS does not key the token on, or whose token memory left the store with a deleted plan, or whose Region is resolved differently from the signing scope, falls straight through to the mint path in ops/create_recovery_plan.rs and answers an ARN for a brand-new plan rather than the plan already created.

Fix: the CreateRecoveryPlan handler's idempotency path and the token memory it reads (the operation's handler plus the service state that holds spent create tokens), so a create that repeats a spent clientToken reports the already-created plan -- same recoveryPlanArn, same createdAt -- and only a genuinely new request mints a plan and a new ARN.

Traces: drs-recovery-plan-lifecycle-and-tag-round-trip#task#1.

## Evidence
Fixture drs-recovery-plan-lifecycle-and-tag-round-trip, step task#1, operation CreateRecoveryPlan (service drs).
Expected: HTTP 201 with $.recoveryPlan.recoveryPlanArn equal to the recovery plan ARN the fixture already binds for this plan (expectation literal '{{recovery_plan_arn}}').
Actual: HTTP 201 with $.recoveryPlan.recoveryPlanArn = a newly minted ARN naming a second plan (observed in this run as 'arn:aws:drs:us-west-2:000000000000:recovery-plan/plan-XkEV1jkS2qiCCn2Tx'; the region, account and plan id characters are per-run values -- the requirement is that the ARN name the plan already created).
Verdict: mismatch. divergence_key service=drs|CreateRecoveryPlan|status=201->201|keys=$.recoveryPlan.recoveryPlanArn; detail "$.recoveryPlan.recoveryPlanArn: value_mismatch (expected '{{recovery_plan_arn}}', got 'arn:aws:drs:us-west-2:000000000000:recovery-plan/plan-XkEV1jkS2qiCCn2Tx')". affected_count 1.
No other member of the 201 diverged and the status itself matched, so the divergence is confined to which plan the returned ARN names.
Model citations: Smithy CreateRecoveryPlan http {POST /CreateRecoveryPlan, code 201}; CreateRecoveryPlanRequest$clientToken -> ClientIdempotencyToken @idempotencyToken @length 0..64; CreateRecoveryPlanResponse$recoveryPlan required; RecoveryPlan$recoveryPlanArn required -> StrictDRSARN @length 20..2048 @pattern ^arn:aws(-[a-z0-9]+)*:drs:[a-z0-9-]+:[0-9]{12}:[a-zA-Z0-9_/.-]+$; RecoveryPlanID @pattern ^plan-[0-9a-zA-Z]{17,59}$; modelled ConflictException (409).
Emulator code touched by the cause: services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/src/ops/create_recovery_plan.rs (token lookup at the top of handle, then the mint path) and services/service-com-amazonaws-drs-elasticdisasterrecoveryservice/src/state/recovery_plans.rs (TokenedCreate, recovery_plan_created_with, arn).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Fixture drs-recovery-plan-lifecycle-and-tag-round-trip, step task#1: CreateRecoveryPlan is issued against the DRS endpoint for a plan the fixture already identifies by its recovery_plan_arn binding, carrying the same clientToken/name/description/tags as the create that produced it.
3. Observe the 201 response body: $.recoveryPlan.recoveryPlanArn is a newly minted ARN (new plan id) rather than the ARN the fixture holds for that plan, so the step is reported as a mismatch on that one key while the status and every other member match.
4. Equivalent by hand: POST /CreateRecoveryPlan with a clientToken and a name, keep the returned recoveryPlanArn, then POST /CreateRecoveryPlan again with the identical body; AWS answers 201 with the SAME recoveryPlanArn (and the same createdAt), the emulator answers 201 with a different recovery-plan/plan-... ARN, and ListRecoveryPlans then shows two plans.
