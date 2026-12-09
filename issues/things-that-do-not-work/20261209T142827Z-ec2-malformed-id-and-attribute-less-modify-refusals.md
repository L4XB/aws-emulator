Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-instance-stop-credit-switch-start
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-instance-stop-credit-switch-start ec2-network-interface-attributes-modified-one-at-a-time ec2-volume-auto-enable-io-attribute-toggle ec2-network-interface-source-dest-check-reset ec2-modify-instance-placement-tenancy-and-affinity-outside-enum
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|ModifyInstanceCreditSpecification|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ModifyInstanceCreditSpecification|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|StartInstances|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|StartInstances|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ModifyNetworkInterfaceAttribute|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ModifyNetworkInterfaceAttribute|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ModifyVolumeAttribute|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ModifyVolumeAttribute|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ResetNetworkInterfaceAttribute|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ResetNetworkInterfaceAttribute|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ModifyInstancePlacement|4xx->2xx|$.Response
Issue-Key: ec2|ModifyInstancePlacement|4xx->2xx|status
Issue-Commit: 71c93715de9875e1e90b67013efca69713ad07f3

# ec2 malformed-id and attribute-less modify refusals use wrong codes and messages

> _Note: this issue was identified against the code base at commit `71c93715de9875e1e90b67013efca69713ad07f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyInstanceCreditSpecification

## Description
Refusals that AWS classifies precisely - a syntactically malformed id, a modify with no attribute, a reset with a value, a placement change that needs host tenancy - come back from the emulator with a different code, a different message, or not at all. 6 causes.

Cause 1 of 6 - ModifyInstanceCreditSpecification with a malformed instance id.
AWS: 400 with code `InvalidInstanceID.Malformed` and message `The instance ID '<id>' is malformed` (fixed text with the offending id from the request). Syntax is checked before existence, and only the malformed id is named.
Emulator: 400 with code `InvalidInstanceID.NotFound` and message `The instance IDs <id-list> do not exist or have been terminated. Change the IDs and try again.` - it treats the malformed id as a lookup miss and names every id in the request, including the valid one.
Why: malformed input is permanent (fix the request) while NotFound can be transient (resource not yet visible); the client's retry decision is wrong, and the message implicates a healthy instance.
Fix: id-syntax validation ahead of the state lookup in ModifyInstanceCreditSpecification (services/service-com-amazonaws-ec2-amazonec2/src/ops/modify_instance_credit_specification.rs).
Traces: ec2-instance-stop-credit-switch-start#task#10.

Cause 2 of 6 - StartInstances with a malformed instance id.
AWS: 400 with code `InvalidInstanceID.Malformed` and message `Invalid id: "<id>"` (fixed text with the id from the request; this operation uses the `Invalid id:` wording).
Emulator: 400 with code `InvalidInstanceID.NotFound` and message `The instance ID '<id>' does not exist`.
Why: same as cause 1 - malformed is reported as not-found.
Fix: id-syntax validation in StartInstances ahead of the lookup (.../ops/start_instances.rs).
Traces: ec2-instance-stop-credit-switch-start#task#13.

Cause 3 of 6 - ModifyNetworkInterfaceAttribute with no attribute named.
AWS: 400 with code `InvalidParameterCombination` and the fixed message `No attributes specified.`
Emulator: 400 with code `MissingParameter` and message `The request must name an attribute to modify: description | sourceDestCheck | groupSet | attachment | associatePublicIpAddress | enablePrimaryIpv6 | connectionTrackingSpecification | associatedSubnetIds | enaSrdSpecification`.
Why: the code is wrong and the message enumerates members AWS does not disclose here.
Fix: ModifyNetworkInterfaceAttribute's parameter-combination validation (.../ops/modify_network_interface_attribute.rs).
Traces: ec2-network-interface-attributes-modified-one-at-a-time#task#12.

Cause 4 of 6 - ModifyVolumeAttribute with no attribute named.
AWS: 400 `InvalidParameterCombination`, fixed message `No attributes specified.`
Emulator: 400 `MissingParameter`, message `The request must name an attribute to modify: autoEnableIO`.
Why: same as cause 3.
Fix: ModifyVolumeAttribute's parameter-combination validation (.../ops/modify_volume_attribute.rs).
Traces: ec2-volume-auto-enable-io-attribute-toggle#task#6.

Cause 5 of 6 - ResetNetworkInterfaceAttribute given a value for sourceDestCheck.
AWS: 400 with code `InvalidRequest` and the fixed message `The request received was invalid.`
Emulator: 400 with code `InvalidParameterValue` and message `Value (true) for parameter sourceDestCheck is invalid. This parameter takes no value`.
Why: the client sees a parameter-value error for what EC2 reports as a malformed request; code-keyed handling diverges.
Fix: ResetNetworkInterfaceAttribute's validation and refusal mapping (.../ops/reset_network_interface_attribute.rs).
Traces: ec2-network-interface-source-dest-check-reset#task#6.

Cause 6 of 6 - ModifyInstancePlacement accepts an Affinity change on a non-host instance.
AWS: 400 with code `InvalidTenancy` and the fixed message `Affinity can only be changed for instances that have tenancy of 'Host'.`
Emulator: HTTP 200 - the change is accepted and no refusal is produced.
Why: the emulator accepts a placement change AWS rejects, so the tenancy precondition is never exercised and the state it leaves behind is unreachable on AWS.
Fix: ModifyInstancePlacement's precondition check on the instance's tenancy (.../ops/modify_instance_placement.rs).
Traces: ec2-modify-instance-placement-tenancy-and-affinity-outside-enum#task#11.

## Evidence
Replay of simparity-wire-aws-v1:
- ModifyInstanceCreditSpecification: expected 'InvalidInstanceID.Malformed' / "The instance ID 'i-0123456789abcdef0' is malformed"; got 'InvalidInstanceID.NotFound' / 'The instance IDs i-039392a572fc88317, i-0123456789abcdef0 do not exist or have been terminated. Change the IDs and try again.'
- StartInstances: expected 'InvalidInstanceID.Malformed' / 'Invalid id: "i-0123456789abcdef0"'; got 'InvalidInstanceID.NotFound' / "The instance ID 'i-0123456789abcdef0' does not exist".
- ModifyNetworkInterfaceAttribute and ModifyVolumeAttribute: expected 'InvalidParameterCombination' / 'No attributes specified.'; got 'MissingParameter' / 'The request must name an attribute to modify: ...'.
- ResetNetworkInterfaceAttribute: expected 'InvalidRequest' / 'The request received was invalid.'; got 'InvalidParameterValue' / 'Value (true) for parameter sourceDestCheck is invalid. This parameter takes no value'.
- ModifyInstancePlacement: expected 400 'InvalidTenancy' / "Affinity can only be changed for instances that have tenancy of 'Host'."; got 200.

## Steps to Reproduce
1. Replay ec2-instance-stop-credit-switch-start steps task#10 and task#13 (requests carrying i-0123456789abcdef0).
2. Replay ec2-network-interface-attributes-modified-one-at-a-time#task#12 and ec2-volume-auto-enable-io-attribute-toggle#task#6 (modify with no attribute).
3. Replay ec2-network-interface-source-dest-check-reset#task#6 (Reset with a value) and ec2-modify-instance-placement-tenancy-and-affinity-outside-enum#task#11 (Affinity on a non-host instance).
