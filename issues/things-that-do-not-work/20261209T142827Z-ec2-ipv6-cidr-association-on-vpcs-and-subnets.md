Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-subnet-ipv6-cidr-associate-and-disassociate
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-subnet-ipv6-cidr-associate-and-disassociate ec2-network-interface-ipv6-assign-then-unassign
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|AssociateSubnetCidrBlock|2xx->4xx|$.AssociateSubnetCidrBlockResponse
Issue-Key: ec2|AssociateSubnetCidrBlock|2xx->4xx|status
Issue-Key: ec2|CreateSubnet|2xx->4xx|$.CreateSubnetResponse
Issue-Key: ec2|CreateSubnet|2xx->4xx|status
Issue-Key: ec2|CreateVpc|2xx->2xx|$.CreateVpcResponse.vpc.ipv6CidrBlockAssociationSet.item.ipv6Pool
Issue-Key: ec2|DescribeVpcs|2xx->2xx|$.DescribeVpcsResponse.vpcSet.item.ipv6CidrBlockAssociationSet.item.ipv6Pool
Issue-Key: ec2|DescribeSubnets|2xx->2xx|$
Issue-Key: ec2|DescribeSubnets|2xx->2xx|$.DescribeSubnetsResponse.subnetSet.item.ipv6CidrBlockAssociationSet
Issue-Key: ec2|DescribeSubnets|2xx->2xx|$.DescribeSubnetsResponse.subnetSet.item.ipv6CidrBlockAssociationSet.item.ipv6CidrBlockState.state
Issue-Key: ec2|AssociateSubnetCidrBlock|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|AssociateSubnetCidrBlock|4xx->4xx|$.Response.Errors.Error.Message
Issue-Commit: 71c93715de9875e1e90b67013efca69713ad07f3

# ec2 IPv6 CIDR association on VPCs and subnets is not modeled end to end

> _Note: this issue was identified against the code base at commit `71c93715de9875e1e90b67013efca69713ad07f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateSubnetCidrBlock

## Description
The emulator cannot carry an Amazon-provided IPv6 CIDR through the VPC/subnet lifecycle: the association member is incomplete on create/read, the subnet association call is refused, the association never reaches `associated`, and a re-association of the same block is misclassified. 6 causes.

Cause 1 of 6 - AssociateSubnetCidrBlock refuses a valid association.
AWS: Smithy: AssociateSubnetCidrBlock takes SubnetId (required) plus Ipv6CidrBlock and returns `ipv6CidrBlockAssociation` (SubnetIpv6CidrBlockAssociation: associationId, ipv6CidrBlock, ipv6CidrBlockState, ipv6AddressAttribute, ipSource) and `subnetId`, HTTP 200. The recording shows state `associating`, ipSource `amazon`, ipv6AddressAttribute `public`.
Emulator: HTTP 400 and no AssociateSubnetCidrBlockResponse.
Why: IPv6 cannot be enabled on a subnet at all, so every dual-stack workflow fails at the first step.
Fix: the AssociateSubnetCidrBlock handler and the subnet IPv6 state it writes (services/service-com-amazonaws-ec2-amazonec2/src/ops/associate_subnet_cidr_block.rs).
Traces: ec2-subnet-ipv6-cidr-associate-and-disassociate#task#4.

Cause 2 of 6 - CreateSubnet refuses an IPv6-carrying subnet create.
AWS: HTTP 200 with `CreateSubnetResponse` carrying subnet.subnetId.
Emulator: HTTP 400, no response.
Why: the fixture's setup cannot even create the subnet, so the dependent IPv6 workflow is unreachable.
Fix: the CreateSubnet handler's handling of the IPv6/CIDR input combination (.../ops/create_subnet.rs).
Traces: ec2-network-interface-ipv6-assign-then-unassign#setup#3.

Cause 3 of 6 - CreateVpc omits ipv6Pool on the Amazon-provided association.
AWS: Smithy: VpcIpv6CidrBlockAssociation.Ipv6Pool (xmlName ipv6Pool) is "The ID of the IPv6 address pool from which the IPv6 CIDR block is allocated"; for an Amazon-provided block EC2 returns `Amazon`.
Emulator: the member is absent from `$.CreateVpcResponse.vpc.ipv6CidrBlockAssociationSet.item`.
Why: a client that keys dual-stack behavior on the pool (`Amazon` vs a BYOIP pool id) sees no pool.
Fix: the CreateVpc response serializer / VPC IPv6 association state (.../ops/create_vpc.rs).
Traces: ec2-subnet-ipv6-cidr-associate-and-disassociate#setup#1.

Cause 4 of 6 - DescribeVpcs omits the same ipv6Pool member.
AWS: as cause 3, `ipv6Pool` = `Amazon` on each association in `vpcSet.item.ipv6CidrBlockAssociationSet`.
Emulator: member absent.
Why: the read-back of a VPC never reports the pool, so the omission is permanent, not just a create-path gap.
Fix: the DescribeVpcs serializer over the same stored association (.../ops/describe_vpcs.rs).
Traces: ec2-subnet-ipv6-cidr-associate-and-disassociate#setup#2.

Cause 5 of 6 - DescribeSubnets never shows the IPv6 association.
AWS: after association the subnet carries `ipv6CidrBlockAssociationSet.item` with the ipv6CidrBlock, associationId, ipv6CidrBlockState.state `associated`, ipv6AddressAttribute `public`, ipSource `amazon`.
Emulator: `ipv6CidrBlockAssociationSet` stays empty for the whole poll window (capped at 180s), so the association never becomes visible or reaches `associated`.
Why: a client polling for `associated` before launching dual-stack instances waits forever.
Fix: subnet IPv6 association state and its transition to associated, surfaced by DescribeSubnets (.../ops/describe_subnets.rs).
Traces: ec2-subnet-ipv6-cidr-associate-and-disassociate#task#5.

Cause 6 of 6 - re-associating an already-associated block is misclassified.
AWS: 400 with code `InvalidSubnet.Conflict` and message `The CIDR '<cidr>' conflicts with another subnet` (fixed text with the requested CIDR).
Emulator: 400 with code `InvalidSubnet.Range` and message `The IPv6 CIDR '<cidr>' is invalid.`
Why: a conflict (retry with a different block) is reported as a malformed range (never retry), so client recovery is wrong.
Fix: AssociateSubnetCidrBlock's conflict detection and refusal mapping (.../ops/associate_subnet_cidr_block.rs).
Traces: ec2-subnet-ipv6-cidr-associate-and-disassociate#task#6.

## Evidence
Replay of simparity-wire-aws-v1:
- AssociateSubnetCidrBlock: expected 200 with ipv6CidrBlockAssociation{ipSource: amazon, ipv6AddressAttribute: public, ipv6CidrBlockState.state: associating}; got 400 (no body).
- CreateSubnet (setup#3): expected 200 with subnet.subnetId; got 400.
- CreateVpc / DescribeVpcs: `...ipv6CidrBlockAssociationSet.item.ipv6Pool: missing (expected 'Amazon', got None)`.
- DescribeSubnets: poll capped at 180s; ipv6CidrBlockAssociationSet observed as '' where the recording has an associated item.
- Re-association: expected 'InvalidSubnet.Conflict' / "The CIDR '2600:1f00:0:8d00::/56' conflicts with another subnet"; got 'InvalidSubnet.Range' / "The IPv6 CIDR '2600:1f00:0:8d00::/56' is invalid."

## Steps to Reproduce
1. Replay fixture ec2-subnet-ipv6-cidr-associate-and-disassociate end to end: setup#1 and setup#2 (ipv6Pool on the VPC association), task#4 (AssociateSubnetCidrBlock), task#5 (DescribeSubnets poll for associated), task#6 (re-associate the same CIDR).
2. Replay ec2-network-interface-ipv6-assign-then-unassign#setup#3 (CreateSubnet).
