Issue-Source: trace-sweep-divergence
Issue-Trace: route53resolver-outbound-endpoint-create-read-delete
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53resolver-outbound-endpoint-create-read-delete route53resolver-outbound-endpoint-ip-address-add-remove-and-rename route53resolver-inbound-endpoint-ip-association-refusals route53resolver-inbound-endpoint-protocol-and-type-update-refusals
Issue-Shape-Id: com.amazonaws.route53resolver#Route53Resolver
Issue-Key: route53resolver|CreateResolverEndpoint|2xx->2xx|$.ResolverEndpoint.Ipv6InternetAccessEnabled
Issue-Key: route53resolver|CreateResolverEndpoint|2xx->2xx|$.ResolverEndpoint.ResolverEndpointType
Issue-Key: route53resolver|CreateResolverEndpoint|2xx->2xx|$.ResolverEndpoint.RniEnhancedMetricsEnabled
Issue-Key: route53resolver|CreateResolverEndpoint|2xx->2xx|$.ResolverEndpoint.StatusMessage
Issue-Key: route53resolver|CreateResolverEndpoint|2xx->2xx|$.ResolverEndpoint.TargetNameServerMetricsEnabled
Issue-Key: route53resolver|DeleteResolverEndpoint|2xx->2xx|$.ResolverEndpoint.Ipv6InternetAccessEnabled
Issue-Key: route53resolver|DeleteResolverEndpoint|2xx->2xx|$.ResolverEndpoint.ResolverEndpointType
Issue-Key: route53resolver|DeleteResolverEndpoint|2xx->2xx|$.ResolverEndpoint.RniEnhancedMetricsEnabled
Issue-Key: route53resolver|DeleteResolverEndpoint|2xx->2xx|$.ResolverEndpoint.StatusMessage
Issue-Key: route53resolver|DeleteResolverEndpoint|2xx->2xx|$.ResolverEndpoint.TargetNameServerMetricsEnabled
Issue-Key: route53resolver|AssociateResolverEndpointIpAddress|2xx->2xx|$.ResolverEndpoint.Ipv6InternetAccessEnabled
Issue-Key: route53resolver|AssociateResolverEndpointIpAddress|2xx->2xx|$.ResolverEndpoint.RniEnhancedMetricsEnabled
Issue-Key: route53resolver|AssociateResolverEndpointIpAddress|2xx->2xx|$.ResolverEndpoint.StatusMessage
Issue-Key: route53resolver|AssociateResolverEndpointIpAddress|2xx->2xx|$.ResolverEndpoint.TargetNameServerMetricsEnabled
Issue-Key: route53resolver|AssociateResolverEndpointIpAddress|2xx->2xx|$.ResolverEndpoint.Dns64Enabled
Issue-Key: route53resolver|AssociateResolverEndpointIpAddress|2xx->2xx|$.ResolverEndpoint.IpAddressCount
Issue-Key: route53resolver|AssociateResolverEndpointIpAddress|2xx->2xx|$.ResolverEndpoint.ResolverEndpointType
Issue-Key: route53resolver|UpdateResolverEndpoint|2xx->2xx|$.ResolverEndpoint.Dns64Enabled
Issue-Key: route53resolver|UpdateResolverEndpoint|2xx->2xx|$.ResolverEndpoint.ResolverEndpointType
Issue-Key: route53resolver|UpdateResolverEndpoint|2xx->2xx|$.ResolverEndpoint.RniEnhancedMetricsEnabled
Issue-Key: route53resolver|UpdateResolverEndpoint|2xx->2xx|$.ResolverEndpoint.StatusMessage
Issue-Key: route53resolver|UpdateResolverEndpoint|2xx->2xx|$.ResolverEndpoint.Ipv6InternetAccessEnabled
Issue-Key: route53resolver|UpdateResolverEndpoint|2xx->2xx|$.ResolverEndpoint.Status
Issue-Key: route53resolver|UpdateResolverEndpoint|2xx->2xx|$.ResolverEndpoint.TargetNameServerMetricsEnabled
Issue-Key: route53resolver|GetResolverEndpoint|2xx->2xx|$.ResolverEndpoint.Dns64Enabled
Issue-Key: route53resolver|GetResolverEndpoint|2xx->2xx|$.ResolverEndpoint.Protocols[*]
Issue-Key: route53resolver|GetResolverEndpoint|2xx->2xx|$.ResolverEndpoint.ResolverEndpointType
Issue-Key: route53resolver|GetResolverEndpoint|2xx->2xx|$.ResolverEndpoint.RniEnhancedMetricsEnabled
Issue-Key: route53resolver|GetResolverEndpoint|2xx->2xx|$.ResolverEndpoint.Status
Issue-Key: route53resolver|GetResolverEndpoint|2xx->2xx|$.ResolverEndpoint.StatusMessage
Issue-Key: route53resolver|DisassociateResolverEndpointIpAddress|2xx->2xx|$.ResolverEndpoint.IpAddressCount
Issue-Key: route53resolver|DisassociateResolverEndpointIpAddress|2xx->2xx|$.ResolverEndpoint.Ipv6InternetAccessEnabled
Issue-Key: route53resolver|DisassociateResolverEndpointIpAddress|2xx->2xx|$.ResolverEndpoint.RniEnhancedMetricsEnabled
Issue-Key: route53resolver|DisassociateResolverEndpointIpAddress|2xx->2xx|$.ResolverEndpoint.StatusMessage
Issue-Key: route53resolver|DisassociateResolverEndpointIpAddress|2xx->2xx|$.ResolverEndpoint.TargetNameServerMetricsEnabled
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: 8c49cb5ed2a6d75ccd59c114048a32448fe32d3c

# route53resolver ResolverEndpoint responses omit modeled fields and report stale status and IpAddressCount

> _Note: this issue was identified against the code base at commit `8c49cb5ed2a6d75ccd59c114048a32448fe32d3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResolverEndpoint

## Description
Nine distinct wire divergences in the route53resolver emulator, all on the ResolverEndpoint structure every endpoint operation returns. They share one fault family — the serializer omits several modeled ResolverEndpoint members entirely, and the endpoint's lifecycle state (Status/StatusMessage/IpAddressCount) is not maintained the way AWS maintains it. Each cause below must be closed before this issue is submitted.

=== Cause 1 of 9: CreateResolverEndpoint omits ResolverEndpointType, StatusMessage, RniEnhancedMetricsEnabled, Ipv6InternetAccessEnabled and TargetNameServerMetricsEnabled ===
AWS: Smithy (services/service-com-amazonaws-route53resolver-route53resolver/smithy-model/com-amazonaws-route53resolver-route53resolver.json) defines ResolverEndpoint with members ResolverEndpointType (enum ResolverEndpointType: IPV6|IPV4|DUALSTACK), StatusMessage (@length 0-255, 'A detailed description of the status of the Resolver endpoint'), RniEnhancedMetricsEnabled (boolean), TargetNameServerMetricsEnabled (boolean) and Ipv6InternetAccessEnabled (boolean); CreateResolverEndpoint returns that shape. Recorded behavior: AWS populates all of them on every create — ResolverEndpointType defaults to IPV4 when the request does not ask for DUALSTACK/IPV6, the three boolean feature flags default to false (they are emitted, not omitted), and StatusMessage carries the human-readable lifecycle sentence for the current Status.
Emulator: CreateResolverEndpoint answers 200 but $.ResolverEndpoint.ResolverEndpointType, $.ResolverEndpoint.StatusMessage, $.ResolverEndpoint.RniEnhancedMetricsEnabled, $.ResolverEndpoint.Ipv6InternetAccessEnabled and $.ResolverEndpoint.TargetNameServerMetricsEnabled are all absent (replay: 'missing (expected False, got None)' / 'missing (expected IPV4, got None)').
Why: a client that reads endpoint.ResolverEndpointType to decide whether an endpoint can take IPv6 addresses, or reads a boolean feature flag, gets None/KeyError instead of a value; in typed SDKs an absent boolean is indistinguishable from 'feature unknown', and code that round-trips a created endpoint into an update request drops the type.
Fix: the ResolverEndpoint serializer (shared by all endpoint operations) plus the endpoint record in the route53resolver crate's state — the record must carry a resolved endpoint type and the three feature booleans with their false defaults, and the serializer must emit them.
Traces: route53resolver-outbound-endpoint-create-read-delete#task#5.

=== Cause 2 of 9: DeleteResolverEndpoint's returned ResolverEndpoint omits the same five members ===
AWS: DeleteResolverEndpoint returns the ResolverEndpoint it is deleting, with Status DELETING and the same fully populated member set as Cause 1 (ResolverEndpointType, StatusMessage, RniEnhancedMetricsEnabled, Ipv6InternetAccessEnabled, TargetNameServerMetricsEnabled all present; the booleans false by default).
Emulator: the delete answers 200 but those five members are absent from $.ResolverEndpoint.
Why: the delete response is the last observation a caller has of the endpoint; tooling that logs or asserts the final state of a torn-down endpoint sees a different shape from the create it is comparing against.
Fix: same serializer/state as Cause 1, on the DeleteResolverEndpoint handler's response path.
Traces: route53resolver-outbound-endpoint-create-read-delete#task#8.

=== Cause 3 of 9: CreateResolverEndpoint on an outbound endpoint omits StatusMessage and the three feature booleans ===
AWS: as Cause 1 — Ipv6InternetAccessEnabled, RniEnhancedMetricsEnabled and TargetNameServerMetricsEnabled are emitted false, StatusMessage carries the lifecycle sentence.
Emulator: absent on this create too, confirming the omission is in the shared serializer rather than one handler.
Why: see Cause 1.
Fix: see Cause 1.
Traces: route53resolver-outbound-endpoint-ip-address-add-remove-and-rename#setup#4.

=== Cause 4 of 9: AssociateResolverEndpointIpAddress omits StatusMessage ('Updating the Resolver Endpoint') and the feature booleans ===
AWS: AssociateResolverEndpointIpAddress returns ResolverEndpoint; while the association is in flight AWS reports Status UPDATING together with StatusMessage whose fixed text is 'Updating the Resolver Endpoint', and emits Ipv6InternetAccessEnabled/RniEnhancedMetricsEnabled/TargetNameServerMetricsEnabled (false by default).
Emulator: answers 200 with $.ResolverEndpoint.StatusMessage, $.ResolverEndpoint.Ipv6InternetAccessEnabled, $.ResolverEndpoint.RniEnhancedMetricsEnabled and $.ResolverEndpoint.TargetNameServerMetricsEnabled all missing.
Why: StatusMessage is the only prose AWS gives for an in-flight endpoint mutation; pollers and console-like UIs that surface it show nothing, and the booleans are missing as in Cause 1.
Fix: the AssociateResolverEndpointIpAddress handler must set the endpoint's StatusMessage when it moves the endpoint to UPDATING, and the shared serializer must emit it and the booleans.
Traces: route53resolver-outbound-endpoint-ip-address-add-remove-and-rename#task#7.

=== Cause 5 of 9: AssociateResolverEndpointIpAddress on an inbound endpoint omits Dns64Enabled, ResolverEndpointType, RniEnhancedMetricsEnabled and StatusMessage, and over-counts IpAddressCount ===
AWS: ResolverEndpoint.Dns64Enabled (boolean, inbound endpoints) is emitted false by default alongside ResolverEndpointType (IPV4 for an IPv4-only inbound endpoint), RniEnhancedMetricsEnabled (false) and StatusMessage ('Updating the Resolver Endpoint'). IpAddressCount is 'the number of IP addresses that the Resolver endpoint can use for DNS queries' — it counts only the addresses AWS actually accepted.
Emulator: those four members are missing, and $.ResolverEndpoint.IpAddressCount reports one more address than AWS does (replay: expected 3, got 4) because the emulator counted an association AWS refused (see the sibling issue filed for the missing out-of-CIDR refusal on this same fixture).
Why: IpAddressCount is how a client checks that an endpoint still satisfies the two-address minimum and has not hit its address limit; an inflated count makes a caller believe capacity exists that does not, and the missing Dns64Enabled/ResolverEndpointType hide the endpoint's addressing configuration.
Fix: the AssociateResolverEndpointIpAddress handler's state update (count only attached addresses, set StatusMessage) and the shared ResolverEndpoint serializer.
Traces: route53resolver-inbound-endpoint-ip-association-refusals#task#11.

=== Cause 6 of 9: UpdateResolverEndpoint's response omits Dns64Enabled, RniEnhancedMetricsEnabled and StatusMessage and reports ResolverEndpointType unchanged-but-wrong ===
AWS: UpdateResolverEndpoint returns ResolverEndpoint with the same fully populated member set; an endpoint created as IPv4 that was never legally migrated still reports ResolverEndpointType IPV4, and StatusMessage carries the lifecycle sentence for the current Status.
Emulator: answers 200 with $.ResolverEndpoint.Dns64Enabled, $.ResolverEndpoint.RniEnhancedMetricsEnabled and $.ResolverEndpoint.StatusMessage missing and $.ResolverEndpoint.ResolverEndpointType reported as DUALSTACK where AWS reports IPV4 (the endpoint type was mutated by an update AWS refuses — see the sibling refusal issue — and the stale value is then echoed by every later read).
Why: a caller reading back the endpoint it just updated sees an addressing mode the service never granted, and no StatusMessage.
Fix: the UpdateResolverEndpoint handler's response construction and the shared serializer; the endpoint type must only change through a transition the service accepts.
Traces: route53resolver-inbound-endpoint-protocol-and-type-update-refusals#task#11.

=== Cause 7 of 9: UpdateResolverEndpoint leaves Status stuck at UPDATING instead of settling to OPERATIONAL, and omits StatusMessage and the booleans ===
AWS: after an endpoint mutation completes, ResolverEndpoint.Status is OPERATIONAL and StatusMessage is the fixed sentence 'This Resolver Endpoint is operational.'; Ipv6InternetAccessEnabled, RniEnhancedMetricsEnabled and TargetNameServerMetricsEnabled are emitted false by default. The Status enum is documented so that UPDATING means Resolver 'is associating or disassociating one or more network interfaces with this endpoint' — a transient state.
Emulator: answers 200 with $.ResolverEndpoint.Status = 'UPDATING' where AWS reports 'OPERATIONAL', $.ResolverEndpoint.StatusMessage missing, and the three booleans missing.
Why: every waiter and provisioning loop (CloudFormation-style resource managers, SDK waiters, retry-until-ready scripts) blocks on Status reaching OPERATIONAL; an endpoint that never leaves UPDATING hangs those clients until they time out.
Fix: the endpoint lifecycle in the route53resolver crate's state — a completed endpoint mutation must settle Status back to OPERATIONAL with the operational StatusMessage; plus the shared serializer for the booleans.
Traces: route53resolver-outbound-endpoint-ip-address-add-remove-and-rename#task#13.

=== Cause 8 of 9: GetResolverEndpoint reports a stale UPDATING status and omits Dns64Enabled, RniEnhancedMetricsEnabled and StatusMessage ===
AWS: GetResolverEndpoint returns the settled endpoint: Status OPERATIONAL with StatusMessage 'This Resolver Endpoint is operational.', Dns64Enabled and RniEnhancedMetricsEnabled emitted false, ResolverEndpointType IPV4 for an endpoint that was never migrated, and Protocols exactly as the service accepted them (Do53 for an unmigrated inbound endpoint).
Emulator: answers 200 with Status 'UPDATING', StatusMessage/Dns64Enabled/RniEnhancedMetricsEnabled missing, ResolverEndpointType 'DUALSTACK' and Protocols ['DoH-FIPS','DoH'] instead of ['Do53'] — the read-back surfaces mutations AWS refuses (filed separately) and never settles the status.
Why: GetResolverEndpoint is the canonical read a client polls; a permanently-UPDATING endpoint with no StatusMessage and the wrong protocol/type set misreports the endpoint's entire configuration.
Fix: the GetResolverEndpoint read path reads the endpoint record, so the fix is in the endpoint lifecycle/state and the shared serializer (as Causes 6 and 7).
Traces: route53resolver-inbound-endpoint-protocol-and-type-update-refusals#task#10.

=== Cause 9 of 9: DisassociateResolverEndpointIpAddress decrements IpAddressCount immediately and omits StatusMessage and the booleans ===
AWS: a disassociation is asynchronous — the response reports Status UPDATING with StatusMessage 'Updating the Resolver Endpoint' and IpAddressCount STILL counting the address being removed (the count drops only once the network interface is detached). Ipv6InternetAccessEnabled, RniEnhancedMetricsEnabled and TargetNameServerMetricsEnabled are emitted false.
Emulator: answers 200 with $.ResolverEndpoint.IpAddressCount already reduced (replay: expected 3, got 2) and StatusMessage plus the three booleans missing.
Why: a client that disassociates and immediately re-reads the count sees capacity change before the service has committed it, so logic that enforces the two-address minimum or that waits for the count to drop as its completion signal reaches the wrong conclusion.
Fix: the DisassociateResolverEndpointIpAddress handler's state transition (mark the address detaching and keep it counted until the detach settles, set StatusMessage) and the shared serializer.
Traces: route53resolver-outbound-endpoint-ip-address-add-remove-and-rename#task#10.

## Evidence
Trace set simparity-wire-aws-v1, 35 fixtures replayed, 315/350 steps passed; all nine clusters below are [mismatch] verdicts with no stub_path and no owning issue.

Cause 1 — route53resolver-outbound-endpoint-create-read-delete#task#5 (CreateResolverEndpoint, 200->200): $.ResolverEndpoint.Ipv6InternetAccessEnabled missing (expected False), $.ResolverEndpoint.ResolverEndpointType missing (expected 'IPV4'), $.ResolverEndpoint.RniEnhancedMetricsEnabled missing (expected False), $.ResolverEndpoint.StatusMessage missing, $.ResolverEndpoint.TargetNameServerMetricsEnabled missing (expected False).
Cause 2 — route53resolver-outbound-endpoint-create-read-delete#task#8 (DeleteResolverEndpoint, 200->200): same five members missing.
Cause 3 — route53resolver-outbound-endpoint-ip-address-add-remove-and-rename#setup#4 (CreateResolverEndpoint, 200->200): Ipv6InternetAccessEnabled, RniEnhancedMetricsEnabled, StatusMessage, TargetNameServerMetricsEnabled missing.
Cause 4 — route53resolver-outbound-endpoint-ip-address-add-remove-and-rename#task#7 (AssociateResolverEndpointIpAddress, 200->200): StatusMessage missing (expected the fixed text 'Updating the Resolver Endpoint'), plus Ipv6InternetAccessEnabled/RniEnhancedMetricsEnabled/TargetNameServerMetricsEnabled missing (expected False).
Cause 5 — route53resolver-inbound-endpoint-ip-association-refusals#task#11 (AssociateResolverEndpointIpAddress, 200->200): Dns64Enabled missing (expected False), ResolverEndpointType missing (expected 'IPV4'), RniEnhancedMetricsEnabled missing (expected False), StatusMessage missing (expected 'Updating the Resolver Endpoint'), IpAddressCount value_mismatch expected 3 got 4.
Cause 6 — route53resolver-inbound-endpoint-protocol-and-type-update-refusals#task#11 (UpdateResolverEndpoint, 200->200): Dns64Enabled missing, RniEnhancedMetricsEnabled missing, StatusMessage missing, ResolverEndpointType value_mismatch expected 'IPV4' got 'DUALSTACK'.
Cause 7 — route53resolver-outbound-endpoint-ip-address-add-remove-and-rename#task#13 (UpdateResolverEndpoint, 200->200): Status value_mismatch expected 'OPERATIONAL' got 'UPDATING'; StatusMessage missing (expected 'This Resolver Endpoint is operational.'); Ipv6InternetAccessEnabled/RniEnhancedMetricsEnabled/TargetNameServerMetricsEnabled missing.
Cause 8 — route53resolver-inbound-endpoint-protocol-and-type-update-refusals#task#10 (GetResolverEndpoint, 200->200): Status expected 'OPERATIONAL' got 'UPDATING'; StatusMessage missing (expected 'This Resolver Endpoint is operational.'); Dns64Enabled and RniEnhancedMetricsEnabled missing; ResolverEndpointType expected 'IPV4' got 'DUALSTACK'; Protocols[0] expected 'Do53' got 'DoH-FIPS' and Protocols[1] extra 'DoH'.
Cause 9 — route53resolver-outbound-endpoint-ip-address-add-remove-and-rename#task#10 (DisassociateResolverEndpointIpAddress, 200->200): IpAddressCount value_mismatch expected 3 got 2; StatusMessage missing (expected 'Updating the Resolver Endpoint'); Ipv6InternetAccessEnabled/RniEnhancedMetricsEnabled/TargetNameServerMetricsEnabled missing.

Model evidence (smithy_query query='shape' shape='ResolverEndpoint' on services/service-com-amazonaws-route53resolver-route53resolver/smithy-model/com-amazonaws-route53resolver-route53resolver.json): ResolverEndpoint declares StatusMessage (@length 0-255), ResolverEndpointType (enum IPV6|IPV4|DUALSTACK), RniEnhancedMetricsEnabled, TargetNameServerMetricsEnabled, Dns64Enabled and Ipv6InternetAccessEnabled (all boolean), Status (enum including CREATING/OPERATIONAL/UPDATING) and IpAddressCount (integer, 'the number of IP addresses that the Resolver endpoint can use for DNS queries'). The three recorded StatusMessage strings ('Updating the Resolver Endpoint', 'This Resolver Endpoint is operational.') are fixed text with no variable part. Generated ids, timestamps and hosts in the recordings are per-run values and are NOT part of any requirement here.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it, then replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Or reproduce by hand against the emulator with a botocore route53resolver client, after creating a VPC, a subnet and a security group:
   a. create_resolver_endpoint(CreatorRequestId=<uuid>, Direction='OUTBOUND', SecurityGroupIds=[<sg>], IpAddresses=[{'SubnetId':<subnet>,'Ip':<ip1>},{'SubnetId':<subnet>,'Ip':<ip2>}]) and inspect ResolverEndpoint — ResolverEndpointType, StatusMessage, RniEnhancedMetricsEnabled, Ipv6InternetAccessEnabled and TargetNameServerMetricsEnabled are absent (Causes 1 and 3).
   b. delete_resolver_endpoint(ResolverEndpointId=<id>) and inspect ResolverEndpoint — same members absent (Cause 2).
   c. associate_resolver_endpoint_ip_address(ResolverEndpointId=<id>, IpAddress={'SubnetId':<subnet>,'Ip':<ip3>}) — no StatusMessage, no feature booleans; on an inbound endpoint Dns64Enabled/ResolverEndpointType are also absent and IpAddressCount is one too high (Causes 4 and 5).
   d. update_resolver_endpoint(ResolverEndpointId=<id>, Name=<new name>) then get_resolver_endpoint(ResolverEndpointId=<id>) — Status stays 'UPDATING' and never settles to 'OPERATIONAL' with StatusMessage 'This Resolver Endpoint is operational.' (Causes 6, 7, 8).
   e. disassociate_resolver_endpoint_ip_address(ResolverEndpointId=<id>, IpAddress={'IpId':<ipId>}) — IpAddressCount drops immediately instead of remaining at its pre-detach value with Status UPDATING / StatusMessage 'Updating the Resolver Endpoint' (Cause 9).
3. Re-replay these fixture steps to confirm the fix: route53resolver-outbound-endpoint-create-read-delete#task#5 and #task#8; route53resolver-outbound-endpoint-ip-address-add-remove-and-rename#setup#4, #task#7, #task#10 and #task#13; route53resolver-inbound-endpoint-ip-association-refusals#task#11; route53resolver-inbound-endpoint-protocol-and-type-update-refusals#task#10 and #task#11.
