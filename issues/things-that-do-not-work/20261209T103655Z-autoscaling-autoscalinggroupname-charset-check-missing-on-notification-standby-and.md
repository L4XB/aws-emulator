Issue-Source: trace-sweep-divergence
Issue-Trace: autoscaling-delete-notification-xml-character-range-edge
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: autoscaling-delete-notification-xml-character-range-edge autoscaling-describe-traffic-sources-character-pattern-edge autoscaling-enter-standby-group-name-pattern-edge autoscaling-exit-standby-group-name-pattern-edge autoscaling-put-notification-xml-character-range-edge batch-delete-scheduled-action-group-name-pattern-edge cancel-instance-refresh-group-name-pattern-edge delete-group-name-control-character-refused scaling-policy-name-pattern-edges start-instance-refresh-group-name-pattern-edge
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling|DeleteNotificationConfiguration|4xx->4xx|$
Issue-Key: autoscaling|DescribeTrafficSources|4xx->4xx|$
Issue-Key: autoscaling|EnterStandby|4xx->4xx|$
Issue-Key: autoscaling|ExitStandby|4xx->4xx|$
Issue-Key: autoscaling|PutNotificationConfiguration|4xx->4xx|$
Issue-Key: autoscaling|BatchDeleteScheduledAction|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: autoscaling|CancelInstanceRefresh|4xx->4xx|$
Issue-Key: autoscaling|DeleteAutoScalingGroup|4xx->4xx|$
Issue-Key: autoscaling|PutScalingPolicy|4xx->4xx|$
Issue-Key: autoscaling|StartInstanceRefresh|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Commit: ae4cf013b972e56d09d6ce5d20f2d54091f00478

# autoScalingGroupName charset check missing on notification, standby and refresh paths

> _Note: this issue was identified against the code base at commit `ae4cf013b972e56d09d6ce5d20f2d54091f00478`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteNotificationConfiguration

## Description
Same root cause as the attach/lifecycle bundle, on ten further operations: `AutoScalingGroupName` is resolved against state before its modeled character class is enforced, so a control-character name produces a 'not found' message instead of AWS's ValidationError pattern message.

The shared requirement (all ten causes). Smithy: each of these inputs targets `XmlStringMaxLen255` with @length(min:1,max:255) and @pattern "^[\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\\n\\t]*$". A value containing U+0001/U+0007/U+001F fails it, and AWS answers HTTP 400, Type=Sender, Code=ValidationError, Message="1 validation error detected: Value at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\\n\\t]*". Fixed text: everything but the member path, which is the wire name of the failing member ('autoScalingGroupName' for all ten). The printed class omits the model's ^...$ anchors and the value is not echoed. Validation precedes state lookup.

Cause 1 of 10: DeleteNotificationConfiguration. Emulator: 400 Code ValidationError Message 'AutoScalingGroup name not found - <name>'. Traces: autoscaling-delete-notification-xml-character-range-edge#task#2.
Cause 2 of 10: DescribeTrafficSources. Emulator: 400 Message "AutoScalingGroup name not found - Could not find Auto Scaling group named '<name>'". Traces: autoscaling-describe-traffic-sources-character-pattern-edge#task#1.
Cause 3 of 10: EnterStandby. Emulator: 400 Message 'AutoScalingGroup name not found - AutoScalingGroup <name> not found'. Traces: autoscaling-enter-standby-group-name-pattern-edge#task#6.
Cause 4 of 10: ExitStandby. Emulator: 400 Message 'AutoScalingGroup name not found - AutoScalingGroup <name> not found'. Traces: autoscaling-exit-standby-group-name-pattern-edge#task#1.
Cause 5 of 10: PutNotificationConfiguration. Emulator: 400 Message 'AutoScalingGroup name not found - <name>'. Traces: autoscaling-put-notification-xml-character-range-edge#task#2.
Cause 6 of 10: BatchDeleteScheduledAction. Emulator: 400 Message 'AutoScalingGroup name not found - null'. Traces: batch-delete-scheduled-action-group-name-pattern-edge#task#1.
Cause 7 of 10: CancelInstanceRefresh. Emulator: 400 Message 'AutoScalingGroup name not found - Auto Scaling group with name <name> not found'. Traces: cancel-instance-refresh-group-name-pattern-edge#task#6.
Cause 8 of 10: DeleteAutoScalingGroup. Emulator: 400 Message "AutoScalingGroup name not found - AutoScalingGroup '<name>' not found". Traces: delete-group-name-control-character-refused#task#6.
Cause 9 of 10: PutScalingPolicy. Emulator: 400 Message 'Group <name> not found' (not even the 'AutoScalingGroup name not found - ' prefix the other handlers use). Traces: scaling-policy-name-pattern-edges#task#6.
Cause 10 of 10: StartInstanceRefresh. Emulator: 400 Message 'AutoScalingGroup name not found - null'. Traces: start-instance-refresh-group-name-pattern-edge#task#6.

Why this matters: clients cannot tell a malformed request from a missing group, and the 'null' interpolations expose emulator internals. Automation that reacts to a not-found by (re)creating a group will act on a request AWS classified as a client validation error.

Fix: the same shared request-validation layer for the autoscaling query protocol (apply modeled @pattern/@length to every input member before the handler touches state); these ten handlers' not-found branches must only be reachable for well-formed names.

Traces: autoscaling-delete-notification-xml-character-range-edge#task#2, autoscaling-describe-traffic-sources-character-pattern-edge#task#1, autoscaling-enter-standby-group-name-pattern-edge#task#6, autoscaling-exit-standby-group-name-pattern-edge#task#1, autoscaling-put-notification-xml-character-range-edge#task#2, batch-delete-scheduled-action-group-name-pattern-edge#task#1, cancel-instance-refresh-group-name-pattern-edge#task#6, delete-group-name-control-character-refused#task#6, scaling-policy-name-pattern-edges#task#6, start-instance-refresh-group-name-pattern-edge#task#6

## Evidence
Representative (DeleteNotificationConfiguration, autoscaling-delete-notification-xml-character-range-edge#task#2): expected 400 body ErrorResponse.Error {Type: Sender, Code: ValidationError, Message: "1 validation error detected: Value at 'autoScalingGroupName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\\n\\t]*"}; actual 400 <ErrorResponse><Error><Code>ValidationError</Code><Message>AutoScalingGroup name not found - sim2real-probe-asgndel-...\u001f</Message>. The nine other causes diverge identically, each with its handler's own not-found sentence (listed per cause). Model: smithy_query operation=DeleteNotificationConfiguration,PutNotificationConfiguration,DescribeTrafficSources,PutScalingPolicy -> AutoScalingGroupName target XmlStringMaxLen255 with the XmlString pattern.

## Steps to Reproduce
1. Replay autoscaling-delete-notification-xml-character-range-edge step task#2 (DeleteNotificationConfiguration whose AutoScalingGroupName ends in U+001F). 2. Observe 'AutoScalingGroup name not found - ...' instead of the pattern ValidationError. 3. Repeat for the nine traces in trace_ids — each is the same control-character name sent to a different operation.
