Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__ebs__ec2__kms.create-volume-naming-a-key-without-the-encrypted-flag-rejected-and-no-data-key-is-generated
Issue-Key: cloudtrail__ebs__ec2__kms.create-volume-naming-a-key-without-the-encrypted-flag-rejected-and-no-data-key-is-generated|run#12|AssertionError|assert refused == (
Issue-Finder-Service: com.amazonaws.ebs#Ebs
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.ebs#Ebs com.amazonaws.ec2#AmazonEC2 com.amazonaws.kms#TrentService
Issue-Commit: eb0a2f3eaf0f609a4b34653a099fcd687f49721c

# REOPENS 20261216T202136Z: EC2 CreateVolume's InvalidParameterDependency refusal still omits the brackets around the member name

> _Note: this issue was identified against the code base at commit `eb0a2f3eaf0f609a4b34653a099fcd687f49721c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateVolume

## Description
REOPENS 20261216T202136Z-cloudtrail-ebs-ec2-kms-ebs-ec2-encrypted-volume-paths-wrong-invalidparameterdependency-text.md: its fix left the call refused.

That issue's Cause 1 of 3 named exactly this defect on exactly this check id (cloudtrail__ebs__ec2__kms.create-volume-naming-a-key-without-the-encrypted-flag-rejected-and-no-data-key-is-generated) and was marked fixed, but the replay still shows the pre-fix message. This is not a new defect; it is the same cause unresolved.

Cause 1 of 1: EC2 CreateVolume refuses a request that names KmsKeyId with Encrypted=false using the right status and error code but the wrong message text — the dependent member name is emitted bare where AWS brackets it on this operation.

AWS: recorded behavior only. Smithy: the EC2 model is ec2Query and CreateVolume declares no modeled errors (CreateVolume.errors: []); CreateVolume.KmsKeyId and CreateVolume.Encrypted (target Boolean, ec2QueryName Encrypted) are independent optional members, so the dependency is enforced only at runtime and the code/message are the recorded contract. The recording shows HTTP 400, error code InvalidParameterDependency, and the message "The parameter [KmsKeyId] requires the parameter Encrypted to be set." The fixed text of the template is "The parameter [" + "] requires the parameter Encrypted to be set." with the member name bracketed; the only variable part is the dependent member name taken from the request (here KmsKeyId). No volume is created and nothing is left behind. Note that this bracketed wording is specific to the CreateVolume path: on RunInstances, CopyImage and CopySnapshot AWS words the same error class with the member name bare — that per-operation split is already described in the open issue 20261220T132558Z-ec2-kms-the-invalidparameterdependency-refusal-on-runinstances-copyimage.md and in 20261221T061940Z-ec2-4-net-new-causes-invalidparameterdependency-message-brackets.md, both of which cover the OTHER (bare-name) operations and neither of which covers the CreateVolume path or carries this check's replay key.

Emulator: answers the correct status and the correct code InvalidParameterDependency, but the message "The parameter KmsKeyId requires the parameter Encrypted to be set." — the square brackets around the member name are absent. Everything else about the refusal is right: the call is refused and the check's follow-up read shows no stray volume tagged for the refused call.

Why: the error message is part of the refusal contract. A client that matches AWS's exact CreateVolume refusal text — an SDK error matcher, a CloudFormation resource-handler reason string, a runbook or a retry classifier keyed on the message — does not recognise the refusal even though the code is right, and a client written against the emulator's text breaks against real AWS. Because the two wordings for this error class are per-operation, a fix must not simply unify them: CreateVolume keeps the bracketed form while RunInstances/CopyImage/CopySnapshot keep the bare form.

Fix: the CreateVolume handler's parameter-dependency validation and the message it constructs (the shared EC2 dependency-refusal formatter, if the earlier fix routed CreateVolume onto the bare-name template used by the CopyImage/CopySnapshot/RunInstances paths — that would explain the regression). Re-verify that the sibling operations keep the bare-name wording after the change.

Traces: cloudtrail__ebs__ec2__kms.create-volume-naming-a-key-without-the-encrypted-flag-rejected-and-no-data-key-is-generated.

## Evidence
Failing check cloudtrail__ebs__ec2__kms.create-volume-naming-a-key-without-the-encrypted-flag-rejected-and-no-data-key-is-generated [mismatch]:

check_cloudtrail__ebs__ec2__kms_create_volume_naming_a_key_without_the_encrypted_flag_rejected_and_no_data_key_is_generated.py, line 217, in run
    assert refused == (
AssertionError: CreateVolume naming a key with Encrypted false answered ('InvalidParameterDependency', 'The parameter KmsKeyId requires the parameter Encrypted to be set.')

expected: ('InvalidParameterDependency', 'The parameter [KmsKeyId] requires the parameter Encrypted to be set.')
actual:   ('InvalidParameterDependency', 'The parameter KmsKeyId requires the parameter Encrypted to be set.')

HTTP status (400) and error code (InvalidParameterDependency) match; only the message text diverges.

Message anatomy — fixed text: 'The parameter [' ... '] requires the parameter Encrypted to be set.'; variable part: the dependent member name supplied in the request ('KmsKeyId'). No id, ARN, region, account, timestamp or request id appears in the message, so nothing in it is per-run.

Prior filing: 20261216T202136Z-...-wrong-invalidparameterdependency-text.md (status fixed) recorded 'Cause 1 — expected (InvalidParameterDependency, The parameter [KmsKeyId] requires the parameter Encrypted to be set.); actual (InvalidParameterDependency, The parameter KmsKeyId requires the parameter Encrypted to be set.)' for this same check id. The replay reproduces that exact expected/actual pair.

## Steps to Reproduce
1. kms.CreateKey (symmetric, ENCRYPT_DECRYPT) twice: one key for the snapshot, one to name on the volume.
2. ebs.StartSnapshot(VolumeSize=1, Encrypted=true, KmsKeyArn=<snapshot key arn>), ebs.PutSnapshotBlock(BlockIndex=0, 524288 bytes, SHA256 checksum), ebs.CompleteSnapshot(ChangedBlocksCount=1, LINEAR aggregation); wait for ec2.DescribeSnapshots to read State='completed'.
3. ec2.DescribeAvailabilityZones to pick an available zone.
4. ec2.CreateVolume(AvailabilityZone=<zone>, SnapshotId=<snap>, VolumeType='gp3', Encrypted=false, KmsKeyId=<named key arn>, TagSpecifications=[{ResourceType:'volume', Tags:[{Key:'sim2real', Value:<tag>}]}]).
5. Read the error code and the error message. Expect code InvalidParameterDependency with message 'The parameter [KmsKeyId] requires the parameter Encrypted to be set.'; observe the same code with the brackets around KmsKeyId missing.
6. Re-replay the check id in trace_ids to confirm the fix, and re-replay ec2__kms.copy-image-kms-key-without-encrypted-flag-rejected / ec2__kms.copy-snapshot-kms-key-without-encrypted-flag-rejected to confirm those operations still emit the BARE member name.
