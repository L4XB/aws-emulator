Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.copy-image-key-without-encrypted-flag-is-rejected ec2.run-instances-block-device-kms-key-without-encrypted-flag-rejected ec2.ena-queue-count-m8gb-16xlarge-per-interface-and-card-pool-limits-refused-one-above-maximum ec2.ena-queue-count-m8ine-large-per-interface-limit-refused-one-above-maximum ec2.m8gb-24xlarge-ena-queue-validation-accepts-128-per-interface-and-384-per-card-and-refuses-one-over ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected ec2.ena-queue-count-over-the-m8gb-large-interface-maximum-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-ena-queue-count-above-eight-on-m8a-2xlarge-rejected ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.run-instances-subnet-zone-mismatched-availability-zone-rejected ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected ec2.multicast-domain-association-through-a-deleted-attachment-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.copy-image-key-without-encrypted-flag-is-rejected|run#23|AssertionError|assert (code, message) == (
Issue-Key: ec2.run-instances-block-device-kms-key-without-encrypted-flag-rejected|run#24|AssertionError|assert got == (_DEPENDENCY_CODE, _DEPENDENCY_MSG), (
Issue-Key: ec2.ena-queue-count-m8gb-16xlarge-per-interface-and-card-pool-limits-refused-one-above-maximum|run#22|AssertionError|assert one_over == per_interface_refusal, (
Issue-Key: ec2.ena-queue-count-m8ine-large-per-interface-limit-refused-one-above-maximum|run#22|AssertionError|assert one_over == per_interface_refusal, (
Issue-Key: ec2.m8gb-24xlarge-ena-queue-validation-accepts-128-per-interface-and-384-per-card-and-refuses-one-over|run#19|AssertionError|assert got == expected, f"{label}: expected {expected!r}, got {got!r}"
Issue-Key: ec2.multicast-domain-association-through-a-deleted-attachment-rejected|run#36|AssertionError|assert (code, message) == expected, (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 0aca573bb0aa42d604fdcec1cccf4b110d6fa462

# EC2: 4 net-new causes — InvalidParameterDependency message brackets the member name, EnaQueueCount per-interface maximum unvalidated, an ENA-queue check never settles, and the deleted-attachment IncorrectState message is reworded

> _Note: this issue was identified against the code base at commit `0aca573bb0aa42d604fdcec1cccf4b110d6fa462`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunInstances

## Description
Four distinct root causes in the EC2 emulator, all grounded in failing behavioural checks listed under `### ec2`. A fixer must close all four before submitting.

Cause 1 of 4: the InvalidParameterDependency refusal wraps the dependent member name in square brackets.
AWS: recorded behavior only — the EC2 Smithy model (ec2Query) declares no modeled errors for CopyImage or RunInstances (`CopyImage.errors: []`), and `CopyImage.KmsKeyId` / `CopyImage.Encrypted` are independent optional members, so the dependency is enforced only at runtime. The recorded refusal is HTTP 400 with error code `InvalidParameterDependency` and the message `The parameter KmsKeyId requires the parameter Encrypted to be set.` The fixed text is `The parameter ` + `<member name>` + ` requires the parameter Encrypted to be set.`; the only variable part is the request member that was supplied (here `KmsKeyId`, taken from the request).
Emulator: answers the right code but the message `The parameter [KmsKeyId] requires the parameter Encrypted to be set.` — the member name is wrapped in `[ ]`, which AWS does not do for this error class. Seen on CopyImage (a KmsKeyId with no Encrypted flag) and on RunInstances (a block-device mapping KmsKeyId with no Encrypted flag, observed through a DryRun).
Why: a client that asserts on the refusal message — an SDK error matcher, a CloudFormation resource-handler reason string, or a retry classifier keyed on the message — does not recognise the refusal, even though the code is right.
Fix: the shared parameter-dependency refusal formatter used by the CopyImage handler's validation and by the RunInstances block-device-mapping validation; emit the member name bare, not bracketed.
Traces: ec2.copy-image-key-without-encrypted-flag-is-rejected; ec2.run-instances-block-device-kms-key-without-encrypted-flag-rejected. The open issue 20261220T132558Z-ec2-kms-the-invalidparameterdependency-refusal-on-runinstances-copyimage.md describes the same message template but is filed under service `ec2__kms` and does not carry these two replay keys, so it does not cover them.

Cause 2 of 4: RunInstances accepts an EnaQueueCount above the instance type's per-interface maximum.
AWS: recorded behavior only — the model types EnaQueueCount as a plain integer with no range trait and RunInstances declares no modeled errors, so the per-type ceiling is enforced only at runtime. AWS refuses with HTTP 400, error code `InvalidParameterValue` and the message `The ENA queue count for an interface on network card <card index> exceeds the maximum allowed value of <per-interface maximum>`. Fixed text: `The ENA queue count for an interface on network card ` … ` exceeds the maximum allowed value of `; the variable parts are the network-card index from the request's network-interface specification and the per-interface maximum published for the requested instance type.
Emulator: accepts the request. Under DryRun it answers `DryRunOperation` / `Request would have succeeded, but DryRun flag is set.` for a count exactly one above the published per-interface maximum, i.e. no validation runs at all. Reproduced on three instance types whose published per-interface maxima differ, so this is not a single wrong constant but a missing check.
Why: a client sizing interfaces against the published per-type maxima gets no refusal for an over-provisioned request; it believes a launch that AWS rejects would succeed, and the check that the maximum itself is enforced silently passes.
Fix: RunInstances request validation of `NetworkInterfaces[].EnaQueueCount` against the instance type's per-interface maximum (and the same validation on the attach/modify paths that share it).
Traces: ec2.ena-queue-count-m8gb-16xlarge-per-interface-and-card-pool-limits-refused-one-above-maximum; ec2.ena-queue-count-m8ine-large-per-interface-limit-refused-one-above-maximum; ec2.m8gb-24xlarge-ena-queue-validation-accepts-128-per-interface-and-384-per-card-and-refuses-one-over. The open issue 20261218T114440Z-ec2-flexible-ena-queues-describeinstancetypes-omits-the-ena.md covers the same family but does not carry these three replay keys.

Cause 3 of 4: the m8i-flex.2xlarge ENA-queue refusal flow never settles.
AWS: recorded behavior only — the same flow as cause 2 on instance type m8i-flex.2xlarge; every call in it is a describe/launch/dry-run that AWS answers promptly, and the sibling checks of this family complete inside the same budget.
Emulator: the check never reaches an assertion — its process outlived the 60 s budget and was killed, so some call or state transition in the flow (subnet/launch-template setup, the AL2023 image lookup, or the launch itself for this instance type) never returns or never reaches a terminal state. Hypothesis: the m8i-flex.2xlarge instance type is not resolvable in the emulator's instance-type catalog and a poll on it never converges.
Why: a client exercising this instance type hangs instead of getting either a launch or a refusal.
Fix: whichever EC2 handler in the m8i-flex.2xlarge launch/describe path does not settle — identify it from the hang, then make it answer or refuse.
Traces: ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected.

Cause 4 of 4: the deleted-attachment IncorrectState message is reworded.
AWS: recorded behavior only — AssociateTransitGatewayMulticastDomain declares no modeled errors in the model (`errors: []`). AWS refuses an association naming a transit-gateway attachment in the `deleted` state with HTTP 400, error code `IncorrectState`, and the message `<transit gateway attachment id> is in invalid state`. Fixed text: ` is in invalid state`; the variable part is the attachment id copied from the request.
Emulator: answers the right code with a different message — `transit-gateway-attachment '<attachment id>' is in the 'deleted' state.` — which adds a resource-type prefix, quotes the id, and names the concrete state.
Why: a client matching the documented refusal text does not recognise the refusal; the message is part of the error contract, so a differently worded one is a divergence even with the right code.
Fix: the AssociateTransitGatewayMulticastDomain handler's state validation and its error-message construction.
Traces: ec2.multicast-domain-association-through-a-deleted-attachment-rejected.

## Evidence
Cause 1 — ec2.copy-image-key-without-encrypted-flag-is-rejected:
  expected: ('InvalidParameterDependency', 'The parameter KmsKeyId requires the parameter Encrypted to be set.')
  got:      ('InvalidParameterDependency', 'The parameter [KmsKeyId] requires the parameter Encrypted to be set.')
  ec2.run-instances-block-device-kms-key-without-encrypted-flag-rejected (DryRun):
  AssertionError: Encrypted omitted: the dry run answered ('InvalidParameterDependency', 'The parameter [KmsKeyId] requires the parameter Encrypted to be set.') instead of the dependency refusal

Cause 2 — expected ('InvalidParameterValue', 'The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of <max>'):
  m8gb.16xlarge: 'AssertionError: 65 queues on one interface gave (\'DryRunOperation\', \'Request would have succeeded, but DryRun flag is set.\')'
  m8ine.large:   'AssertionError: 3 queues on one interface gave (\'DryRunOperation\', \'Request would have succeeded, but DryRun flag is set.\')'
  m8gb.24xlarge: "AssertionError: 129 on one interface: expected ('InvalidParameterValue', 'The ENA queue count for an interface on network card 0 exceeds the maximum allowed value of 128'), got ('DryRunOperation', 'Request would have succeeded, but DryRun flag is set.')"

Cause 3 — ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected:
  'Error: the check timed out: its process outlived its 60s budget and was killed' (no assertion reached)

Cause 4 — ec2.multicast-domain-association-through-a-deleted-attachment-rejected:
  AssertionError: association through the deleted attachment gave 'IncorrectState': "transit-gateway-attachment '<tgw-attach-id>' is in the 'deleted' state.", expected ('IncorrectState', '<tgw-attach-id> is in invalid state')

## Steps to Reproduce
Replay the behavioral suite and re-run the seven check ids in trace_ids.

Cause 1: CreateVolume -> CreateSnapshot -> RegisterImage, then CopyImage(SourceImageId, SourceRegion, Name, KmsKeyId=<cmk arn>) with no Encrypted member; read the error code and message. Repeat with RunInstances(DryRun=true, BlockDeviceMappings=[{Ebs:{KmsKeyId:<cmk arn>}}]) and no Encrypted member.

Cause 2: for each of m8gb.16xlarge (max 64), m8ine.large (max 2), m8gb.24xlarge (max 128), call RunInstances with DryRun=true and a network-interface specification whose EnaQueueCount is one above the type's published per-interface maximum; expect InvalidParameterValue, observe DryRunOperation.

Cause 3: run the m8i-flex.2xlarge variant of the same flow and observe that it never completes within the 60 s budget.

Cause 4: create a transit gateway, a multicast domain and a VPC attachment, delete the attachment, then call AssociateTransitGatewayMulticastDomain naming the deleted attachment id and read the error message.
