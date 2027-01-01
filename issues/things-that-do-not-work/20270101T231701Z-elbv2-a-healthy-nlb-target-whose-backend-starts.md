Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2.nlb-failed-target-holds-unhealthy-draining-and-recovers-to-healthy
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elbv2.nlb-failed-target-holds-unhealthy-draining-and-recovers-to-healthy|_until#34|AssertionError|raise AssertionError(f"{what} not seen within {budget_s:.0f}s; last read {value!r}")
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: f83dd5f001f69a78628f6612455c6f6b059a5a71

# elbv2: a healthy NLB target whose backend starts failing its health checks never leaves 'healthy' — DescribeTargetHealth never reports unhealthy.draining/Target.FailedHealthChecks under a non-zero unhealthy draining interval

> _Note: this issue was identified against the code base at commit `f83dd5f001f69a78628f6612455c6f6b059a5a71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTargetHealth

## Description
One net-new root cause in the ELBv2 target-health state machine, observed through DescribeTargetHealth.

Related open issue that does NOT cover this check: 20270101T015151Z-elbv2-4-net-new-causes-target-health-never.md. That issue's causes are (1) a target stuck in 'initial' and never reaching unhealthy, and (2) a target stuck in 'unhealthy' and never recovering to healthy. The failure replayed here is neither: the target DOES reach 'healthy' now, and the defect is the downward transition out of 'healthy'. The replay report does not mark this check OWNED or ALREADY FILED, so its replay key is not carried by that issue.

=== Cause 1 of 1: a 'healthy' target is latched — a backend that starts answering a non-matching status never drives the target out of 'healthy' into 'unhealthy.draining' ===
AWS: Target health is re-evaluated continuously in both directions. Smithy (this service's model, TargetHealthStateEnum) models 'unhealthy.draining' as a first-class state alongside 'healthy' and 'unhealthy', and TargetHealth$Reason documents that when the target state is 'unhealthy' the reason code can be 'Target.FailedHealthChecks - The load balancer received an error while establishing a connection to the target or the target response was malformed' (Description 'Health checks failed'), while 'If the target state is healthy, a reason code is not provided'. For a Network Load Balancer target group with target_health_state.unhealthy.connection_termination.enabled = false and a non-zero target_health_state.unhealthy.draining_interval_seconds, AWS reports the failing target as State 'unhealthy.draining' (not plain 'unhealthy') with Reason 'Target.FailedHealthChecks' and Description 'Health checks failed', holds it in that state for the configured draining interval, and returns it to State 'healthy' with no Reason and no Description once HealthyThresholdCount consecutive checks pass again. The transition out of healthy is bounded by the group's own settings: after UnhealthyThresholdCount consecutive failed checks spaced HealthCheckIntervalSeconds apart (here 2 x 10s).
Emulator: once the registration has been verdicted 'healthy', every subsequent DescribeTargetHealth read returns {'State': 'healthy'} regardless of what the backend now answers. In the replayed check the target is the private address of an internal ALB whose HTTP:80 listener default action is switched from a fixed-response 200 to a fixed-response 503 (the health check is HTTP '/' on port 80, matcher default 200). After that change the target still reads State 'healthy' on every poll; it never becomes 'unhealthy.draining' with Target.FailedHealthChecks / 'Health checks failed', and therefore the subsequent legs of the behavior (holding that state inside the draining interval, and returning to 'healthy' with no Reason/Description) are never reachable either. Hypothesis: the probe's successful verdict is latched and failed observations are not counted toward UnhealthyThresholdCount for an already-healthy registration, so the state machine is one-way upward for this path.
Why: a client relying on AWS's behavior is told a dead backend is in service. Every unhealthy-host alarm, deployment gate, rollback, ASG/ECS replacement and zonal-shift decision keys off the target leaving 'healthy'; with a latched 'healthy' the load balancer appears to have a full healthy set while the target serves 503s, UnHealthyHostCount never rises, and the target_health_state.unhealthy.* attributes the group accepted and reads back have no observable effect at all.
Fix: the target-health verdict path in the ELBv2 state — the probe/threshold counting in services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/src/state/target_health.rs must count failing observations toward UnhealthyThresholdCount for a registration already verdicted healthy, and must select State 'unhealthy.draining' (instead of 'unhealthy') while the group's target_health_state.unhealthy.connection_termination.enabled is false and its draining interval has not expired. The DescribeTargetHealth read handler itself (src/ops/describe_target_health.rs) only renders what the state machine decided.
Caveat for the fixer: in this replay the assertion's observation window had been shortened to 5s by the check's own remaining-time cap, which is shorter than the 2 x 10s the group's HealthCheckIntervalSeconds/UnhealthyThresholdCount require; re-replay the check with a full budget to confirm the transition is absent rather than merely unobserved, and note that the earlier leg of the same check (reaching 'healthy' with no Reason/Description) did pass.
Traces: elbv2.nlb-failed-target-holds-unhealthy-draining-and-recovers-to-healthy — 'the failing target leaving healthy not seen within 5s; last read {\'State\': \'healthy\'}'.

## Evidence
Replayed against the emulator. The check is listed under '### elbv2' in the behavioral suite report and is the only failing elbv2 check NOT marked OWNED or ALREADY FILED.

Setup performed by the check (all calls succeeded): CreateTargetGroup(Protocol='TCP', Port=80, TargetType='ip', HealthCheckProtocol='HTTP', HealthCheckPath='/', HealthCheckIntervalSeconds=10, HealthyThresholdCount=2, UnhealthyThresholdCount=2); ModifyTargetGroupAttributes setting target_health_state.unhealthy.connection_termination.enabled='false' and target_health_state.unhealthy.draining_interval_seconds='3600' (both read back correctly via DescribeTargetGroupAttributes); RegisterTargets with the private address of an internal ALB whose HTTP:80 listener answers a fixed-response 200; the target reached {'State': 'healthy'} with no Reason and no Description, which the check accepted.

Then ModifyListener changed the registered ALB's default action to a fixed-response 503.

  expected: DescribeTargetHealth reports TargetHealth {'State': 'unhealthy.draining', 'Reason': 'Target.FailedHealthChecks', 'Description': 'Health checks failed'}, held unchanged for the configured draining interval, and then {'State': 'healthy'} with no Reason/Description once the listener answers 200 again
  actual:   TargetHealth {'State': 'healthy'} on every read — 'AssertionError: the failing target leaving healthy not seen within 5s; last read {\'State\': \'healthy\'}' (check_elbv2_nlb_failed_target_holds_unhealthy_draining_and_recovers_to_healthy.py line 248, via _until at line 76)

Fixed text vs variable parts: 'Target.FailedHealthChecks' and the description 'Health checks failed' are whole fixed strings carrying no value from the request or state; 'unhealthy.draining' is a modeled enum value. The threshold timing (2 consecutive failures, 10s apart) comes from the request's UnhealthyThresholdCount/HealthCheckIntervalSeconds, and the hold duration from the group's target_health_state.unhealthy.draining_interval_seconds — none of the addresses, ARNs or names in the recording are part of the requirement.

Model citations: TargetHealthStateEnum values ['initial','healthy','unhealthy','unhealthy.draining','unused','draining','unavailable'] and TargetHealth$Reason / TargetHealthReasonEnum ('Target.FailedHealthChecks', and 'If the target state is healthy, a reason code is not provided') from services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/smithy-model/com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10.json.

## Steps to Reproduce
1. Create a VPC with two subnets in distinct Availability Zones and a security group allowing TCP 80 from the VPC range.
2. CreateLoadBalancer(Type='application', Scheme='internal') in those subnets, and CreateListener(Protocol='HTTP', Port=80) with a fixed-response 200 default action. Wait for State.Code 'active'.
3. CreateLoadBalancer(Type='network', Scheme='internal') in the same subnets. Wait for 'active'.
4. CreateTargetGroup(Protocol='TCP', Port=80, VpcId=<vpc>, TargetType='ip', HealthCheckProtocol='HTTP', HealthCheckPath='/', HealthCheckIntervalSeconds=10, HealthyThresholdCount=2, UnhealthyThresholdCount=2).
5. ModifyTargetGroupAttributes: target_health_state.unhealthy.connection_termination.enabled='false', target_health_state.unhealthy.draining_interval_seconds='3600'.
6. RegisterTargets with the private address of one of the ALB's own network interfaces (port 80), then CreateListener on the NLB (Protocol='TCP', Port=80) forwarding to that group.
7. Poll DescribeTargetHealth until the target reads {'State': 'healthy'} with no Reason/Description.
8. ModifyListener on the ALB's HTTP:80 listener to a fixed-response 503, then poll DescribeTargetHealth for at least UnhealthyThresholdCount x HealthCheckIntervalSeconds (>= 20s, allow a full minute).
   AWS: the target leaves 'healthy' and reads {'State': 'unhealthy.draining', 'Reason': 'Target.FailedHealthChecks', 'Description': 'Health checks failed'}, and keeps reading exactly that for the whole 3600s draining interval.
   Emulator: the target keeps reading {'State': 'healthy'} indefinitely.
9. ModifyListener back to a fixed-response 200 and poll again: AWS returns the target to {'State': 'healthy'} with no Reason and no Description; the emulator never left 'healthy', so this leg is unreachable.
