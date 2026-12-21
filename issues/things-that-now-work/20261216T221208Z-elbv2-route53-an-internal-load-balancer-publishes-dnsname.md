Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2__route53.private-zone-alias-to-load-balancer-lists-lower-cased-dualstack-name elbv2__route53.private-zone-alias-to-name-outside-load-balancer-zone-rejected
Issue-Key: elbv2__route53.private-zone-alias-to-load-balancer-lists-lower-cased-dualstack-name|run#11|AssertionError|assert re.fullmatch(r"internal-[A-Za-z0-9-]+-[0-9]+", labels[0]) and (
Issue-Key: elbv2__route53.private-zone-alias-to-name-outside-load-balancer-zone-rejected|run#11|AssertionError|assert re.fullmatch(r"internal-[A-Za-z0-9-]+-[0-9]+", labels[0]) and (
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 8e81846a28a05691222aa1525cff8231fe278632

# elbv2__route53: an internal load balancer publishes DNSName as an <ip>:<port> authority, so no Route 53 alias can be built from it

> _Note: this issue was identified against the code base at commit `8e81846a28a05691222aa1525cff8231fe278632`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
One net-new root cause under the elbv2__route53 heading.

Cause 1 of 1: DescribeLoadBalancers reports an internal load balancer's DNSName as a host:port authority instead of a DNS host name.
AWS: an Elastic Load Balancing v2 load balancer's DNSName is a DNS host name — for an internal balancer 'internal-<name>-<id>.<region>.elb.amazonaws.com' — and CanonicalHostedZoneId is the balancer's hosted zone id. Those two values are exactly what a Route 53 A alias consumes: an alias in a private zone to 'dualstack.' + DNSName with that CanonicalHostedZoneId is listed with its target lower-cased and dotted, and an alias naming the balancer's zone id with a target OUTSIDE that zone's domain is refused and creates nothing.
Emulator: the balancer publishes DNSName '127.0.0.1:38527' (and '127.0.0.1:43273' in the second scenario) — an address-and-port authority, not a host name, so neither the 'dualstack.' alias nor the out-of-zone refusal can be exercised. (The address and port differ per environment; the requirement is that DNSName is a DNS name under the balancer's hosted zone, not that it is any particular value.)
Why: a Route 53 alias to an ALB/NLB is the standard way to put a name in front of a load balancer. A DNSName with a port in it is not a legal DNS name: it cannot be stored as an alias target, cannot be prefixed with 'dualstack.', and does not fall inside the CanonicalHostedZoneId's domain — so the alias is either rejected by the client or stored as nonsense, and the service-side validation that an alias target must lie inside the named zone can never fire.
Fix: the elbv2 load-balancer state and its DescribeLoadBalancers/CreateLoadBalancer projection — DNSName must be a host name under the regional ELB domain, with the port kept out of it, and CanonicalHostedZoneId must be the zone that name belongs to. Related but not covering: open issue 20261212T004341Z-acm-ec2-elbv2-iam-lambda-route53-the-alb.md reports the ALB DNSName as an unserved '<name>-<id>.<region>.elb.localhost:<port>' authority under a different heading; the two checks here are reported with no owner and concern the internal (private-zone alias) form.
Traces: elbv2__route53.private-zone-alias-to-load-balancer-lists-lower-cased-dualstack-name, elbv2__route53.private-zone-alias-to-name-outside-load-balancer-zone-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout (242/352 passed, bootstrap_signal=false). Heading elbv2__route53: 1/3 passed; both failing checks are net-new (no ALREADY FILED / OWNED marker) and fail on the same assertion:
- elbv2__route53.private-zone-alias-to-load-balancer-lists-lower-cased-dualstack-name: "AssertionError: an internal load balancer published DNSName '127.0.0.1:38527'"
- elbv2__route53.private-zone-alias-to-name-outside-load-balancer-zone-rejected: "AssertionError: an internal load balancer published DNSName '127.0.0.1:43273'"
Both checks stop at the DNSName shape assertion, before the Route 53 alias they grade (the first expects ListResourceRecordSets to show the alias target lower-cased with a trailing dot; the second expects an alias naming the balancer's CanonicalHostedZoneId with an out-of-zone DNSName to be refused with nothing created).

## Steps to Reproduce
1. git clone the project repository and boot the emulator built from that checkout.
2. Replay behavioral suite simparity-behavioral-aws-v1 and look under '### elbv2__route53'.
3. Create a VPC with subnets and CreateLoadBalancer(Scheme='internal'), then DescribeLoadBalancers: DNSName must be a DNS host name of the form 'internal-<name>-<id>.<region>.elb.amazonaws.com' with no port, and CanonicalHostedZoneId must name the zone that host belongs to.
4. Create an A alias in a private hosted zone whose AliasTarget is {'HostedZoneId': CanonicalHostedZoneId, 'DNSName': 'dualstack.' + DNSName} and list the zone's record sets — the target must read back lower-cased with a trailing dot.
5. Create the same alias with a DNSName outside that zone's domain — it must be refused and create nothing.
