Issue-Source: trace-sweep-divergence
Issue-Trace: asg-delete-lifecycle-hook-name-pattern-edges
Issue-Step: setup#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: asg-delete-lifecycle-hook-name-pattern-edges asg-describe-lifecycle-hooks-group-name-character-range
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling|CreateAutoScalingGroup|2xx->4xx|status
Issue-Key: autoscaling|PutLifecycleHook|2xx->4xx|status
Issue-Key: autoscaling|DescribeLifecycleHooks|2xx->2xx|$.DescribeLifecycleHooksResponse.DescribeLifecycleHooksResult.LifecycleHooks
Issue-Key: autoscaling|DeleteLifecycleHook|2xx->4xx|$.DeleteLifecycleHookResponse
Issue-Key: autoscaling|DeleteLifecycleHook|2xx->4xx|status
Issue-Commit: ae4cf013b972e56d09d6ce5d20f2d54091f00478

# Lifecycle hook setup path refuses group and hook names AWS accepts

> _Note: this issue was identified against the code base at commit `ae4cf013b972e56d09d6ce5d20f2d54091f00478`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAutoScalingGroup

## Description
The mirror image of the over-permissive bundle: here the emulator REFUSES requests AWS accepts, and the whole lifecycle-hook flow collapses behind it.

Cause 1 of 4: CreateAutoScalingGroup. AWS: recorded behavior — a group whose AutoScalingGroupName contains an embedded space (and, as recorded, a trailing control byte) is accepted with HTTP 200 and an empty CreateAutoScalingGroupResponse; the group is then addressable under that exact name, as the later DescribeLifecycleHooks projection shows (AutoScalingGroupName 'sim2real-probe-dlhp-... two words'). Smithy: AutoScalingGroupName targets XmlStringMaxLen255 whose @pattern character class explicitly includes U+0020, so a space is legal and must not be rejected. Emulator: HTTP 400. Why: every client that uses a human-readable group name containing spaces is locked out of group creation; this single refusal cascades into the three causes below, so the emulator cannot exercise lifecycle hooks at all for such a group. Fix: CreateAutoScalingGroup's name validation — stop applying a stricter-than-modeled character/format rule to AutoScalingGroupName. Traces: asg-delete-lifecycle-hook-name-pattern-edges#setup#5 (and asg-describe-lifecycle-hooks-group-name-character-range#setup#5).

Cause 2 of 4: PutLifecycleHook on that group. AWS: 200 with an empty PutLifecycleHookAnswer for a hook name matching AsciiStringMaxLen255 (@pattern ^[A-Za-z0-9\\-_\\/]+$ — the recorded name 'sim2real-hk-.../stage_two-b' uses only legal characters, '/' included). Emulator: 400. Why: hook registration is unusable on this group. Fix: PutLifecycleHook validation/handler — accept names that satisfy the modeled pattern (including '/' and '_'), and do not inherit the group-name refusal. Traces: asg-delete-lifecycle-hook-name-pattern-edges#setup#6 (and asg-describe-lifecycle-hooks-group-name-character-range#setup#6).

Cause 3 of 4: DescribeLifecycleHooks. AWS: 200 projecting the registered hook with AutoScalingGroupName, LifecycleHookName, LifecycleTransition ('autoscaling:EC2_INSTANCE_TERMINATING'), DefaultResult ('CONTINUE'), HeartbeatTimeout and GlobalTimeout (GlobalTimeout being the service-computed ceiling, a multiple of the heartbeat, not a client value). Emulator: 200 with LifecycleHooks empty. Why: a client polling for its hook never sees it, so a termination-hook workflow never starts. Fix: DescribeLifecycleHooks projection/state — serialize every registered hook with the full member set above. Traces: asg-delete-lifecycle-hook-name-pattern-edges#task#9 (and asg-describe-lifecycle-hooks-group-name-character-range#task#11).

Cause 4 of 4: DeleteLifecycleHook of the registered hook. AWS: 200 with DeleteLifecycleHookResponse/DeleteLifecycleHookResult present. Emulator: 400 and no DeleteLifecycleHookResponse element at all. Why: the hook cannot be removed, so teardown and re-registration both fail. Fix: DeleteLifecycleHook handler/state — resolve the hook by (group, name) and return the empty success envelope. Traces: asg-delete-lifecycle-hook-name-pattern-edges#task#10.

Note: causes 2-4 are reached only once cause 1 is fixed; a fixer must re-replay all four steps in order rather than stopping at the first green.

Traces: asg-delete-lifecycle-hook-name-pattern-edges#setup#5, asg-delete-lifecycle-hook-name-pattern-edges#setup#6, asg-delete-lifecycle-hook-name-pattern-edges#task#9, asg-delete-lifecycle-hook-name-pattern-edges#task#10

## Evidence
Cause 1: step setup#5 expected status 200, got 400 (also asg-describe-lifecycle-hooks-group-name-character-range#setup#5). Cause 2: step setup#6 expected 200, got 400. Cause 3: expected $.DescribeLifecycleHooksResponse.DescribeLifecycleHooksResult.LifecycleHooks = {member: {AutoScalingGroupName: 'sim2real-probe-dlhp-... two words', LifecycleHookName: 'sim2real-hk-.../stage_two-b', LifecycleTransition: 'autoscaling:EC2_INSTANCE_TERMINATING', GlobalTimeout: '12000', HeartbeatTimeout: '120', DefaultResult: 'CONTINUE'}}, got '' (empty). Cause 4: expected 200 with $.DeleteLifecycleHookResponse {DeleteLifecycleHookResult: '', ResponseMetadata: {...}}, got 400 and $.DeleteLifecycleHookResponse missing. Model: smithy_query shape=XmlStringMaxLen255 (character class includes \\u0020) and AsciiStringMaxLen255 (^[A-Za-z0-9\\-_\\/]+$); operation=PutLifecycleHook/DescribeLifecycleHooks.

## Steps to Reproduce
1. Replay fixture asg-delete-lifecycle-hook-name-pattern-edges from the start. 2. setup#5 (CreateAutoScalingGroup with a space in the group name) returns 400 where the recording has 200 — everything after it is unreachable. 3. After fixing that, setup#6 (PutLifecycleHook) still returns 400. 4. task#9 (DescribeLifecycleHooks) returns an empty LifecycleHooks list, and task#10 (DeleteLifecycleHook) returns 400 with no response envelope.
