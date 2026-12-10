Issue-Source: trace-sweep-divergence
Issue-Trace: elbv2-load-balancer-created-time-iso8601-utc-millis
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elbv2-load-balancer-created-time-iso8601-utc-millis
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elbv2|CreateLoadBalancer|2xx->2xx|$.CreateLoadBalancerResponse.CreateLoadBalancerResult.LoadBalancers.member.CreatedTime
Issue-Key: elbv2|DescribeLoadBalancers|2xx->2xx|$.DescribeLoadBalancersResponse.DescribeLoadBalancersResult.LoadBalancers.member.CreatedTime
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 22d6cae3c899407f6fbf03ccf6052d07b4dbade2

# elbv2 LoadBalancer CreatedTime is serialized with sub-millisecond fractional seconds

> _Note: this issue was identified against the code base at commit `22d6cae3c899407f6fbf03ccf6052d07b4dbade2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
2 causes, one mechanism: the awsQuery timestamp serializer for LoadBalancer.CreatedTime emits whatever fractional precision the clock produced instead of the fixed ISO-8601 UTC millisecond form AWS uses. The instant itself is a per-run value and is not asserted; the format is.
AWS: Smithy LoadBalancer.CreatedTime is a timestamp carried in the awsQuery XML response; recorded behavior only (the model carries no timestampFormat override) -- ELBv2 renders it as ISO-8601 UTC with exactly three fractional-second digits and a 'Z' suffix, 'YYYY-MM-DDTHH:MM:SS.mmmZ'.
Emulator: renders a variable number of fractional digits (the recording shows five, '...:47.88037Z'), so the value does not match the millisecond form.
Why: clients and SDK date parsers that expect the fixed-width millisecond form -- and any consumer comparing or sorting the string, or round-tripping it back into a request -- mis-parse or reject the timestamp, and the response differs from AWS for every load balancer.
Fix: the ELBv2 timestamp serializer used by the load-balancer response projection (format to exactly 3 fractional digits in UTC), not the clock that produced the instant.

Cause 1 of 2: CreateLoadBalancer response.
Traces: elbv2-load-balancer-created-time-iso8601-utc-millis#task#10 ($.CreateLoadBalancerResponse.CreateLoadBalancerResult.LoadBalancers.member.CreatedTime).

Cause 2 of 2: DescribeLoadBalancers response -- the same member off the describe path, so it must be re-replayed separately.
Traces: elbv2-load-balancer-created-time-iso8601-utc-millis#task#11 ($.DescribeLoadBalancersResponse.DescribeLoadBalancersResult.LoadBalancers.member.CreatedTime).

## Evidence
Both steps answer HTTP 200 as expected; only CreatedTime diverges.
- elbv2-load-balancer-created-time-iso8601-utc-millis#task#10 (CreateLoadBalancer): CreatedTime was shape-asserted as an ISO-8601 UTC millisecond timestamp ('<shaped-not-asserted>'); the emulator answered '2026-12-10T21:07:47.88037Z' -- five fractional digits instead of three.
- elbv2-load-balancer-created-time-iso8601-utc-millis#task#11 (DescribeLoadBalancers): same value, same shape failure, on the describe projection.
The date/time itself is a per-run value and is not the finding; the fractional-second width is.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. POST ELBv2 awsQuery Action=CreateLoadBalancer&Version=2015-12-01&Name=<name>&Type=application with subnets and read LoadBalancers.member.CreatedTime: it carries more (or fewer) than three fractional-second digits.
3. POST Action=DescribeLoadBalancers for the same load balancer and read the same member.
4. Re-replay the fixture steps named in Issue-Step and Issue-Trace-Ids.
