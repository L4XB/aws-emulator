Issue-Source: trace-sweep-divergence
Issue-Trace: asg-delete-lifecycle-hook-name-pattern-edges
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: asg-delete-lifecycle-hook-name-pattern-edges asg-describe-lifecycle-hooks-group-name-length-and-name-count-edges asg-describe-scheduled-actions-control-character-inputs asg-describe-scheduled-actions-group-name-length-edge asg-launch-configuration-name-length-bounds asg-put-lifecycle-hook-name-pattern-edge asg-terminate-instance-ids-count-bounds asg-terminate-instance-xml-character-range autoscaling-resume-processes-process-name-length-bounds complete-lifecycle-action-name-length-edges complete-lifecycle-action-name-pattern-edges
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling|DeleteLifecycleHook|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: autoscaling|DescribeLifecycleHooks|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: autoscaling|DescribeScheduledActions|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: autoscaling|DescribeLaunchConfigurations|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: autoscaling|PutLifecycleHook|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: autoscaling|TerminateInstanceInAutoScalingGroup|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: autoscaling|ResumeProcesses|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: autoscaling|CompleteLifecycleAction|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Commit: ae4cf013b972e56d09d6ce5d20f2d54091f00478

# ValidationError message text diverges: anchored pattern and list rendering

> _Note: this issue was identified against the code base at commit `ae4cf013b972e56d09d6ce5d20f2d54091f00478`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteLifecycleHook

## Description
Eight causes where the emulator detects the right fault with the right status and code, but renders the message by a different template than AWS. Three sub-templates are wrong: the pattern is printed with its regex anchors, a list member's value is summarised instead of rendered, and the collection-level constraint block is replaced by a per-element one.

Shared requirement. AWS's query-protocol validation message is a strict template: "1 validation error detected: Value <value> at '<memberPath>' failed to satisfy constraint: <constraint phrase>". The fixed text is everything but <value>, <memberPath> and the limit numbers, which come from the request and the model. Two AWS-specific renderings matter here: (a) the constraint phrase prints the @pattern BODY, i.e. without the ^ and $ the Smithy model carries; (b) when the failing member is a LIST, AWS reports the list itself - <value> is the whole list rendered '[e1, e2, ...]' (elements comma-space separated), <memberPath> is the list member's name with no index, and the constraint phrase is the collection form 'Member must satisfy constraint: [<per-element constraints, comma separated>]'.

Cause 1 of 8: DeleteLifecycleHook, bad LifecycleHookName. Smithy: LifecycleHookName targets AsciiStringMaxLen255 @pattern "^[A-Za-z0-9\\-_\\/]+$". AWS prints '... Member must satisfy regular expression pattern: [A-Za-z0-9\\-_\\/]+'; the emulator prints the anchored '^[A-Za-z0-9\\-_\\/]+$'. Traces: asg-delete-lifecycle-hook-name-pattern-edges#task#7.
Cause 2 of 8: PutLifecycleHook, same anchored-pattern defect on 'lifecycleHookName'. Traces: asg-put-lifecycle-hook-name-pattern-edge#task#4.
Cause 3 of 8: DescribeLifecycleHooks with 51 LifecycleHookNames (Smithy: LifecycleHookNames @length(min:0,max:50)). AWS renders the whole list as the value: "1 validation error detected: Value '[n1, n2, ...]' at 'lifecycleHookNames' failed to satisfy constraint: Member must have length less than or equal to 50"; the emulator substitutes "Value '51 items'". Traces: asg-describe-lifecycle-hooks-group-name-length-and-name-count-edges#task#8.
Cause 4 of 8: DescribeLaunchConfigurations with an over-long element in LaunchConfigurationNames. AWS reports the LIST: "Value '[<element>]' at 'launchConfigurationNames' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\\n\\t]*]"; the emulator reports the ELEMENT: "Value '<element>' at 'launchConfigurationNames.1.member' failed to satisfy constraint: Member must have length less than or equal to 255". Traces: asg-launch-configuration-name-length-bounds#task#2 (and task#3).
Cause 5 of 8: TerminateInstanceInAutoScalingGroup with an over-count/over-long instance-id list — same list-vs-element rendering defect. Traces: asg-terminate-instance-ids-count-bounds#task#5 (and task#6, asg-terminate-instance-xml-character-range#task#3, #task#4).
Cause 6 of 8: ResumeProcesses with an over-long ScalingProcesses element — same defect, AWS prints 'Value '[AZRebalance, PPPP...]' at 'scalingProcesses' ... Member must satisfy constraint: [...]', emulator prints 'scalingProcesses.2.member' with a single constraint. Traces: autoscaling-resume-processes-process-name-length-bounds#task#7 (and task#9).
Cause 7 of 8: CompleteLifecycleAction with an over-long authorization resource — same defect on 'authorizationResources.1.member.resourceIdentifier' (@length max 1600); the emulator also truncates the echoed value. Traces: complete-lifecycle-action-name-length-edges#task#3 (and complete-lifecycle-action-name-pattern-edges#task#1, #task#3).
Cause 8 of 8: DescribeScheduledActions for an absent group. AWS's not-found message is exactly 'Group <name> not found'; the emulator prefixes and duplicates: 'AutoScalingGroup name not found - AutoScalingGroup <name> not found'. Fixed text 'Group ' + ' not found' around the group name from the request. Traces: asg-describe-scheduled-actions-control-character-inputs#task#2 (and autoscaling-describe-scheduled-actions-group-name-length-edge#task#1).

Why this matters: the error message is part of the contract. Clients and test suites match on it, humans copy the printed regex straight into their own validators (and an anchored, escaped pattern behaves differently when embedded), and 'Value \'51 items\'' hides which element was at fault. A doubled 'name not found - ... not found' sentence breaks exact-match assertions.

Fix: the autoscaling validation-message formatter (and the not-found message in the DescribeScheduledActions handler): print the @pattern body without anchors, report list-constraint failures against the list member with the whole list as the value and the bracketed collection constraint block, and stop prefixing handler not-found messages.

Traces: asg-delete-lifecycle-hook-name-pattern-edges#task#7, asg-put-lifecycle-hook-name-pattern-edge#task#4, asg-describe-lifecycle-hooks-group-name-length-and-name-count-edges#task#8, asg-launch-configuration-name-length-bounds#task#2, asg-terminate-instance-ids-count-bounds#task#5, autoscaling-resume-processes-process-name-length-bounds#task#7, complete-lifecycle-action-name-length-edges#task#3, asg-describe-scheduled-actions-control-character-inputs#task#2

## Evidence
Cause 1 (asg-delete-lifecycle-hook-name-pattern-edges#task#7): expected "... Member must satisfy regular expression pattern: [A-Za-z0-9\\-_\\/]+", got "... pattern: ^[A-Za-z0-9\\-_\\/]+$". Cause 3: expected "Value '[sim2real-hk-..., ... -n50]' at 'lifecycleHookNames' ... length less than or equal to 50", got "Value '51 items' at 'lifecycleHookNames' ...". Cause 4: expected "Value '[...]' at 'launchConfigurationNames' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [...]]", got "Value '...' at 'launchConfigurationNames.1.member' failed to satisfy constraint: Member must have length less than or equal to 255". Cause 8: expected 'Group <name> not found', got 'AutoScalingGroup name not found - AutoScalingGroup <name> not found'. Model: smithy_query shape=AsciiStringMaxLen255 -> pattern ^[A-Za-z0-9\\-_\\/]+$; operation=DescribeLifecycleHooks -> LifecycleHookNames @length(min:0,max:50); operation=CompleteLifecycleAction -> AutoScalingGroupName target ResourceName @length max 1600.

## Steps to Reproduce
1. Replay asg-delete-lifecycle-hook-name-pattern-edges#task#7 and asg-put-lifecycle-hook-name-pattern-edge#task#4: compare the printed regex (anchored vs unanchored). 2. Replay asg-describe-lifecycle-hooks-group-name-length-and-name-count-edges#task#8: message says "Value '51 items'". 3. Replay asg-launch-configuration-name-length-bounds#task#2, asg-terminate-instance-ids-count-bounds#task#5, autoscaling-resume-processes-process-name-length-bounds#task#7, complete-lifecycle-action-name-length-edges#task#3: all report '<list>.N.member' with one constraint instead of the list with the bracketed constraint set. 4. Replay asg-describe-scheduled-actions-control-character-inputs#task#2 for the doubled not-found sentence.
