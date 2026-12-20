Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__ec2__kms.volume-naming-a-key-without-the-encrypted-flag-rejected-and-audited-with-its-code
Issue-Key: cloudtrail__ec2__kms.volume-naming-a-key-without-the-encrypted-flag-rejected-and-audited-with-its-code|run#23|AssertionError|assert vol["Encrypted"] is True and vol.get("KmsKeyId") == managed, (
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.ec2#AmazonEC2 com.amazonaws.kms#TrentService
Issue-Commit: 02e9ac9de86f6f7258f2cd04ce26f263e0827fc9

# cloudtrail__ec2__kms: a volume created with KmsKeyId='alias/aws/ebs' reads back as that alias instead of the AWS-managed EBS key's ARN

> _Note: this issue was identified against the code base at commit `02e9ac9de86f6f7258f2cd04ce26f263e0827fc9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeVolumes

## Description
One root cause, grounded in one failing behavioral check.

Cause 1 of 1: DescribeVolumes echoes the alias string the CreateVolume request used rather than the resolved key ARN, including for the AWS-managed EBS key alias.
  AWS: recorded behavior only (the EC2 model types Volume.KmsKeyId as a plain string). CreateVolume resolves whatever key reference it is given — alias name, alias ARN, bare key id or key ARN — and the volume thereafter reports the RESOLVED key ARN 'arn:aws:kms:<region>:<account>:key/<key id>'. For KmsKeyId='alias/aws/ebs' with Encrypted=True, the volume's KmsKeyId equals the ARN that kms.describe_key(KeyId='alias/aws/ebs') reports as KeyMetadata.Arn, not the alias string.
  Emulator: the volume is created and reaches 'available' with Encrypted=True, but DescribeVolumes answers KmsKeyId='alias/aws/ebs' — the request's own reference form — instead of the AWS-managed EBS key ARN the same emulator's kms.describe_key returns for that alias.
  Why: a client correlating a volume to its key by ARN — the form every other AWS surface (KMS, CloudTrail, Config, cost/usage) returns — never matches, so key-usage inventories, 'which volumes use the AWS-managed key vs a CMK' reports and grant/ARN-keyed tooling mis-group or fail to resolve the key.
  Fix: the ec2 CreateVolume/DescribeVolumes key-reference resolution — resolve the reference to a key ARN at create time, store the ARN in volume state, and project that in DescribeVolumes instead of the request string. The open issue 20261127T103003Z-ec2-kms-describevolumes-echoes-the-kmskeyid-reference-form.md reports the same resolution gap for customer aliases and bare key ids under a different check; it does not carry this check's replay key, so this check is filed here and should be re-replayed with it.
  Traces: cloudtrail__ec2__kms.volume-naming-a-key-without-the-encrypted-flag-rejected-and-audited-with-its-code.

## Evidence
cloudtrail__ec2__kms.volume-naming-a-key-without-the-encrypted-flag-rejected-and-audited-with-its-code — AssertionError: control volume Encrypted=True KmsKeyId='alias/aws/ebs', expected 'arn:aws:kms:us-west-2:<account>:key/<aws-managed ebs key id>'.

The refusal arm of the same check passes (CreateVolume with KmsKeyId and no Encrypted is answered InvalidParameterDependency 'The parameter [KmsKeyId] requires the parameter Encrypted to be set.'); only the control volume's read-back key reference diverges. Expected: Volume.KmsKeyId == kms.describe_key(KeyId='alias/aws/ebs')['KeyMetadata']['Arn'] (shape 'arn:aws:kms:<region>:<account>:key/<uuid>'). Actual: the literal alias 'alias/aws/ebs'. (The particular key uuid in the message is this run's value, not part of the requirement.)

## Steps to Reproduce
1. kms.describe_key(KeyId='alias/aws/ebs') and note KeyMetadata.Arn.
2. ec2.create_volume(AvailabilityZone=<az>, Size=1, VolumeType='gp3', Encrypted=True, KmsKeyId='alias/aws/ebs').
3. Wait for the volume to reach 'available', then ec2.describe_volumes(VolumeIds=[<id>]).
4. Observe KmsKeyId='alias/aws/ebs'; AWS reports the resolved 'arn:aws:kms:<region>:<account>:key/<id>' from step 1.
