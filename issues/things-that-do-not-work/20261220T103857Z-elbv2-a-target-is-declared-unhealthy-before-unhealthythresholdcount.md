Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2.health-check-transitions-to-unhealthy-with-reason
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elbv2.health-check-transitions-to-unhealthy-with-reason|run#29|AssertionError|assert elapsed >= min_s - 5, (
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 6dc5c0b8a268e4ffd23029a62176c3e5ff685573

# elbv2: a target is declared unhealthy before UnhealthyThresholdCount x HealthCheckIntervalSeconds can have elapsed — the health verdict is canned, not probed

> _Note: this issue was identified against the code base at commit `6dc5c0b8a268e4ffd23029a62176c3e5ff685573`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTargetHealth

## Description
One root cause in the ELBv2 target-group health state machine.

Cause 1 of 1: the transition out of `initial` into `unhealthy` is published far sooner than the configured health-check schedule allows.
  AWS:      Smithy: CreateTargetGroup.UnhealthyThresholdCount — "The number of consecutive health check failures required before considering a target unhealthy. The range is 2-10"; CreateTargetGroup.HealthCheckIntervalSeconds — "The approximate amount of time, in seconds, between health checks of an individual target. The range is 5-300". DescribeTargetHealth reports TargetHealth.State from the enum initial|healthy|unhealthy|unhealthy.draining|unused|draining|unavailable, with Reason from TargetHealthReasonEnum (Target.Timeout / Target.FailedHealthChecks for a connect/timeout failure, Target.ResponseCodeMismatch for an unexpected HTTP code) and a non-empty Description. Because the verdict requires UnhealthyThresholdCount CONSECUTIVE failed checks spaced HealthCheckIntervalSeconds apart, the earliest a newly attached target can be reported `unhealthy` is UnhealthyThresholdCount x HealthCheckIntervalSeconds after health checking starts — the general rule, with both factors taken from the target group's own configuration, not from any one recording's numbers.
  Emulator: for a target group configured with HealthCheckIntervalSeconds=5 and UnhealthyThresholdCount=2 (floor 10 s), DescribeTargetHealth reports State='unhealthy' about 3.0 s after the group is attached to a listener — i.e. before even one full interval x threshold window could have been probed. The emulator is answering from a precomputed verdict instead of running the probe schedule; the replayed check fails with 'AssertionError: declared unhealthy after 3.0s but UnhealthyThresholdCount=2 x interval=5s requires >= 10s'.
  Why:      a client that configures thresholds and intervals to suppress flapping, to gate a deployment, or to size a health-check grace period gets a verdict on a schedule it never asked for. Anything that measures convergence time (blue/green cutovers, Auto Scaling ELB health, CloudFormation waiters) observes timings that cannot occur on AWS, and a target that is momentarily failing is condemned instead of being re-probed UnhealthyThresholdCount times.
  Fix:      the target-group health evaluator in the elasticloadbalancingv2 service (the component that computes TargetHealth for DescribeTargetHealth): drive state from an actual probe schedule — one check per HealthCheckIntervalSeconds, held in `initial` with Reason Elb.InitialHealthChecking until UnhealthyThresholdCount consecutive failures (or HealthyThresholdCount consecutive successes) have been recorded — rather than emitting a terminal verdict as soon as the group is attached.
  Traces:   elbv2.health-check-transitions-to-unhealthy-with-reason

Related but distinct from the open issue 20261217T011029Z-autoscaling-ec2-elbv2-2-net-new-causes-createautoscalinggroup.md, which reports a target group that NEVER reports an instance unhealthy; this is the opposite failure (a verdict delivered too early) and the same check also exercises the earlier `initial`/Elb.InitialHealthChecking stage, which that issue does not cover.

## Evidence
Replay of elbv2.health-check-transitions-to-unhealthy-with-reason: target group created with HealthCheckIntervalSeconds=5, HealthCheckTimeoutSeconds=2, HealthyThresholdCount=2, UnhealthyThresholdCount=2; an in-VPC ip target with nothing listening is registered and the group attached to a listener.
Expected: DescribeTargetHealth stays in State='initial' (Reason Elb.RegistrationInProgress / Elb.InitialHealthChecking) until at least UnhealthyThresholdCount x HealthCheckIntervalSeconds = 10 s of health checking has happened, then reports State='unhealthy' with Reason Target.Timeout or Target.FailedHealthChecks and a non-empty Description.
Actual: State='unhealthy' is already reported 3.0 s after attachment — 'AssertionError: declared unhealthy after 3.0s but UnhealthyThresholdCount=2 x interval=5s requires >= 10s' (check file line 290).

## Steps to Reproduce
1. CreateTargetGroup with TargetType='ip', Protocol=HTTP, Port=80, HealthCheckIntervalSeconds=5, HealthCheckTimeoutSeconds=2, HealthyThresholdCount=2, UnhealthyThresholdCount=2.
2. RegisterTargets with an in-VPC address that has nothing listening.
3. CreateLoadBalancer (application) + CreateListener forwarding to that group, and record the wall-clock moment the group becomes attached.
4. Poll DescribeTargetHealth once a second and note the elapsed time at which TargetHealth.State first becomes 'unhealthy'.
5. Observe the verdict arrives in ~3 s, below the UnhealthyThresholdCount x HealthCheckIntervalSeconds = 10 s floor; repeat with interval=30/threshold=5 to confirm the elapsed time does not track the configuration at all.
