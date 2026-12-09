Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__elbv2__logs.alb-unhealthy-only-target-fails-open-empty-group-returns-503
Issue-Key: ecs__elbv2__logs.alb-unhealthy-only-target-fails-open-empty-group-returns-503|_assert_stays#30|Timeout|observed = probe()
Issue-Commit: 790678ceb6030621ceab3857d3e9679dc94ad01f

# ecs__elbv2__logs: the ALB fail-open / empty-target-group 503 differential still reaches no verdict — the unhealthy-target and empty-group routing states are never observable

> _Note: this issue was identified against the code base at commit `790678ceb6030621ceab3857d3e9679dc94ad01f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTargetHealth

## Description
Cause 1 of 1: an ALB in front of an ECS service never reaches any of the three routing states the check grades, so neither fail-open nor the empty-group 503 is observable. Open issue 20261111T010150Z-ecs-elbv2-logs-alb-fail-open-with-a-single-unhealthy-ecs.md describes this same behaviour but carries a different replay key (it was keyed on a _poll_until timeout inside the check); the suite does not report this failure as owned by it, and open issues 20261108T200250Z-ecs-elbv2-logs-an-alb-fronted-awsvpc-fargate.md and 20261110T220525Z-cloudwatch-ecs-elbv2-logs-an-alb-answers-502-47cb37.md cover other checks and carry neither this key nor this differential.
AWS: recorded behavior only — elbv2's model exposes DescribeTargetHealth -> TargetHealthDescription.TargetHealth {State, Reason} (Reason values include Target.ResponseCodeMismatch), and AWS documents target-group health checks and fail-open for a group in which no target is healthy. The recording shows three distinct outcomes: (a) with the group's ONLY target unhealthy (State 'unhealthy', Reason 'Target.ResponseCodeMismatch'), the listener still forwards and answers HTTP 200; (b) with NO targets registered, the listener answers HTTP 503; (c) after the health-check path is repaired, the target reports State 'healthy' and the listener keeps answering 200.
Emulator: none of the three is reached. The check is cut off at its budget ('Check timed out after 60.0s') while polling for the first state — an ECS task registered as an ip target and that target reporting unhealthy with Reason Target.ResponseCodeMismatch — so the HTTP responses that distinguish fail-open from 503 are never produced.
Why: fail-open versus 503 is the difference between a degraded service that still serves and a hard outage. A client cannot verify that its only remaining (unhealthy) task still receives traffic, nor that draining the group to empty yields 503, so resilience runbooks, chaos tests and capacity-loss alarms built on AWS's semantics cannot be exercised at all.
Fix: the elbv2 listener's target-selection/health evaluation (forward to all targets when none is healthy; answer HTTP 503 for an empty target group) together with the ECS-service-to-target-group registration and health-check evaluation in the ecs/elbv2 crates that must make a task's target health observable through DescribeTargetHealth.
Traces: ecs__elbv2__logs.alb-unhealthy-only-target-fails-open-empty-group-returns-503.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout (827/941 passed; ecs__elbv2__logs 3/6).

Failing check ecs__elbv2__logs.alb-unhealthy-only-target-fails-open-empty-group-returns-503 —
  Actual (emulator): 'Error: Check timed out after 60.0s'. No graded comparison is reached: the polls for an ECS task registered as an ip target and for TargetHealth.State 'unhealthy' with Reason 'Target.ResponseCodeMismatch' never settle.
  Expected (AWS): TargetHealth {State: 'unhealthy', Reason: 'Target.ResponseCodeMismatch'} on the group's only target and an HTTP GET to the listener answering 200 (fail open); after deregistering that target, the listener answering 503; after repairing the health-check path, State 'healthy' and 200s again.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay suite simparity-behavioral-aws-v1 (check ecs__elbv2__logs.alb-unhealthy-only-target-fails-open-empty-group-returns-503).
2. CreateLoadBalancer plus CreateTargetGroup (TargetType=ip) whose health-check path the container does not serve, with a listener forwarding to the group.
3. Create an ECS awsvpc Fargate service serving HTTP on the target port with that target group in its loadBalancers config, and poll DescribeTargetHealth: AWS reports the task's ip target 'unhealthy' with Reason 'Target.ResponseCodeMismatch'; the emulator never reports a target in that state and the check is killed at 60 s.
4. GET the listener: AWS answers 200 (fail open). Empty the group and GET again: AWS answers 503. Repair the health-check path: the target becomes 'healthy' and GETs answer 200. None of these three steps is reached against the emulator.
