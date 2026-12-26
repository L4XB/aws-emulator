Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ec2__elbv2.asghc-elb-type-group-replaces-its-unhealthy-instance-while-an-ec2-type-group-keeps-its-own autoscaling__ec2__elbv2.asghc-nlb-target-stays-unhealthy-on-the-cluster-sg-until-the-subnet-cidr-is-admitted
Issue-Key: autoscaling__ec2__elbv2.asghc-elb-type-group-replaces-its-unhealthy-instance-while-an-ec2-type-group-keeps-its-own|run#18|AssertionError|assert health.get(kept) == ("unhealthy", "Target.FailedHealthChecks"), (
Issue-Key: autoscaling__ec2__elbv2.asghc-nlb-target-stays-unhealthy-on-the-cluster-sg-until-the-subnet-cidr-is-admitted|run#17|AssertionError|assert health == {iid: ("unhealthy", "Target.FailedHealthChecks")}, (
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 82e6fd0e95b4fe234caf1a0e9ac8523eff4d3e93

# autoscaling__ec2__elbv2: an NLB target group whose HTTP health-check port is blocked by the security group reports Reason 'Target.Timeout' instead of 'Target.FailedHealthChecks'

> _Note: this issue was identified against the code base at commit `82e6fd0e95b4fe234caf1a0e9ac8523eff4d3e93`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTargetHealth

## Description
Cause 1 of 1 (failing checks: autoscaling__ec2__elbv2.asghc-elb-type-group-replaces-its-unhealthy-instance-while-an-ec2-type-group-keeps-its-own, autoscaling__ec2__elbv2.asghc-nlb-target-stays-unhealthy-on-the-cluster-sg-until-the-subnet-cidr-is-admitted): an instance target registered in a NETWORK load balancer target group whose HTTP health check (HealthCheckProtocol=HTTP, HealthCheckPort=4000, HealthCheckPath=/health-check) cannot reach the target because the instance security group admits nothing on that port is reported unhealthy with the wrong reason code.

AWS: Smithy (services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10) models TargetHealth.Reason = TargetHealthReasonEnum with values [Elb.RegistrationInProgress, Elb.InitialHealthChecking, Target.ResponseCodeMismatch, Target.Timeout, Target.FailedHealthChecks, Target.NotRegistered, Target.NotInUse, Target.DeregistrationInProgress, Target.InvalidState, Target.IpUnusable, Target.HealthCheckDisabled, Elb.InternalError], documenting 'Target.FailedHealthChecks - The load balancer received an error while establishing a connection to the target or the target response was malformed' and 'Target.Timeout - The health check requests timed out'. For this configuration the recorded AWS behavior is DescribeTargetHealth answering TargetHealth {State: 'unhealthy', Reason: 'Target.FailedHealthChecks'} for the instance whose :4000 responder the NLB's probe cannot establish a connection to: both checks assert that exact pair, one of them as the differential barrier under which an EC2-type Auto Scaling group keeps the instance that an ELB-type group on the same target group replaces. Recorded behavior only for the discriminator between the two reason codes: a connection the balancer cannot establish is Target.FailedHealthChecks, while Target.Timeout is reserved for a probe that connects and gets no answer in HealthCheckTimeoutSeconds (what the GENEVE/TCP gateway check in this suite expects for a silent address).

Emulator: the same DescribeTargetHealth call returns State 'unhealthy' with Reason 'Target.Timeout' for every target that does not answer. Replay detail, verbatim: "AssertionError: the EC2-type group's target should be failing the same checks: {'i-02545224ada1f35cb': ('unhealthy', 'Target.Timeout'), 'i-02545225a227783e7': ('unhealthy', 'Target.Timeout')}" and "AssertionError: with no address rule for :4000 the NLB's checks must fail: {'i-0108d08c3c50d85b6': ('unhealthy', 'Target.Timeout')}". The state transition itself is right; only the reason classification is wrong, so the emulator appears to emit one fixed reason for all failure modes instead of distinguishing a refused/blocked connection from a probe that timed out after connecting.

Why: Reason is the field operators and automation read to tell WHY a target is failing — a blocked security group / refused connection (Target.FailedHealthChecks) calls for a different remediation than a slow application (Target.Timeout). Runbooks, dashboards and tests that branch on Reason, and any assertion on the documented reason vocabulary, take the wrong branch against this emulator, and the Description text that accompanies each reason is likewise wrong.

Fix: the ELBv2 target-group health evaluation / DescribeTargetHealth serializer that fills TargetHealth.Reason and .Description — it must classify an unreachable (connection-refused or security-group-dropped) probe as Target.FailedHealthChecks and keep Target.Timeout for probes that connect but do not answer within HealthCheckTimeoutSeconds.

Traces: behavioral checks autoscaling__ec2__elbv2.asghc-elb-type-group-replaces-its-unhealthy-instance-while-an-ec2-type-group-keeps-its-own and autoscaling__ec2__elbv2.asghc-nlb-target-stays-unhealthy-on-the-cluster-sg-until-the-subnet-cidr-is-admitted (both verdict mismatch). Open issues about ELBv2 target health that do NOT carry these checks and so do not cover this cause: 20261226T021402Z-autoscaling-ec2-elbv2-an-asg-launched-instance-target.md (the state never reaches 'unhealthy' at all for an ALB HTTP group), 20261221T015400Z-ec2-elbv2-ip-type-target-health-never-settles.md (ip-type targets never leave 'initial'), 20261225T155839Z-autoscaling-ec2-elbv2-a-newly-registered-alb-target--r2.md (the unhealthy verdict lands too early). Here the state and timing are accepted and only Reason diverges.

## Evidence
Expected (AWS): with an internal network load balancer forwarding to an instance target group (HealthCheckProtocol=HTTP, HealthCheckPort=4000, HealthCheckPath=/health-check, interval 10s, timeout 5s, UnhealthyThresholdCount=2) and an instance security group that references only itself (nothing admits the NLB's probe on :4000 even though the instance serves 200 on that port), DescribeTargetHealth(TargetGroupArn) returns, for the instance target, TargetHealth {State: 'unhealthy', Reason: 'Target.FailedHealthChecks'}. Reason flips to absent once TCP 4000 is admitted from the subnet CIDR and the target turns healthy.

Actual (emulator): the same call returns {State: 'unhealthy', Reason: 'Target.Timeout'}. Replay details, verbatim:
  [mismatch] autoscaling__ec2__elbv2.asghc-elb-type-group-replaces-its-unhealthy-instance-while-an-ec2-type-group-keeps-its-own
  AssertionError: the EC2-type group's target should be failing the same checks: {'i-02545224ada1f35cb': ('unhealthy', 'Target.Timeout'), 'i-02545225a227783e7': ('unhealthy', 'Target.Timeout')}
  [mismatch] autoscaling__ec2__elbv2.asghc-nlb-target-stays-unhealthy-on-the-cluster-sg-until-the-subnet-cidr-is-admitted
  AssertionError: with no address rule for :4000 the NLB's checks must fail: {'i-0108d08c3c50d85b6': ('unhealthy', 'Target.Timeout')}
The requirement is the reason vocabulary and its classification rule ('Target.FailedHealthChecks' when the balancer cannot establish a connection to the health-check port); the instance ids, target-group ARN and group names any one run mints are values of that run, not part of the requirement.

## Steps to Reproduce
1. CreateVpc 172.25.0.0/16 and one /23 subnet in an AZ offering t3.micro; CreateSecurityGroup with SELF-REFERENCING rules only (no rule admitting the subnet CIDR on :4000).
2. CreateLaunchTemplate for a t3.micro AL2023 instance in that group whose user data serves HTTP 200 on 0.0.0.0:4000 at /health-check.
3. CreateTargetGroup(Protocol=TCP/HTTP instance group in that VPC, HealthCheckEnabled=true, HealthCheckProtocol=HTTP, HealthCheckPort='4000', HealthCheckPath='/health-check', HealthCheckIntervalSeconds=10, HealthCheckTimeoutSeconds=5, HealthyThresholdCount=2, UnhealthyThresholdCount=2).
4. CreateLoadBalancer(Type='network', Scheme='internal', Subnets=[subnet]) and CreateListener forwarding to that target group; wait for State.Code 'active'.
5. CreateAutoScalingGroup on the launch template with MinSize=MaxSize=DesiredCapacity=1 and TargetGroupARNs=[tg]; wait for one InService instance.
6. Call DescribeTargetHealth(TargetGroupArn=tg) and read the instance target's TargetHealth.
   -> AWS: State 'unhealthy', Reason 'Target.FailedHealthChecks'. Emulator: State 'unhealthy', Reason 'Target.Timeout'.
7. AuthorizeSecurityGroupIngress TCP 4000 from the subnet CIDR and poll DescribeTargetHealth until the target is 'healthy' with no Reason (both AWS and emulator agree here).
