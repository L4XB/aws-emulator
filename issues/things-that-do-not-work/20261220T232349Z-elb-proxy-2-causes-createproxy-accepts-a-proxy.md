Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elb-proxy.create-proxy-with-every-address-family-off-rejected elb-proxy.internal-proxy-lifecycle-lists-while-active-and-reads-gone-after-delete
Issue-Shape-Id: com.amazonaws.elbproxy#ELBProxy
Issue-Key: elb-proxy.create-proxy-with-every-address-family-off-rejected|_refusal#21|AssertionError|raise AssertionError(f"a proxy with no address family on was created: {stray!r}")
Issue-Key: elb-proxy.internal-proxy-lifecycle-lists-while-active-and-reads-gone-after-delete|run#59|AssertionError|assert labels and labels[0] == f"internal-{name}-{proxy_id}", (
Issue-Finder-Service: com.amazonaws.elbproxy#ELBProxy
Issue-Trace-Services: com.amazonaws.elbproxy#ELBProxy
Issue-Commit: 8cd8a08ca5350a26a9ba2671420fe9f098c25692

# elb-proxy: 2 causes — CreateProxy accepts a proxy with every address family off, and a proxy's dnsName is the emulator's request host instead of the internal-<name>-<id>.<region> DNS name

> _Note: this issue was identified against the code base at commit `8cd8a08ca5350a26a9ba2671420fe9f098c25692`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProxy

## Description
Two net-new root causes in the elb-proxy proxy resource. Both must be closed before submitting.

=== Cause 1 of 2: CreateProxy creates a proxy whose IPv4 and IPv6 addressability are both `off` ===
Failing check: elb-proxy.create-proxy-with-every-address-family-off-rejected

AWS: a proxy must be reachable on at least one address family. Smithy (services/service-com-amazonaws-elbproxy-elbproxy/smithy-model/com-amazonaws-elbproxy-elbproxy.json): ProxyIpAddressingConfiguration.ipv4Addressability and .ipv6Addressability are both @required enums with values off|internet-facing|internal (`off` documented as "The proxy is not IPv4-addressable." / "...not IPv6-addressable."), and CreateProxy declares ValidationException (HTTP 400). The model cannot express "not both off", so that rule is recorded behavior only: AWS refuses with HTTP 400, error code `ValidationException` and message `IP addressing configuration is invalid. IPv4 Addressability: <ipv4Addressability>, IPv6 Addressability: <ipv6Addressability>` — fixed text `IP addressing configuration is invalid. IPv4 Addressability: ` / `, IPv6 Addressability: `, the two values taken verbatim from the request (here `off`, `off`). Nothing is created, so ListProxies does not list that name afterwards; the identical request with ipv4Addressability `internal` is accepted and settles `active` reporting {ipv4Addressability: internal, ipv6Addressability: off}.

Emulator: the request is accepted. CreateProxy answers HTTP 200 with a proxy body echoing {'ipv4Addressability': 'off', 'ipv6Addressability': 'off'}, status `create-in-progress`, a minted ARN, and the record is inserted into the store so ListProxies lists it. services/service-com-amazonaws-elbproxy-elbproxy/src/ops/create_proxy.rs never inspects input.network_configuration.ip_configuration — it stores it as given.

Why: a client gets an ARN for a proxy with no reachable address family, i.e. a resource AWS would have refused, and must now tear it down; code that catches the ValidationException to correct the request never sees it, and an unreachable proxy is reported `active` where real AWS has no such state.

Fix: the CreateProxy handler's validation (services/service-com-amazonaws-elbproxy-elbproxy/src/ops/create_proxy.rs), alongside the existing configuration/list-length refusals and before any identity is minted or the store is locked; share the predicate with UpdateProxy via crate::state.

=== Cause 2 of 2: dnsName reports the host the request arrived on, not a proxy DNS name ===
Failing check: elb-proxy.internal-proxy-lifecycle-lists-while-active-and-reads-gone-after-delete

AWS: Smithy documents GetProxyResponse.dnsName / CreateProxyResponse.dnsName only as "The DNS name of the proxy" (String), so the shape of that name is recorded behavior only: an internal proxy's DNS name is a dotted hostname whose FIRST label is `internal-<name>-<proxy-id>` — fixed text `internal-`, then the proxy's `name` from the request and the ARN's trailing resource id (`arn:...:proxy/<name>:<proxy-id>`) — and which carries the request's region as one of its labels. ListProxies reports the same dnsName as GetProxy for the same proxy.

Emulator: dnsName is `127.0.0.1` — a bare host with no labels, no name, no proxy id and no region. services/service-com-amazonaws-elbproxy-elbproxy/src/ops/create_proxy.rs derives it from crate::state::announced_dns_host(ctx), i.e. the Host the request was received on, rather than minting a name from the proxy's identity.

Why: dnsName is the one value a client uses to reach the proxy and to recognise which proxy it is looking at. A caller that parses it (to read the proxy id back out, to pick the regional endpoint, or to tell an internal proxy from an internet-facing one) gets nothing parseable; a caller that compares GetProxy's dnsName against a recorded or DNS-registered name never matches. Per-environment hosts and ports are not the point — the requirement is the name's STRUCTURE, which is absent.

Fix: mint the DNS name from the proxy's stored identity (name, resource id, region, addressing scheme) where it is built — crate::state::announced_dns_host / mint_identity in services/service-com-amazonaws-elbproxy-elbproxy/src/state.rs, used by services/service-com-amazonaws-elbproxy-elbproxy/src/ops/create_proxy.rs line 341 and by the GetProxy/ListProxies renderers — so create, read and list all report the same structured name. Keep any environment-specific reachability concern out of the reported value.

Traces: elb-proxy.create-proxy-with-every-address-family-off-rejected; elb-proxy.internal-proxy-lifecycle-lists-while-active-and-reads-gone-after-delete.

## Evidence
Cause 1 — check elb-proxy.create-proxy-with-every-address-family-off-rejected [mismatch]
Expected (AWS): create_proxy(... ipAddressingConfiguration={'ipv4Addressability': 'off', 'ipv6Addressability': 'off'} ...) raises ClientError HTTP 400, Error.Code == 'ValidationException', Error.Message == 'IP addressing configuration is invalid. IPv4 Addressability: off, IPv6 Addressability: off', and ListProxies does not list the name.
Actual (emulator): HTTP 200 (content-type application/cbor, smithy-protocol rpc-v2-cbor), body =
{'arn': 'arn:aws:elasticloadbalancing:us-west-2:000000000000:proxy/<name>:<id>', 'name': '<name>', 'type': 'envoy', 'proxyVersion': '1.40', 'dnsName': '127.0.0.1', 'networkConfiguration': {'ipConfiguration': {'ipAddressingConfiguration': {'ipv4Addressability': 'off', 'ipv6Addressability': 'off'}}, ...}, 'status': {'code': 'create-in-progress', 'reasons': []}, ...}
Harness assertion: AssertionError: a proxy with no address family on was created: {...} (check_elb_proxy_create_proxy_with_every_address_family_off_rejected.py line 170, in _refusal)

Cause 2 — check elb-proxy.internal-proxy-lifecycle-lists-while-active-and-reads-gone-after-delete [mismatch]
Expected (AWS): GetProxy(proxyIdentifier=<arn>)['dnsName'].split('.')[0] == 'internal-<name>-<proxy-id>' where <proxy-id> is arn.rsplit(':', 1)[1], and the region appears as one of the dotted labels.
Actual (emulator): dnsName == '127.0.0.1' — a single label, equal to the host the request was sent to.
Harness assertion: AssertionError: an internal proxy's DNS name should start with internal-<name>-<id>, got '127.0.0.1' (check_elb_proxy_internal_proxy_lifecycle_lists_while_active_and_reads_gone_after_delete.py line 357)

## Steps to Reproduce
Cause 1:
1. With ec2 create a VPC, two subnets in two availability zones and a security group; with iam create a role assumable by elasticloadbalancing.amazonaws.com with a logs-write inline policy.
2. epx = client('elb-proxy'); version = epx.list_proxy_versions(type='envoy')['items'][0]['version'].
3. epx.create_proxy(name=<name>, type='envoy', proxyVersion=version, roleArn=<role arn>, configuration={'configurationFile': {'configurationBytes': <envoy yaml>}}, networkConfiguration={'ipConfiguration': {'ipAddressingConfiguration': {'ipv4Addressability': 'off', 'ipv6Addressability': 'off'}}, 'vpcConfiguration': {'subnets': [...], 'securityGroups': [...]}}, tags={...}, clientToken=str(uuid4())).
4. Observe HTTP 200 and a proxy in ListProxies; AWS raises ValidationException 'IP addressing configuration is invalid. IPv4 Addressability: off, IPv6 Addressability: off' and creates nothing.

Cause 2:
1. Same network/role setup; create an INTERNAL proxy (ipAddressingConfiguration {'ipv4Addressability': 'internal', 'ipv6Addressability': 'off'}).
2. Poll epx.get_proxy(proxyIdentifier=<arn>) until status.code == 'active'.
3. Read got['dnsName'] — it is '127.0.0.1'. Split it on '.': the first label must be 'internal-<name>-<proxy-id>' (proxy-id = <arn>.rsplit(':', 1)[1]) and the labels must include the region; neither holds.
4. epx.list_proxies() reports the same unstructured dnsName.
