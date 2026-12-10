Issue-Source: trace-sweep-divergence
Issue-Trace: route53resolver-inbound-endpoint-ip-association-refusals
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53resolver-inbound-endpoint-ip-association-refusals route53resolver-outbound-endpoint-create-read-delete route53resolver-outbound-endpoint-ip-address-add-remove-and-rename
Issue-Shape-Id: com.amazonaws.route53resolver#Route53Resolver
Issue-Key: route53resolver|GetResolverEndpoint|2xx->2xx|$.ResolverEndpoint.IpAddressCount
Issue-Key: route53resolver|GetResolverEndpoint|2xx->2xx|$.ResolverEndpoint.Ipv6InternetAccessEnabled
Issue-Key: route53resolver|GetResolverEndpoint|2xx->2xx|$.ResolverEndpoint.TargetNameServerMetricsEnabled
Issue-Related: 20261210T031544Z-route53resolver-resolverendpoint-responses-omit-modeled-fields-and-report.md
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: 9e47c0554abb2cc41292b174d910eb4dfd26121b

# route53resolver GetResolverEndpoint read-back omits modeled ResolverEndpoint members and over-counts IpAddressCount

> _Note: this issue was identified against the code base at commit `9e47c0554abb2cc41292b174d910eb4dfd26121b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResolverEndpoint

## Description
Three distinct wire divergences in the route53resolver emulator, all on the ResolverEndpoint structure returned by the GetResolverEndpoint READ path. They share one fault family: the emulator's ResolverEndpoint representation does not carry the endpoint's feature-flag booleans, its resolved IP-address type or its lifecycle StatusMessage, and the address count it reports is derived from addresses the service never accepted. Each of the three causes below must be closed before this issue is submitted.

Related but NOT covering this: the open issue 20261210T031544Z-route53resolver-resolverendpoint-responses-omit-modeled-fields-and-report.md covers the same family for Create/Delete/Update/Associate/Disassociate and for GetResolverEndpoint's Dns64Enabled/ResolverEndpointType/RniEnhancedMetricsEnabled/Status/StatusMessage/Protocols keys. It does NOT carry the GetResolverEndpoint keys in the three clusters below (Ipv6InternetAccessEnabled, TargetNameServerMetricsEnabled, IpAddressCount on the Get path), which the replay reports as unowned, so they are filed here.

=== Cause 1 of 3: GetResolverEndpoint on an inbound endpoint omits Dns64Enabled, ResolverEndpointType, RniEnhancedMetricsEnabled and StatusMessage, and reports one IP address too many ===
AWS: Smithy (services/service-com-amazonaws-route53resolver-route53resolver/smithy-model/com-amazonaws-route53resolver-route53resolver.json; smithy_query query='operation' operation='GetResolverEndpoint' and query='shape' shape='ResolverEndpoint') models GetResolverEndpointResponse.ResolverEndpoint as the ResolverEndpoint structure, whose members include Dns64Enabled (boolean, 'Indicates whether DNS64 is enabled for the inbound Resolver endpoint'), RniEnhancedMetricsEnabled (boolean), ResolverEndpointType (enum ResolverEndpointType), StatusMessage (target StatusMessage, @length 0-255, 'A detailed description of the status of the Resolver endpoint') and IpAddressCount (integer, 'The number of IP addresses that the Resolver endpoint can use for DNS queries'). Recorded behavior: AWS emits all of these on a read of a healthy inbound IPv4 endpoint — the feature booleans are emitted as false rather than omitted, ResolverEndpointType resolves to IPV4 when no dual-stack/IPv6 migration was granted, StatusMessage carries the fixed sentence 'This Resolver Endpoint is operational.' (no variable part), and IpAddressCount counts only the addresses the service actually attached.
Emulator: answers 200 but $.ResolverEndpoint.Dns64Enabled, $.ResolverEndpoint.ResolverEndpointType, $.ResolverEndpoint.RniEnhancedMetricsEnabled and $.ResolverEndpoint.StatusMessage are absent ('missing (expected False, got None)' / "missing (expected 'IPV4', got None)" / "missing (expected 'This Resolver Endpoint is operational.', got None)"), and $.ResolverEndpoint.IpAddressCount reports 4 where AWS reports 3 — the emulator counted an association AWS refuses (the refusal itself is the sibling issue's; the count it leaks into the read path is this one's).
Why: a client reads IpAddressCount to check that an endpoint still satisfies the two-address minimum and has not exhausted its address limit; an inflated count makes a caller believe capacity exists that the service never granted. The absent booleans are indistinguishable from 'feature unknown' in a typed SDK, the absent ResolverEndpointType hides whether the endpoint can take IPv6 addresses at all, and the absent StatusMessage removes the only prose the API gives for the endpoint's lifecycle state.
Fix: the route53resolver GetResolverEndpoint read path and the shared ResolverEndpoint serializer must emit the modeled booleans with their false defaults, the resolved endpoint type and the lifecycle StatusMessage; the endpoint record in the crate's state must count only attached addresses so the read does not report capacity the service refused.
Traces: route53resolver-inbound-endpoint-ip-association-refusals#task#12.

=== Cause 2 of 3: GetResolverEndpoint on an outbound endpoint omits Ipv6InternetAccessEnabled, TargetNameServerMetricsEnabled, ResolverEndpointType, RniEnhancedMetricsEnabled and StatusMessage ===
AWS: Smithy ResolverEndpoint additionally declares Ipv6InternetAccessEnabled (boolean, 'Indicates whether IPv6 internet access is enabled for the outbound Resolver endpoint') and TargetNameServerMetricsEnabled (boolean, 'Indicates whether target name server metrics are enabled for the outbound Resolver endpoint'). Recorded behavior: a read of a freshly created outbound endpoint emits both as false, RniEnhancedMetricsEnabled as false, ResolverEndpointType as IPV4, and StatusMessage as the fixed sentence 'This Resolver Endpoint is operational.'
Emulator: answers 200 with $.ResolverEndpoint.Ipv6InternetAccessEnabled, $.ResolverEndpoint.TargetNameServerMetricsEnabled, $.ResolverEndpoint.RniEnhancedMetricsEnabled, $.ResolverEndpoint.ResolverEndpointType and $.ResolverEndpoint.StatusMessage all absent.
Why: the read-back after a create is the canonical confirmation step; a client that creates an endpoint and then reads it to record its configuration (outbound IPv6 egress, target-name-server metrics, address type) gets nothing where AWS gives an explicit value, and code that round-trips a read endpoint into an update request drops the endpoint type.
Fix: same component as Cause 1 — the shared ResolverEndpoint serializer plus the endpoint record that must hold the outbound feature flags with their false defaults.
Traces: route53resolver-outbound-endpoint-create-read-delete#task#6.

=== Cause 3 of 3: GetResolverEndpoint omits Ipv6InternetAccessEnabled, TargetNameServerMetricsEnabled, RniEnhancedMetricsEnabled and the operational StatusMessage across the endpoint's whole address-mutation lifecycle ===
AWS: the same ResolverEndpoint members are emitted on every read, including the reads taken between address associations, disassociations and renames; once a mutation has settled, Status is OPERATIONAL and StatusMessage is the fixed sentence 'This Resolver Endpoint is operational.'
Emulator: three separate reads in this fixture (the cluster's affected steps) all answer 200 with $.ResolverEndpoint.Ipv6InternetAccessEnabled, $.ResolverEndpoint.TargetNameServerMetricsEnabled, $.ResolverEndpoint.RniEnhancedMetricsEnabled and $.ResolverEndpoint.StatusMessage missing — confirming the omission is in the shared read/serialize path and not specific to one point in the endpoint's life.
Why: a provisioning loop that polls GetResolverEndpoint and keys on StatusMessage for progress prose, or that asserts the feature flags are unchanged across a mutation, sees a shape that differs from AWS's on every poll.
Fix: same component as Causes 1 and 2 — the shared ResolverEndpoint serializer and the endpoint state record, applied to the GetResolverEndpoint handler's response path.
Traces: route53resolver-outbound-endpoint-ip-address-add-remove-and-rename#task#8 (cluster also covers #task#11 and #task#14).

## Evidence
Trace set simparity-wire-aws-v1 replayed against the emulator built from this checkout: 35 fixtures, 350 steps, 316 passed, score 90.3%, emulator_up=true, bootstrap_signal=false. All three clusters below are [mismatch] verdicts with stub_path empty and owned_by empty (no owning issue).

Cause 1 — route53resolver-inbound-endpoint-ip-association-refusals#task#12, GetResolverEndpoint, expected 200 / actual 200:
  $.ResolverEndpoint.Dns64Enabled: missing (expected False, got None)
  $.ResolverEndpoint.IpAddressCount: value_mismatch (expected 3, got 4)
  $.ResolverEndpoint.ResolverEndpointType: missing (expected 'IPV4', got None)
  $.ResolverEndpoint.RniEnhancedMetricsEnabled: missing (expected False, got None)
  $.ResolverEndpoint.StatusMessage: missing (expected 'This Resolver Endpoint is operational.', got None)

Cause 2 — route53resolver-outbound-endpoint-create-read-delete#task#6, GetResolverEndpoint, expected 200 / actual 200:
  $.ResolverEndpoint.Ipv6InternetAccessEnabled: missing (expected False, got None)
  $.ResolverEndpoint.ResolverEndpointType: missing (expected 'IPV4', got None)
  $.ResolverEndpoint.RniEnhancedMetricsEnabled: missing (expected False, got None)
  $.ResolverEndpoint.StatusMessage: missing (expected 'This Resolver Endpoint is operational.', got None)
  $.ResolverEndpoint.TargetNameServerMetricsEnabled: missing (expected False, got None)

Cause 3 — route53resolver-outbound-endpoint-ip-address-add-remove-and-rename#task#8, GetResolverEndpoint, expected 200 / actual 200 (cluster affected_count=3: #task#8, #task#11, #task#14):
  $.ResolverEndpoint.Ipv6InternetAccessEnabled: missing (expected False, got None)
  $.ResolverEndpoint.RniEnhancedMetricsEnabled: missing (expected False, got None)
  $.ResolverEndpoint.StatusMessage: missing (expected 'This Resolver Endpoint is operational.', got None)
  $.ResolverEndpoint.TargetNameServerMetricsEnabled: missing (expected False, got None)

Model evidence (smithy_query on services/service-com-amazonaws-route53resolver-route53resolver/smithy-model/com-amazonaws-route53resolver-route53resolver.json): GetResolverEndpoint input ResolverEndpointId (required, @length 1-64), output member ResolverEndpoint -> ResolverEndpoint; errors AccessDeniedException, InternalServiceErrorException, InvalidParameterException, ResourceNotFoundException, ThrottlingException. ResolverEndpoint declares StatusMessage (@length 0-255), ResolverEndpointType (enum), Dns64Enabled / Ipv6InternetAccessEnabled / RniEnhancedMetricsEnabled / TargetNameServerMetricsEnabled (boolean), Status (enum CREATING|OPERATIONAL|UPDATING|AUTO_RECOVERING|ACTION_NEEDED|...) and IpAddressCount (integer, 'The number of IP addresses that the Resolver endpoint can use for DNS queries').

Requirement vs per-run value: the status code (200), the member set, the false boolean defaults, the IPV4 type resolution and the fixed StatusMessage text 'This Resolver Endpoint is operational.' are requirements; the IpAddressCount requirement is 'count only the addresses the service attached' (the recorded 3 is this fixture's instance of it). The endpoint ids, IpIds (rni-...), ARNs, IP addresses, subnet ids, CreationTime/ModificationTime values and host/port in the recordings are per-run values and are NOT requirements.

## Steps to Reproduce
1. git_clone, boot the emulator built from the checkout, then replay trace set simparity-wire-aws-v1 (replay_wire_corpus). The three GetResolverEndpoint clusters above come back as mismatches.
2. By hand with a botocore route53resolver client against the emulator:
   a. Create a VPC, a subnet and a security group, then create_resolver_endpoint(CreatorRequestId=<uuid>, Direction='OUTBOUND', SecurityGroupIds=[<sg>], IpAddresses=[{'SubnetId':<subnet>,'Ip':<ip1>},{'SubnetId':<subnet>,'Ip':<ip2>}]).
   b. get_resolver_endpoint(ResolverEndpointId=<id>) and inspect ResolverEndpoint: Ipv6InternetAccessEnabled, TargetNameServerMetricsEnabled, RniEnhancedMetricsEnabled, ResolverEndpointType and StatusMessage are absent where AWS returns False/False/False/'IPV4'/'This Resolver Endpoint is operational.' (Cause 2).
   c. associate_resolver_endpoint_ip_address / disassociate_resolver_endpoint_ip_address / update_resolver_endpoint(Name=...) on that endpoint, calling get_resolver_endpoint after each: the same members stay absent at every point in the lifecycle (Cause 3).
   d. Create an INBOUND IPv4 endpoint with two addresses, then associate_resolver_endpoint_ip_address with an IP outside the subnet CIDR (which AWS refuses), then get_resolver_endpoint: IpAddressCount reads 4 instead of 3, and Dns64Enabled, ResolverEndpointType, RniEnhancedMetricsEnabled and StatusMessage are absent (Cause 1).
3. Re-replay these fixture steps to confirm the fix: route53resolver-inbound-endpoint-ip-association-refusals#task#12; route53resolver-outbound-endpoint-create-read-delete#task#6; route53resolver-outbound-endpoint-ip-address-add-remove-and-rename#task#8, #task#11 and #task#14.
