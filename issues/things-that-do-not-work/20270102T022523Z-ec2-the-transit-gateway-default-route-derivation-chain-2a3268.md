Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: ec416a5e92ec1838733971c8228d211e3f023f18

# ec2: the transit-gateway default-route derivation chain never settles — nfwr-workload-instance-default-route-resolves-dmz-attachment is killed at its 60 s replay budget with no verdict

> _Note: this issue was identified against the code base at commit `ec416a5e92ec1838733971c8228d211e3f023f18`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTransitGatewayAttachments

## Description
One failing check under the suite report's `### ec2` heading, clustered into 1 net-new root cause. The check is marked NEITHER `ALREADY FILED` NOR `OWNED by` in this replay, so it is filed here. The one cause is numbered below and must be closed before this issue is submitted.

Cause 1 of 1: the control-plane-only transit-gateway default-route derivation chain never reaches a settled state, so a check that only reads state back burns its entire process budget inside poll loops and is killed before it grades anything.
Failing check id for this cause: ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment.

AWS: Smithy (services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json): com.amazonaws.ec2#TransitGatewayState = [pending, available, modifying, deleting, deleted]; com.amazonaws.ec2#TransitGatewayAttachmentState = [initiating, initiatingRequest, pendingAcceptance, rollingBack, pending, available, modifying, deleting, deleted, failed, rejected, rejecting, failing]; com.amazonaws.ec2#TransitGatewayAssociationState = [associating, associated, disassociating, disassociated]; com.amazonaws.ec2#TransitGatewayRouteState = [pending, active, blackhole, deleting, deleted]. Every hop on this path settles on AWS and the recording succeeds throughout — there is no refusal anywhere on it, so this is a settling/projection requirement, not an error-shape one. Concretely, on AWS: CreateTransitGateway and CreateTransitGatewayRouteTable reach State `available`; CreateTransitGatewayVpcAttachment reaches State `available`; DescribeInstances becomes consistent for a freshly run instance (InvalidInstanceID.NotFound for a few seconds only, then the instance is visible in its subnet/VPC and carries no PublicIpAddress in a subnet without public-IP mapping); DescribeRouteTables filtered by `association.subnet-id` returns exactly the explicitly associated table, whose single 0.0.0.0/0 route carries TransitGatewayId; DescribeTransitGatewayAttachments filtered by `transit-gateway-id` + `resource-id` returns exactly one attachment whose Association.State is `associated` and whose Association.TransitGatewayRouteTableId is the table AssociateTransitGatewayRouteTable bound it to; SearchTransitGatewayRoutes with Filters=[{Name: "route-search.exact-match", Values: ["0.0.0.0/0"]}] returns that one static route with State `active` carrying a TransitGatewayAttachments entry naming the DMZ attachment, which describes back as ResourceType `vpc` with the DMZ VPC's id, whose CidrBlock is the DMZ CIDR.
Emulator: the replay reports `[mismatch] ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment / Error: the check timed out: its process outlived its 60s budget and was killed`. The check polls at a 3 s interval against an internal 600 s deadline (`_EC2_DEADLINE_S = 600`), so any predicate that never becomes true consumes the whole process budget: either a transit gateway / TGW route table / VPC attachment never reports `available`, or the workload attachment never reports Association.State `associated` under the transit-gateway-id + resource-id filters, or the exact-match 0.0.0.0/0 route never reports State `active` toward the DMZ attachment, or the freshly launched instance never becomes visible to DescribeInstances. Every individual call keeps answering 200 with an unsettled value — no diverging HTTP status, error code, error message or state value is produced for the failing step, so there is nothing to diff.
Why: a client that discovers a path the way AWS clients do — instance -> its subnet's route table -> the transit gateway in the default route -> the attachment for that VPC -> the TGW route table the attachment is associated with -> that table's 0.0.0.0/0 route -> the attachment behind it -> the VPC behind that — blocks indefinitely instead of resolving the DMZ VPC. Because every read answers 200 with a non-terminal value rather than failing, "the gateway is wired", "the association is still converging" and "it will never converge" are indistinguishable: there is nothing to retry on and nothing to fail fast against, so firewall/inspection-VPC topologies built on transit gateways cannot be validated at all.
Fix: the transit-gateway attachment and route-table association state machine and the route state it feeds — the state scheduled by CreateTransitGateway, CreateTransitGatewayRouteTable and CreateTransitGatewayVpcAttachment, the association written by AssociateTransitGatewayRouteTable, the state minted for a static route by CreateTransitGatewayRoute, and the projection of State/Association in DescribeTransitGatewayAttachments and SearchTransitGatewayRoutes (plus DescribeInstances read-after-write visibility for a freshly run instance). Generated vpc/subnet/tgw/attachment/route-table/instance ids, the fixed CIDRs and the tag nonce of any one run are request/state values, never part of the requirement.
Traces: ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment.

Related but NOT covering (named per instruction, since this replay marks the check neither ALREADY FILED nor OWNED by any of them): 20270101T103241Z-ec2-the-transit-gateway-default-route-derivation-chain-8a996b.md, 20270101T093620Z-ec2-2-net-new-causes-the-two-sided.md, 20270101T053948Z-ec2-2-net-new-causes-the-blackholed-peering.md and 20261228T213542Z-ec2-the-transit-gateway-default-route-derivation-chain.md all list this check id among their trace ids, but none of them carries its current replay key, so none is reported as owning it. 20261218T185735Z-ec2-10-causes-transit-gateway-attachment-route-table.md covers transit-gateway attachment/route-table READ-BACK shape causes for other checks, not a never-settling state machine.

## Evidence
Failing check, exactly as the suite report lists it under `### ec2` (no ALREADY FILED and no OWNED marker on it):

- [mismatch] ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS), hop by hop, each hop derived from the previous answer:
1. DescribeInstances reports the instance placed in the workload subnet/VPC, with no PublicIpAddress (the subnet has no public-IP mapping).
2. DescribeRouteTables(Filters=[{Name: "association.subnet-id", Values: [<workload subnet>]}]) returns exactly the workload route table, whose single 0.0.0.0/0 route carries TransitGatewayId == the created transit gateway.
3. DescribeTransitGatewayAttachments(Filters=[{Name: "transit-gateway-id", Values: [<tgw>]}, {Name: "resource-id", Values: [<workload vpc>]}]) returns exactly one attachment — the workload attachment — with Association.State == "associated" and Association.TransitGatewayRouteTableId == the created TGW route table.
4. SearchTransitGatewayRoutes(TransitGatewayRouteTableId=<that table>, Filters=[{Name: "route-search.exact-match", Values: ["0.0.0.0/0"]}]) returns exactly one route with State == "active" whose attachment is the DMZ attachment.
5. DescribeTransitGatewayAttachments(TransitGatewayAttachmentIds=[<that attachment>]) describes back (ResourceType, ResourceId) == ("vpc", <dmz vpc>), and DescribeVpcs on it reports the DMZ VPC's CidrBlock (10.2.0.0/16 in this fixture).

Actual (emulator): none of those assertions is ever graded. The check process is killed at the 60 s replay budget while still inside a poll loop — instance visibility, the workload attachment's Association.State reaching "associated", the TGW/route-table/attachment State reaching "available", or the exact-match 0.0.0.0/0 route reaching State "active" toward the DMZ attachment. Every individual API call answers 200 with an unsettled value, so no diverging HTTP status, error code, error message or state value is emitted at all.

Smithy grounding used (services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json): TransitGatewayState = [pending, available, modifying, deleting, deleted]; TransitGatewayAttachmentState = [initiating, initiatingRequest, pendingAcceptance, rollingBack, pending, available, modifying, deleting, deleted, failed, rejected, rejecting, failing]; TransitGatewayAssociationState = [associating, associated, disassociating, disassociated]; TransitGatewayRouteState = [pending, active, blackhole, deleting, deleted].

## Steps to Reproduce
1. CreateVpc 10.1.0.0/16 (workload) and 10.2.0.0/16 (dmz); CreateSubnet 10.1.0.0/24 and 10.2.0.0/24 in one availability zone (DescribeAvailabilityZones filtered state=available, zone-type=availability-zone).
2. CreateRouteTable in the workload VPC and AssociateRouteTable it with the workload subnet.
3. CreateTransitGateway (Options: AmazonSideAsn 64512, DefaultRouteTableAssociation disable, DefaultRouteTablePropagation disable, VpnEcmpSupport enable, DnsSupport enable); poll DescribeTransitGateways until State == "available". CreateTransitGatewayRouteTable on it; poll until State == "available". CreateTransitGatewayVpcAttachment for each VPC with its subnet; poll DescribeTransitGatewayAttachments until each State == "available".
4. AssociateTransitGatewayRouteTable for both attachments. CreateTransitGatewayRoute 0.0.0.0/0 -> dmz attachment, 10.1.0.0/16 -> workload attachment, 10.2.0.0/16 -> dmz attachment. CreateRoute 0.0.0.0/0 -> the transit gateway in the workload route table.
5. RunInstances one t3.micro from the newest Amazon-owned al2023 x86_64 image (DescribeImages Owners=[amazon], name filter al2023-ami-2023.*-kernel-*-x86_64, state=available) into the workload subnet.
6. Poll DescribeInstances until the instance is visible; assert its SubnetId/VpcId are the workload ones and PublicIpAddress is absent.
7. Poll DescribeTransitGatewayAttachments(Filters=[transit-gateway-id, resource-id=<workload vpc>]) until exactly one attachment reports Association.State == "associated"; read Association.TransitGatewayRouteTableId off it.
8. Poll SearchTransitGatewayRoutes on that table with Filters=[{Name: "route-search.exact-match", Values: ["0.0.0.0/0"]}] until the route reports State "active" toward the dmz attachment; then DescribeTransitGatewayAttachments on that attachment and DescribeVpcs on its ResourceId.

Observe: against the emulator one of the polls in step 3, 6, 7 or 8 never satisfies its predicate — every call keeps answering 200 with a non-terminal value — and the check is killed at its 60 s process budget before any final assertion (the default route's attachment fronting vpc/<dmz vpc> with CidrBlock 10.2.0.0/16) is graded.
