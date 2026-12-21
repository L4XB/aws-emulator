Issue-Source: trace-sweep-divergence
Issue-Trace: networkmanager-customer-gateway-association-lifecycle
Issue-Step: setup#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: networkmanager-customer-gateway-association-lifecycle
Issue-Shape-Id: com.amazonaws.networkmanager#NetworkManager
Issue-Key: networkmanager|GetNetworkResources|2xx->2xx|$
Issue-Key: networkmanager|GetNetworkResources|2xx->2xx|$.NetworkResources[*]
Issue-Key: networkmanager|GetNetworkResources|2xx->2xx|$.NetworkResources[*].ResourceType
Issue-Finder-Service: com.amazonaws.networkmanager#NetworkManager
Issue-Trace-Services: com.amazonaws.networkmanager#NetworkManager
Issue-Commit: e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7

# networkmanager GetNetworkResources never discovers a registered gateway's customer gateways, so the inventory poll never converges

> _Note: this issue was identified against the code base at commit `e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetNetworkResources

## Description
One net-new root cause from the wire replay.

Cause 1 of 1: GetNetworkResources reports no customer-gateway resources for a global network whose transit gateway is registered, so the setup poll of the customer-gateway lifecycle never converges.
AWS: Smithy: GetNetworkResources (GET /global-networks/{GlobalNetworkId}/network-resources) takes the httpQuery filters registeredGatewayArn, awsRegion, accountId, resourceType and resourceArn, and returns NetworkResources of NetworkResource (ResourceArn, ResourceId, ResourceType, ...); ResourceType's own documentation enumerates the Amazon VPC kinds the inventory reports, customer-gateway among them. Recorded behavior: once a transit gateway is registered with the global network, the global network discovers that gateway's EC2-side resources, so a read filtered to ResourceType="customer-gateway" converges within the recorded poll window on one entry per customer gateway, carrying ResourceId = the EC2 customer-gateway id and ResourceType "customer-gateway" (the ResourceArn is not asserted).
Emulator: NetworkResources stays [] — the poll is capped at 60s after 7 attempts and never sees the resource. The inventory is built only from records the networkmanager store itself minted, and an EC2-created customer gateway is not among them.
Why: this is the setup step of the customer-gateway association lifecycle: a client (and the Network Manager console, and Route Analyzer) identifies the gateway to associate to a device/link by the inventory entry this listing returns, so a caller that waits for its customer gateway to appear hangs indefinitely and can never drive AssociateCustomerGateway the way AWS drives it. Because this is a setup step, everything the fixture would exercise after it is never reached.
Fix: the state backing GetNetworkResources (the network-resource projection fed by the RegisterTransitGateway path) must report the registered gateway's EC2-side resources, customer-gateway included, for as long as the registration is live.
Traces: networkmanager-customer-gateway-association-lifecycle#setup#10.

Related, but not covering this: the open behavioral issue 20261209T093216Z-networkmanager-8-net-new-causes-a-registered-transit.md (cause 2) reports the same absent discovery join for ResourceType transit-gateway-attachment and transit-gateway-connect-peer. It carries behavioral check ids only and no replay key for this wire fixture, so this step is filed separately; a fixer closing one should re-replay this fixture too.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator, fixture networkmanager-customer-gateway-association-lifecycle, step setup#10, GetNetworkResources (200/200):
$: poll capped at 60s — expected {'NetworkResources': [{'ResourceArn': '<shaped-not-asserted>', 'ResourceId': '<customer-gateway-id>', 'ResourceType': 'customer-gateway'}]}, got {'NetworkResources': []}
$.NetworkResources[0]: missing
$.NetworkResources[0].ResourceType: poll: not in ['customer-gateway'] after 7 attempt(s) (expected 'customer-gateway', got None)

The customer-gateway id in the recording is that run's value; the requirement is that a registered gateway's customer gateways appear in the inventory with ResourceType "customer-gateway".

## Steps to Reproduce
1. Replay the simparity-wire-aws-v1 fixture networkmanager-customer-gateway-association-lifecycle; step setup#10 diverges and blocks the rest of the fixture.
2. By hand: create a global network with a site, device and link; create an EC2 transit gateway and a customer gateway; RegisterTransitGateway the gateway with the global network and wait for the registration to read AVAILABLE.
3. Poll GetNetworkResources(GlobalNetworkId=<gn>, ResourceType="customer-gateway") — expect an entry whose ResourceId is the customer gateway's id and whose ResourceType is "customer-gateway"; the emulator returns an empty list indefinitely.
