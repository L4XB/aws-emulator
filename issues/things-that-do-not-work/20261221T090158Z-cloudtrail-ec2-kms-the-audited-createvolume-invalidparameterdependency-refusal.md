Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__ec2__kms.volume-naming-a-key-without-the-encrypted-flag-rejected-and-audited-with-its-code
Issue-Key: cloudtrail__ec2__kms.volume-naming-a-key-without-the-encrypted-flag-rejected-and-audited-with-its-code|run#17|AssertionError|assert got == (_CODE, _MESSAGE), f"a key without Encrypted was answered {got!r}"
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.ec2#AmazonEC2 com.amazonaws.kms#TrentService
Issue-Commit: eb0a2f3eaf0f609a4b34653a099fcd687f49721c

# cloudtrail__ec2__kms: the audited CreateVolume InvalidParameterDependency refusal drops the brackets around the member name

> _Note: this issue was identified against the code base at commit `eb0a2f3eaf0f609a4b34653a099fcd687f49721c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateVolume

## Description
Cause 1 of 1: CreateVolume with a KmsKeyId and no Encrypted flag is refused with the right code but a reworded message, which is also what CloudTrail then audits.
AWS: Smithy: `CreateVolume` (ec2Query) declares no modeled errors (`errors: []`); `Encrypted` and `KmsKeyId` are independent optional input members, so the dependency is a runtime rule. AWS answers HTTP 400, error code `InvalidParameterDependency`, message `The parameter [KmsKeyId] requires the parameter Encrypted to be set.` — fixed text `The parameter [` + `<member name>` + `] requires the parameter Encrypted to be set.`, with only the member name taken from the request. CloudTrail records the same call with `errorCode` = `Client.InvalidParameterDependency` (the fault side prefixed onto the API's code) and no `responseElements`.
Emulator: answers the right code with the message `The parameter KmsKeyId requires the parameter Encrypted to be set.` — the brackets around the member name are missing, so the audited errorMessage diverges too.
Why: a client or auditor that matches the refusal text (SDK error matcher, CloudTrail-based control that asserts the message, or a handler-reason comparison) does not recognise the refusal; the message is part of the error contract even when the code is right.
Fix: the CreateVolume handler's parameter-dependency validation and the shared `InvalidParameterDependency` message formatter it uses (the same text is then copied into the CloudTrail record).
Traces: cloudtrail__ec2__kms.volume-naming-a-key-without-the-encrypted-flag-rejected-and-audited-with-its-code. The open issues 20261220T132558Z-ec2-kms-the-invalidparameterdependency-refusal-on-runinstances-copyimage.md and 20261221T061940Z-ec2-4-net-new-causes-invalidparameterdependency-message-brackets.md discuss the same template for RunInstances/CopyImage/CopySnapshot under other service headings and assert the bare form there; neither carries this check's replay key.

## Evidence
cloudtrail__ec2__kms.volume-naming-a-key-without-the-encrypted-flag-rejected-and-audited-with-its-code:
  AssertionError: a key without Encrypted was answered ('InvalidParameterDependency', 'The parameter KmsKeyId requires the parameter Encrypted to be set.')
  expected: ('InvalidParameterDependency', 'The parameter [KmsKeyId] requires the parameter Encrypted to be set.')
  (the check then asserts the CloudTrail record carries errorCode 'Client.InvalidParameterDependency' and no responseElements)

## Steps to Reproduce
Replay the behavioral suite and re-run the check id in trace_ids.

1. Call CreateVolume(AvailabilityZone=<zone>, Size=1, VolumeType='gp3', Encrypted=false, KmsKeyId=<cmk>) — a key named with the Encrypted flag left false.
2. Read the error code and message; expect ('InvalidParameterDependency', 'The parameter [KmsKeyId] requires the parameter Encrypted to be set.').
3. Look the call up through CloudTrail LookupEvents and check errorCode == 'Client.InvalidParameterDependency' and responseElements absent.
