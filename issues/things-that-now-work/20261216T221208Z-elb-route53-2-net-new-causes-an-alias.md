Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elb__route53.classic-load-balancer-alias-evaluating-target-health-fails-over-until-an-instance-is-in-service elb__route53.failover-primary-alias-to-classic-load-balancer-without-target-health-rejected
Issue-Key: elb__route53.classic-load-balancer-alias-evaluating-target-health-fails-over-until-an-instance-is-in-service|_until#31|AssertionError|raise AssertionError(f"gave up after {budget_s:.0f}s waiting for {what}; last={last!r}")
Issue-Key: elb__route53.failover-primary-alias-to-classic-load-balancer-without-target-health-rejected|_refusal#17|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7 com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 8e81846a28a05691222aa1525cff8231fe278632

# elb__route53: 2 net-new causes — an alias to a Classic Load Balancer is answered with the emulator's loopback instead of the balancer's addresses, and a failover PRIMARY alias with no health signal is accepted

> _Note: this issue was identified against the code base at commit `8e81846a28a05691222aa1525cff8231fe278632`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ChangeResourceRecordSets

## Description
Two net-new root causes under the elb__route53 heading. Each cause is numbered with its own failing check ids; both must be closed before submitting.

Cause 1 of 2: an alias record targeting a Classic Load Balancer is never answered with the balancer's interface addresses.
AWS: per the AliasTarget reference, an A alias to a Classic Load Balancer is answered with the addresses of the balancer's network interfaces; with EvaluateTargetHealth true a failover PRIMARY alias answers the SECONDARY while no registered instance is healthy and switches to the balancer's addresses once an instance is InService, while a simple alias without EvaluateTargetHealth answers the balancer throughout.
Emulator: the zone answers the alias name with 127.0.0.1 and never with the balancer's interface addresses — the check gives up after its wait budget with last=((0, True, ['127.0.0.1']), []) for the alias that must answer the balancer. The loopback address is the emulator's own frontend, not an address of the ELB's interfaces (the specific addresses differ per environment; what is required is that they are the balancer's ENI addresses, which DescribeNetworkInterfaces reports for the load balancer).
Why: nothing can be routed to a Classic Load Balancer through Route 53 — a client resolving the alias is sent to an address that is not the balancer, so the whole documented alias-to-CLB pattern (including target-health failover) does not work.
Fix: the authoritative DNS answer synthesis for AliasTarget record sets pointing at an ELB — the answer must be built from the load balancer's network-interface addresses, and the EvaluateTargetHealth path must consult the balancer's instance health.
Traces: elb__route53.classic-load-balancer-alias-evaluating-target-health-fails-over-until-an-instance-is-in-service.

Cause 2 of 2: a failover PRIMARY alias to a Classic Load Balancer with EvaluateTargetHealth false and no health check is accepted.
AWS: per the dns-failover-configuring documentation a failover PRIMARY record must have a health signal: an alias PRIMARY whose AliasTarget sets EvaluateTargetHealth false and which names no HealthCheckId is refused (its SECONDARY could never be served) and nothing is written; with EvaluateTargetHealth true the identical record is accepted.
Emulator: the change is accepted — 200 with a PENDING ChangeInfo ({'ChangeInfo': {'Id': '/change/CZG0TIS3PNMEI5A', 'Status': 'PENDING', ...}}).
Why: the caller ends up with a failover group that can never fail over — the PRIMARY is always considered healthy — which is precisely the misconfiguration the refusal exists to prevent, and it is only discovered during an outage.
Fix: the ChangeResourceRecordSets validation stage — a PRIMARY failover record set must carry either HealthCheckId or an AliasTarget with EvaluateTargetHealth true.
Traces: elb__route53.failover-primary-alias-to-classic-load-balancer-without-target-health-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout (242/352 passed, bootstrap_signal=false). Heading elb__route53: 0/2 passed, both failing checks net-new (no ALREADY FILED / OWNED marker).

Cause 1 — "AssertionError: gave up after 10s waiting for ignored.sim2real-clb-<id>.example.test to answer the balancer interface addresses; last=((0, True, ['127.0.0.1']), [])": the name is answered NOERROR/authoritative with the loopback address, never with the addresses DescribeNetworkInterfaces reports for the Classic Load Balancer.
Cause 2 — "AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'text/xml', 'content-length': '254'...}}, 'ChangeInfo': {'Id': '/change/CZG0TIS3PNMEI5A', 'Status': 'PENDING', 'SubmittedAt': ...}}" for a PRIMARY failover alias with EvaluateTargetHealth false and no HealthCheckId.

## Steps to Reproduce
1. git clone the project repository and boot the emulator built from that checkout.
2. Replay behavioral suite simparity-behavioral-aws-v1 and look under '### elb__route53'.
3. Cause 1: create a Classic Load Balancer in a VPC, create an A alias to it in a hosted zone (one with EvaluateTargetHealth true as failover PRIMARY plus a SECONDARY, and one simple alias without it), then query the zone's name servers: the simple alias must answer the balancer's network-interface addresses throughout, and the failover alias must answer the SECONDARY until an instance is InService and the balancer's addresses afterwards.
4. Cause 2: submit a failover PRIMARY alias to the same balancer with AliasTarget.EvaluateTargetHealth=false and no HealthCheckId — it must be refused and write nothing; the identical record with EvaluateTargetHealth=true must be accepted.
