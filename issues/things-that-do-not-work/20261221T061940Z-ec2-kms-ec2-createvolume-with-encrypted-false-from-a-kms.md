Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__kms.volume-from-kms-encrypted-snapshot-with-encryption-off-rejected
Issue-Key: ec2__kms.volume-from-kms-encrypted-snapshot-with-encryption-off-rejected|_refusal#20|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.kms#TrentService
Issue-Commit: 0aca573bb0aa42d604fdcec1cccf4b110d6fa462

# EC2: CreateVolume with Encrypted=false from a KMS-encrypted snapshot is accepted and silently returns an encrypted volume

> _Note: this issue was identified against the code base at commit `0aca573bb0aa42d604fdcec1cccf4b110d6fa462`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateVolume

## Description
Cause 1 of 1: CreateVolume does not validate the requested Encrypted value against the source snapshot's encryption state.
AWS: recorded behavior only — the EC2 Smithy model declares no errors for CreateVolume (`CreateVolume.errors: []`) and types `Encrypted` as a plain boolean and `SnapshotId` as a plain id, so the consistency rule is enforced only at runtime. AWS refuses a CreateVolume that names an encrypted SnapshotId together with Encrypted=false with HTTP 400, error code `InvalidParameterCombination`, and the message `EncryptedVolume parameter [false] is inconsistent with snapshot encryption state [true]`. Fixed text: `EncryptedVolume parameter [` … `] is inconsistent with snapshot encryption state [` … `]`; the variable parts are the Encrypted value taken from the request and the source snapshot's encryption state taken from the emulator's state. Nothing is created.
Emulator: answers HTTP 200 and creates the volume anyway, ignoring Encrypted=false — the created volume reads back `Encrypted: true` with the snapshot's `KmsKeyId`, and the volume is listed among the restores of that snapshot.
Why: the request is over-permissive in the direction that loses a safety property. A client that relies on AWS refusing an encryption downgrade gets a volume it never asked to be encrypted (and, in the inverse reading, believes it successfully created an unencrypted volume from encrypted data); the refusal path that the client's error handling depends on never fires, and the extra volume leaks into the account.
Fix: the CreateVolume handler's validation — compare the requested `Encrypted` against the encryption state of the snapshot named by `SnapshotId` before any volume is allocated, and refuse with InvalidParameterCombination instead of creating.
Traces: ec2__kms.volume-from-kms-encrypted-snapshot-with-encryption-off-rejected.

## Evidence
Expected: refusal ('InvalidParameterCombination', 'EncryptedVolume parameter [false] is inconsistent with snapshot encryption state [true]') and no volume restored from the snapshot.

Actual (emulator): HTTP 200 from CreateVolume(AvailabilityZone=<az>, SnapshotId=<encrypted snap>, VolumeType='gp3', Encrypted=False):
  AssertionError: the call was expected to be refused but returned {... 'VolumeId': 'vol-...', 'SnapshotId': 'snap-...', 'State': 'creating', 'Encrypted': True, 'KmsKeyId': 'arn:aws:kms:<region>:<account>:key/<key id>', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}

Note the response carries Encrypted=True and the snapshot's KmsKeyId even though the request set Encrypted=False.

## Steps to Reproduce
1. kms:CreateKey to get a customer managed key.
2. ec2:CreateVolume(AvailabilityZone=<az>, Size=1, VolumeType='gp3', Encrypted=True, KmsKeyId=<key>) and wait for 'available'.
3. ec2:CreateSnapshot of that volume; wait for 'completed' and confirm it reads Encrypted=True with the customer key ARN.
4. ec2:CreateVolume(AvailabilityZone=<az>, SnapshotId=<that snapshot>, VolumeType='gp3', Encrypted=False).
   Expected: 400 InvalidParameterCombination 'EncryptedVolume parameter [false] is inconsistent with snapshot encryption state [true]' and no volume created.
   Observed: 200 with a volume whose Encrypted=true and KmsKeyId is the snapshot's key.
5. ec2:DescribeVolumes filtered by snapshot-id — the refused restore is listed.
