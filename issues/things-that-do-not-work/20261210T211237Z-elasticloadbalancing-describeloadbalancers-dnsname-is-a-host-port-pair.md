Issue-Source: trace-sweep-divergence
Issue-Trace: elbv2-alb5xx-traj-target-group-discovery-by-load-balancer
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elbv2-alb5xx-traj-target-group-discovery-by-load-balancer
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elasticloadbalancing|DescribeLoadBalancers|2xx->2xx|$.DescribeLoadBalancersResponse.DescribeLoadBalancersResult.LoadBalancers.member.DNSName
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 22d6cae3c899407f6fbf03ccf6052d07b4dbade2

# elasticloadbalancing DescribeLoadBalancers DNSName is a host:port pair, not a load-balancer DNS hostname

> _Note: this issue was identified against the code base at commit `22d6cae3c899407f6fbf03ccf6052d07b4dbade2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeLoadBalancers

## Description
1 cause: the DNSName the emulator reports for a load balancer is not a DNS name.
AWS: Smithy LoadBalancer.DNSName -> DNSName, documented as "The public DNS name of the load balancer". It is always a resolvable hostname with no port and no scheme: for an internet-facing Application Load Balancer '<lb-name>-<id>.<region>.elb.amazonaws.com', and for an internal one 'internal-<lb-name>-<id>.<region>.elb.amazonaws.com'. The concrete name, id and region are environment-specific and are not the requirement; the shape -- a dotted hostname, no ':<port>' -- is.
Emulator: DescribeLoadBalancers returns DNSName as a host:port pair (the recording shows '127.0.0.1:36631', the emulator's own data listener address). HTTP status matches (200); only this member diverges.
Why: every client builds a URL from DNSName (http://{DNSName}/...), hands it to a DNS lookup, or writes it into a Route 53 alias / CloudFormation output. A value containing a colon and a port is not a hostname: the DNS lookup and the alias target fail, and a URL built by concatenation gets a port appended twice. Clients also cannot distinguish internet-facing from internal load balancers, which they do by the 'internal-' prefix.
Fix: the DescribeLoadBalancers (and CreateLoadBalancer) response projection for LoadBalancer.DNSName -- synthesise a hostname-shaped DNS name from the load balancer's name, generated id, scheme and region, and keep the reachable host:port out of this member.
Traces: elbv2-alb5xx-traj-target-group-discovery-by-load-balancer#task#9.

## Evidence
elbv2-alb5xx-traj-target-group-discovery-by-load-balancer#task#9 (DescribeLoadBalancers), HTTP 200 both sides: $.DescribeLoadBalancersResponse.DescribeLoadBalancersResult.LoadBalancers.member.DNSName was shape-asserted (recorded as '<shaped-not-asserted>', i.e. any value of the AWS DNS-name shape) and the emulator answered '127.0.0.1:36631', which fails that shape because it carries a ':<port>' and no dotted elb.amazonaws.com-style hostname.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. POST ELBv2 awsQuery Action=CreateLoadBalancer&Version=2015-12-01&Name=<name>&Type=application with subnets, then Action=DescribeLoadBalancers for that load balancer.
3. Read LoadBalancers.member.DNSName: it is '<host>:<port>' instead of a port-less DNS hostname ('<name>-<id>.<region>.elb.amazonaws.com', or 'internal-...' for Scheme=internal).
4. Re-replay the fixture step named in Issue-Step.
