Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-copy-volumes-error-handling
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-copy-volumes-error-handling ec2-image-copy-and-fpga-invalid-input-errors ec2-copy-ami-cross-region-workflow ec2-asghc-traj-describe-launch-template-versions-version-mistakes ec2-page-describe-launch-template-versions-two-pages ec2-pip-traj-secondary-ip-request-mistakes
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CopyVolumes|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CopyVolumes|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CopyImage|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CopyImage|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeLaunchTemplateVersions|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|AssignPrivateIpAddresses|4xx->4xx|$.Response.Errors.Error.Message
Issue-Commit: 2c4d8eb63f4c49d4dbdcef3f969a4694a0c5667c

# ec2 input-validation refusals carry the wrong error code and emulator-authored message text

> _Note: this issue was identified against the code base at commit `2c4d8eb63f4c49d4dbdcef3f969a4694a0c5667c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyVolumes

## Description
Five net-new clusters show the same defect in different ec2 request-validation paths: the refusal happens with the right HTTP status but the emulator classifies it under its own error code and/or writes its own message text instead of AWS's wording for that error class. EC2 uses the ec2Query protocol and the Smithy model declares no modeled errors for any of these operations (errors: [] for CopyVolumes, CopyImage, DescribeLaunchTemplateVersions and AssignPrivateIpAddresses), so the code/message requirements below are taken from the recorded responses; the fixed text of each message is quoted and its variable parts are named. None of these clusters is owned by an open issue (owned_by=[]) and none is blocked by an unimplemented operation (stub_path="").

Cause 1 of 5: CopyVolumes classifies a malformed volume id as a lookup miss.
AWS: 400 with Response.Errors.Error.Code 'InvalidVolumeID.Malformed' and message "The volume ID '<volume-id>' is malformed" - fixed text "The volume ID '" ... "' is malformed", the single variable part being the SourceVolumeId value exactly as it arrived in the request. Smithy: CopyVolumes.SourceVolumeId targets VolumeId and is required; CopyVolumes declares no modeled errors, so this is recorded behavior only.
Emulator: 400 with Code 'InvalidVolume.NotFound' and message "The volume '<volume-id>' does not exist." - it skips the id-syntax check and reports the result of a state lookup instead.
Why: the two codes mean opposite things to a client. 'InvalidVolume.NotFound' says the request was well formed and the volume is simply absent, so retry/creation logic and SDK error matchers treat it as a transient or recoverable state; 'InvalidVolumeID.Malformed' says the caller's input can never work. A client keyed on the code retries forever or never surfaces the real input bug.
Fix: CopyVolumes' input validation - validate the volume-id syntax before the state lookup and emit the malformed classification and message from there.
Traces: ec2-copy-volumes-error-handling#task#1 (the cluster also covers ec2-copy-volumes-error-handling#task#2).

Cause 2 of 5: CopyImage reports a missing cross-region source AMI with the wrong code and message class.
AWS: 400 with Code 'InvalidRequest' and message "Source AMI <source-image-id> not found in region <source-region>" - fixed text "Source AMI " ... " not found in region ", variable parts being the request's SourceImageId and SourceRegion. Smithy: CopyImage.SourceImageId and CopyImage.SourceRegion are both required members; CopyImage declares no modeled errors (recorded behavior only).
Emulator: 400 with Code 'InvalidAMIID.NotFound' and message "The image id '[<source-image-id>]' does not exist" - the local DescribeImages-style not-found error, which also brackets the id and never mentions the source region.
Why: for a cross-region copy the distinction is the whole diagnosis: AWS says the AMI is not visible in the SOURCE region named in the request, while the emulator says the AMI id does not exist at all. A client that keys on InvalidAMIID.NotFound retries in the wrong region or deletes its AMI mapping.
Fix: CopyImage's validation/handler path for resolving SourceImageId within SourceRegion.
Traces: ec2-image-copy-and-fpga-invalid-input-errors#task#1.

Cause 3 of 5: CopyImage's malformed-id message echoes a normalized identifier instead of the one supplied.
AWS: 400 with message 'Invalid id: "<value exactly as supplied>"' - fixed text 'Invalid id: "' ... '"', the variable part being the raw request value, not a cleaned-up form of it. Recorded behavior only (no modeled errors).
Emulator: it pads the supplied 16-hex-digit id out to the canonical 17-digit width before formatting the message, so the quoted identifier is not the one the client sent (recording: expected 'Invalid id: "ami-0123456789abcdef"', emulator 'Invalid id: "ami-0123456789abcdef0"').
Why: the message exists so a caller can find the bad value in its own input. Echoing a repaired identifier makes the error unactionable - the string the client grep for is absent - and it implies the emulator accepted a width it should have rejected.
Fix: CopyImage's id validation/message formatting - echo the request value verbatim and do not normalize before reporting.
Traces: ec2-copy-ami-cross-region-workflow#task#3.

Cause 4 of 5: DescribeLaunchTemplateVersions rejects a bad version token with emulator-authored prose.
AWS: 400 with message "Invalid launch template version: either '$Default', '$Latest', or a numeric version are allowed." - entirely fixed text, no variable parts. Smithy: DescribeLaunchTemplateVersions.Versions targets VersionStringList; the operation declares no modeled errors (recorded behavior only).
Emulator: 400 with the same error code but the message "Invalid value 'latest' for version. Valid values are $Latest, $Default, and numbers" - its own sentence, which echoes the offending token and lists the alternatives in a different form.
Why: the message is part of the contract clients log, match and surface to users. A different sentence breaks message-matching tests and translations, and the altered wording states the rule less precisely than AWS does.
Fix: DescribeLaunchTemplateVersions' version-token validation message.
Traces: ec2-asghc-traj-describe-launch-template-versions-version-mistakes#task#6 (the cluster also covers ec2-page-describe-launch-template-versions-two-pages#task#9).

Cause 5 of 5: AssignPrivateIpAddresses reports the mutual-exclusion rule as a two-parameter conflict.
AWS: 400 with message "You may specify one and only one of privateIpAddressSet or secondaryPrivateIpAddressCount or ipv4Prefixes or ipv4PrefixCount, but not more than one of them." - fixed text naming all four mutually exclusive inputs, no variable parts. Smithy: AssignPrivateIpAddresses input carries PrivateIpAddresses (xmlName privateIpAddress), SecondaryPrivateIpAddressCount, Ipv4Prefixes and Ipv4PrefixCount; no modeled errors (recorded behavior only).
Emulator: 400 with "The parameter privateIpAddress cannot be used with the parameter secondaryPrivateIpAddressCount" - a pairwise message that names only the two members present in this request.
Why: the AWS message states the actual rule (at most one of four), so a client can correct its request in one step; the pairwise sentence suggests only that one pair conflicts, so a caller that swaps in ipv4PrefixCount hits the same refusal again.
Fix: AssignPrivateIpAddresses' input validation - one mutual-exclusion check across the four members with AWS's single message.
Traces: ec2-pip-traj-secondary-ip-request-mistakes#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1 (expected and actual status agree in every cause; only the error code and/or message diverge):

Cause 1 - ec2-copy-volumes-error-handling#task#1 (CopyVolumes, 400 -> 400, affects task#1 and task#2):
  $.Response.Errors.Error.Code: expected 'InvalidVolumeID.Malformed', got 'InvalidVolume.NotFound'
  $.Response.Errors.Error.Message: expected "The volume ID 'vol-0123456789abcdef0' is malformed", got "The volume 'vol-0123456789abcdef0' does not exist."

Cause 2 - ec2-image-copy-and-fpga-invalid-input-errors#task#1 (CopyImage, 400 -> 400):
  $.Response.Errors.Error.Code: expected 'InvalidRequest', got 'InvalidAMIID.NotFound'
  $.Response.Errors.Error.Message: expected 'Source AMI ami-00000000 not found in region us-west-2', got "The image id '[ami-00000000]' does not exist"

Cause 3 - ec2-copy-ami-cross-region-workflow#task#3 (CopyImage, 400 -> 400):
  $.Response.Errors.Error.Message: expected 'Invalid id: "ami-0123456789abcdef"', got 'Invalid id: "ami-0123456789abcdef0"' (emulator appended a digit to reach the canonical 17-hex-character width before echoing it)

Cause 4 - ec2-asghc-traj-describe-launch-template-versions-version-mistakes#task#6 (DescribeLaunchTemplateVersions, 400 -> 400, affects this step and ec2-page-describe-launch-template-versions-two-pages#task#9):
  $.Response.Errors.Error.Message: expected "Invalid launch template version: either '$Default', '$Latest', or a numeric version are allowed.", got "Invalid value 'latest' for version. Valid values are $Latest, $Default, and numbers"

Cause 5 - ec2-pip-traj-secondary-ip-request-mistakes#task#6 (AssignPrivateIpAddresses, 400 -> 400):
  $.Response.Errors.Error.Message: expected 'You may specify one and only one of privateIpAddressSet or secondaryPrivateIpAddressCount or ipv4Prefixes or ipv4PrefixCount, but not more than one of them.', got 'The parameter privateIpAddress cannot be used with the parameter secondaryPrivateIpAddressCount'

Model check: smithy_query on services/service-com-amazonaws-ec2-amazonec2 reports errors: [] for CopyVolumes, CopyImage, DescribeLaunchTemplateVersions and AssignPrivateIpAddresses (ec2Query refusals are not modeled), so the codes and messages above are the recorded contract.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1 (representative): fixture ec2-copy-volumes-error-handling step task#1 - CopyVolumes with a malformed SourceVolumeId; compare Response.Errors.Error.Code/Message with the recording.
4. Cause 2: ec2-image-copy-and-fpga-invalid-input-errors#task#1 - CopyImage naming a source AMI that does not exist in SourceRegion.
5. Cause 3: ec2-copy-ami-cross-region-workflow#task#3 - CopyImage with a short (16 hex digit) AMI id; check the identifier quoted in the message.
6. Cause 4: ec2-asghc-traj-describe-launch-template-versions-version-mistakes#task#6 - DescribeLaunchTemplateVersions with version 'latest'.
7. Cause 5: ec2-pip-traj-secondary-ip-request-mistakes#task#6 - AssignPrivateIpAddresses with both privateIpAddress and secondaryPrivateIpAddressCount.
