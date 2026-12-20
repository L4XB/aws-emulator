Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__ebs__ec2__kms.create-volume-naming-a-key-without-the-encrypted-flag-rejected-and-no-data-key-is-generated cloudtrail__ebs__ec2__kms.attaching-an-encrypted-volume-records-a-grant-scoped-to-that-volume cloudtrail__ebs__ec2__kms.volume-restored-under-a-second-key-generates-its-data-key-under-that-key
Issue-Key: cloudtrail__ebs__ec2__kms.create-volume-naming-a-key-without-the-encrypted-flag-rejected-and-no-data-key-is-generated|run#12|AssertionError|assert refused == (
Issue-Key: cloudtrail__ebs__ec2__kms.attaching-an-encrypted-volume-records-a-grant-scoped-to-that-volume|run#21|AssertionError|assert (vol["State"], vol.get("Encrypted"), vol.get("KmsKeyId")) == ("available", True, key_arn), (
Issue-Key: cloudtrail__ebs__ec2__kms.volume-restored-under-a-second-key-generates-its-data-key-under-that-key|_data_key_record#16|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.ebs#Ebs com.amazonaws.ec2#AmazonEC2 com.amazonaws.kms#TrentService
Issue-Commit: db62a63a29ba7078a650bae01b9dc7103edd4af0

# EBS/EC2 encrypted-volume paths: wrong InvalidParameterDependency text, restore loses the snapshot's key, and no data-key audit record (3 causes)

> _Note: this issue was identified against the code base at commit `db62a63a29ba7078a650bae01b9dc7103edd4af0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateVolume

## Description
Three net-new root causes in cloudtrail__ebs__ec2__kms. Each must be closed before submitting.

Cause 1 of 3: CreateVolume's KmsKeyId-without-Encrypted refusal uses the wrong message.
AWS: naming KmsKeyId with Encrypted=false is refused with the EC2 error code InvalidParameterDependency and the fixed message "The parameter [KmsKeyId] requires the parameter Encrypted to be set." — the member name is bracketed. No volume is created.
Emulator: the code is right and nothing is left behind, but the message is "The parameter KmsKeyId requires the parameter Encrypted to be set." — the brackets around the member name are missing.
Why: a client matching the documented text, or surfacing it, diverges on an otherwise correct refusal.
Fix: the CreateVolume parameter-dependency validation's message.
Traces: cloudtrail__ebs__ec2__kms.create-volume-naming-a-key-without-the-encrypted-flag-rejected-and-no-data-key-is-generated.

Cause 2 of 3: a volume restored from an encrypted snapshot does not carry the snapshot's CMK.
AWS: CreateVolume from an encrypted snapshot yields a volume whose DescribeVolumes reads State "available", Encrypted true and KmsKeyId equal to the key ARN the snapshot is encrypted under (unless another key is named). Recorded behavior only.
Emulator: the restored volume reads State='available' and Encrypted=True, but its KmsKeyId is not the snapshot's key (under-snapshot-key=False).
Why: a client that verifies which CMK protects a restored volume — the basis of key-scoped grants and of any compliance check on key usage — reads the wrong key.
Fix: the CreateVolume handler's key resolution from SnapshotId, and the volume state it stores.
Traces: cloudtrail__ebs__ec2__kms.attaching-an-encrypted-volume-records-a-grant-scoped-to-that-volume.

Cause 3 of 3: restoring a volume under a second CMK generates no auditable data key under that key.
AWS: creating a volume under a named CMK causes EBS to call KMS GenerateDataKeyWithoutPlaintext under that key with an encryption context naming the new volume (aws:ebs:id = <volume id>), and that KMS call is recorded in CloudTrail under eventSource kms.amazonaws.com. Recorded behavior only.
Emulator: no GenerateDataKeyWithoutPlaintext record under the volume's key naming the volume in its encryption context ever appears before the deadline.
Why: a client cannot prove which key protects which volume from the audit trail, and key-usage monitoring sees no activity for a key that is in use.
Fix: the EBS/EC2 volume-creation path's KMS call (and its encryption context), plus the CloudTrail recording of KMS data-key operations.
Traces: cloudtrail__ebs__ec2__kms.volume-restored-under-a-second-key-generates-its-data-key-under-that-key.

## Evidence
Cause 1 — expected ('InvalidParameterDependency','The parameter [KmsKeyId] requires the parameter Encrypted to be set.'); actual ('InvalidParameterDependency','The parameter KmsKeyId requires the parameter Encrypted to be set.').
Cause 2 — expected (State, Encrypted, KmsKeyId) == ('available', True, <snapshot key ARN>); actual "the restore reads State='available' Encrypted=True under-snapshot-key=False".
Cause 3 — expected a GenerateDataKeyWithoutPlaintext record under the volume's key whose encryptionContext names the volume id; actual "no GenerateDataKeyWithoutPlaintext under the volume's key named the volume in its encryption context before the deadline".

## Steps to Reproduce
Cause 1: ec2 CreateVolume with Encrypted=False and KmsKeyId set.
Cause 2: create an encrypted volume under a CMK, snapshot it, CreateVolume from that snapshot, then DescribeVolumes and compare KmsKeyId.
Cause 3: CreateVolume from the snapshot naming a second CMK, then look for the KMS GenerateDataKeyWithoutPlaintext record under that key with encryptionContext aws:ebs:id = <new volume id>.
