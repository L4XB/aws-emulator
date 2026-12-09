Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-modify-instance-metadata-options-state-outside-enum
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-modify-instance-metadata-options-state-outside-enum ec2-instance-auto-recovery-disable-and-restore ec2-modify-instance-placement-tenancy-and-affinity-outside-enum ec2-placement-group-strategy-and-spread-level-outside-enum-refused ec2-volume-modify-to-a-type-outside-the-enum-refused
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|ModifyInstanceMetadataOptions|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ModifyInstanceMetadataOptions|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ModifyInstanceMaintenanceOptions|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ModifyInstanceMaintenanceOptions|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ModifyInstancePlacement|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ModifyInstancePlacement|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreatePlacementGroup|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreatePlacementGroup|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ModifyVolume|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ModifyVolume|4xx->4xx|$.Response.Errors.Error.Message
Issue-Commit: 71c93715de9875e1e90b67013efca69713ad07f3

# ec2 out-of-enum parameter values refused with ValidationError instead of EC2 error codes

> _Note: this issue was identified against the code base at commit `71c93715de9875e1e90b67013efca69713ad07f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyInstanceMetadataOptions

## Description
Create/Modify operations that take an enumerated value refuse an out-of-enum value with the generic `ValidationError` and the Smithy enum set, instead of the per-parameter code and wording EC2 uses. 5 causes.

Cause 1 of 5 - ModifyInstanceMetadataOptions HttpTokens outside its enum.
AWS: Smithy: ModifyInstanceMetadataOptions.HttpTokens targets the HttpTokensState enum (optional, required). EC2 refuses another value with HTTP 400, code `InvalidParameterValue`, message `A value of '<value>' is not valid for HttpTokens. Specify either 'optional' or 'required' and try again.` - fixed text with the rejected value from the request.
Emulator: 400 `ValidationError`, message `1 validation error detected: Value 'requires' at 'httpTokens' failed to satisfy constraint: Member must satisfy enum value set: [optional, required]`.
Why: clients keyed on InvalidParameterValue (and on EC2's remediation wording) mis-handle a plain input error.
Fix: ModifyInstanceMetadataOptions' input validation (services/service-com-amazonaws-ec2-amazonec2/src/ops/modify_instance_metadata_options.rs).
Traces: ec2-modify-instance-metadata-options-state-outside-enum#task#6 (cluster also covers #task#7).

Cause 2 of 5 - ModifyInstanceMaintenanceOptions AutoRecovery outside its enum.
AWS: 400 `InvalidParameterValue`, message `"<value>" is an invalid option for auto recovery. Specify "default" or "disabled" and try again.` (fixed text, rejected value from the request).
Emulator: 400 `ValidationError`, message `1 validation error detected: Value 'enabled' at 'autoRecovery' failed to satisfy constraint: Member must satisfy enum value set: [disabled, default]`.
Why: same as cause 1.
Fix: ModifyInstanceMaintenanceOptions' validation (.../ops/modify_instance_maintenance_options.rs).
Traces: ec2-instance-auto-recovery-disable-and-restore#task#7.

Cause 3 of 5 - ModifyInstancePlacement Tenancy outside its enum.
AWS: 400 with the tenancy-specific code `InvalidTenancy` and message `Invalid value '<value>' for Tenancy.` (fixed text, value from the request). Note ModifyInstancePlacement does not accept `shared`.
Emulator: 400 `ValidationError`, message `1 validation error detected: Value 'shared' at 'tenancy' failed to satisfy constraint: Member must satisfy enum value set: [default, dedicated, host]`.
Why: `InvalidTenancy` never reaches the client, so tenancy-specific handling is dead code against the emulator.
Fix: ModifyInstancePlacement's validation (.../ops/modify_instance_placement.rs).
Traces: ec2-modify-instance-placement-tenancy-and-affinity-outside-enum#task#7 (cluster also covers #task#8).

Cause 4 of 5 - CreatePlacementGroup Strategy (and SpreadLevel) outside the enum.
AWS: 400 `InvalidParameterValue` with the fixed message `The placement strategy is invalid.` - no part of it comes from the request.
Emulator: 400 `ValidationError`, message `1 validation error detected: Value 'clustered' at 'strategy' failed to satisfy constraint: Member must satisfy enum value set: [cluster, spread, partition, precision-time]`.
Why: same as cause 1; the emulator also discloses the enum, which EC2 does not.
Fix: CreatePlacementGroup's validation (.../ops/create_placement_group.rs).
Traces: ec2-placement-group-strategy-and-spread-level-outside-enum-refused#task#1 (cluster also covers #task#2).

Cause 5 of 5 - ModifyVolume VolumeType outside the enum.
AWS: Smithy: ModifyVolume.VolumeType targets the VolumeType enum. EC2 refuses an unknown type with 400, code `UnknownVolumeType`, message `Unsupported volume type '<type>' for volume creation.` (fixed text, type from the request).
Emulator: 400 `ValidationError`, message `1 validation error detected: Value 'gp4' at 'volumeType' failed to satisfy constraint: Member must satisfy enum value set: [standard, io1, io2, gp2, sc1, st1, gp3, gp3a, io2a]`.
Why: `UnknownVolumeType` is the documented code for this condition and never appears.
Fix: ModifyVolume's validation (.../ops/modify_volume.rs).
Traces: ec2-volume-modify-to-a-type-outside-the-enum-refused#task#3.

## Evidence
Replay of simparity-wire-aws-v1; all five clusters are 400 on both sides with Code and Message diverging:
- ModifyInstanceMetadataOptions: expected 'InvalidParameterValue' / "A value of 'requires' is not valid for HttpTokens. Specify either 'optional' or 'required' and try again."; got 'ValidationError' / enum constraint text.
- ModifyInstanceMaintenanceOptions: expected 'InvalidParameterValue' / '"enabled" is an invalid option for auto recovery. Specify "default" or "disabled" and try again.'; got 'ValidationError' / enum constraint text.
- ModifyInstancePlacement: expected 'InvalidTenancy' / "Invalid value 'shared' for Tenancy."; got 'ValidationError' / enum constraint text.
- CreatePlacementGroup: expected 'InvalidParameterValue' / 'The placement strategy is invalid.'; got 'ValidationError' / enum constraint text.
- ModifyVolume: expected 'UnknownVolumeType' / "Unsupported volume type 'gp4' for volume creation."; got 'ValidationError' / enum constraint text.

## Steps to Reproduce
1. Replay ec2-modify-instance-metadata-options-state-outside-enum#task#6 (HttpTokens=requires).
2. Replay ec2-instance-auto-recovery-disable-and-restore#task#7 (AutoRecovery=enabled), ec2-modify-instance-placement-tenancy-and-affinity-outside-enum#task#7 (Tenancy=shared), ec2-placement-group-strategy-and-spread-level-outside-enum-refused#task#1 (Strategy=clustered) and ec2-volume-modify-to-a-type-outside-the-enum-refused#task#3 (VolumeType=gp4); compare $.Response.Errors.Error.Code/Message.
