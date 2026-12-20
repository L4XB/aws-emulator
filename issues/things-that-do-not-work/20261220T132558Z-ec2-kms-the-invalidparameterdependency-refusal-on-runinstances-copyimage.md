Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__kms.asglf-kms-key-without-encrypted-flag-rejected-at-launch ec2__kms.copy-image-kms-key-without-encrypted-flag-rejected ec2__kms.copy-image-kms-key-without-the-encrypted-flag-rejected ec2__kms.copy-snapshot-kms-key-without-encrypted-flag-rejected
Issue-Key: ec2__kms.asglf-kms-key-without-encrypted-flag-rejected-at-launch|run#4|AssertionError|assert got == (_ERR_PARAM_DEPENDENCY, _MSG_PARAM_DEPENDENCY), (
Issue-Key: ec2__kms.copy-image-kms-key-without-encrypted-flag-rejected|run#29|AssertionError|assert got == (
Issue-Key: ec2__kms.copy-image-kms-key-without-the-encrypted-flag-rejected|run#8|AssertionError|assert got == (_DEPENDENCY_CODE, _DEPENDENCY_MESSAGE), (
Issue-Key: ec2__kms.copy-snapshot-kms-key-without-encrypted-flag-rejected|run#23|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.kms#TrentService
Issue-Commit: 02e9ac9de86f6f7258f2cd04ce26f263e0827fc9

# ec2__kms: the InvalidParameterDependency refusal on RunInstances, CopyImage and CopySnapshot brackets the parameter name ('[KmsKeyId]') where AWS words it bare

> _Note: this issue was identified against the code base at commit `02e9ac9de86f6f7258f2cd04ce26f263e0827fc9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyImage

## Description
One root cause, grounded in four failing behavioral checks across three operations.

Cause 1 of 1: a KmsKeyId given without Encrypted is refused with the right code but the wrong message text on RunInstances (via a launch template's block device mapping), CopyImage and CopySnapshot.
  AWS: recorded behavior only (the EC2 Smithy model carries no modeled error shape for this — EC2 query errors are untyped, so the code and message are the recorded contract). All four recordings show HTTP 400 with error code 'InvalidParameterDependency' and the message 'The parameter KmsKeyId requires the parameter Encrypted to be set.' — fixed text, with the parameter name 'KmsKeyId' appearing bare, i.e. the only variable part is the offending parameter name taken from the request. AWS brackets the name only on the CreateVolume path ('The parameter [KmsKeyId] requires the parameter Encrypted to be set.'), so the two wordings are per-operation and not interchangeable.
  Emulator: every one of these operations answers the bracketed CreateVolume wording — code 'InvalidParameterDependency', message 'The parameter [KmsKeyId] requires the parameter Encrypted to be set.' — for RunInstances from a launch template whose Ebs names a KmsKeyId with Encrypted=false and with Encrypted omitted (both DryRun=True and DryRun=False), for CopyImage with KmsKeyId and no Encrypted, and for CopySnapshot with KmsKeyId and no Encrypted. The status and the code are right; only the message diverges.
  Why: the message is part of the refusal contract. A client (or a test, runbook or error-mapping layer) that matches on AWS's exact refusal text for these operations — the common pattern for distinguishing 'you forgot Encrypted' from other InvalidParameterDependency cases — does not match, so the failure is surfaced as an unknown error or retried; conversely a client written against the emulator's bracketed text breaks on real AWS.
  Fix: the shared EC2 refusal-message template used by the RunInstances/launch-template block-device validation, CopyImage validation and CopySnapshot validation — these three must emit the bare-name wording; only the CreateVolume path keeps the bracketed form. The open issue 20261216T202136Z-cloudtrail-ebs-ec2-kms-ebs-ec2-encrypted-volume-paths-wrong-invalidparameterdependency-text.md covers the EBS/CreateVolume wording, not these three operations, so it does not cover these checks.
  Traces: ec2__kms.asglf-kms-key-without-encrypted-flag-rejected-at-launch, ec2__kms.copy-image-kms-key-without-encrypted-flag-rejected, ec2__kms.copy-image-kms-key-without-the-encrypted-flag-rejected, ec2__kms.copy-snapshot-kms-key-without-encrypted-flag-rejected.

## Evidence
ec2__kms.asglf-kms-key-without-encrypted-flag-rejected-at-launch — AssertionError: Encrypted=false, DryRun=True: RunInstances returned ('InvalidParameterDependency', 'The parameter [KmsKeyId] requires the parameter Encrypted to be set.'); expected ('InvalidParameterDependency', 'The parameter KmsKeyId requires the parameter Encrypted to be set.').

ec2__kms.copy-image-kms-key-without-encrypted-flag-rejected — AssertionError: a KmsKeyId without Encrypted gave ('InvalidParameterDependency', 'The parameter [KmsKeyId] requires the parameter Encrypted to be set.'); expected the same code with 'The parameter KmsKeyId requires the parameter Encrypted to be set.'

ec2__kms.copy-image-kms-key-without-the-encrypted-flag-rejected — AssertionError: KmsKeyId without Encrypted was answered ('InvalidParameterDependency', 'The parameter [KmsKeyId] requires the parameter Encrypted to be set.'); expected the bare-name message.

ec2__kms.copy-snapshot-kms-key-without-encrypted-flag-rejected — AssertionError: CopySnapshot with KmsKeyId and no Encrypted flag answered ('InvalidParameterDependency', 'The parameter [KmsKeyId] requires the parameter Encrypted to be set.'); expected the bare-name message.

Fixed text in all four: 'The parameter ' + <parameter name> + ' requires the parameter Encrypted to be set.' The only request-derived part is the parameter name ('KmsKeyId'); no id, region or account appears in the message.

## Steps to Reproduce
1. kms.create_key (SYMMETRIC_DEFAULT / ENCRYPT_DECRYPT).
2. ec2.create_launch_template with BlockDeviceMappings[0].Ebs = {KmsKeyId: <key arn>} and Encrypted=false (and a second version with Encrypted omitted); then ec2.run_instances(LaunchTemplate=..., DryRun=True) and again with DryRun=False.
3. ec2.copy_image(SourceImageId=<ami>, SourceRegion=<region>, KmsKeyId=<key arn>) with no Encrypted.
4. ec2.copy_snapshot(SourceSnapshotId=<snap>, SourceRegion=<region>, KmsKeyId=<key arn>) with no Encrypted.
5. Observe code InvalidParameterDependency with the message 'The parameter [KmsKeyId] requires the parameter Encrypted to be set.'; AWS answers 'The parameter KmsKeyId requires the parameter Encrypted to be set.' for all of these (the bracketed form belongs to CreateVolume only).
