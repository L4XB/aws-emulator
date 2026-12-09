Issue-Source: trace-sweep-divergence
Issue-Trace: asg-describe-lifecycle-hooks-group-name-character-range
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: asg-describe-lifecycle-hooks-group-name-character-range asg-filter-name-xml-character-range asg-traffic-source-type-length-bounds autoscaling-describe-launch-configurations-next-token-pattern describe-launch-configurations-unissued-page-token autoscaling-update-group-placement-group-control-character-refused scaling-policy-name-pattern-edges
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling|DescribeLifecycleHooks|4xx->2xx|$.ErrorResponse
Issue-Key: autoscaling|DescribeLifecycleHooks|4xx->2xx|status
Issue-Key: autoscaling|DescribeAutoScalingGroups|4xx->2xx|$.ErrorResponse
Issue-Key: autoscaling|DescribeAutoScalingGroups|4xx->2xx|status
Issue-Key: autoscaling|DescribeTrafficSources|4xx->2xx|$.ErrorResponse
Issue-Key: autoscaling|DescribeTrafficSources|4xx->2xx|status
Issue-Key: autoscaling|DescribeLaunchConfigurations|4xx->2xx|$.ErrorResponse
Issue-Key: autoscaling|DescribeLaunchConfigurations|4xx->2xx|status
Issue-Key: autoscaling|UpdateAutoScalingGroup|4xx->2xx|$.ErrorResponse
Issue-Key: autoscaling|UpdateAutoScalingGroup|4xx->2xx|status
Issue-Key: autoscaling|DescribeAutoScalingGroups|2xx->2xx|$
Issue-Key: autoscaling|PutScalingPolicy|4xx->2xx|$
Issue-Key: autoscaling|PutScalingPolicy|4xx->2xx|status
Issue-Key: autoscaling|PutScalingPolicy|4xx->2xx|$.ErrorResponse
Issue-Key: autoscaling|DescribePolicies|2xx->2xx|$
Issue-Commit: ae4cf013b972e56d09d6ce5d20f2d54091f00478

# Control-character and over-long inputs accepted with 200 instead of refused

> _Note: this issue was identified against the code base at commit `ae4cf013b972e56d09d6ce5d20f2d54091f00478`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeLifecycleHooks

## Description
Nine causes where the emulator does not merely mis-word the refusal — it does not refuse at all. An input AWS rejects with HTTP 400 is answered HTTP 200, and in the mutating cases the illegal value is persisted and then echoed back on the read path.

Shared requirement. Smithy: the members below target XmlString / XmlStringMaxLen255 / XmlStringMaxLen64 with @pattern "^[\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\\n\\t]*$" and, where applicable, @length(min:1,max:255). A C0 control character or an over-long value must produce HTTP 400 Type=Sender Code=ValidationError with Message "1 validation error detected: Value at '<memberPath>' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\\n\\t]*" — fixed text apart from the member path, which is the failing member's wire path taken from the request (including list/member indices such as 'filters.1.member.name').

Cause 1 of 9: DescribeLifecycleHooks with a control-character AutoScalingGroupName. Expected 400 pattern ValidationError on 'autoScalingGroupName'; emulator returns 200 with an empty hook list. Traces: asg-describe-lifecycle-hooks-group-name-character-range#task#7 (and task#8).
Cause 2 of 9: DescribeAutoScalingGroups with Filters[0].Name containing a control character. Expected 400 with member path 'filters.1.member.name' (AWS numbers the list element 1-based and names the struct member in lower camel); emulator returns 200. Traces: asg-filter-name-xml-character-range#task#3 (and task#4).
Cause 3 of 9: DescribeTrafficSources with a TrafficSourceType that is both over-length and unsupported. AWS answers 400 Code ValidationError, Message 'Setting <value> as traffic sources is currently not supported. Supported sources are [elb, elbv2, vpc-lattice]. Provide a supported traffic source in your request and try again.' — fixed text with the rejected type echoed from the request. Emulator returns 200. Traces: asg-traffic-source-type-length-bounds#task#5.
Cause 4 of 9: DescribeLaunchConfigurations with a control-character NextToken. Expected 400 pattern ValidationError on 'nextToken' (Smithy: NextToken target XmlString); emulator returns 200. Traces: autoscaling-describe-launch-configurations-next-token-pattern#task#1 (and describe-launch-configurations-unissued-page-token#task#2).
Cause 5 of 9: UpdateAutoScalingGroup with a control-character PlacementGroup. Expected 400 pattern ValidationError on 'placementGroup'; emulator returns 200 and stores the value. Traces: autoscaling-update-group-placement-group-control-character-refused#task#7.
Cause 6 of 9: the read-back of cause 5 — DescribeAutoScalingGroups then serializes the stored control character inside <PlacementGroup>, where AWS's group has no PlacementGroup at all (the update never happened). AWS leaves the member absent. Traces: autoscaling-update-group-placement-group-control-character-refused#task#8.
Cause 7 of 9: PutScalingPolicy with a control-character PolicyName. Expected 400 pattern ValidationError on 'policyName'; emulator returns 200 and mints a PolicyARN that embeds the control character. Traces: scaling-policy-name-pattern-edges#task#7.
Cause 8 of 9: PutScalingPolicy with a non-ASCII-printable PolicyName. AWS answers 400 Code ValidationError with its own fixed text: 'The PolicyName may only contain ASCII printable characters. Please select a different name which doesn\u2019t contain special characters.' (note AWS's U+2019 apostrophe); emulator returns 200. Traces: scaling-policy-name-pattern-edges#task#8.
Cause 9 of 9: the read-back of causes 7/8 — DescribePolicies lists the illegal-named policies alongside the legal one, so the policy collection diverges from AWS's (which holds only the legally named policy). Traces: scaling-policy-name-pattern-edges#task#10.

Why this matters: these are the cases where the emulator is not just differently worded but differently behaved. A client that relies on the service to reject malformed names gets a resource it cannot address or delete by name, an ARN containing an unprintable byte, and a describe response whose XML carries characters the XML charset forbids — which can crash a strict XML parser in the SDK.

Fix: enforce the modeled @pattern/@length for every input member in the autoscaling query request-validation layer (not only for members the handler happens to look up), including list-element struct members and pagination tokens, before the handler mutates or reads state; and add the PolicyName ASCII-printable check and the DescribeTrafficSources supported-source check to those operations' validation.

Traces: asg-describe-lifecycle-hooks-group-name-character-range#task#7, asg-filter-name-xml-character-range#task#3, asg-traffic-source-type-length-bounds#task#5, autoscaling-describe-launch-configurations-next-token-pattern#task#1, autoscaling-update-group-placement-group-control-character-refused#task#7, autoscaling-update-group-placement-group-control-character-refused#task#8, scaling-policy-name-pattern-edges#task#7, scaling-policy-name-pattern-edges#task#8, scaling-policy-name-pattern-edges#task#10

## Evidence
Cause 1: expected status 400 + ErrorResponse.Error pattern message on 'autoScalingGroupName'; actual 200, $.ErrorResponse missing. Cause 2: expected 400 on 'filters.1.member.name'; actual 200. Cause 3: expected 400 'Setting <type> as traffic sources is currently not supported. Supported sources are [elb, elbv2, vpc-lattice]...'; actual 200. Cause 4: expected 400 on 'nextToken'; actual 200. Cause 5: expected 400 on 'placementGroup'; actual 200. Cause 6: actual DescribeAutoScalingGroups member contains <PlacementGroup> with the stored U+0001 while expected group has PlacementGroup absent. Cause 7: expected 400 on 'policyName'; actual 200 <PutScalingPolicyResponse> with PolicyARN '.../policyName/sim2real-probe-asgedge-pol-...\u0001'. Cause 8: expected 400 'The PolicyName may only contain ASCII printable characters...'; actual 200. Cause 9: expected ScalingPolicies holding only the legally named policy; actual two members, the first with PolicyName ending U+0001. Model: smithy_query shape=XmlString,XmlStringMaxLen255 -> pattern ^[\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\\n\\t]*$; operation=DescribeAutoScalingGroups/DescribeTrafficSources/PutScalingPolicy confirm the member targets.

## Steps to Reproduce
1. Replay asg-describe-lifecycle-hooks-group-name-character-range step task#7: DescribeLifecycleHooks with a control character in AutoScalingGroupName returns 200 instead of 400. 2. Replay scaling-policy-name-pattern-edges task#7, task#8 then task#10: the two illegal PutScalingPolicy calls succeed and both policies appear in DescribePolicies. 3. Replay autoscaling-update-group-placement-group-control-character-refused task#7 then task#8: the update is accepted and the control-character PlacementGroup is echoed back. 4. Replay asg-filter-name-xml-character-range#task#3, asg-traffic-source-type-length-bounds#task#5 and autoscaling-describe-launch-configurations-next-token-pattern#task#1 for the remaining causes.
