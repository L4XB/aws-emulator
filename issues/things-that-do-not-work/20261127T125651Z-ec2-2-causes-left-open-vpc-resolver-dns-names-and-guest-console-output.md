Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.interface-endpoint-regional-dns-name-resolves-to-its-network-interface-addresses ec2.ec2-interface-endpoint-private-dns-answers-regional-name-with-endpoint-eni-addresses ec2.ec2-instance-public-dns-name-resolves-to-private-address-in-vpc-and-public-address-outside ec2.imds-token-put-carrying-x-forwarded-for-rejected-while-the-plain-put-is-served
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.interface-endpoint-regional-dns-name-resolves-to-its-network-interface-addresses|_poll#2|AssertionError|raise AssertionError(f"gave up after {budget:.0f}s waiting for {what}; last={value!r}")
Issue-Key: ec2.ec2-interface-endpoint-private-dns-answers-regional-name-with-endpoint-eni-addresses|_poll#20|Timeout|value = read()
Issue-Key: ec2.ec2-instance-public-dns-name-resolves-to-private-address-in-vpc-and-public-address-outside|_poll#20|Timeout|value = read()
Issue-Key: ec2.imds-token-put-carrying-x-forwarded-for-rejected-while-the-plain-put-is-served|_await_result#15|AssertionError|raise AssertionError(
Issue-Commit: ae5d8a902292096d9ed4c36fc40ed704ee301e98

# ec2: 2 causes left open by the eight-cause bundle - the VPC resolver answers no endpoint or instance DNS name, and a guest's IMDS probe output does not reach its console

> _Note: these two causes were filed as causes 7 and 8 of
> `20261127T125651Z-ec2-8-net-new-causes-the-transitgateway-attachment.md`, whose other six
> causes are fixed. They are carried here so a reader and a later scan can see what is still
> open: neither is served, neither is declined, and each is a capability of its own rather
> than a variation of the six._

## Operation
CreateVpcEndpoint

## Description

Cause 1 of 2 (cause 7 of the bundle): the VPC Resolver answers no record for VPC-endpoint and
instance DNS names.
AWS: recorded behavior only. The VPC's resolver answers an interface endpoint's Regional DNS
name with the A records of the endpoint's network interfaces, answers that name likewise from
inside the VPC when private DNS is enabled, and answers an instance's public DNS name with the
private address inside the VPC and the public address outside it.
Emulator: `CreateVpcEndpoint` reports three `DnsEntries` whose `DnsName` is each the host this
process is reached at (`127.0.0.1`), so there is no Regional DNS name among them to resolve at
all, and the resolver answers SERVFAIL with an empty answer section for the name AWS publishes.
Why: every client that reaches an interface endpoint or an instance BY NAME — the only
supported way to use a PrivateLink endpoint — fails to resolve, and a SERVFAIL is retried by
resolvers rather than reported.
What is in the way: this emulator reports every public DNS name it hands a client as the host
THIS PROCESS is reached at, by an explicit decision stated in
`services/service-com-amazonaws-ec2-amazonec2/src/ops/create_vpc_endpoint.rs:1440-1465`
("`DnsEntry$DnsName` is the DNS name of an entry a client RESOLVES and then dials … the only
value that serves the endpoint is an address this process answers on") and in
`src/state/network_interfaces_and_transit_gateways.rs:1060-1081` ("a public hostname is an
address of THIS PROCESS rather than a property of the resource"). That decision is also the
RULE of about twenty-five existing suites of the EC2 crate
(`public_hostnames_name_the_reached_host.rs`, `vpc_endpoint_announced_dns_entries.rs`,
`elastic_ip_public_hostname.rs`, `launch_public_hostname_and_usage_operation.rs`,
`public_ip_dns_name_options.rs` and their siblings). Serving this cause therefore means
reversing that decision for the endpoint-specific and instance public names, across the EC2
crate and the Route 53 Resolver crate's `state::vpc_dns` zone data, and rewriting those suites
around the new rule — a change of its own, not a variation of the six causes beside it.
Fix: publish the endpoint's Regional and zonal names (`<endpoint-id>-<suffix>[-<zone>].
<service>.<region>.vpce.amazonaws.com`, which resolve nowhere in public DNS, unlike a service's
own published name) on its network interfaces' addresses, publish the instance's public DNS
name with split-horizon answers, and answer both from `state::vpc_dns`.
Traces: ec2.interface-endpoint-regional-dns-name-resolves-to-its-network-interface-addresses,
ec2.ec2-interface-endpoint-private-dns-answers-regional-name-with-endpoint-eni-addresses,
ec2.ec2-instance-public-dns-name-resolves-to-private-address-in-vpc-and-public-address-outside.

Cause 2 of 2 (cause 8 of the bundle): a guest's IMDS probe output does not reach the instance's
console output.
AWS: recorded behavior only. User data that probes IMDS and echoes a line carrying the run's
nonce appears in `GetConsoleOutput`, which is how the check reads the guest's verdict on the
token PUT.
Emulator: the nonce line never appears within the budget — "the guest's IMDS probe line for
nonce '<nonce>' never reached the instance's console output within 30s".
What has been done: the metadata service now refuses a token request carrying an
`X-Forwarded-For` header with HTTP 403 and serves the same request without it
(`services/common/src/instance_metadata_service.rs`, covered by
`services/service-com-amazonaws-ec2-amazonec2/tests/all/imds_token_forwarded_for.rs`), which
also shows a guest probe of that shape reaching `GetConsoleOutput` through both its console
device and its standard output. The recorded probe still writes nothing to the console, and
what it does differently has not been found.
Where to look next: `crate::state::record_instance_boot`
(`src/state/instance_boots.rs:100-190`) DISCARDS a whole boot — its console lines included —
when the boot's program both asked to wait and ended non-zero, and owes the boot again up to
`MAX_GUEST_PROGRAM_WAIT`; a console is a buffer a guest writes as it runs, so what a program
already wrote arguably belongs on it whatever status the program ends with.
Traces: ec2.imds-token-put-carrying-x-forwarded-for-rejected-while-the-plain-put-is-served.

## Evidence
Cause 1 - expected one Regional DNS name among the endpoint's `DnsEntries` and the A records of
its ENIs; actual `[{'DnsName': '127.0.0.1', 'HostedZoneId': 'Z00000000000B2'}, {'DnsName':
'127.0.0.1', ...}, {'DnsName': '127.0.0.1', ...}]`, and `{'rcode': 2, 'answers': []}` for the
name AWS publishes, with the two sibling DNS checks timing out after 60s.
Cause 2 - expected the nonce line in `GetConsoleOutput`; actual "the guest's IMDS probe line for
nonce '<nonce>' never reached the instance's console output within 30s".

## Steps to Reproduce
Cause 1: create an interface VPC endpoint with private DNS, read its `DnsEntries`, then query
the VPC resolver for the endpoint's Regional DNS name and for a launched instance's public DNS
name from inside and outside the VPC.
Cause 2: `RunInstances` with user data that PUTs `/latest/api/token` with and without
`X-Forwarded-For` and echoes a nonce-tagged line; poll `GetConsoleOutput` for that line.
