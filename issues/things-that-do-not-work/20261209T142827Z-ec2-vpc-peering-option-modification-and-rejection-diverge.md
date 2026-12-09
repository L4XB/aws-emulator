Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-vpc-peering-dns-resolution-options-per-side
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-vpc-peering-dns-resolution-options-per-side ec2-vpc-peering-request-rejected-by-accepter
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|ModifyVpcPeeringConnectionOptions|4xx->2xx|$.Response
Issue-Key: ec2|ModifyVpcPeeringConnectionOptions|4xx->2xx|status
Issue-Key: ec2|ModifyVpcPeeringConnectionOptions|2xx->2xx|$.ModifyVpcPeeringConnectionOptionsResponse.accepterPeeringConnectionOptions
Issue-Key: ec2|ModifyVpcPeeringConnectionOptions|2xx->2xx|$.ModifyVpcPeeringConnectionOptionsResponse.requesterPeeringConnectionOptions
Issue-Key: ec2|RejectVpcPeeringConnection|2xx->4xx|$.RejectVpcPeeringConnectionResponse
Issue-Key: ec2|RejectVpcPeeringConnection|2xx->4xx|status
Issue-Commit: 71c93715de9875e1e90b67013efca69713ad07f3

# ec2 VPC peering option modification and rejection diverge from AWS

> _Note: this issue was identified against the code base at commit `71c93715de9875e1e90b67013efca69713ad07f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyVpcPeeringConnectionOptions

## Description
The VPC peering surface diverges in three ways: a precondition that AWS enforces is not enforced, the per-side option blocks are omitted from the response, and rejecting a pending request fails. 4 causes.

Cause 1 of 4 - enabling DNS resolution without public hostnames is accepted.
AWS: 400 with code `InvalidVpcPeeringConnectionState.DnsHostnamesDisabled` and message `Public Hostnames are disabled for: <vpcId>` (fixed text with the VPC id from state). EC2 refuses allowDnsResolutionFromRemoteVpc while the VPC has DNS hostnames disabled.
Emulator: HTTP 200 - the option is accepted and no refusal is produced.
Why: a client learns the requirement from the error; the emulator silently accepts a configuration AWS rejects, so the failure only surfaces in production.
Fix: ModifyVpcPeeringConnectionOptions' precondition check against the VPC's DNS attributes (services/service-com-amazonaws-ec2-amazonec2/src/ops/modify_vpc_peering_connection_options.rs).
Traces: ec2-vpc-peering-dns-resolution-options-per-side#task#8.

Cause 2 of 4 - accepter option block omitted from the response.
AWS: Smithy: ModifyVpcPeeringConnectionOptionsResult.AccepterPeeringConnectionOptions (xmlName accepterPeeringConnectionOptions) targets PeeringConnectionOptions; EC2 returns the resulting allowDnsResolutionFromRemoteVpc, allowEgressFromLocalClassicLinkToRemoteVpc and allowEgressFromLocalVpcToRemoteClassicLink.
Emulator: `$.ModifyVpcPeeringConnectionOptionsResponse.accepterPeeringConnectionOptions` is absent.
Why: the caller cannot confirm which options took effect without a follow-up describe.
Fix: the ModifyVpcPeeringConnectionOptions response serializer (same handler).
Traces: ec2-vpc-peering-dns-resolution-options-per-side#task#11.

Cause 3 of 4 - requester option block omitted from the response.
AWS: as cause 2 for RequesterPeeringConnectionOptions (xmlName requesterPeeringConnectionOptions).
Emulator: the member is absent.
Why: same as cause 2, on the requester side.
Fix: same serializer.
Traces: ec2-vpc-peering-dns-resolution-options-per-side#task#13.

Cause 4 of 4 - RejectVpcPeeringConnection fails on a pending-acceptance request.
AWS: HTTP 200 with `RejectVpcPeeringConnectionResponse` carrying requestId and `return` = `true`.
Emulator: HTTP 400 and no response body.
Why: a peering request can never be rejected, so the accepter side of the workflow is unusable.
Fix: the RejectVpcPeeringConnection handler and the peering-connection state machine it reads (.../ops/reject_vpc_peering_connection.rs).
Traces: ec2-vpc-peering-request-rejected-by-accepter#task#8.

## Evidence
Replay of simparity-wire-aws-v1:
- expected 400 with Code 'InvalidVpcPeeringConnectionState.DnsHostnamesDisabled' / 'Public Hostnames are disabled for: vpc-...'; got 200 with no Response element.
- 'accepterPeeringConnectionOptions: missing (expected {allowDnsResolutionFromRemoteVpc: false, allowEgressFromLocalClassicLinkToRemoteVpc: false, allowEgressFromLocalVpcToRemoteClassicLink: false}, got None)'.
- 'requesterPeeringConnectionOptions: missing (expected {allowDnsResolutionFromRemoteVpc: true, ...}, got None)'.
- RejectVpcPeeringConnection: expected 200 with return 'true'; got 400.

## Steps to Reproduce
1. Replay ec2-vpc-peering-dns-resolution-options-per-side steps task#8, task#11 and task#13.
2. Replay ec2-vpc-peering-request-rejected-by-accepter#task#8 (RejectVpcPeeringConnection on a pending-acceptance connection).
