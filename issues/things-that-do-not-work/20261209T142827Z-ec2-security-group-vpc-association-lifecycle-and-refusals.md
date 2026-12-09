Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-security-group-second-vpc-association-round-trip
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-security-group-second-vpc-association-round-trip ec2-security-group-vpc-association-associate-describe-disassociate ec2-security-group-quota-validation-reserved-for-aws-services
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|AssociateSecurityGroupVpc|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeSecurityGroupVpcAssociations|2xx->2xx|$.DescribeSecurityGroupVpcAssociationsResponse.securityGroupVpcAssociationSet
Issue-Key: ec2|DescribeSecurityGroupVpcAssociations|2xx->2xx|$.DescribeSecurityGroupVpcAssociationsResponse.securityGroupVpcAssociationSet.item
Issue-Key: ec2|DisassociateSecurityGroupVpc|2xx->4xx|$.DisassociateSecurityGroupVpcResponse
Issue-Key: ec2|DisassociateSecurityGroupVpc|2xx->4xx|status
Issue-Key: ec2|ValidateSecurityGroupQuotasForInterface|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ValidateSecurityGroupQuotasForInterface|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ValidateSecurityGroupQuotasForInterface|4xx->4xx|status
Issue-Commit: 71c93715de9875e1e90b67013efca69713ad07f3

# ec2 security-group VPC association lifecycle and refusals diverge

> _Note: this issue was identified against the code base at commit `71c93715de9875e1e90b67013efca69713ad07f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateSecurityGroupVpc

## Description
The security-group-to-VPC association family diverges in its refusal wording, in the disassociate path and in what the describe reports afterwards. 4 causes.

Cause 1 of 4 - associating a group with its own VPC.
AWS: 400 with the fixed message `Security Group VPC association functionality is not supported for the primary VPC of the security group.` (no request values in it).
Emulator: 400 with `Value (<vpcId>) for parameter vpcId is invalid. The security group '<groupId>' was created in that VPC`.
Why: the message is a requirement; the emulator's parameter-style wording does not state the actual rule (primary VPC unsupported).
Fix: AssociateSecurityGroupVpc's validation and refusal text (services/service-com-amazonaws-ec2-amazonec2/src/ops/associate_security_group_vpc.rs).
Traces: ec2-security-group-second-vpc-association-round-trip#task#6 (cluster also covers ec2-security-group-vpc-association-associate-describe-disassociate#task#8).

Cause 2 of 4 - DescribeSecurityGroupVpcAssociations keeps a disassociated association forever.
AWS: Smithy: the operation returns SecurityGroupVpcAssociation items (groupId, vpcId, vpcOwnerId, state, stateReason, groupOwnerId). Once the association completes disassociation EC2 drops it, so the recorded set is empty.
Emulator: the item stays in `securityGroupVpcAssociationSet` with state `disassociated` for the whole poll window (30 attempts).
Why: a client that waits for the association to disappear before deleting the group or VPC never proceeds.
Fix: the security-group VPC association state (removal on terminal disassociation) behind DescribeSecurityGroupVpcAssociations (.../ops/describe_security_group_vpc_associations.rs).
Traces: ec2-security-group-second-vpc-association-round-trip#task#8.

Cause 3 of 4 - DisassociateSecurityGroupVpc refuses a valid disassociation.
AWS: Smithy: DisassociateSecurityGroupVpc takes GroupId and VpcId (both required) and returns `state`, HTTP 200 (recorded state `disassociated`).
Emulator: HTTP 400 and no DisassociateSecurityGroupVpcResponse.
Why: the association cannot be torn down, so the resource is stuck and dependent deletes fail.
Fix: the DisassociateSecurityGroupVpc handler (.../ops/disassociate_security_group_vpc.rs).
Traces: ec2-security-group-second-vpc-association-round-trip#task#9.

Cause 4 of 4 - ValidateSecurityGroupQuotasForInterface answers 403 instead of refusing a malformed id.
AWS: 400 with code `InvalidSecurityGroupId.Malformed` and message `The security-group ID '<id>' is malformed` (fixed text with the id from the request); malformed-input validation precedes authorization.
Emulator: HTTP 403 with code `UnauthorizedOperation` and message `Caller is not allowed to call this API.`
Why: the client sees an authorization failure (operator action, no retry) for what is a malformed request, and the HTTP status class changes from 400 to 403.
Fix: the ValidateSecurityGroupQuotasForInterface handler's validation/authorization precedence (.../ops/validate_security_group_quotas_for_interface.rs).
Traces: ec2-security-group-quota-validation-reserved-for-aws-services#task#8 (cluster also covers #task#11).

## Evidence
Replay of simparity-wire-aws-v1:
- AssociateSecurityGroupVpc: expected message 'Security Group VPC association functionality is not supported for the primary VPC of the security group.'; got "Value (vpc-...) for parameter vpcId is invalid. The security group 'sg-...' was created in that VPC" (400/400).
- DescribeSecurityGroupVpcAssociations: expected securityGroupVpcAssociationSet ''; got an item with state 'disassociated' - 'poll: still present after 30 attempt(s)'.
- DisassociateSecurityGroupVpc: expected 200 with state 'disassociated'; got 400.
- ValidateSecurityGroupQuotasForInterface: expected 400 'InvalidSecurityGroupId.Malformed' / "The security-group ID 'sg-1234zz' is malformed"; got 403 'UnauthorizedOperation' / 'Caller is not allowed to call this API.'

## Steps to Reproduce
1. Replay ec2-security-group-second-vpc-association-round-trip steps task#6, task#8 and task#9.
2. Replay ec2-security-group-quota-validation-reserved-for-aws-services#task#8 (ValidateSecurityGroupQuotasForInterface with a malformed group id).
