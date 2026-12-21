Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ebs__ec2__kms.start-snapshot-kms-key-with-encryption-off-rejected ebs__ec2__kms.direct-api-snapshot-under-a-customer-key-restores-a-volume-under-that-key
Issue-Key: ebs__ec2__kms.start-snapshot-kms-key-with-encryption-off-rejected|run#10|AssertionError|raise AssertionError(
Issue-Key: ebs__ec2__kms.direct-api-snapshot-under-a-customer-key-restores-a-volume-under-that-key|run#30|AssertionError|assert (vol["Encrypted"], vol.get("KmsKeyId"), vol.get("SnapshotId"), vol["Size"]) == (
Issue-Finder-Service: com.amazonaws.ebs#Ebs
Issue-Trace-Services: com.amazonaws.ebs#Ebs com.amazonaws.ec2#AmazonEC2 com.amazonaws.kms#TrentService
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# ebs__ec2__kms: 2 net-new causes — StartSnapshot accepts Encrypted=false together with KmsKeyArn, and a volume restored from a customer-key snapshot reports no KmsKeyId

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSnapshot

## Description
Two independent defects on the EBS/EC2/KMS encryption path, grounded in the failing behavioral checks under the suite's `### ebs__ec2__kms` heading.

Cause 1 of 2: StartSnapshot accepts Encrypted=false together with a KmsKeyArn instead of refusing the contradiction.
AWS: Smithy (com.amazonaws.ebs#StartSnapshot) models both Encrypted (boolean) and KmsKeyArn (@length 1..2048, pattern ^arn:aws[a-z\-]*:kms:.*:[0-9]{12}:key/, @sensitive) as optional, and models ValidationException (httpError 400). The recording shows AWS refusing the pair with code ValidationException and the message `Encrypt cannot be false when KmsKeyArn is specified` — fixed text, no variable parts — and creating no snapshot. The same request with Encrypted=true is accepted, echoes KmsKeyArn, and the completed snapshot is reported by EC2 as Encrypted=true with KmsKeyId equal to that key ARN.
Emulator: returns 201 with a pending snapshot that carries both `KmsKeyArn` and `SseType: 'sse-kms'` even though the request said Encrypted=false, leaving a tagged snapshot behind.
Why: a caller gets an encrypted snapshot while having explicitly asked for an unencrypted one, so the request's stated intent and the resource's actual encryption state disagree, and the contradiction a client is written to catch is never reported.
Fix: the Encrypted/KmsKeyArn cross-member validation in the EBS StartSnapshot handler's validation, before any snapshot is created.
Traces: ebs__ec2__kms.start-snapshot-kms-key-with-encryption-off-rejected.

Cause 2 of 2: a volume restored from a direct-API snapshot encrypted under a customer key is marked encrypted but names no key.
AWS: recorded behavior only. The recording shows a snapshot started with Encrypted=true and KmsKeyArn=<customer key> and sealed with CompleteSnapshot; CreateVolume from it yields a volume that DescribeVolumes reports with Encrypted=true, Size equal to the snapshot's VolumeSize, SnapshotId equal to that snapshot, and KmsKeyId equal to the snapshot's customer key ARN — the restore inherits the source snapshot's key.
Emulator: DescribeVolumes reports the restored volume as Encrypted=true, correct SnapshotId and Size, but KmsKeyId absent (None) — the snapshot's key is not propagated onto the restored volume.
Why: a client cannot tell which CMK protects the volume, so key-scoped access checks, grant creation for an attaching instance, and any audit that joins volumes to keys all fail or fall back to the account default key; an encrypted-with-unknown-key volume is also indistinguishable from one under the AWS-managed key.
Fix: the KmsKeyId propagation from the source snapshot into the volume record, in the EC2 CreateVolume handler's state write (the DescribeVolumes serializer already emits the field when present).
Note: the open issue 20261216T202136Z-cloudtrail-ebs-ec2-kms-ebs-ec2-encrypted-volume-paths-wrong-invalidparameterdependency-text.md describes a related "restore loses the snapshot's key" symptom under the cloudtrail__ebs__ec2__kms heading; this check is not marked as owned by it and is filed separately so the ebs__ec2__kms replay key is carried.
Traces: ebs__ec2__kms.direct-api-snapshot-under-a-customer-key-restores-a-volume-under-that-key.

## Evidence
Cause 1 — ebs__ec2__kms.start-snapshot-kms-key-with-encryption-off-rejected:
  expected refusal ('ValidationException', 'Encrypt cannot be false when KmsKeyArn is specified')
  actual   AssertionError: StartSnapshot with Encrypted=false and a KMS key was accepted: {'HTTPStatusCode': 201, 'SnapshotId': 'snap-01fb690bec70774aa', 'Status': 'pending', 'VolumeSize': 1, 'BlockSize': 524288, 'KmsKeyArn': 'arn:aws:kms:us-west-2:000000000000:key/<uuid>', 'SseType': 'sse-kms'}

Cause 2 — ebs__ec2__kms.direct-api-snapshot-under-a-customer-key-restores-a-volume-under-that-key:
  expected (Encrypted, KmsKeyId, from-snapshot, Size) == (True, <snapshot's customer key ARN>, True, 1)
  actual   AssertionError: the volume restored from the direct-API snapshot reads Encrypted=True KmsKeyId=None from-snapshot=True Size=1; expected 1 GiB under the customer key

## Steps to Reproduce
Cause 1: key = kms.create_key()['KeyMetadata']; arn = kms.describe_key(KeyId=key['KeyId'])['KeyMetadata']['Arn']; then ebs.start_snapshot(VolumeSize=1, Encrypted=False, KmsKeyArn=arn, Tags=[{'Key':'sim2real','Value':'x'}]). AWS refuses with ValidationException; the emulator returns 201.

Cause 2: create a customer CMK; sid = ebs.start_snapshot(VolumeSize=1, Encrypted=True, KmsKeyArn=<key arn>)['SnapshotId']; put block 0; ebs.complete_snapshot(SnapshotId=sid, ChangedBlocksCount=1); wait until ec2.describe_snapshots reports 'completed'; vol = ec2.create_volume(SnapshotId=sid, AvailabilityZone=<az>); then ec2.describe_volumes(VolumeIds=[vol]) and read Encrypted and KmsKeyId.
