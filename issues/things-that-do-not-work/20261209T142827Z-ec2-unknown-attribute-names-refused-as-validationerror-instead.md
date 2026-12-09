Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-describe-instance-attribute-name-outside-enum
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-describe-instance-attribute-name-outside-enum ec2-reset-instance-attribute-name-outside-enum ec2-volume-attribute-name-enum-edge ec2-image-description-attribute-relabel ec2-image-launch-permission-reset-to-private ec2-reset-address-attribute-name-outside-enum
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceAttribute|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeInstanceAttribute|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ResetInstanceAttribute|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ResetInstanceAttribute|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeVolumeAttribute|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeVolumeAttribute|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeImageAttribute|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeImageAttribute|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ResetImageAttribute|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ResetImageAttribute|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ResetAddressAttribute|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ResetAddressAttribute|4xx->4xx|$.Response.Errors.Error.Message
Issue-Commit: 71c93715de9875e1e90b67013efca69713ad07f3

# ec2 unknown attribute names refused as ValidationError instead of EC2 attribute errors

> _Note: this issue was identified against the code base at commit `71c93715de9875e1e90b67013efca69713ad07f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceAttribute

## Description
Every Describe*/Reset*Attribute operation refuses an attribute name outside its enum with the generic `ValidationError` plus the enumerated value set, instead of EC2's own refusal for an unknown attribute. 6 causes.

Cause 1 of 6 - DescribeInstanceAttribute with an unknown attribute.
AWS: Smithy: DescribeInstanceAttribute.Attribute is required and targets the InstanceAttributeName enum. EC2 refuses a value outside it with HTTP 400, code `InvalidParameterValue`, message `Value (<attribute>) for parameter attribute is invalid. Unknown attribute.` - fixed text `Value (` ... `) for parameter attribute is invalid. Unknown attribute.` with the rejected attribute name taken from the request.
Emulator: 400 with code `ValidationError` and message `1 validation error detected: Value '<attribute>' at 'attribute' failed to satisfy constraint: Member must satisfy enum value set: [instanceType, kernel, ...]`.
Why: the client sees a code EC2 never returns and a message that leaks the whole enum; code-keyed error handling breaks.
Fix: DescribeInstanceAttribute's input validation (services/service-com-amazonaws-ec2-amazonec2/src/ops/describe_instance_attribute.rs).
Traces: ec2-describe-instance-attribute-name-outside-enum#task#6.

Cause 2 of 6 - ResetInstanceAttribute with an unknown attribute.
AWS: 400 `InvalidParameterValue`, message `Value (<attribute>) for parameter attribute is invalid. Unknown attribute.` (same template as cause 1).
Emulator: 400 `ValidationError` with the InstanceAttributeName enum set.
Why: same as cause 1.
Fix: ResetInstanceAttribute's validation (.../ops/reset_instance_attribute.rs).
Traces: ec2-reset-instance-attribute-name-outside-enum#task#7.

Cause 3 of 6 - DescribeVolumeAttribute with a mis-cased/unknown attribute.
AWS: 400 `InvalidParameterValue`, message `Value (<attribute>) for parameter attribute is invalid. Unknown attribute.` EC2's attribute names are case-sensitive, so `AutoEnableIO` is unknown while `autoEnableIO` is valid.
Emulator: 400 `ValidationError` with message `... at 'attribute' failed to satisfy constraint: Member must satisfy enum value set: [autoEnableIO, productCodes]`.
Why: same as cause 1.
Fix: DescribeVolumeAttribute's validation (.../ops/describe_volume_attribute.rs).
Traces: ec2-volume-attribute-name-enum-edge#task#4 (cluster also covers #task#6, #task#7, #task#8).

Cause 4 of 6 - DescribeImageAttribute with an unknown attribute.
AWS: 400 with code `InvalidRequest` and the fixed message `The request received was invalid.` (EC2 answers the image-attribute family with the generic invalid-request refusal, not an attribute-specific one).
Emulator: 400 `ValidationError` with the ImageAttributeName enum set.
Why: same as cause 1, and the status class of the failure is attributed to a non-existent code.
Fix: DescribeImageAttribute's validation (.../ops/describe_image_attribute.rs).
Traces: ec2-image-description-attribute-relabel#task#13.

Cause 5 of 6 - ResetImageAttribute with an attribute other than launchPermission.
AWS: 400 `InvalidRequest`, fixed message `The request received was invalid.`
Emulator: 400 `ValidationError`, message `1 validation error detected: Value 'description' at 'attribute' failed to satisfy constraint: Member must satisfy enum value set: [launchPermission]`.
Why: same as cause 4.
Fix: ResetImageAttribute's validation (.../ops/reset_image_attribute.rs).
Traces: ec2-image-launch-permission-reset-to-private#task#11.

Cause 6 of 6 - ResetAddressAttribute with an attribute outside the enum.
AWS: the request is resolved against the allocation first, so the recorded refusal is 400 `InvalidAllocationID.NotFound` with message `No ptr record found for <address> .` (fixed text `No ptr record found for ` + the address from state + ` .`).
Emulator: 400 `ValidationError`, message `1 validation error detected: Value 'domain-names' at 'attribute' failed to satisfy constraint: Member must satisfy enum value set: [domain-name]` - the request is rejected at the envelope before the allocation is looked up.
Why: the client cannot distinguish "no PTR record for this allocation" from a malformed request, and the precedence between parameter validation and resource lookup is inverted.
Fix: ResetAddressAttribute's handler and validation order (.../ops/reset_address_attribute.rs).
Traces: ec2-reset-address-attribute-name-outside-enum#task#2 (cluster also covers #task#3).

## Evidence
Replay of simparity-wire-aws-v1. All six clusters are status 400 on both sides with $.Response.Errors.Error.Code and $.Response.Errors.Error.Message diverging:
- DescribeInstanceAttribute: expected 'InvalidParameterValue' / 'Value (instanceTypes) for parameter attribute is invalid. Unknown attribute.'; got 'ValidationError' / "1 validation error detected: Value 'instanceTypes' at 'attribute' failed to satisfy constraint: Member must satisfy enum value set: [instanceType, kernel, ramdisk, ...]".
- ResetInstanceAttribute: expected 'InvalidParameterValue' / 'Value (sourceDestChecks) for parameter attribute is invalid. Unknown attribute.'; got 'ValidationError' / enum constraint text.
- DescribeVolumeAttribute: expected 'InvalidParameterValue' / 'Value (AutoEnableIO) for parameter attribute is invalid. Unknown attribute.'; got 'ValidationError' / "... enum value set: [autoEnableIO, productCodes]".
- DescribeImageAttribute and ResetImageAttribute: expected 'InvalidRequest' / 'The request received was invalid.'; got 'ValidationError' / enum constraint text.
- ResetAddressAttribute: expected 'InvalidAllocationID.NotFound' / 'No ptr record found for 3.0.0.2 .'; got 'ValidationError' / "... enum value set: [domain-name]".

## Steps to Reproduce
1. Replay ec2-describe-instance-attribute-name-outside-enum#task#6 (DescribeInstanceAttribute Attribute=instanceTypes).
2. Replay ec2-reset-instance-attribute-name-outside-enum#task#7, ec2-volume-attribute-name-enum-edge#task#4, ec2-image-description-attribute-relabel#task#13, ec2-image-launch-permission-reset-to-private#task#11, ec2-reset-address-attribute-name-outside-enum#task#2 and compare $.Response.Errors.Error.Code/Message in each.
