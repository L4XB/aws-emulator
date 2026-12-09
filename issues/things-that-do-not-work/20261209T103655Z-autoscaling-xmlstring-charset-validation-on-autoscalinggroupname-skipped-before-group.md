Issue-Source: trace-sweep-divergence
Issue-Trace: asg-attach-load-balancers-group-name-pattern-edge
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: asg-attach-load-balancers-group-name-pattern-edge asg-delete-lifecycle-hook-name-pattern-edges asg-delete-policy-member-character-range asg-delete-scheduled-action-control-character-names asg-describe-scheduled-actions-control-character-inputs asg-put-lifecycle-hook-name-pattern-edge asg-set-instance-protection-group-name-xml-character-range asg-warmpool-delete-group-name-character-range autoscaling-attach-instances-group-name-pattern-edge autoscaling-batch-put-scheduled-action-group-name-pattern-edge
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling|AttachLoadBalancers|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: autoscaling|DeleteLifecycleHook|4xx->4xx|$
Issue-Key: autoscaling|DeletePolicy|4xx->4xx|$
Issue-Key: autoscaling|DeleteScheduledAction|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: autoscaling|DescribeScheduledActions|4xx->4xx|$
Issue-Key: autoscaling|PutLifecycleHook|4xx->4xx|$
Issue-Key: autoscaling|SetInstanceProtection|4xx->4xx|$
Issue-Key: autoscaling|DeleteWarmPool|4xx->4xx|$
Issue-Key: autoscaling|AttachInstances|4xx->4xx|$
Issue-Key: autoscaling|BatchPutScheduledUpdateGroupAction|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Commit: ae4cf013b972e56d09d6ce5d20f2d54091f00478

# XmlString charset validation on autoScalingGroupName skipped before group lookup (write paths)

> _Note: this issue was identified against the code base at commit `ae4cf013b972e56d09d6ce5d20f2d54091f00478`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AttachLoadBalancers

## Description
Ten operations share ONE defect: the request's `AutoScalingGroupName` is never checked against its modeled character class before the handler goes looking for the group in state. AWS refuses the request at the protocol/validation layer with a ValidationError naming the member and the pattern; the emulator instead performs a group lookup, misses, and returns its own 'not found' prose under the same HTTP 400 / Code ValidationError.

The shared requirement (all ten causes). Smithy: every one of these inputs targets `XmlStringMaxLen255` (or `ResourceName`) with `@length(min:1,max:255)` and `@pattern "^[\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\\n\\t]*$"`. A value carrying a C0 control character (U+0001, U+0007, U+001F ...) is outside that class, so AWS answers HTTP 400 with:
  Type=Sender, Code=ValidationError,
  Message="1 validation error detected: Value at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\\n\\t]*"
In that message the ONLY variable part is the member path ('autoScalingGroupName' here, lower-camel, as the wire name of the member that failed); the leading '1 validation error detected: Value at ', the ' failed to satisfy constraint: Member must satisfy regular expression pattern: ' connector and the printed character class are fixed text. Note the printed class is the pattern body WITHOUT the model's ^...$ anchors, and the offending value is NOT echoed for a scalar member. Because this is request validation, it must run BEFORE any state lookup, so the group's existence is irrelevant.

Cause 1 of 10: AttachLoadBalancers. Emulator: HTTP 400 Code ValidationError, Message 'AutoScalingGroup name not found - null' (it even interpolates a null group). Traces: asg-attach-load-balancers-group-name-pattern-edge#task#6 (and task#7).
Cause 2 of 10: DeleteLifecycleHook. Emulator: 400 with Message "No Lifecycle Hook found with name '<hook>' for group '<group>'" — a hook lookup performed on an unvalidatable group name. Traces: asg-delete-lifecycle-hook-name-pattern-edges#task#8.
Cause 3 of 10: DeletePolicy. Emulator: 400 Message 'AutoScalingGroup name not found - AutoScalingGroup <name> not found'. Traces: asg-delete-policy-member-character-range#task#4 (and task#5).
Cause 4 of 10: DeleteScheduledAction. Emulator: 400 Message 'AutoScalingGroup name not found - null'. Traces: asg-delete-scheduled-action-control-character-names#task#7 (and task#8).
Cause 5 of 10: DescribeScheduledActions. Emulator: 400 Message 'AutoScalingGroup name not found - AutoScalingGroup <name> not found'. Traces: asg-describe-scheduled-actions-control-character-inputs#task#1 (and task#3).
Cause 6 of 10: PutLifecycleHook. Emulator: 400 Message 'AutoScalingGroup name not found - No such Auto Scaling group: <name>'. Traces: asg-put-lifecycle-hook-name-pattern-edge#task#5.
Cause 7 of 10: SetInstanceProtection. Emulator: 400 Message 'AutoScalingGroup name not found - AutoScalingGroup <name> not found'. Traces: asg-set-instance-protection-group-name-xml-character-range#task#1.
Cause 8 of 10: DeleteWarmPool. Emulator: 400 Message 'AutoScalingGroup name not found - No such Auto Scaling group: <name>'. Traces: asg-warmpool-delete-group-name-character-range#task#2.
Cause 9 of 10: AttachInstances. Emulator: 400 Message 'AutoScalingGroup name not found - AutoScalingGroup: <name> not found'. Traces: autoscaling-attach-instances-group-name-pattern-edge#task#1.
Cause 10 of 10: BatchPutScheduledUpdateGroupAction. Emulator: 400 Message 'AutoScalingGroup name not found - null'. Traces: autoscaling-batch-put-scheduled-action-group-name-pattern-edge#task#6.

Why this matters: a client that validates its own input against the service's reported constraint, or that distinguishes 'malformed request' from 'resource absent', is told the group does not exist when in fact the request was never legal. Retry/provisioning logic keyed on the not-found wording will create or re-create resources in response to what AWS calls a client validation fault, and the five emulator wordings (five different sentences for one condition) make the response unparseable.

Fix: shared request-validation layer for the autoscaling query protocol — apply each member's modeled @pattern/@length before the operation handler resolves state, and emit the single ValidationError template above. The per-operation handlers' 'not found' branches should then only be reachable for a well-formed name.

Traces: asg-attach-load-balancers-group-name-pattern-edge#task#6, asg-delete-lifecycle-hook-name-pattern-edges#task#8, asg-delete-policy-member-character-range#task#4, asg-delete-scheduled-action-control-character-names#task#7, asg-describe-scheduled-actions-control-character-inputs#task#1, asg-put-lifecycle-hook-name-pattern-edge#task#5, asg-set-instance-protection-group-name-xml-character-range#task#1, asg-warmpool-delete-group-name-character-range#task#2, autoscaling-attach-instances-group-name-pattern-edge#task#1, autoscaling-batch-put-scheduled-action-group-name-pattern-edge#task#6

## Evidence
Representative (AttachLoadBalancers, asg-attach-load-balancers-group-name-pattern-edge#task#6): expected HTTP 400 $.ErrorResponse.Error = {Type: Sender, Code: ValidationError, Message: "1 validation error detected: Value at 'autoScalingGroupName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\\n\\t]*"}; actual HTTP 400 with Message 'AutoScalingGroup name not found - null'. Same expected/actual shape for the nine other causes, with the emulator substituting one of: 'AutoScalingGroup name not found - null', 'AutoScalingGroup name not found - AutoScalingGroup <name> not found', 'AutoScalingGroup name not found - No such Auto Scaling group: <name>', 'AutoScalingGroup name not found - AutoScalingGroup: <name> not found', "No Lifecycle Hook found with name '<hook>' for group '<group>'". Model: smithy_query operation=AttachLoadBalancers/PutLifecycleHook/DescribeScheduledActions -> AutoScalingGroupName target XmlStringMaxLen255, pattern ^[\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\\n\\t]*$.

## Steps to Reproduce
1. Replay fixture asg-attach-load-balancers-group-name-pattern-edge, step task#6 (AttachLoadBalancers with an AutoScalingGroupName containing a C0 control character). 2. Observe HTTP 400 but Error.Message 'AutoScalingGroup name not found - null' instead of the '1 validation error detected: Value at \'autoScalingGroupName\' ...' pattern message. 3. Repeat for each trace listed in trace_ids; each sends a control-character group name to a different operation and gets that operation's own not-found prose.
