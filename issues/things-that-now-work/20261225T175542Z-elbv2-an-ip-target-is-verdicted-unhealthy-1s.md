Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2.health-check-transitions-to-unhealthy-with-reason
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elbv2.health-check-transitions-to-unhealthy-with-reason|run#29|AssertionError|assert elapsed >= min_s - 5, (
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 8b5ec8c774d6a828cb6d68cf866d2ad5b358e9e8

# elbv2: an ip target is verdicted 'unhealthy' ~1s after its target group is attached to a listener, before UnhealthyThresholdCount x HealthCheckIntervalSeconds of health checking can have elapsed

> _Note: this issue was identified against the code base at commit `8b5ec8c774d6a828cb6d68cf866d2ad5b358e9e8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTargetHealth

## Description
Cause 1 of 1: the ELBv2 target-group health verdict is not produced by probes run at the configured cadence — the terminal 'unhealthy' verdict is served almost immediately after the group is attached to a listener, so HealthCheckIntervalSeconds and UnhealthyThresholdCount have no effect on how fast a target is condemned.

  AWS:      Smithy (elasticloadbalancingv2): CreateTargetGroup.HealthCheckIntervalSeconds — "The approximate amount of time, in seconds, between health checks of an individual target. The range is 5-300"; CreateTargetGroup.UnhealthyThresholdCount — "The number of consecutive health check failures required before considering a target unhealthy. The range is 2-10". DescribeTargetHealth reports TargetHealth.State from the set initial|healthy|unhealthy|unhealthy.draining|unused|draining|unavailable with a TargetHealthReasonEnum Reason. Because the verdict requires UnhealthyThresholdCount CONSECUTIVE failed probes spaced one HealthCheckIntervalSeconds apart, a target cannot leave 'initial' for 'unhealthy' sooner than UnhealthyThresholdCount x HealthCheckIntervalSeconds after the group starts being health-checked (the values are whatever the target group carries; in this check UnhealthyThresholdCount=2 and HealthCheckIntervalSeconds=5, i.e. >= 10s). Until then DescribeTargetHealth reports State 'initial' with Reason 'Elb.RegistrationInProgress'/'Elb.InitialHealthChecking'.
  Emulator: for an ip target in the default VPC with nothing listening on the health-check port, DescribeTargetHealth already reports a terminal State 'unhealthy' about 1.0s after CreateListener attached the group — less than one interval, let alone two. The states and reason codes themselves are right (the check's earlier steps pass: 'unused'/'Target.NotInUse' while unattached, then 'initial' with an Elb.* reason, then 'unhealthy' with a target-side Reason and a Description), so only the timing is wrong: the verdict is a canned value rather than the output of probes issued every HealthCheckIntervalSeconds. Failing assertion: "declared unhealthy after 1.0s but UnhealthyThresholdCount=2 x interval=5s requires >= 10s".
  Why:      a client that tunes HealthCheckIntervalSeconds/UnhealthyThresholdCount to control how long a flapping or slow-starting target stays in service gets a target taken out immediately regardless of those knobs. Deployment code that relies on the 'initial'/'Elb.InitialHealthChecking' window to keep serving, that measures time-to-unhealthy, or that sets a high threshold to ride out transient failures behaves differently here than against AWS.
  Fix:      the target-group health evaluator behind DescribeTargetHealth (the ELBv2 health state machine) — it must drive state from probes actually issued every HealthCheckIntervalSeconds and transition initial->unhealthy only after UnhealthyThresholdCount consecutive failures (and ->healthy after HealthyThresholdCount successes), instead of answering a precomputed terminal state as soon as the group is attached.
  Traces:   elbv2.health-check-transitions-to-unhealthy-with-reason

Related but not covering it: open issue 20261225T155839Z-autoscaling-ec2-elbv2-a-newly-registered-alb-target--r2.md records the same timing defect for an EC2 instance target under the autoscaling__ec2__elbv2 heading (check autoscaling__ec2__elbv2.alb-health-check-marks-ec2-instance-unhealthy, ~10s against a 2 x 10s window); this check is a separate replay key in the elbv2 service, exercises an ip-type target with nothing listening, and shows the window collapsed to ~1s, so it is not carried by that issue's key.

## Evidence
Expected: with a target group created HealthCheckProtocol=HTTP, HealthCheckPort=80, HealthCheckPath=/, HealthCheckIntervalSeconds=5, HealthyThresholdCount=2, UnhealthyThresholdCount=2, Matcher.HttpCode=200, and an in-VPC ip target with nothing listening, DescribeTargetHealth keeps State 'initial' (Reason 'Elb.RegistrationInProgress' or 'Elb.InitialHealthChecking') for at least UnhealthyThresholdCount x HealthCheckIntervalSeconds (>= 10s here) after the group is attached to a listener, and only then reports State 'unhealthy' with Reason 'Target.Timeout' or 'Target.FailedHealthChecks' plus a non-empty Description.
Actual: the terminal State 'unhealthy' is served ~1.0s after CreateListener attached the group — about one fifth of a single health-check interval.
Replay output: AssertionError: declared unhealthy after 1.0s but UnhealthyThresholdCount=2 x interval=5s requires >= 10s (check_elbv2_health_check_transitions_to_unhealthy_with_reason.py line 290).
The surrounding assertions pass, so state names, reason codes and the Description are correct; the divergence is purely that the transition is not paced by threshold x interval.

## Steps to Reproduce
1. CreateTargetGroup with TargetType=ip, Protocol=HTTP, Port=80, VpcId=<default VPC>, HealthCheckProtocol=HTTP, HealthCheckPort=80, HealthCheckPath=/, HealthCheckIntervalSeconds=5, HealthCheckTimeoutSeconds=2, HealthyThresholdCount=2, UnhealthyThresholdCount=2, Matcher={HttpCode: 200}.
2. RegisterTargets with an unused in-VPC IP address on port 80 (nothing listening). DescribeTargetHealth reports 'unused'/'Target.NotInUse' while the group has no load balancer.
3. CreateLoadBalancer (application) over the VPC subnets, wait for State.Code=active, then CreateListener on port 80 forwarding to the target group. Record the wall-clock time of that call.
4. Poll DescribeTargetHealth every second until State is one of unhealthy/healthy/unavailable and note the elapsed time since step 3.
5. Observe the emulator answers 'unhealthy' after ~1s; AWS cannot answer before UnhealthyThresholdCount x HealthCheckIntervalSeconds = 10s and reports 'initial' with an Elb.* reason until then.
