Issue-Source: trace-sweep-divergence
Issue-Trace: codepipeline-stage-transition-toggle-on-parked-run
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codepipeline-stage-transition-toggle-on-parked-run codepipeline-update-pipeline-repeated-blocker-name
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline|GetPipelineState|2xx->2xx|$.stageStates[*].inboundTransitionState.disabledReason
Issue-Key: codepipeline|GetPipelineState|2xx->2xx|$.stageStates[*].inboundTransitionState.enabled
Issue-Key: codepipeline|GetPipelineState|2xx->2xx|$.stageStates[*].inboundTransitionState.lastChangedAt
Issue-Key: codepipeline|GetPipelineState|2xx->2xx|$.stageStates[*].inboundTransitionState.lastChangedBy
Issue-Key: codepipeline|UpdatePipeline|4xx->2xx|$.__type
Issue-Key: codepipeline|UpdatePipeline|4xx->2xx|$.message
Issue-Key: codepipeline|UpdatePipeline|4xx->2xx|status
Issue-Key: codepipeline|GetPipeline|2xx->2xx|$.pipeline.stages[*].blockers
Issue-Key: codepipeline|GetPipeline|2xx->2xx|$.pipeline.version
Issue-Key: codepipeline|UpdatePipeline|2xx->2xx|$.pipeline.version
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: 8c5b13a1ce6d65bc2a31d7f7eeaca2d7b996758f

# codepipeline pipeline-mutation bookkeeping: stage transition state and version counter diverge

> _Note: this issue was identified against the code base at commit `8c5b13a1ce6d65bc2a31d7f7eeaca2d7b996758f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePipeline

## Description
The emulator does not maintain the bookkeeping that surrounds a pipeline mutation: a stage's inbound transition state is not recorded when DisableStageTransition/EnableStageTransition change it, and UpdatePipeline skips the blocker-declaration validation so an invalid update is applied and consumes a pipeline version. 7 causes.

Cause 1 of 7 - GetPipelineState does not record a disabled inbound transition.
AWS: Smithy: GetPipelineState output stageStates -> StageState.inboundTransitionState -> TransitionState { enabled (boolean, default false), lastChangedBy, lastChangedAt (timestamp), disabledReason (@length 1..300, pattern ^[a-zA-Z0-9!@ \(\)\.\*\?\-]+$) }. After DisableStageTransition on a stage's Inbound transition, GetPipelineState reports that stage's inboundTransitionState with enabled=false, disabledReason equal to the reason string supplied in the DisableStageTransition request, lastChangedAt set to the time of that call, and lastChangedBy set to the ARN of the caller that made it.
Emulator: the inboundTransitionState keeps enabled=true and carries no disabledReason, no lastChangedAt and no lastChangedBy at all after the disable call.
Why: a client that parks a stage and then polls GetPipelineState to confirm the gate is closed sees the transition still enabled and no reason, so it concludes the hold never took effect (or reapplies it in a loop); dashboards that render "who disabled this and why" have nothing to render.
Fix: the stage-transition state held for each stage in pipeline state, plus the GetPipelineState handler that projects it into StageState.inboundTransitionState.
Traces: codepipeline-stage-transition-toggle-on-parked-run#task#10.

Cause 2 of 7 - the transition-state change stamp is not written on re-enable either.
AWS: EnableStageTransition flips enabled back to true and refreshes lastChangedAt/lastChangedBy to that call (TransitionState members per Smithy above); disabledReason is dropped once the transition is enabled.
Emulator: after the enable call, enabled is correct but lastChangedAt and lastChangedBy are both absent.
Why: the transition state carries no history, so a client cannot tell when or by whom the gate was last touched - a change that AWS always timestamps appears to have never happened.
Fix: same stage-transition state, on the enable path.
Traces: codepipeline-stage-transition-toggle-on-parked-run#task#12.

Cause 3 of 7 - lastChangedBy is never populated on any subsequent read.
AWS: TransitionState.lastChangedBy is the identity that last changed the transition, and AWS returns it on every GetPipelineState once a transition has been changed.
Emulator: on later GetPipelineState calls lastChangedAt appears but lastChangedBy is still missing, i.e. the member is never populated for any transition change.
Why: the principal attribution AWS supplies for a transition change is permanently unavailable to clients and to audit tooling.
Fix: populate TransitionState.lastChangedBy from the caller identity of the Disable/EnableStageTransition request when the state is written.
Traces: codepipeline-stage-transition-toggle-on-parked-run#task#14, and the same cluster member at #task#16.

Cause 4 of 7 - UpdatePipeline accepts two blockers with the same name in one stage.
AWS: Smithy: UpdatePipeline errors include InvalidBlockerDeclarationException (client error, HTTP 400). A stage declaration whose blockers list repeats a blocker name is rejected with HTTP 400, __type "InvalidBlockerDeclarationException" and message "Blocker name '<blockerName>' is used more than once in pipeline stage '<stageName>'" - the fixed text is "Blocker name '", "' is used more than once in pipeline stage '", "'", and the two variable parts are the duplicated blocker name and the stage name taken from the request.
Emulator: answers HTTP 200 with no __type and no message, i.e. it validates nothing and accepts the declaration.
Why: a client that relies on CodePipeline to reject a malformed stage silently installs a pipeline definition AWS would never have stored, and gets no error to surface to the user.
Fix: UpdatePipeline's input validation (duplicate blocker-name check across each stage's blockers, before any state mutation).
Traces: codepipeline-update-pipeline-repeated-blocker-name#task#8.

Cause 5 of 7 - the rejected update is persisted, so GetPipeline serves the invalid declaration.
AWS: because the update is rejected, the stored pipeline is unchanged: GetPipeline still returns the previous declaration, with no blockers on the stage and version 1 (Smithy: PipelineDeclaration.version - "A new pipeline always has a version number of 1. This number is incremented when a pipeline is updated").
Emulator: GetPipeline returns the stage carrying the duplicated blockers list and pipeline.version 2.
Why: the client's subsequent read confirms a definition that cannot exist on AWS, so round-trip/drift checks compare against a shape real CodePipeline would never return.
Fix: follows from cause 4 - validation must run before the pipeline state and version counter are mutated.
Traces: codepipeline-update-pipeline-repeated-blocker-name#task#9.

Cause 6 of 7 - the pipeline version counter is one ahead for the rest of the pipeline's life.
AWS: each accepted UpdatePipeline increments PipelineDeclaration.version by one; a rejected update consumes no version, so the next valid update returns version 2.
Emulator: the next valid UpdatePipeline returns pipeline.version 3.
Why: version is the optimistic-concurrency handle clients pass back and compare; an off-by-one makes every later version number wrong and breaks any client that pins or asserts a pipeline version.
Fix: the version counter in pipeline state (incremented only on an accepted update).
Traces: codepipeline-update-pipeline-repeated-blocker-name#task#10.

Cause 7 of 7 - the inflated version is also served on the read path.
AWS: GetPipeline reports the same version the accepting UpdatePipeline returned - 2 after one accepted update.
Emulator: GetPipeline reports pipeline.version 3.
Why: the read path and the write path agree with each other but both disagree with AWS, so a client cannot detect the skew and will use the wrong version in subsequent calls.
Fix: same version counter in pipeline state.
Traces: codepipeline-update-pipeline-repeated-blocker-name#task#11.

## Evidence
Cause 1 - codepipeline-stage-transition-toggle-on-parked-run#task#10, GetPipelineState, status 200 vs 200: $.stageStates[1].inboundTransitionState.enabled expected False, got True; .disabledReason expected 'Outbound hold?', got None; .lastChangedAt and .lastChangedBy expected present (shaped), got None.
Cause 2 - same fixture #task#12: $.stageStates[1].inboundTransitionState.lastChangedAt and .lastChangedBy expected present (shaped), got None.
Cause 3 - same fixture #task#14 (and #task#16): $.stageStates[1].inboundTransitionState.lastChangedBy expected present (shaped), got None.
Cause 4 - codepipeline-update-pipeline-repeated-blocker-name#task#8, UpdatePipeline: expected status 400 with $.__type 'InvalidBlockerDeclarationException' and $.message "Blocker name 'weekend-freeze' is used more than once in pipeline stage 'Review'"; got status 200 with neither member.
Cause 5 - same fixture #task#9, GetPipeline: $.pipeline.stages[1].blockers expected absent, got [{'name': 'weekend-freeze', 'type': 'Schedule'}, {'name': 'weekend-freeze', 'type': 'Schedule'}]; $.pipeline.version expected 1, got 2.
Cause 6 - same fixture #task#10, UpdatePipeline: $.pipeline.version expected 2, got 3.
Cause 7 - same fixture #task#11, GetPipeline: $.pipeline.version expected 2, got 3.
(Blocker name, stage name and pipeline names above are this recording's values filling the message/state template, not requirements.)

## Steps to Reproduce
1. Replay fixture codepipeline-stage-transition-toggle-on-parked-run: create a pipeline, start a run that parks before the second stage, call DisableStageTransition on that stage's Inbound transition with a reason, then GetPipelineState (step task#10). Inspect stageStates[1].inboundTransitionState. Call EnableStageTransition and GetPipelineState again (task#12, task#14, task#16).
2. Replay fixture codepipeline-update-pipeline-repeated-blocker-name: create a pipeline, then call UpdatePipeline with a stage whose blockers list repeats one blocker name (task#8) - expect HTTP 400 InvalidBlockerDeclarationException. Then GetPipeline (task#9) and confirm the stage has no blockers and version is still 1. Apply one valid UpdatePipeline (task#10) and GetPipeline (task#11) and confirm version is 2.
