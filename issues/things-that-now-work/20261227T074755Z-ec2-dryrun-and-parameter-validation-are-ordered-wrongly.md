Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-copy-snapshot-completion-duration-out-of-range-rejected
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-copy-snapshot-completion-duration-out-of-range-rejected ec2-create-fleet-dry-run-admits-burstable-performance-outside-enum ec2-create-fleet-type-outside-allowed-values-rejected ec2-fleet-override-placement-tenancy-unrecognized ec2-instance-metadata-defaults-http-endpoint-enum ec2-instance-metadata-defaults-http-tokens-values ec2-instance-metadata-defaults-tags-option-outside-enum-refused ec2-vpce-traj-endpoint-lookup-mistakes ec2-create-fleet-launch-template-name-pattern ec2-fleet-dry-run-override-metadata-http-tokens ec2-fleet-instance-requirements-accelerator-manufacturer-outside-enum-rejected ec2-fleet-instance-requirements-local-storage-outside-enum-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CopySnapshot|4xx->4xx|status
Issue-Key: ec2|CreateFleet|4xx->4xx|status
Issue-Key: ec2|ModifyInstanceMetadataDefaults|4xx->4xx|status
Issue-Key: ec2|CreateVpcEndpoint|4xx->4xx|status
Issue-Related: 20261217T064940Z-ec2-out-of-enum-parameter-refusals-answer-validationerror.md
Issue-Related: 20261217T094653Z-ec2-out-of-enum-and-malformed-value-refusals.md
Issue-Related: 20261221T235205Z-ec2-volume-and-snapshot-parameter-refusals-wrong-error.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 186e723e08212e543edb940c1482f4fd95c93aac

# EC2 DryRun and parameter validation are ordered wrongly across five operations

> _Note: this issue was identified against the code base at commit `186e723e08212e543edb940c1482f4fd95c93aac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopySnapshot

## Description
On a DryRun request the emulator answers 412 DryRunOperation before it validates the request's parameters, so requests AWS refuses are reported as "would have succeeded"; on CreateFleet the ordering is inverted the other way and a reference AWS resolves is refused before the DryRun answer. Five net-new divergence clusters on five operations of ec2 are bundled here; a fixer must close all five.

Shared shape of the fault — AWS: DryRun is evaluated after request validation. A DryRun request whose parameters are invalid is refused with the operation's normal 400 error (code and message), and only a request that would otherwise have succeeded gets HTTP 412 with Code 'DryRunOperation' and the fixed message 'Request would have succeeded, but DryRun flag is set.' Emulator: the DryRun short-circuit runs first (causes 1-4), or a launch-template AMI reference is rejected before DryRun is answered (cause 5). Why: a client using DryRun as a pre-flight check is told an invalid request is fine and only discovers the refusal on the real call; and a client pre-flighting a valid launch-template-backed fleet is told its AMI id is malformed. Fix: the per-operation handler ordering — validate input, then resolve references, then apply the DryRun short-circuit; the DryRun check belongs after the operation's validation stage.

Cause 1 of 5 (fixture ec2-copy-snapshot-completion-duration-out-of-range-rejected, step task#2) — CopySnapshot with CompletionDurationMinutes above its bound. AWS: Smithy CopySnapshot.CompletionDurationMinutes @range min 1 max 2880; the recorded refusal is HTTP 400, Code 'InvalidParameterValue', message "'<value>' is not a valid value for completion duration. Specify a value between 15 and 2880 minutes, in 15 minute increments only" — fixed text apart from the quoted value, which is the request's CompletionDurationMinutes. The 15-minute-increment rule is recorded behavior only. Emulator: 412 / 'DryRunOperation' / 'Request would have succeeded, but DryRun flag is set.'
Cause 2 of 5 (fixture ec2-create-fleet-dry-run-admits-burstable-performance-outside-enum, step task#4) — CreateFleet with a Type outside its enum. AWS: 400, Code 'InvalidParameterValue', message 'FleetType must be "request", "maintain" or "instant"' (fully fixed text). Emulator: 412 / 'DryRunOperation'.
Cause 3 of 5 (fixture ec2-instance-metadata-defaults-http-endpoint-enum, step task#4) — ModifyInstanceMetadataDefaults with HttpEndpoint outside its enum. AWS: 400, Code 'InvalidParameterValue', message 'Invalid value for HttpEndpoint. Expected "enabled", "disabled", or "no-preference".' (fixed text; the member name is the offending member). Emulator: 412 / 'DryRunOperation'.
Cause 4 of 5 (fixture ec2-vpce-traj-endpoint-lookup-mistakes, step task#14) — CreateVpcEndpoint with an unrecognized VpcEndpointType. AWS: 400, Code 'InvalidVpcEndpointType', message 'Unrecognized VPC endpoint type <value>, expected one of [Gateway, Interface, GatewayLoadBalancer]' — the value comes from the request, the bracketed list is fixed text (Smithy VpcEndpointType enum: Interface, Gateway, GatewayLoadBalancer, Resource, ServiceNetwork, Tunnel; the refusal text lists the three publicly creatable ones). Emulator: 412 / 'DryRunOperation'.
Cause 5 of 5 (fixture ec2-create-fleet-launch-template-name-pattern, step task#6) — CreateFleet DryRun over a launch template whose ImageId is an SSM parameter reference ('resolve:ssm:/aws/service/ami-amazon-linux-latest/...'). AWS: the reference is accepted and the DryRun answer is 412, Code 'DryRunOperation', message 'Request would have succeeded, but DryRun flag is set.' Emulator: 400, Code 'InvalidAMIID.Malformed', message 'Invalid id: "<the resolve:ssm reference>"' — it treats the reference as a literal AMI id.

Open issues "EC2 RunInstances ENA queue limits and DryRun ordering diverge from AWS" (20261224T112456Z) and "ec2 CreateVpnConcentrator rejects an out-of-enum Type before DryRun" (20261226T031847Z) describe the same ordering fault on other operations and carry none of these five replay keys.

## Evidence
ec2-copy-snapshot-completion-duration-out-of-range-rejected#task#2: status expected 400, got 412; Code expected 'InvalidParameterValue', got 'DryRunOperation'; Message expected "'2881' is not a valid value for completion duration. Specify a value between 15 and 2880 minutes, in 15 minute increments only", got 'Request would have succeeded, but DryRun flag is set.' (also affects task#3).
ec2-create-fleet-dry-run-admits-burstable-performance-outside-enum#task#4: status 400 -> 412; Message expected 'FleetType must be "request", "maintain" or "instant"' (also affects ec2-create-fleet-type-outside-allowed-values-rejected#task#2 and ec2-fleet-override-placement-tenancy-unrecognized#task#4).
ec2-instance-metadata-defaults-http-endpoint-enum#task#4: status 400 -> 412; Message expected 'Invalid value for HttpEndpoint. Expected "enabled", "disabled", or "no-preference".' (also affects ec2-instance-metadata-defaults-http-tokens-values#task#1 and ec2-instance-metadata-defaults-tags-option-outside-enum-refused#task#2).
ec2-vpce-traj-endpoint-lookup-mistakes#task#14: status 400 -> 412; Code expected 'InvalidVpcEndpointType', Message expected 'Unrecognized VPC endpoint type interface, expected one of [Gateway, Interface, GatewayLoadBalancer]'.
ec2-create-fleet-launch-template-name-pattern#task#6: status expected 412, got 400; Code expected 'DryRunOperation', got 'InvalidAMIID.Malformed'; Message expected 'Request would have succeeded, but DryRun flag is set.', got 'Invalid id: "resolve:ssm:/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64"' (also affects five further steps in the cluster).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Replay each listed fixture/step: each sends the operation with DryRun=true and either an out-of-range/out-of-enum parameter (causes 1-4) or a launch template whose ImageId is a resolve:ssm reference (cause 5).
3. Observe the HTTP status and $.Response.Errors.Error.Code/Message: the emulator answers the DryRun short-circuit instead of the validation refusal (1-4), or the AMI refusal instead of the DryRun answer (5).
