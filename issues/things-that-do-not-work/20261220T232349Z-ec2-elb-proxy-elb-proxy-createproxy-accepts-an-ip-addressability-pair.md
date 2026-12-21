Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__elb-proxy.create-proxy-mixed-addressability-schemes-rejected
Issue-Key: ec2__elb-proxy.create-proxy-mixed-addressability-schemes-rejected|attempt_create#17|AssertionError|raise AssertionError(f"CreateProxy accepted IPv4 {ipv4!r} with IPv6 {ipv6!r}: {made!r}")
Issue-Finder-Service: com.amazonaws.elbproxy#ELBProxy
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.elbproxy#ELBProxy
Issue-Commit: 8cd8a08ca5350a26a9ba2671420fe9f098c25692

# elb-proxy CreateProxy accepts an IP addressability pair that mixes internet-facing with internal instead of refusing it with ValidationException

> _Note: this issue was identified against the code base at commit `8cd8a08ca5350a26a9ba2671420fe9f098c25692`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProxy

## Description
Cause 1 of 1: CreateProxy performs no cross-member validation of networkConfiguration.ipConfiguration.ipAddressingConfiguration, so an addressability pair that mixes an internet-facing family with an internal family is created instead of refused.

AWS: a proxy has ONE addressability scheme; the IPv4 and IPv6 families may not disagree about it. Smithy (services/service-com-amazonaws-elbproxy-elbproxy/smithy-model/com-amazonaws-elbproxy-elbproxy.json): ProxyIpAddressingConfiguration.ipv4Addressability (ProxyIpv4Addressability, @required, enum off|internet-facing|internal) and .ipv6Addressability (ProxyIpv6Addressability, @required, same enum); CreateProxy declares ValidationException (HTTP 400, "The input does not satisfy the constraints specified by an AWS service."). The model cannot express the cross-member rule, so the pairing rule itself is recorded behavior only: AWS refuses the request with HTTP 400, error code `ValidationException` and the message `IP addressing configuration is invalid. IPv4 Addressability: <ipv4Addressability>, IPv6 Addressability: <ipv6Addressability>` — the fixed text is `IP addressing configuration is invalid. IPv4 Addressability: `, `, IPv6 Addressability: `; the two variable parts are the enum values taken verbatim from the request (so `internet-facing`/`internal` in one direction and `internal`/`internet-facing` in the other). No proxy of that name comes into existence, so a following ListProxies does not list it.

Emulator: both mixed pairs are accepted. CreateProxy answers HTTP 200 with a full proxy body echoing `ipv4Addressability: internet-facing` with `ipv6Addressability: internal` (and symmetrically the reverse), status `create-in-progress`, a minted ARN and a stored record that ListProxies/GetProxy then report. No ValidationException is raised at all: services/service-com-amazonaws-elbproxy-elbproxy/src/ops/create_proxy.rs validates the configuration halves, the subnet/security-group/attribute list lengths and the subnet ids, and then stores `input.network_configuration` unexamined.

Why: a client that relies on AWS to reject a contradictory addressing scheme gets a 200 and an ARN for a proxy AWS would never have built, then has to tear down a resource it believed was never created. Negative-path tests of this rule pass vacuously, and code that branches on the refusal (catching ValidationException to fall back to a single-family scheme) never takes that branch.

Fix: add the cross-member addressability check to the CreateProxy handler's validation, before any identity is minted or the store is written — services/service-com-amazonaws-elbproxy-elbproxy/src/ops/create_proxy.rs — emitting CreateProxyErrorModeled::ValidationException with the message template above; the same rule belongs wherever UpdateProxy re-reads the pair, so it is worth placing in crate::state next to the other shared validators.

Traces: ec2__elb-proxy.create-proxy-mixed-addressability-schemes-rejected (the check also exercises the legal neighbour — internal/internal — which must still be accepted and settle active).

Note: the suite lists this check under the heading `### ec2__elb-proxy`, a multi-service heading, so `service` is copied from that heading; the diverging operation is elb-proxy's CreateProxy.

## Evidence
Check: ec2__elb-proxy.create-proxy-mixed-addressability-schemes-rejected [mismatch]

Expected (AWS): create_proxy(... ipAddressingConfiguration={ipv4Addressability: 'internet-facing', ipv6Addressability: 'internal'} ...) raises ClientError with HTTP 400, Error.Code == 'ValidationException' and Error.Message == 'IP addressing configuration is invalid. IPv4 Addressability: internet-facing, IPv6 Addressability: internal'; the reversed pair raises the same code with 'IP addressing configuration is invalid. IPv4 Addressability: internal, IPv6 Addressability: internet-facing'. ListProxies then does not list the name.

Actual (emulator): HTTP 200, smithy-protocol rpc-v2-cbor, body =
{'arn': 'arn:aws:elasticloadbalancing:us-west-2:000000000000:proxy/<name>:<id>', 'name': '<name>', 'type': 'envoy', 'proxyVersion': '1.40', 'dnsName': '127.0.0.1', 'roleArn': 'arn:aws:iam::000000000000:role/<name>', 'networkConfiguration': {'ipConfiguration': {'ipAddressingConfiguration': {'ipv4Addressability': 'internet-facing', 'ipv6Addressability': 'internal'}}, ...}, 'status': {'code': 'create-in-progress', 'reasons': []}, ...}

Harness assertion:
  AssertionError: CreateProxy accepted IPv4 'internet-facing' with IPv6 'internal': {...}
  (check_ec2__elb_proxy_create_proxy_mixed_addressability_schemes_rejected.py line 299, in attempt_create)

## Steps to Reproduce
1. With ec2, create a VPC with an Amazon-provided IPv6 block and two dual-stack subnets in two availability zones, plus a security group in that VPC.
2. With iam, create a role assumable by elasticloadbalancing.amazonaws.com and attach a logs-write policy.
3. epx = client('elb-proxy'); version = epx.list_proxy_versions(type='envoy')['items'][0]['version'].
4. epx.create_proxy(name=<name>, type='envoy', proxyVersion=version, roleArn=<role arn>, configuration={'configurationFile': {'configurationBytes': <envoy yaml>}}, networkConfiguration={'ipConfiguration': {'ipAddressingConfiguration': {'ipv4Addressability': 'internet-facing', 'ipv6Addressability': 'internal'}}, 'vpcConfiguration': {'subnets': [{'subnetId': s} for s in subnets], 'securityGroups': [{'securityGroupId': sg}]}}, attributes=[{'key': 'deletion_protection.enabled', 'value': 'false'}], tags={...}).
5. Observe HTTP 200 and a created proxy; AWS raises ValidationException with 'IP addressing configuration is invalid. IPv4 Addressability: internet-facing, IPv6 Addressability: internal'.
6. Repeat with the pair reversed ('internal' / 'internet-facing') — also accepted.
7. epx.list_proxies() lists the name, which after a refusal it must not.
