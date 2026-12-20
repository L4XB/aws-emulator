Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__ebs__ec2__kms.attaching-an-encrypted-volume-records-a-grant-scoped-to-that-volume
Issue-Key: cloudtrail__ebs__ec2__kms.attaching-an-encrypted-volume-records-a-grant-scoped-to-that-volume|_poll#27|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.ebs#Ebs com.amazonaws.ec2#AmazonEC2 com.amazonaws.kms#TrentService
Issue-Commit: c58add9b9bf73808622cefb53d001ca71f5dd949

# Attaching a CMK-encrypted EBS volume creates no KMS grant for the instance, so no volume-scoped Decrypt grant is listed and no CreateGrant is audited

> _Note: this issue was identified against the code base at commit `c58add9b9bf73808622cefb53d001ca71f5dd949`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AttachVolume

## Description
Cause 1 of 1 — EC2's AttachVolume performs no KMS grant creation for a volume encrypted under a customer managed key.
AWS: when a volume encrypted under a customer managed key is attached to an instance, EC2 creates a grant on that key on the caller's behalf (documented at https://docs.aws.amazon.com/kms/latest/developerguide/services-ebs.html and https://docs.aws.amazon.com/ebs/latest/userguide/how-ebs-encryption-works.html). The grant allows `Decrypt` only, is constrained by an EncryptionContextSubset of `aws:ebs:id` = the volume id, names the instance's infrastructure session as grantee principal (`arn:aws:sts::<account>:assumed-role/aws:ec2-infrastructure/<instance-id>`) and names `ec2.<region>.amazonaws.com` as retiring principal. KMS ListGrants(KeyId=<key>) lists that grant while the volume is attached, and CloudTrail records the matching CreateGrant management event on the key with those same requestParameters and no errorCode. Recorded behavior only for the exact grantee-ARN form (the KMS Smithy model does not describe EBS's service integration); the AttachVolume Smithy model says nothing about grants.
Emulator: AttachVolume stores an attachment and nothing else — `services/service-com-amazonaws-ec2-amazonec2/src/ops/attach_volume.rs` resolves the instance and the volume, validates device/zone/limits, pushes an `attaching` attachment onto the volume record and reads it back; there is no KMS interaction anywhere in the handler, and its module doc enumerates the operation's whole contract without mentioning a grant. Consequently KMS ListGrants on the volume's key returns no grant scoped to `aws:ebs:id` = <volume id> for the life of the attachment, and no CreateGrant record ever appears in CloudTrail for that key. The check therefore never reaches a verdict — it polls for the volume-scoped grant (300 s budget) and then for the audited CreateGrant, and is killed at the harness's 60 s limit with no assertion reached.
Why: a client that proves an instance may decrypt a volume by listing the key's grants, or that audits who was granted Decrypt on a CMK and with what constraint, sees nothing: least-privilege reviews read the key as unused by EC2, grant-retirement/cleanup logic finds nothing to retire, and a control that asserts the grant is scoped to exactly one volume cannot distinguish 'correctly scoped' from 'absent'. Polling for the grant blocks rather than failing fast.
Fix: the AttachVolume handler (`services/service-com-amazonaws-ec2-amazonec2/src/ops/attach_volume.rs`) — on admitting an attach of a volume whose `Encrypted` is true and whose `KmsKeyId` is a customer managed key, create the Decrypt-only grant in KMS state with the `aws:ebs:id` EncryptionContextSubset constraint, the instance-infrastructure grantee and EC2's retiring principal, and emit the corresponding CreateGrant audit record; the detach/terminate path must retire it.
Traces: cloudtrail__ebs__ec2__kms.attaching-an-encrypted-volume-records-a-grant-scoped-to-that-volume.

## Evidence
cloudtrail__ebs__ec2__kms.attaching-an-encrypted-volume-records-a-grant-scoped-to-that-volume:
  Error: Check timed out after 60.0s — the check blocks in `_poll(lambda: _volume_grants(kms, key_arn, volume_id), bool, 'a key grant scoped to the attached volume', limit_s=300.0)` and then in `_grant_record(...)`, neither of which can ever be satisfied.

Expected after ec2.attach_volume(VolumeId=<vol>, InstanceId=<i>, Device='/dev/sdf') on a volume restored from a snapshot encrypted under <key-arn>:
  - kms.list_grants(KeyId=<key-arn>) contains exactly one grant with Constraints.EncryptionContextSubset['aws:ebs:id'] == <vol> and Operations == ['Decrypt'];
  - cloudtrail.lookup_events(LookupAttributes=[{ResourceName: <key-arn>}]) contains a CreateGrant record with requestParameters.operations == ['Decrypt'], requestParameters.keyId == <key-arn>, requestParameters.constraints.encryptionContextSubset['aws:ebs:id'] == <vol>, requestParameters.granteePrincipal matching 'arn:aws:sts::<account>:assumed-role/aws:ec2-infrastructure/<i>', requestParameters.retiringPrincipal == 'ec2.<region>.amazonaws.com', and no errorCode.
Actual: no such grant and no such audit record exist. Source evidence: services/service-com-amazonaws-ec2-amazonec2/src/ops/attach_volume.rs lines 193-451 (the whole `handle` body) touches only EC2 volume/instance state — no KMS grant is created and no audit record is emitted.

## Steps to Reproduce
1. kms.create_key(...) -> <key-arn>.
2. Via the EBS direct APIs, ebs.start_snapshot(VolumeSize=1, Encrypted=True, KmsKeyArn=<key-arn>), put_snapshot_block, complete_snapshot; wait until ec2.describe_snapshots reports State='completed' -> <snap>.
3. Create a VPC and subnet in an AZ offering t3.micro and ec2.run_instances(...) there; wait for 'running' -> <i>.
4. ec2.create_volume(AvailabilityZone=<az>, SnapshotId=<snap>, VolumeType='gp3'); wait for 'available' (reads Encrypted=True, KmsKeyId=<key-arn>) -> <vol>.
5. ec2.attach_volume(VolumeId=<vol>, InstanceId=<i>, Device='/dev/sdf'); wait until DescribeVolumes reports State='in-use' / attachment 'attached'.
6. kms.list_grants(KeyId=<key-arn>).
   Expected: one grant, Operations=['Decrypt'], Constraints.EncryptionContextSubset={'aws:ebs:id': <vol>}.
   Actual: no grant scoped to the volume, for as long as the attachment lasts.
7. cloudtrail.lookup_events(LookupAttributes=[{'AttributeKey':'ResourceName','AttributeValue':<key-arn>}]).
   Expected: a CreateGrant record as described in Evidence.
   Actual: none.
