Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__elbv2.reachability-path-naming-a-load-balancer-arn-as-destination-rejected ec2__elbv2.reachability-path-to-a-deleted-load-balancer-interface-reports-no-source-or-destination ec2__elbv2.removing-the-host-region-from-an-endpoint-service-rejected ec2__elbv2.gateway-target-answering-health-port-turns-healthy-while-silent-address-stays-unhealthy
Issue-Key: ec2|DescribeNetworkInsightsPaths|InvalidFilter
Issue-Key: ec2__elbv2.reachability-path-to-a-deleted-load-balancer-interface-reports-no-source-or-destination|run#38|AssertionError|assert (dead["Status"], dead.get("NetworkPathFound"), codes) == (
Issue-Key: ec2__elbv2.removing-the-host-region-from-an-endpoint-service-rejected|run#28|AssertionError|assert got == ("InvalidParameter", expected), (
Issue-Key: ec2__elbv2.gateway-target-answering-health-port-turns-healthy-while-silent-address-stays-unhealthy|_poll#42|Timeout|value = read()
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 82e6fd0e95b4fe234caf1a0e9ac8523eff4d3e93

# ec2__elbv2: 4 net-new causes — DescribeNetworkInsightsPaths refuses tag filters, an analysis of a path to a released load-balancer interface never reports NO_SOURCE_OR_DESTINATION, the host-Region removal refusal is misworded, and gateway-load-balancer GENEVE target health never settles

> _Note: this issue was identified against the code base at commit `82e6fd0e95b4fe234caf1a0e9ac8523eff4d3e93`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeNetworkInsightsPaths, StartNetworkInsightsAnalysis, ModifyVpcEndpointServiceConfiguration, DescribeTargetHealth

## Description
Four independent root causes, all grounded in failing checks of this suite's ec2__elbv2 group. A fixer must close all four before submitting.

Cause 1 of 4 — DescribeNetworkInsightsPaths rejects the 'tag:<key>' filter (failing check: ec2__elbv2.reachability-path-naming-a-load-balancer-arn-as-destination-rejected).
AWS: Smithy (services/service-com-amazonaws-ec2-amazonec2) models DescribeNetworkInsightsPaths.Filters as the generic EC2 FilterList; its prose list of filter names (destination, filter-at-source.*, filter-at-destination.*, protocol, source) is the resource-specific list and is not exhaustive — recorded behavior only: a network-insights path created with TagSpecifications(ResourceType='network-insights-path') is listed by DescribeNetworkInsightsPaths(Filters=[{Name:'tag:Name', Values:[<name>]}]) with HTTP 200, exactly as every EC2 Describe of a taggable resource accepts tag:<key>/tag-key. The check relies on that both ways: the accepted path must list under its tag, and the refused one must not.
Emulator: the call is refused HTTP 400 'InvalidFilter' with the message 'Filter name must be one of [destination, filter-at-source.source-address, filter-at-source.source-port-range, filter-at-source.destination-address, filter-at-source.destination-port-range, filter-at-destination.source-address, filter-at-destination.source-port-range, filter-at-destination.destination-address, filter-at-destination.destination-port-range, protocol, source]' — the validator's allow-list omits the tag filters, so no caller can find a path by tag.
Why: tagging is the standard way clients and test harnesses locate the resources they created; a refusal here breaks every tag-scoped listing and cleanup of reachability paths, and masks the rest of the scenario (the load-balancer-ARN-as-destination refusal) because the check never gets past the listing.
Fix: the DescribeNetworkInsightsPaths handler's filter validation — accept the generic tag filters ('tag:<key>', 'tag-key') alongside the resource-specific names and match them against the path's tags.

Cause 2 of 4 — an analysis of a path whose destination interface has been released still reports a found path (failing check: ec2__elbv2.reachability-path-to-a-deleted-load-balancer-interface-reports-no-source-or-destination).
AWS: Smithy models NetworkInsightsAnalysis.NetworkPathFound (boolean) and .Explanations (ExplanationList of Explanation, carrying ExplanationCode and MissingComponent, documented against the Reachability Analyzer explanation codes). Recorded behavior: re-running StartNetworkInsightsAnalysis on a path whose Destination is an interface that Elastic Load Balancing has released (its internal ALB was deleted) finishes with Status 'succeeded', NetworkPathFound false and exactly one explanation whose ExplanationCode is 'NO_SOURCE_OR_DESTINATION' and whose MissingComponent is the released interface id; the SAME path analysed while the load balancer ran answers NetworkPathFound true.
Emulator: the second analysis answers Status 'succeeded' with NetworkPathFound absent (None), an empty Explanations list and no StatusMessage — replay detail, verbatim: "AssertionError: the path to the released interface analysed as ('succeeded', None, [], None)". The first (live) analysis does answer NetworkPathFound true, so the analyzer neither notices that an endpoint no longer exists nor emits the required false/explanation pair; NetworkPathFound is omitted entirely instead of being serialized as false.
Why: Reachability Analyzer is consulted precisely to find out why traffic stopped. A client gets 'path still reachable' (and cannot even read a boolean, since the member is missing) for a destination that no longer exists, so a diagnosis loop keyed on NetworkPathFound==false or on NO_SOURCE_OR_DESTINATION never fires.
Fix: the StartNetworkInsightsAnalysis / DescribeNetworkInsightsAnalyses handler and its analysis state — resolve both endpoints at analysis time, serialize NetworkPathFound=false when an endpoint is gone, and emit one Explanation with ExplanationCode 'NO_SOURCE_OR_DESTINATION' and MissingComponent set to the missing endpoint's id.

Cause 3 of 4 — the refusal to drop an endpoint service's host Region is misworded (failing check: ec2__elbv2.removing-the-host-region-from-an-endpoint-service-rejected).
AWS: Smithy models ModifyVpcEndpointServiceConfiguration with RemoveSupportedRegions (ValueStringList, xmlName RemoveSupportedRegion) and no modeled errors, so the refusal is a service-common error: recorded behavior is HTTP 400 with Error.Code 'InvalidParameter' and the message 'Cannot remove service region <region> from <serviceId>'. Fixed text: 'Cannot remove service region ' and ' from '; variable parts: the Region named in RemoveSupportedRegions and the ServiceId from the request (e.g. us-west-2 and vpce-svc-<hex> in any one run). The service keeps its host Region in SupportedRegions and the earlier valid modification (AcceptanceRequired=false) still reads back.
Emulator: the code is right but the message is rewritten as 'The Region us-west-2 hosts this service configuration, so it cannot be removed from the Regions the service is offered from' — prose of its own with no part of AWS's template.
Why: a client matching or logging the refusal text (or a test asserting it) does not recognise the error; the code/message pair is part of the contract.
Fix: the ModifyVpcEndpointServiceConfiguration handler's validation of RemoveSupportedRegions — emit InvalidParameter with AWS's template 'Cannot remove service region {region} from {serviceId}'.

Cause 4 of 4 — a Gateway Load Balancer's GENEVE ip-target health never settles, so the check is killed at its budget (failing check: ec2__elbv2.gateway-target-answering-health-port-turns-healthy-while-silent-address-stays-unhealthy).
AWS: Smithy models CreateTargetGroup with Protocol GENEVE / Port 6081 / TargetType ip and HealthCheckProtocol TCP, and TargetHealth.Reason = TargetHealthReasonEnum including 'Target.Timeout' ('The health check requests timed out'). Recorded behavior: a 'gateway'-type load balancer with a GENEVE target group registering two ip targets — a live instance address serving TCP 80 and an address no interface holds — reaches State 'active', then reports the live address 'healthy' with NO Reason and HealthCheckPort '80' and Target.Port 6081, and the silent address 'unhealthy' with Reason 'Target.Timeout'; revoking the health port's ingress flips the live one to unhealthy/Target.Timeout and re-authorizing it flips it back to healthy.
Emulator: the check never reaches any of those observations — replay detail, verbatim: "Error: Check timed out after 60.0s". Comparable instance/NLB data-plane checks in this suite complete well inside that budget, so a poll in this path never converges. Hypothesis (stated by neither the model nor any response captured in this run, since no intermediate value was recorded): either the gateway-type load balancer never leaves 'provisioning' for 'active' or the GENEVE/TCP health evaluation never produces the healthy/unhealthy split for ip targets, leaving one of the three polls (balancer active, live healthy + silent unhealthy, flip after revoke/restore) spinning.
Why: every gateway-load-balancer appliance workflow gates on the GENEVE target group turning healthy; against this emulator such a wait hangs forever instead of converging, and no reason code is ever observable.
Fix: the gateway load balancer lifecycle (State.Code transition to 'active') and the GENEVE target-group health evaluation behind DescribeTargetHealth for ip targets, including the TCP health-check probe that must honour the target security group's ingress on the health-check port.

Traces: see the four failing check ids in trace_ids. Open ec2__elbv2 issues that do NOT carry these checks and so do not cover these causes: 20261215T112326Z-ec2-elbv2-a-privatelink-endpoint-service-configuration-reports.md (SupportedRegions/zone reporting, not the removal refusal text), 20261226T004149Z-ec2-elbv2-the-transit-gateway-attachment-refusal-on.md (a different endpoint-service refusal message), 20261221T015400Z-ec2-elbv2-ip-type-target-health-never-settles.md (ALB/NLB ip targets, not GENEVE/gateway).

## Evidence
Cause 1 — Expected (AWS): DescribeNetworkInsightsPaths(Filters=[{Name:'tag:Name', Values:['sim2real-ralb-ok-<n>']}]) answers HTTP 200 listing the path created with that Name tag. Actual (emulator), verbatim: botocore.exceptions.ClientError: An error occurred (InvalidFilter) when calling the DescribeNetworkInsightsPaths operation: Filter name must be one of [destination, filter-at-source.source-address, filter-at-source.source-port-range, filter-at-source.destination-address, filter-at-source.destination-port-range, filter-at-destination.source-address, filter-at-destination.source-port-range, filter-at-destination.destination-address, filter-at-destination.destination-port-range, protocol, source]

Cause 2 — Expected (AWS): (Status, NetworkPathFound, sorted ExplanationCodes) == ('succeeded', False, ['NO_SOURCE_OR_DESTINATION']) and Explanations[0].MissingComponent == the released eni id, after the ALB is deleted and its interface released (the same path analysed before the delete gives ('succeeded', True)). Actual (emulator), verbatim: AssertionError: the path to the released interface analysed as ('succeeded', None, [], None) — i.e. (Status, NetworkPathFound, codes, StatusMessage).

Cause 3 — Expected (AWS): ModifyVpcEndpointServiceConfiguration(ServiceId=<vpce-svc-id>, RemoveSupportedRegions=[<host region>]) is refused HTTP 400 ('InvalidParameter', 'Cannot remove service region <region> from <serviceId>'). Actual (emulator), verbatim: AssertionError: removing the host Region answered ('InvalidParameter', 'The Region us-west-2 hosts this service configuration, so it cannot be removed from the Regions the service is offered from'). Fixed text of the AWS message: 'Cannot remove service region ' + ' from '; variable parts: the Region from RemoveSupportedRegions and the ServiceId from the request.

Cause 4 — Expected (AWS): after CreateLoadBalancer(Type='gateway') reaches State.Code 'active' and two ip targets are registered in the GENEVE target group, DescribeTargetHealth reports the answering address {State:'healthy'} with no Reason, Target.Port 6081 and HealthCheckPort '80', and the silent address {State:'unhealthy', Reason:'Target.Timeout'}; revoking the :80 ingress rule flips the live address to {State:'unhealthy', Reason:'Target.Timeout'} and re-authorizing it returns it to 'healthy' while the silent one stays 'unhealthy'. Actual (emulator), verbatim: Error: Check timed out after 60.0s — none of those observations is ever reached (no intermediate value was recorded).

## Steps to Reproduce
Cause 1:
1. CreateSecurityGroup + CreateLoadBalancer(Type='application', Scheme='internal', two subnets) and wait until available; find the ELB-managed interface via DescribeNetworkInterfaces(Filters=[{Name:'description', Values:['ELB app/<name>/<id>']}]).
2. CreateNetworkInterface in that subnet as the source; CreateNetworkInsightsPath(Source=<source eni>, Destination=<lb eni>, Protocol='tcp', DestinationPort=80, TagSpecifications=[{ResourceType:'network-insights-path', Tags:[{Key:'Name', Value:<name>}]}]).
3. DescribeNetworkInsightsPaths(Filters=[{Name:'tag:Name', Values:[<name>]}]).
   -> AWS: 200 with that path. Emulator: 400 InvalidFilter 'Filter name must be one of [...]'.

Cause 2:
1. As above, create an internal ALB with a security group admitting TCP 80 from a client group, a source interface in the same subnet, and a path Source=<source eni> Destination=<lb eni> Protocol=tcp DestinationPort=80.
2. StartNetworkInsightsAnalysis on the path and poll DescribeNetworkInsightsAnalyses until Status != 'running' -> ('succeeded', NetworkPathFound True).
3. DeleteLoadBalancer and wait until the ELB interface is released (DescribeNetworkInterfaces no longer returns it).
4. StartNetworkInsightsAnalysis on the SAME path and poll to a terminal status.
   -> AWS: Status 'succeeded', NetworkPathFound false, Explanations=[{ExplanationCode:'NO_SOURCE_OR_DESTINATION', MissingComponent:<released eni id>}]. Emulator: Status 'succeeded', NetworkPathFound absent, Explanations empty.

Cause 3:
1. CreateVpc 10.86.0.0/16 + one subnet; CreateLoadBalancer(Type='network', Scheme='internal', Subnets=[subnet]) and wait for 'active'.
2. CreateVpcEndpointServiceConfiguration(NetworkLoadBalancerArns=[nlb], AcceptanceRequired=true); confirm SupportedRegions == [<host region>].
3. ModifyVpcEndpointServiceConfiguration(ServiceId=<svc>, AcceptanceRequired=false) -> Return true.
4. ModifyVpcEndpointServiceConfiguration(ServiceId=<svc>, RemoveSupportedRegions=[<host region>]).
   -> AWS: ('InvalidParameter', 'Cannot remove service region <region> from <serviceId>'). Emulator: same code, message 'The Region <region> hosts this service configuration, so it cannot be removed from the Regions the service is offered from'.

Cause 4:
1. CreateVpc 10.71.0.0/16, one /24 subnet in an AZ offering t3.micro, a security group admitting TCP 80 from the VPC CIDR; RunInstances one t3.micro whose user data serves 'python3 -m http.server 80'.
2. CreateLoadBalancer(Name=<n>, Type='gateway', Subnets=[subnet]) and poll DescribeLoadBalancers for State.Code 'active'.
3. CreateTargetGroup(Protocol='GENEVE', Port=6081, TargetType='ip', VpcId=<vpc>, HealthCheckProtocol='TCP', HealthCheckPort='80', HealthCheckIntervalSeconds=10, HealthyThresholdCount=2, UnhealthyThresholdCount=2) and CreateListener forwarding to it.
4. RegisterTargets with the instance's private IP and an address in the subnet that no interface holds; poll DescribeTargetHealth for live='healthy' and silent='unhealthy'.
   -> AWS: settles, live healthy with no Reason, silent unhealthy Reason 'Target.Timeout'. Emulator: the poll never converges; the check is killed at its budget.
5. RevokeSecurityGroupIngress of the :80 rule and poll for the live target 'unhealthy'/Target.Timeout; re-authorize and poll for 'healthy' while the silent address stays 'unhealthy'.
