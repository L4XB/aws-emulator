Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__iotsecuretunneling.deploy-tunnel-round-trip-then-child-drop-and-stack-delete cloudformation__iotsecuretunneling.deploy-tunnel-tag-update-with-illegal-value-rejected cloudformation__iotsecuretunneling.deploy-tunnel-to-thing-that-does-not-exist-rejected
Issue-Key: cloudformation__iotsecuretunneling|CreateStack|ValidationError
Issue-Commit: 09f0d0c9d5bdd31177246b61018822329c07eac5

# cloudformation__iotsecuretunneling: AWS::IoTSecureTunneling::Tunnel is not a registered resource type — CreateStack refuses every secure-tunnel template with "Unrecognized resource types"

> _Note: this issue was identified against the code base at commit `09f0d0c9d5bdd31177246b61018822329c07eac5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CloudFormation's resource-type registry does not carry AWS::IoTSecureTunneling::Tunnel, so any template declaring a secure tunnel is refused at CreateStack template parse time and no stack is ever created. Failing checks: cloudformation__iotsecuretunneling.deploy-tunnel-round-trip-then-child-drop-and-stack-delete, cloudformation__iotsecuretunneling.deploy-tunnel-tag-update-with-illegal-value-rejected, cloudformation__iotsecuretunneling.deploy-tunnel-to-thing-that-does-not-exist-rejected.

AWS: AWS::IoTSecureTunneling::Tunnel is a published, generally available CloudFormation resource type backed by the IoT Secure Tunneling control plane (the iotsecuretunneling service is bootstrapped in this emulator and its OpenTunnel/DescribeTunnel/ListTunnels/TagResource/CloseTunnel operations are served). AWS therefore ACCEPTS a template declaring it: CreateStack returns 200 with a StackId and the stack settles CREATE_COMPLETE, the resource is provisioned by calling OpenTunnel with the template's DestinationConfig (ThingName, Services), TimeoutConfig.MaxLifetimeTimeoutMinutes, Description and Tags, Ref and Fn::GetAtt TunnelArn resolve to arn:<partition>:iot:<region>:<account>:tunnel/<tunnelId>, Fn::GetAtt TunnelId resolves to the tunnel id and Fn::GetAtt Status to the tunnel status (OPEN). The 400 ValidationError whose message is the fixed text "Template format error: Unrecognized resource types: [" + the comma-joined type names from the request + "]" is AWS's refusal for types the registry genuinely does not have — correct wording, wrong applied to a supported type. Smithy: the CloudFormation model does not enumerate resource types (the registry is data, not model), so the registry membership of this type is recorded behavior only; the per-resource behavior the checks assert (handler-refusal reasons of the form "<service message> (Service: IoTSecureTunneling; Operation: OpenTunnel|TagResource; Status Code: 400; Error Code: ValidationException; Request ID: <id>)" with HandlerErrorCode InvalidRequest, where the fixed text is the parenthesised Service/Operation/Status/Error-Code frame and the variable parts are the service message, the operation name and the request id) is recorded behavior of the IoT Secure Tunneling resource handler.

Emulator: CreateStack answers 400 ValidationError "Template format error: Unrecognized resource types: [AWS::IoTSecureTunneling::Tunnel]" for every template declaring the type — the happy-path round trip, the tag-value-rejection update flow and the missing-destination-thing rejection flow all abort on their FIRST CreateStack, before any stack, tunnel or event exists.

Why: a client cannot deploy secure tunnels declaratively at all. Infrastructure-as-code estates (CDK/SAM/plain templates) that contain a tunnel fail wholesale at submit time rather than deploying, so every downstream behavior — the tunnel's Ref/GetAtt identity, tag propagation on update, sibling-resource drop deleting only that tunnel, stack delete reaping the tunnel, and the stack-level rollback and CREATE_FAILED/UPDATE_FAILED reason when the tunnel handler refuses (nonexistent destination thing, illegal tag value) — is unreachable and untestable.

Fix: register AWS::IoTSecureTunneling::Tunnel in the CloudFormation resource-type registry and add its provisioning handler: create via OpenTunnel, read via DescribeTunnel, update tags via TagResource/UntagResource, delete via CloseTunnel(delete=true); publish Ref = TunnelArn and the TunnelId / TunnelArn / Status GetAtt attributes; surface the service's refusal as the resource's *_FAILED ResourceStatusReason in the registry-handler frame with HandlerErrorCode InvalidRequest, so the stack rolls back (ROLLBACK_COMPLETE / UPDATE_ROLLBACK_COMPLETE) instead of failing template validation.

Traces: the three failing checks listed above, all of which stop at CreateStack.

## Evidence
Expected (AWS): CreateStack with a template whose Resources include {"Type": "AWS::IoTSecureTunneling::Tunnel", "Properties": {"DestinationConfig": {"ThingName": ..., "Services": ["SSH"]}, "TimeoutConfig": {"MaxLifetimeTimeoutMinutes": 25}, "Tags": [...]}} returns 200 with a StackId; DescribeStacks settles CREATE_COMPLETE; Outputs resolve Ref/GetAtt TunnelArn to arn:<partition>:iot:<region>:<account>:tunnel/<tunnelId>, GetAtt TunnelId to the id and GetAtt Status to "OPEN"; DescribeTunnel on that id reports status OPEN with the template's description, destinationConfig and timeoutConfig.

Actual (emulator): botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::IoTSecureTunneling::Tunnel] — HTTP 400, error code ValidationError. All three checks raise this on their first CreateStack call, so no stack id, no stack events and no tunnel are produced.

Diverging status/code/message, verbatim: 400 / ValidationError / "Template format error: Unrecognized resource types: [AWS::IoTSecureTunneling::Tunnel]". Its fixed text is "Template format error: Unrecognized resource types: [...]"; the bracketed value is the set of type names taken from the submitted template. The defect is not the wording but that this supported type is classified unrecognized.

Downstream assertions that consequently never ran: handler reason "Thing <name> does not exist (Service: IoTSecureTunneling; Operation: OpenTunnel; Status Code: 400; Error Code: ValidationException; Request ID: <id>)" with HandlerErrorCode InvalidRequest and stack status ROLLBACK_COMPLETE for a missing destination thing; handler reason "1 validation error detected: Value '<value>' at 'tags.1.member.value' failed to satisfy constraint: Member must satisfy regular expression pattern: ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$ (Service: IoTSecureTunneling; Operation: TagResource; Status Code: 400; Error Code: ValidationException; Request ID: <id>)" with HandlerErrorCode InvalidRequest and UPDATE_ROLLBACK_COMPLETE for an illegal tag value; and the dropped-sibling/stack-delete reaping asserted via ResourceNotFoundException "Tunnel <id> does not exist."

## Steps to Reproduce
1. Point a botocore client at the emulator's cloudformation endpoint.
2. Call CreateStack with StackName=<any> and TemplateBody={"AWSTemplateFormatVersion":"2010-09-09","Resources":{"Device":{"Type":"AWS::IoT::Thing","Properties":{"ThingName":"<thing>"}},"Link":{"Type":"AWS::IoTSecureTunneling::Tunnel","DependsOn":"Device","Properties":{"Description":"tunnel to a named device","DestinationConfig":{"ThingName":"<thing>","Services":["SSH"]},"TimeoutConfig":{"MaxLifetimeTimeoutMinutes":20}}}},"Outputs":{"LinkId":{"Value":{"Fn::GetAtt":["Link","TunnelId"]}}}}.
3. Observe the call raise ClientError 400 ValidationError "Template format error: Unrecognized resource types: [AWS::IoTSecureTunneling::Tunnel]" instead of returning a StackId.
4. Equivalently, replay any of the three listed behavioral checks; each aborts on its first CreateStack.
