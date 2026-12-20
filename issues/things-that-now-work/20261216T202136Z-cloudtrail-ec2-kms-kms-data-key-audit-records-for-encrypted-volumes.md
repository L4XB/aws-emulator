Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__ec2__kms.encrypted-volume-data-key-is-generated-under-the-volume-id-encryption-context cloudtrail__ec2__kms.volume-naming-a-key-without-the-encrypted-flag-rejected-and-audited-with-its-code
Issue-Key: cloudtrail__ec2__kms.encrypted-volume-data-key-is-generated-under-the-volume-id-encryption-context|run#23|AssertionError|assert contexts == [("kms.amazonaws.com", {"aws:ebs:id": volume_id})], (
Issue-Key: cloudtrail__ec2__kms.volume-naming-a-key-without-the-encrypted-flag-rejected-and-audited-with-its-code|run#17|AssertionError|assert got == (_CODE, _MESSAGE), f"a key without Encrypted was answered {got!r}"
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.ec2#AmazonEC2 com.amazonaws.kms#TrentService
Issue-Commit: db62a63a29ba7078a650bae01b9dc7103edd4af0

# KMS data-key audit records for encrypted volumes carry no encryption context, and CreateVolume's dependency message is unbracketed (2 causes)

> _Note: this issue was identified against the code base at commit `db62a63a29ba7078a650bae01b9dc7103edd4af0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GenerateDataKeyWithoutPlaintext

## Description
Two net-new root causes in cloudtrail__ec2__kms. Each must be closed before submitting.

Cause 1 of 2: the CloudTrail record for the data-key request behind an encrypted volume has no encryptionContext.
AWS: creating an encrypted volume under a CMK makes EBS request a data key from KMS under that key with the encryption context {"aws:ebs:id": "<volume id>"}, and the CloudTrail record (eventSource kms.amazonaws.com) carries that context in requestParameters.encryptionContext. Recorded behavior only.
Emulator: the record exists with eventSource kms.amazonaws.com but its encryption context is absent — the check reads [('kms.amazonaws.com', None)] where it expects one entry bound to the volume id.
Why: a client cannot tie a data-key request to the volume it protects, so key-usage auditing and any condition keyed on the EBS encryption context are unverifiable.
Fix: the EBS/EC2 volume-creation path must pass the aws:ebs:id encryption context to KMS, and the CloudTrail record serializer for the KMS data-key operations must include requestParameters.encryptionContext.
Traces: cloudtrail__ec2__kms.encrypted-volume-data-key-is-generated-under-the-volume-id-encryption-context.

Cause 2 of 2: CreateVolume's KmsKeyId-without-Encrypted refusal uses the wrong message.
AWS: refused with code InvalidParameterDependency and the fixed message "The parameter [KmsKeyId] requires the parameter Encrypted to be set." — the member name is bracketed.
Emulator: same code, message "The parameter KmsKeyId requires the parameter Encrypted to be set." (brackets missing).
Why: a client matching the documented text treats a correct refusal as an unknown one; the audited errorMessage diverges too.
Fix: the CreateVolume parameter-dependency validation's message.
Traces: cloudtrail__ec2__kms.volume-naming-a-key-without-the-encrypted-flag-rejected-and-audited-with-its-code.

## Evidence
Cause 1 — expected [('kms.amazonaws.com', {'aws:ebs:id': '<volume id>'})]; actual [('kms.amazonaws.com', None)].
Cause 2 — expected ('InvalidParameterDependency','The parameter [KmsKeyId] requires the parameter Encrypted to be set.'); actual ('InvalidParameterDependency','The parameter KmsKeyId requires the parameter Encrypted to be set.').

## Steps to Reproduce
Cause 1: create a CMK, CreateVolume with Encrypted=True and KmsKeyId=<key>, then read the KMS data-key records for that key from cloudtrail and inspect requestParameters.encryptionContext.
Cause 2: ec2 CreateVolume with KmsKeyId set and Encrypted=False and compare the Error.Message.
