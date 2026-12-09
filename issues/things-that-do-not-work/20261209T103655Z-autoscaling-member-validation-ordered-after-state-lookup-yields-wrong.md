Issue-Source: trace-sweep-divergence
Issue-Trace: asg-terminate-instance-xml-character-range
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: asg-terminate-instance-xml-character-range autoscaling-delete-notification-configuration-name-and-topic-length-edge autoscaling-delete-notification-xml-character-range-edge autoscaling-describe-traffic-sources-character-pattern-edge autoscaling-launch-configuration-name-and-image-id-character-pattern autoscaling-predictive-forecast-for-new-forecast-only-policy autoscaling-put-notification-name-and-topic-length-edge autoscaling-put-notification-xml-character-range-edge complete-lifecycle-action-name-length-edges
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling|TerminateInstanceInAutoScalingGroup|4xx->4xx|$
Issue-Key: autoscaling|DeleteNotificationConfiguration|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: autoscaling|CreateLaunchConfiguration|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: autoscaling|CreateLaunchConfiguration|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: autoscaling|GetPredictiveScalingForecast|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: autoscaling|PutNotificationConfiguration|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: autoscaling|CompleteLifecycleAction|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Related: 20261209T103655Z-autoscaling-nexttoken-charset-validation-and-invalidnexttoken-contract-diverge.md
Issue-Related: 20261209T103655Z-autoscaling-validationerror-message-text-diverges-anchored-pattern-and-list.md
Issue-Commit: ae4cf013b972e56d09d6ce5d20f2d54091f00478

# Member validation ordered after state lookup yields wrong error code

> _Note: this issue was identified against the code base at commit `ae4cf013b972e56d09d6ce5d20f2d54091f00478`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TerminateInstanceInAutoScalingGroup

## Description
Seven causes where the emulator reaches the WRONG error class because it evaluates the request in the wrong order: state lookups, account-level refusals and secondary members are consulted before (or instead of) the member whose value is actually illegal. Unlike the message-wording bundle, here the Error.Code itself diverges on four causes.

Shared requirement. AWS validates all input members against the model first and reports the FIRST failing member; only a request that passes validation reaches state resolution or account-feature checks. The validation response is always HTTP 400 Type=Sender Code=ValidationError with "1 validation error detected: Value at '<memberPath>' failed to satisfy constraint: ..." (fixed text apart from the member path and limits).

Cause 1 of 7: TerminateInstanceInAutoScalingGroup with a control-character InstanceId. Smithy: InstanceId targets XmlStringMaxLen19 with the XmlString @pattern. AWS: 400 ValidationError on 'instanceId'. Emulator: 400 ValidationError but Message 'Instance Id not found - No managed instance found for instance ID: <id>' — it looked the instance up. Traces: asg-terminate-instance-xml-character-range#task#1.
Cause 2 of 7: DescribeTrafficSources with a legal group name and a control-character TrafficSourceType. AWS: 400 ValidationError on 'trafficSourceType'. Emulator: reports the GROUP instead — "AutoScalingGroup name not found - Could not find Auto Scaling group named '<name>'". Traces: autoscaling-describe-traffic-sources-character-pattern-edge#task#2.
Cause 3 of 7: CreateLaunchConfiguration with a control-character LaunchConfigurationName. AWS: 400 Code ValidationError on 'launchConfigurationName'. Emulator: 400 Code UnsupportedOperation, Message 'The Launch Configuration creation operation is not available in your account. Use launch templates to create configuration templates for your Auto Scaling groups.' — the account-level refusal is correct for a VALID request but must not pre-empt member validation. Traces: autoscaling-launch-configuration-name-and-image-id-character-pattern#task#1 (and task#2).
Cause 4 of 7: PutNotificationConfiguration with a legal group and a 255-char TopicARN that is not an ARN. AWS: 400 ValidationError 'Invalid TopicARN: <topicArn>' (fixed prefix 'Invalid TopicARN: ' + the value from the request). Emulator: 'AutoScalingGroup name not found - <group>' — it resolved the group (wrongly) instead of validating the topic. Traces: autoscaling-put-notification-name-and-topic-length-edge#task#3 (and autoscaling-put-notification-xml-character-range-edge#task#4).
Cause 5 of 7: DeleteNotificationConfiguration for a topic that is not configured. AWS: 400 ValidationError "Notification Topic '<topicArn>' doesn't exist for '<accountId>'" — fixed text with the topic from the request and the caller's account id from state. Emulator: 'Invalid TopicARN: <topicArn>', i.e. it reports a format fault for a well-formed-but-absent subscription. Traces: autoscaling-delete-notification-configuration-name-and-topic-length-edge#task#10 (and autoscaling-delete-notification-xml-character-range-edge#task#4).
Cause 6 of 7: CompleteLifecycleAction with a malformed ARN-shaped AutoScalingGroupName. AWS: 400 Code InvalidParameterValue, Message 'Invalid ARN specified' (entirely fixed text). Emulator: Code ValidationError, Message 'No active Lifecycle Action found with instance ID <instanceId>' — it skipped ARN parsing and searched for a lifecycle action. Traces: complete-lifecycle-action-name-length-edges#task#4.
Cause 7 of 7: GetPredictiveScalingForecast with EndTime before StartTime. AWS: 400 ValidationError 'A valid start and end time must be specified.' (fixed text, no values). Emulator: 'Given end time must be after start time'. Traces: autoscaling-predictive-forecast-for-new-forecast-only-policy#task#5.

Why this matters: Error.Code is the branch key for every SDK error handler. UnsupportedOperation tells a client the feature is disabled for the account (a permanent, account-wide condition) when the real problem is one bad character in the request; ValidationError instead of InvalidParameterValue hides which parameter class failed; reporting a missing group or instance for a request that was never legal sends callers down a provisioning path. The message texts are equally part of the contract.

Fix: ordering inside each operation's validation — run the full modeled member validation (all members, in model order) before state lookup, ARN parsing, or account-feature gating, and use AWS's error class and message text for the post-validation faults (InvalidParameterValue/'Invalid ARN specified', 'Invalid TopicARN: X', "Notification Topic 'X' doesn't exist for 'acct'", 'A valid start and end time must be specified.').

Traces: asg-terminate-instance-xml-character-range#task#1, autoscaling-describe-traffic-sources-character-pattern-edge#task#2, autoscaling-launch-configuration-name-and-image-id-character-pattern#task#1, autoscaling-put-notification-name-and-topic-length-edge#task#3, autoscaling-delete-notification-configuration-name-and-topic-length-edge#task#10, complete-lifecycle-action-name-length-edges#task#4, autoscaling-predictive-forecast-for-new-forecast-only-policy#task#5

## Evidence
Cause 1: expected "1 validation error detected: Value at 'instanceId' failed to satisfy constraint: Member must satisfy regular expression pattern: [...]", got 'Instance Id not found - No managed instance found for instance ID: i-0123456789\u0001abcd'. Cause 3: expected Code ValidationError + pattern message on 'launchConfigurationName', got Code UnsupportedOperation + 'The Launch Configuration creation operation is not available in your account...'. Cause 4: expected 'Invalid TopicARN: sim2real-probe-asgntop-...', got 'AutoScalingGroup name not found - sim2real-probe-asgnlen-...'. Cause 5: expected "Notification Topic 'sim2real-probe-absent-topic-...' doesn't exist for '000000000000'", got 'Invalid TopicARN: sim2real-probe-absent-topic-...'. Cause 6: expected Code InvalidParameterValue + 'Invalid ARN specified', got Code ValidationError + 'No active Lifecycle Action found with instance ID i-0123456789abcdef0'. Cause 7: expected 'A valid start and end time must be specified.', got 'Given end time must be after start time'. Model: smithy_query operation=CompleteLifecycleAction (InstanceId XmlStringMaxLen19, AutoScalingGroupName ResourceName), PutNotificationConfiguration/DeleteNotificationConfiguration (TopicARN XmlStringMaxLen255 required), CreateLaunchConfiguration (LaunchConfigurationName XmlStringMaxLen255 with XmlString pattern), GetPredictiveScalingForecast (StartTime/EndTime required timestamps).

## Steps to Reproduce
1. Replay asg-terminate-instance-xml-character-range#task#1: a control character in InstanceId yields an instance not-found message instead of the 'instanceId' pattern ValidationError. 2. Replay autoscaling-launch-configuration-name-and-image-id-character-pattern#task#1: observe Code UnsupportedOperation instead of ValidationError. 3. Replay complete-lifecycle-action-name-length-edges#task#4: observe Code ValidationError instead of InvalidParameterValue 'Invalid ARN specified'. 4. Replay the remaining traces in trace_ids for the notification, traffic-source and forecast causes.
