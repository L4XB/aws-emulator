Issue-Source: trace-sweep-divergence
Issue-Trace: asg-detach-load-balancers-group-name-255-edge
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: asg-detach-load-balancers-group-name-255-edge autoscaling-classic-load-balancer-detach-from-group autoscaling-group-created-time-utc-iso8601 autoscaling-instance-refresh-rollback-restores-version autoscaling-instance-refresh-start-then-cancel autoscaling-instances-attach-then-detach-keeps-instance autoscaling-launch-instances-synchronous-into-own-subnet autoscaling-predictive-forecast-for-new-forecast-only-policy
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling|DescribeLoadBalancers|2xx->2xx|$
Issue-Key: autoscaling|DescribeLoadBalancers|2xx->2xx|$.DescribeLoadBalancersResponse.DescribeLoadBalancersResult.LoadBalancers.member.State
Issue-Key: autoscaling|DescribeAutoScalingGroups|2xx->2xx|$.DescribeAutoScalingGroupsResponse.DescribeAutoScalingGroupsResult.AutoScalingGroups.member.CreatedTime
Issue-Key: autoscaling|DescribeInstanceRefreshes|2xx->2xx|$.DescribeInstanceRefreshesResponse.DescribeInstanceRefreshesResult.InstanceRefreshes.member.DesiredConfiguration.LaunchTemplate.LaunchTemplateName
Issue-Key: autoscaling|DescribeInstanceRefreshes|2xx->2xx|$.DescribeInstanceRefreshesResponse.DescribeInstanceRefreshesResult.InstanceRefreshes.member.RollbackDetails.RollbackReason
Issue-Key: autoscaling|DescribeInstanceRefreshes|2xx->2xx|$.DescribeInstanceRefreshesResponse.DescribeInstanceRefreshesResult.InstanceRefreshes.member.StatusReason
Issue-Key: autoscaling|DetachInstances|2xx->2xx|$.DetachInstancesResponse.DetachInstancesResult.Activities.member.Cause
Issue-Key: autoscaling|DescribeScalingActivities|2xx->2xx|$.DescribeScalingActivitiesResponse.DescribeScalingActivitiesResult.Activities.member.Cause
Issue-Key: autoscaling|LaunchInstances|2xx->2xx|$.LaunchInstancesResponse.LaunchInstancesResult.Instances.member.MarketType
Issue-Key: autoscaling|LaunchInstances|2xx->2xx|$.LaunchInstancesResponse.LaunchInstancesResult.Instances.member.Origin
Issue-Key: autoscaling|GetPredictiveScalingForecast|2xx->2xx|$.GetPredictiveScalingForecastResponse.GetPredictiveScalingForecastResult.UpdateTime
Issue-Commit: ae4cf013b972e56d09d6ce5d20f2d54091f00478

# Read-path projection omits modeled fields and misreports activity causes

> _Note: this issue was identified against the code base at commit `ae4cf013b972e56d09d6ce5d20f2d54091f00478`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeLoadBalancers

## Description
Eight causes on successful (HTTP 200) read paths: the status matches but the projected document diverges — a state machine that never advances, modeled members omitted, service-authored texts reworded, and a timestamp rendered with the wrong precision.

Cause 1 of 8: DescribeLoadBalancers never reports InService. AWS: Smithy documents LoadBalancerState.State as Adding -> Added -> InService (and 'the load balancer enters this state immediately if you attach it in the CreateAutoScalingGroup API call'); a classic load balancer attached to a group reaches 'InService'. Emulator: State stays 'Added' forever — the replay polled 37 times over the 180s cap. Why: any client that waits for InService before cutting traffic over hangs indefinitely. Fix: the load-balancer attachment state machine in autoscaling state — advance Added -> InService once an instance passes the ELB health check (immediately when there are no instances to wait for). Traces: asg-detach-load-balancers-group-name-255-edge#task#8 (and autoscaling-classic-load-balancer-detach-from-group#task#8).

Cause 2 of 8: DescribeAutoScalingGroups CreatedTime precision. AWS: recorded behavior — CreatedTime is ISO-8601 UTC with at most millisecond precision and a 'Z' suffix (the fixture asserts the shape, not the instant). Emulator: '2026-12-09T10:23:18.972589Z' — 6 fractional digits. Why: clients and parsers that accept the documented precision reject or mis-round the value; this is a format defect, not the per-run instant. Fix: the autoscaling timestamp serializer for query-protocol responses. Traces: autoscaling-group-created-time-utc-iso8601#task#7.

Cause 3 of 8: DescribeInstanceRefreshes after a manual rollback. AWS: RollbackDetails.RollbackReason is the service-authored sentence 'Rollback triggered due to user request.' and the refresh carries DesiredConfiguration.LaunchTemplate.LaunchTemplateName (the template the refresh targets, echoed from state). Emulator: RollbackReason 'A manual rollback was initiated.' and DesiredConfiguration.LaunchTemplate.LaunchTemplateName absent. Why: a client reading the rollback reason or re-deriving the desired template from the refresh record gets the wrong text and a missing name. Fix: DescribeInstanceRefreshes projection + the rollback path in state. Traces: autoscaling-instance-refresh-rollback-restores-version#task#11.

Cause 4 of 8: DescribeInstanceRefreshes after a cancel. AWS: StatusReason 'Cancelled due to user request.' plus the same DesiredConfiguration.LaunchTemplate.LaunchTemplateName. Emulator: StatusReason absent and LaunchTemplateName absent (Smithy: InstanceRefresh.StatusReason and .DesiredConfiguration are modeled members). Why: the only machine-readable explanation of a cancelled refresh is missing. Fix: same projection — populate StatusReason on cancel. Traces: autoscaling-instance-refresh-start-then-cancel#task#10.

Cause 5 of 8: DetachInstances activity Cause text. AWS: the Activity.Cause for a user-requested detach is 'At <timestamp> instance <instanceId> was detached in response to a user request, shrinking the capacity from <old> to <new>.' — fixed wording with the activity time, the detached instance id and the two capacities taken from the request/state. Emulator: 'At <timestamp> a user request explicitly detached instances from the group changing the desired capacity from <old> to <new>.' — different sentence and it never names the instance. Why: Cause is the audit trail; tooling that extracts the instance id from it finds nothing. Fix: the activity-cause formatter for the DetachInstances handler. Traces: autoscaling-instances-attach-then-detach-keeps-instance#task#12.

Cause 6 of 8: the same wrong Cause text resurfaces through DescribeScalingActivities, so the stored activity (not just the synchronous response) carries it. Fix: same formatter, applied where the activity is recorded in state. Traces: autoscaling-instances-attach-then-detach-keeps-instance#task#15.

Cause 7 of 8: LaunchInstances omits per-collection fields. AWS: each Instances member carries MarketType 'on-demand' (Smithy: InstanceCollection.MarketType, 'the market type for the instances (On-Demand or Spot)') and Origin 'EC2' (recorded behavior only — Origin is not in the on-disk InstanceCollection shape, but AWS returns it). Emulator: both members absent. Why: a client that distinguishes spot from on-demand capacity, or EC2-originated from other-originated instances, has nothing to read. Fix: the LaunchInstances response projection. Traces: autoscaling-launch-instances-synchronous-into-own-subnet#task#6 (and task#7).

Cause 8 of 8: GetPredictiveScalingForecast emits UpdateTime for a brand-new forecast-only policy. AWS: recorded behavior — for a policy with no computed forecast yet the response omits UpdateTime entirely (the model marks it required, but the recording shows the element absent). Emulator: UpdateTime present with a current timestamp. Why: a client uses UpdateTime's presence to decide whether a forecast has ever been computed, so it reads stale/empty forecast data as fresh. Fix: GetPredictiveScalingForecast projection — emit UpdateTime only once a forecast exists. Traces: autoscaling-predictive-forecast-for-new-forecast-only-policy#task#4.

Traces: asg-detach-load-balancers-group-name-255-edge#task#8, autoscaling-group-created-time-utc-iso8601#task#7, autoscaling-instance-refresh-rollback-restores-version#task#11, autoscaling-instance-refresh-start-then-cancel#task#10, autoscaling-instances-attach-then-detach-keeps-instance#task#12, autoscaling-instances-attach-then-detach-keeps-instance#task#15, autoscaling-launch-instances-synchronous-into-own-subnet#task#6, autoscaling-predictive-forecast-for-new-forecast-only-policy#task#4

## Evidence
Cause 1: $.DescribeLoadBalancersResponse...LoadBalancers.member.State expected 'InService', got 'Added'; poll capped at 180s, 'not in [InService] after 37 attempt(s)'. Cause 2: CreatedTime expected shape-asserted ISO-8601 UTC, got '2026-12-09T10:23:18.972589Z' (microsecond precision). Cause 3: RollbackDetails.RollbackReason expected 'Rollback triggered due to user request.', got 'A manual rollback was initiated.'; DesiredConfiguration.LaunchTemplate.LaunchTemplateName expected present, got None. Cause 4: StatusReason expected 'Cancelled due to user request.', got None; LaunchTemplateName expected present, got None. Causes 5/6: Activity.Cause expected 'At <ts> instance <id> was detached in response to a user request, shrinking the capacity from 1 to 0.', got 'At <ts> a user request explicitly detached instances from the group changing the desired capacity from 1 to 0.'. Cause 7: Instances.member.MarketType expected 'on-demand' got None; .Origin expected 'EC2' got None. Cause 8: GetPredictiveScalingForecastResult.UpdateTime expected absent, got '2026-12-09T10:21:54.860319Z'. Model: smithy_query shape=LoadBalancerState (State doc lists Adding/Added/InService/Removing/Removed), InstanceRefresh (StatusReason, DesiredConfiguration, RollbackDetails), RollbackDetails (RollbackReason), InstanceCollection (MarketType; no Origin member), Activity (Cause required XmlStringMaxLen1023).

## Steps to Reproduce
1. Replay asg-detach-load-balancers-group-name-255-edge#task#8 and watch DescribeLoadBalancers poll: State stays 'Added' through the 180s cap. 2. Replay autoscaling-instance-refresh-rollback-restores-version#task#11 and autoscaling-instance-refresh-start-then-cancel#task#10 and diff RollbackReason/StatusReason/DesiredConfiguration. 3. Replay autoscaling-instances-attach-then-detach-keeps-instance#task#12 and #task#15 and compare Activity.Cause. 4. Replay autoscaling-launch-instances-synchronous-into-own-subnet#task#6 (missing MarketType/Origin), autoscaling-group-created-time-utc-iso8601#task#7 (6-digit fraction) and autoscaling-predictive-forecast-for-new-forecast-only-policy#task#4 (unexpected UpdateTime).
