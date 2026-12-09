Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ec2.deploy-cfn-ec2-host-instance-family-and-instance-type-together-rejected cloudformation__ec2.deploy-ec2-transit-gateway-multicast-domain-association-subnet-outside-attachment-rejected cloudformation__ec2.deploy-cfn-ec2-transit-gateway-multicast-domain-round-trip-then-child-and-stack-delete cloudformation__ec2.deploy-ec2-transit-gateway-connect-round-trip-then-child-and-stack-delete cloudformation__ec2.deploy-ec2-transit-gateway-multicast-domain-association-round-trip-and-delete cloudformation__ec2.deploy-ec2-gateway-route-table-association-on-table-with-a-route-outside-the-vpc-rejected cloudformation__ec2.deploy-ec2-vpc-endpoint-connection-notification-unknown-event-rejected
Issue-Key: cloudformation__ec2.deploy-cfn-ec2-host-instance-family-and-instance-type-together-rejected|run#8|AssertionError|assert re.fullmatch(r"h-[0-9a-f]+", host_id), f"Ref of the host is not a host id: {host_id!r}"
Issue-Key: ec2|GetTransitGatewayMulticastDomainAssociations|InvalidTransitGatewayMulticastDomainId.Malformed
Issue-Key: cloudformation__ec2.deploy-cfn-ec2-transit-gateway-multicast-domain-round-trip-then-child-and-stack-delete|stack_outputs#7|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Key: cloudformation__ec2.deploy-ec2-transit-gateway-connect-round-trip-then-child-and-stack-delete|stack_outputs#9|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Key: cloudformation__ec2.deploy-ec2-transit-gateway-multicast-domain-association-round-trip-and-delete|stack_outputs#7|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Key: cloudformation__ec2|UpdateStack|ValidationError
Issue-Commit: 790678ceb6030621ceab3857d3e9679dc94ad01f

# cloudformation__ec2: 4 net-new causes — AWS::EC2::Host and TransitGatewayMulticastDomain Refs are CFN-generated names instead of EC2 ids, transit-gateway stack Outputs carry no OutputValue, and UpdateStack rejects two documented AWS::EC2::* resource types

> _Note: this issue was identified against the code base at commit `790678ceb6030621ceab3857d3e9679dc94ad01f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
Four distinct net-new root causes in the CloudFormation provisioning/serialization of AWS::EC2::* resources. They are related to, but not covered by, the open issues 20261129T203045Z-cloudformation-ec2-5-net-new-causes-createstack-refuses.md (CreateStack refusing AWS::EC2::* types, Outputs omitting OutputValue), 20261117T184012Z-cloudformation-ec2-6-net-new-causes-on-cloudformation-ec2-stacks.md and 20261108T011133Z-ec2-5-net-new-root-causes-describeinstances-refuses.md (CFN-built instances reporting a name as their id): none of the failing checks below is marked OWNED by any of them, and each exercises a different resource type / a different operation (UpdateStack rather than CreateStack).

Cause 1 of 4: the physical resource id of AWS::EC2::Host is the CloudFormation-generated name, not a dedicated-host id.
AWS: Smithy/recorded behavior — EC2 dedicated hosts are identified by AllocateHosts/DescribeHosts `HostId`, which has the form `h-` followed by lowercase hex. For AWS::EC2::Host, CloudFormation's Ref resolves to that HostId, so `Ref` always matches `h-[0-9a-f]+` (recorded behavior only for the CFN resource schema; the EC2 model fixes the id form).
Emulator: Ref resolves to the CloudFormation-generated physical id built from stack name + logical id, e.g. a value of the shape `<stack-name>-Host-<suffix>` (the recorded run returned 'sim2real-cfnhostfam-ok-a07e672f2b6e-Host-952CA5EA5D23'; the stack name and suffix are per-run values, the `-<LogicalId>-<suffix>` name form is the defect).
Why: a client that Refs a Host and passes the value to any EC2 Hosts API (DescribeHosts, ModifyHosts, ReleaseHosts, or a Placement.HostId on RunInstances) is handed a string EC2 cannot resolve, so the deploy-then-use pattern is dead for dedicated hosts.
Fix: the AWS::EC2::Host resource provisioner/schema in the CloudFormation service — it must record the id returned by the EC2 AllocateHosts call as the resource's PhysicalResourceId, not synthesize a name.
Traces: cloudformation__ec2.deploy-cfn-ec2-host-instance-family-and-instance-type-together-rejected

Cause 2 of 4: the physical resource id of AWS::EC2::TransitGatewayMulticastDomain is the CloudFormation-generated name, so EC2 refuses it as malformed.
AWS: Smithy: GetTransitGatewayMulticastDomainAssociations.TransitGatewayMulticastDomainId (required) targets TransitGatewayMulticastDomainId; multicast-domain ids have the form `tgw-mcast-domain-<hex>`. CloudFormation's Ref on AWS::EC2::TransitGatewayMulticastDomain resolves to that id, and the call then succeeds (recorded behavior for the CFN schema).
Emulator: Ref yields the generated name (`<stack-name>-Domain-<suffix>` in the recorded run: 'sim2real-xsvc-mcastneg-bbe1bb281784-Domain-DA438F44947C'), and GetTransitGatewayMulticastDomainAssociations then fails with error code `InvalidTransitGatewayMulticastDomainId.Malformed` and message `Invalid id: "<value>"` — fixed text `Invalid id: ` plus the request's id value in quotes. The refusal is correct for that input; the defect is the id CloudFormation handed out.
Why: every post-deploy EC2 call against a CFN-created multicast domain (associations, group members/sources, deletion) is refused, so the resource is unusable from the stack that created it.
Fix: the AWS::EC2::TransitGatewayMulticastDomain resource provisioner in the CloudFormation service — persist the EC2-returned TransitGatewayMulticastDomainId as the PhysicalResourceId.
Traces: cloudformation__ec2.deploy-ec2-transit-gateway-multicast-domain-association-subnet-outside-attachment-rejected

Cause 3 of 4: DescribeStacks returns a settled stack's Outputs rows with an OutputKey but no OutputValue when the output is a Ref or Fn::GetAtt on a transit-gateway resource.
AWS: recorded behavior only — for a stack in CREATE_COMPLETE/UPDATE_COMPLETE, every entry of DescribeStacks Stacks[].Outputs carries both OutputKey and the resolved OutputValue; an output whose Ref/GetAtt could not be resolved makes CreateStack/the stack operation fail instead of yielding a value-less row. The outputs exercised here are Ref and Fn::GetAtt on AWS::EC2::TransitGatewayMulticastDomain (TransitGatewayMulticastDomainArn, TransitGatewayMulticastDomainId, State), AWS::EC2::TransitGatewayConnect (TransitGatewayAttachmentId, TransitGatewayId, State) and AWS::EC2::TransitGatewayMulticastDomainAssociation.
Emulator: the stack reaches CREATE_COMPLETE, but the Outputs rows have only OutputKey, so reading OutputValue raises KeyError: 'OutputValue' in every one of these checks.
Why: a client reading its own stack's outputs — the normal way to hand resource ids to the next deploy step or to a sibling stack — gets a row with no value, so it cannot learn any id the stack created and no deploy-then-use or cross-stack wiring works.
Fix: the CloudFormation output resolution/serializer for these resource types — resolve Ref and Fn::GetAtt against the created resource and emit OutputValue, or fail the stack operation if the attribute is unknown. Same symptom class as 20261129T203045Z-cloudformation-ec2-5-net-new-causes-createstack-refuses.md and 20261117T184012Z-cloudformation-ec2-6-net-new-causes-on-cloudformation-ec2-stacks.md, but for the transit-gateway resource family these checks exercise.
Traces: cloudformation__ec2.deploy-cfn-ec2-transit-gateway-multicast-domain-round-trip-then-child-and-stack-delete, cloudformation__ec2.deploy-ec2-transit-gateway-connect-round-trip-then-child-and-stack-delete, cloudformation__ec2.deploy-ec2-transit-gateway-multicast-domain-association-round-trip-and-delete

Cause 4 of 4: UpdateStack rejects documented AWS::EC2::* resource types as unrecognized.
AWS: recorded behavior only — AWS::EC2::GatewayRouteTableAssociation and AWS::EC2::VPCEndpointConnectionNotification are registered CloudFormation resource types, so an UpdateStack whose template declares them is accepted and the stack proceeds (these checks then grade the rejection/round-trip of the resource's own properties).
Emulator: UpdateStack is refused with HTTP 400, error code `ValidationError` and message `Template format error: Unrecognized resource types: [<Type>]` — fixed text `Template format error: Unrecognized resource types: ` plus the bracketed list of types taken from the request template. Note this is the UpdateStack path specifically: the sibling CreateStack refusal for AWS::EC2::* types is already filed as 20261129T203045Z-cloudformation-ec2-5-net-new-causes-createstack-refuses.md, and these two checks are not marked owned by it.
Why: a client cannot update a stack to add or change either resource type, so the whole edit is refused and the stack cannot be evolved — and because the refusal comes from template validation, no resource-level diagnosis is available.
Fix: the CloudFormation template-validation / resource-type registry consulted by the UpdateStack handler (it must recognize the same resource-type set as CreateStack).
Traces: cloudformation__ec2.deploy-ec2-gateway-route-table-association-on-table-with-a-route-outside-the-vpc-rejected, cloudformation__ec2.deploy-ec2-vpc-endpoint-connection-notification-unknown-event-rejected

## Evidence
Cause 1 — expected: Ref of the AWS::EC2::Host resource matches `h-[0-9a-f]+`. Actual: AssertionError: Ref of the host is not a host id: 'sim2real-cfnhostfam-ok-a07e672f2b6e-Host-952CA5EA5D23'.

Cause 2 — expected: GetTransitGatewayMulticastDomainAssociations(TransitGatewayMulticastDomainId=<Ref of the domain>) succeeds. Actual: botocore.exceptions.ClientError: An error occurred (InvalidTransitGatewayMulticastDomainId.Malformed) when calling the GetTransitGatewayMulticastDomainAssociations operation: Invalid id: "sim2real-xsvc-mcastneg-bbe1bb281784-Domain-DA438F44947C" — i.e. CloudFormation handed out a name where a tgw-mcast-domain-<hex> id was required.

Cause 3 — expected: DescribeStacks(StackName=<id>)["Stacks"][0]["Outputs"] entries each carry OutputKey and OutputValue (outputs GatewayRef/DomainRef/DomainArn/DomainId/DomainState, CoreId/TransportId/TunnelRef/TunnelAttachmentId/TunnelCoreId/TunnelState). Actual, on a CREATE_COMPLETE stack: `return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}` -> KeyError: 'OutputValue' (identical failure in all three checks).

Cause 4 — expected: UpdateStack accepts the template. Actual: botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the UpdateStack operation: Template format error: Unrecognized resource types: [AWS::EC2::GatewayRouteTableAssociation] (and, in the other check, [AWS::EC2::VPCEndpointConnectionNotification]).

## Steps to Reproduce
1. Replay the behavioral suite and re-run the checks listed in trace_ids.
2. Cause 1: CreateStack a template with an AWS::EC2::Host resource and an Output of {"Ref": "Host"}; read the output and observe it is a `<stack>-Host-<suffix>` name rather than an `h-...` host id.
3. Cause 2: CreateStack a template with AWS::EC2::TransitGateway (MulticastSupport enable) plus AWS::EC2::TransitGatewayMulticastDomain; take Ref of the domain and call ec2 GetTransitGatewayMulticastDomainAssociations with it — it is refused InvalidTransitGatewayMulticastDomainId.Malformed.
4. Cause 3: CreateStack a template whose Outputs include {"Ref": "Domain"} / {"Fn::GetAtt": ["Domain", "TransitGatewayMulticastDomainId"]} (or the AWS::EC2::TransitGatewayConnect attributes TransitGatewayAttachmentId/TransitGatewayId/State); wait for CREATE_COMPLETE and call DescribeStacks — the Outputs rows have OutputKey only.
5. Cause 4: CreateStack any accepted template, then UpdateStack with a template that adds an AWS::EC2::GatewayRouteTableAssociation (or AWS::EC2::VPCEndpointConnectionNotification) resource — UpdateStack is refused with ValidationError / "Template format error: Unrecognized resource types: [...]".
