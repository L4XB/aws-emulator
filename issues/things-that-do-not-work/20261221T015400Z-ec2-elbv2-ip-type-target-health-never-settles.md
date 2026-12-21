Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__elbv2.albos-ip-targets-a-listener-stops-routing-to-revert-to-unused-not-in-use ec2__elbv2.albos-stale-ip-targets-behind-a-listener-fail-health-checks-while-an-unrouted-twin-stays-unused
Issue-Key: ec2__elbv2.albos-ip-targets-a-listener-stops-routing-to-revert-to-unused-not-in-use|_poll#11|Timeout|time.sleep(interval_s)
Issue-Key: ec2__elbv2.albos-stale-ip-targets-behind-a-listener-fail-health-checks-while-an-unrouted-twin-stays-unused|_poll#13|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 3fba48b9ec2b346be137eb249a2cd2b9b80e0b01

# ec2__elbv2: ip-type target health never settles — registered unreachable IP targets never leave 'initial' and never revert to unused/Target.NotInUse, so both checks reach no verdict

> _Note: this issue was identified against the code base at commit `3fba48b9ec2b346be137eb249a2cd2b9b80e0b01`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTargetHealth

## Description
Cause 1 of 1 — the elbv2 ip-target health state machine behind an internal ALB never converges, so DescribeTargetHealth never produces a terminal verdict for an ip-type target group.

AWS:      Smithy, elasticloadbalancingv2 TargetHealth.State (TargetHealthStateEnum = initial | healthy | unhealthy | unhealthy.draining | unused | draining | unavailable) with TargetHealth.Reason (TargetHealthReasonEnum). The model states the lifecycle these checks exercise: while a target is being registered/first checked the state is `initial` with reason `Elb.RegistrationInProgress` or `Elb.InitialHealthChecking`; once a listener forwards to the group and the health checks to an address attached to nothing fail, the target settles `unhealthy` (reason `Target.Timeout` or `Target.FailedHealthChecks` — the reason is not the requirement, the state is); and a target in a group that no listener routes to is `unused` with reason `Target.NotInUse` ("The target group is not used by any load balancer or the target is in an Availability Zone that is not enabled for its load balancer"). The state tracks the group's CURRENT wiring: deleting the only listener that forwards to the group moves its targets from unhealthy back to unused/Target.NotInUse, and a twin group holding the same addresses that no listener references is unused/Target.NotInUse at the same moment. The ALB itself leaves State.Code `provisioning` for `active`.

Emulator: neither check reaches any assertion. Both are cut off with `Error: Check timed out after 60.0s` while polling (a) the ALB leaving `provisioning` and (b) the routed targets leaving `initial`. No settled target-health reading is ever produced, so the emulator neither drives registered ip targets to a terminal state nor re-evaluates them when the routing listener is deleted. This is the emulator's own non-convergence: no runner tool, TLS or name-resolution failure was reported, and both checks consist only of elbv2/ec2 control-plane calls whose answers never change.

Why:     a client cannot observe target health at all for ip-type target groups — the single reading every deployment, rollback and diagnosis gate depends on. A poller waiting for `healthy` or for `unhealthy` after a bad rollout waits forever instead of getting an answer, and the 'unused/Target.NotInUse when nothing routes here' signal (how a client tells a dangling target group from a live one) is never reported.

Fix:     the elbv2 target-health state machine for ip targets (its health-check evaluator and the routing-reachability input that decides unused vs unhealthy) together with the load balancer provisioning→active transition it waits on; DescribeTargetHealth must answer a terminal State/Reason rather than leaving targets in `initial` indefinitely.

Traces:  ec2__elbv2.albos-ip-targets-a-listener-stops-routing-to-revert-to-unused-not-in-use, ec2__elbv2.albos-stale-ip-targets-behind-a-listener-fail-health-checks-while-an-unrouted-twin-stays-unused. Nearest open issues do not cover this: 20261115T034057Z-ec2-elbv2-reopens-the-alb-still-announces-an.md concerns the announced ALB address and a revoked target security-group ingress, and 20261217T011029Z-ec2-elbv2-8-net-new-causes-geneve-target.md concerns GENEVE/target-type validation and DNS names; neither owns these two replay keys (the report leaves both unowned).

## Evidence
Suite report, ### ec2__elbv2:
  #### [mismatch] ec2__elbv2.albos-ip-targets-a-listener-stops-routing-to-revert-to-unused-not-in-use
  Error: Check timed out after 60.0s
  #### [mismatch] ec2__elbv2.albos-stale-ip-targets-behind-a-listener-fail-health-checks-while-an-unrouted-twin-stays-unused
  Error: Check timed out after 60.0s

Expected (check 1): after RegisterTargets of two in-CIDR addresses attached to nothing and a CreateListener forwarding to that group, DescribeTargetHealth reports every routed target with TargetHealth.State 'unhealthy'; after DeleteListener it reports every target as ('unused', 'Target.NotInUse').
Expected (check 2): with a default action forwarding to group A and a path-pattern rule forwarding to group B, both groups' targets report State 'unhealthy', while a twin group holding the same addresses that no listener references reports ('unused', 'Target.NotInUse').
Actual: no DescribeTargetHealth reading other than the non-terminal poll ever settles — both runs are killed at the 60 s budget with no assertion evaluated; the polled predicates are 'the ALB leaving provisioning' and 'the routed targets leaving the initial state'.

## Steps to Reproduce
1. Boot the emulator from this checkout; use the ec2 and elbv2 clients.
2. Create a VPC with three /22 subnets across two AZs and a security group.
3. CreateTargetGroup with TargetType 'ip', HealthCheckProtocol HTTPS, HealthCheckPort 443, HealthCheckIntervalSeconds 30, HealthCheckTimeoutSeconds 10, HealthyThresholdCount 2, UnhealthyThresholdCount 3, Matcher HttpCode '200,301,302'.
4. RegisterTargets with two addresses inside the VPC CIDR that are attached to no ENI (e.g. 10.80.4.37 and 10.80.8.112), port 443.
5. CreateLoadBalancer (internal ALB) in two of the subnets and poll DescribeLoadBalancers until State.Code != 'provisioning'.
6. CreateListener on port 80/HTTP whose default action forwards to that group, then poll DescribeTargetHealth until no target is in 'initial'. Observe it never leaves 'initial' and the ALB/target polls never settle.
7. DeleteListener and poll DescribeTargetHealth for ('unused','Target.NotInUse') — it is never reported.
8. Repeat with a second group reached by a path-pattern rule and a third 'twin' group that no listener references: the twin must read ('unused','Target.NotInUse') at the same moment the routed groups read 'unhealthy'.
