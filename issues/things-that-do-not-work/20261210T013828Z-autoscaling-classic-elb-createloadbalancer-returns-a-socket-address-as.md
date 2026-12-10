Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling.describe-load-balancers-pages-attached-classic-load-balancers
Issue-Shape-Id: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Key: autoscaling.describe-load-balancers-pages-attached-classic-load-balancers|_internal_clb#5|AssertionError|assert dns.lower().startswith(f"internal-{name}".lower()), f"CreateLoadBalancer returned DNS name {dns!r}"
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Commit: 582ef6a18e77b81162bcf12c6297a979109f1b00

# Classic ELB CreateLoadBalancer returns a socket address as DNSName instead of an ELB DNS hostname, so no internal load balancer can be identified by its name

> _Note: this issue was identified against the code base at commit `582ef6a18e77b81162bcf12c6297a979109f1b00`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
Cause 1 of 1: CreateLoadBalancer's DNSName is not a DNS name.

AWS: Smithy (service shape com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7) models CreateLoadBalancer output CreateAccessPointOutput with a single member DNSName (target com.amazonaws.elasticloadbalancing#DNSName, string), documented as "The DNS name of the load balancer". AWS returns a resolvable ELB hostname whose form is fixed: for Scheme="internal" it begins with the literal "internal-" followed by the LoadBalancerName from the request, then a generated suffix and the regional ELB domain — "internal-<LoadBalancerName>-<generated-id>.<region>.elb.amazonaws.com"; for an internet-facing balancer the "internal-" prefix is absent. The fixed parts of that template are the "internal-" prefix (for internal scheme), the LoadBalancerName echoed from the request, and the fact that the value is a bare hostname — no scheme, no port, no colon. The generated id, region and the concrete host are per-environment values and are NOT requirements.
Emulator: CreateLoadBalancer(LoadBalancerName=<name>, Scheme="internal", Subnets=[...]) returns DNSName "127.0.0.1:45617" — a host:port socket address. It carries no "internal-" prefix, does not contain the requested LoadBalancerName, and embeds a port, which a DNS name cannot. Hypothesis: the handler echoes the emulator's own listening address instead of minting a per-load-balancer hostname.
Why: DNSName is the only handle AWS gives a client for reaching or identifying a classic load balancer it just created. A client (or a CloudFormation/Terraform consumer of the ELB DNSName output, or a Route 53 alias target) that parses or matches on this value cannot tell which load balancer it got back: two balancers created in the same emulator return the same string, the scheme is unrecoverable from the value, and anything that feeds DNSName to a DNS resolver or an SNI-sensitive client fails because the value is not a hostname. In this check the failure is immediate — the very first CreateLoadBalancer makes the rest of the autoscaling DescribeLoadBalancers pagination scenario unreachable, so a whole classic-ELB-attachment path goes unexercised.
Fix: the elasticloadbalancing CreateLoadBalancer handler's DNSName minting and the load-balancer state that stores it — derive a per-load-balancer hostname from the recorded LoadBalancerName and Scheme (prefixing "internal-" for Scheme=internal) and return a bare hostname, keeping any emulator host/port routing out of the modeled field.
Traces: autoscaling.describe-load-balancers-pages-attached-classic-load-balancers.

Note on attribution: the failing operation belongs to elasticloadbalancing (classic ELB), but the behavioral suite lists this check under the "autoscaling" service heading, so the issue carries service=autoscaling as required.

## Evidence
Check autoscaling.describe-load-balancers-pages-attached-classic-load-balancers, helper _internal_clb:
  dns = elb.create_load_balancer(LoadBalancerName=name, Listeners=[{TCP 80 -> TCP 80}], Subnets=[subnet], Scheme="internal", Tags=...)["DNSName"]
  assert dns.lower().startswith(f"internal-{name}".lower())
AssertionError: CreateLoadBalancer returned DNS name '127.0.0.1:45617'
Expected: a hostname of the form internal-<LoadBalancerName>-<generated-id>.<region>.elb.amazonaws.com (only the "internal-" prefix and the request's LoadBalancerName are required; the id/region/host are environment values).
Actual: the literal socket address '127.0.0.1:45617' — contains a port, contains no occurrence of the requested LoadBalancerName, and is not a DNS name.
Model: smithy_query operation=CreateLoadBalancer on com-amazonaws-elasticloadbalancing-elasticloadbalancing-v7.json -> output {DNSName: DNSName}, input member Scheme target LoadBalancerScheme, LoadBalancerName target AccessPointName (required).
Consequence: the check aborts at setup, so the DescribeLoadBalancers MaxRecords=1 pagination assertions that follow were never exercised.

## Steps to Reproduce
1. Replay autoscaling.describe-load-balancers-pages-attached-classic-load-balancers.
2. Minimally: create a VPC and one subnet, then call elb.CreateLoadBalancer(LoadBalancerName="<any-name>", Listeners=[{Protocol: TCP, LoadBalancerPort: 80, InstanceProtocol: TCP, InstancePort: 80}], Subnets=[<subnet>], Scheme="internal").
3. Read the DNSName from the response: it is "<host>:<port>" (e.g. '127.0.0.1:45617') instead of a bare hostname starting with "internal-<LoadBalancerName>".
4. Create a second load balancer with a different name and compare the two DNSName values — they are indistinguishable, confirming the value is not derived from the load balancer at all.
