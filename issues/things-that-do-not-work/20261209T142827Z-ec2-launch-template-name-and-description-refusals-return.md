Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-create-launch-template-version-description-over-max
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-create-launch-template-version-description-over-max ec2-create-launch-template-version-length-ceilings ec2-launch-template-version-create-name-outside-charset ec2-delete-launch-template-name-over-max ec2-delete-launch-template-name-pattern-mismatch ec2-launch-template-versions-delete-name-outside-charset ec2-launch-template-versions-delete-name-over-128 ec2-launch-template-versions-describe-name-over-128 ec2-launch-template-versions-name-outside-its-character-set-refused ec2-modify-launch-template-name-length-ceiling ec2-modify-launch-template-name-pattern
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateLaunchTemplate|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateLaunchTemplate|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateLaunchTemplateVersion|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateLaunchTemplateVersion|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DeleteLaunchTemplate|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DeleteLaunchTemplate|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DeleteLaunchTemplateVersions|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DeleteLaunchTemplateVersions|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeLaunchTemplateVersions|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ModifyLaunchTemplate|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ModifyLaunchTemplate|4xx->4xx|$.Response.Errors.Error.Message
Issue-Related: 20261208T104503Z-ec2-input-validation-refusals-carry-the-wrong-error.md
Issue-Commit: 71c93715de9875e1e90b67013efca69713ad07f3

# ec2 launch-template name and description refusals return ValidationError instead of EC2 codes

> _Note: this issue was identified against the code base at commit `71c93715de9875e1e90b67013efca69713ad07f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLaunchTemplate

## Description
Every EC2 launch-template operation that takes a launchTemplateName or a versionDescription refuses an out-of-range value with the generic framework refusal `ValidationError` plus the Smithy constraint text ("1 validation error detected: Value '<value>' at '<member>' failed to satisfy constraint: ..."). EC2 refuses those same inputs with its own error code and its own fixed message. 6 causes.

Cause 1 of 6 - CreateLaunchTemplate, versionDescription longer than the limit.
AWS: Smithy: CreateLaunchTemplate.VersionDescription targets VersionDescription with @length min 0 max 255. EC2 refuses an over-length description with HTTP 400, error code `InvalidParameterValue`, message `Launch template version description must be less than 256 characters.` The whole message is fixed text; nothing in it comes from the request.
Emulator: HTTP 400 with code `ValidationError` and message `1 validation error detected: Value '<description>' at 'versionDescription' failed to satisfy constraint: Member must have length less than or equal to 255`.
Why: a client that branches on `InvalidParameterValue` (or matches EC2's wording) sees an unknown code and treats a well-understood input error as an unexpected failure; the message also echoes the rejected value, which EC2 does not do here.
Fix: the CreateLaunchTemplate handler's input validation in the ec2 service crate (services/service-com-amazonaws-ec2-amazonec2/src/ops/create_launch_template.rs) must emit EC2's refusal instead of letting the generic constraint validator answer.
Traces: ec2-create-launch-template-version-description-over-max#task#1.

Cause 2 of 6 - CreateLaunchTemplateVersion, launchTemplateName outside its length/charset.
AWS: HTTP 400, code `InvalidLaunchTemplateName.MalformedException`, message `A launch template name must be between 3 and 128 characters, and may contain letters, numbers, and the following characters: - ( ) . / _.` - entirely fixed text. The name rule is a service rule, not a modeled constraint (Smithy: CreateLaunchTemplate.LaunchTemplateName targets plain String with no length/pattern trait), so the emulator must implement the rule itself.
Emulator: HTTP 400, code `ValidationError`, message `1 validation error detected: Value '<name>' at 'launchTemplateName' failed to satisfy constraint: Member must have length less than or equal to 128`.
Why: the documented malformed-name code never appears, so retry/validation logic keyed on it never fires.
Fix: launch-template name validation shared by the launch-template handlers (services/service-com-amazonaws-ec2-amazonec2/src/ops/create_launch_template_version.rs).
Traces: ec2-create-launch-template-version-length-ceilings#task#3 (cluster also covers #task#4 and ec2-launch-template-version-create-name-outside-charset#task#3).

Cause 3 of 6 - DeleteLaunchTemplate, name over the maximum / outside the charset.
AWS: same refusal as cause 2: 400 `InvalidLaunchTemplateName.MalformedException` with the fixed message `A launch template name must be between 3 and 128 characters, and may contain letters, numbers, and the following characters: - ( ) . / _.`
Emulator: 400 `ValidationError` with the constraint text and the rejected name echoed.
Why: same as cause 2.
Fix: DeleteLaunchTemplate's validation (services/service-com-amazonaws-ec2-amazonec2/src/ops/delete_launch_template.rs).
Traces: ec2-delete-launch-template-name-over-max#task#2 (cluster also covers ec2-delete-launch-template-name-pattern-mismatch#task#2).

Cause 4 of 6 - DeleteLaunchTemplateVersions, name outside the charset.
AWS: 400 `InvalidLaunchTemplateName.MalformedException`, same fixed message.
Emulator: 400 `ValidationError`, message `1 validation error detected: Value '<name>' at 'launchTemplateName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9\\(\\)\\.\\-/_]+$`.
Why: same as cause 2.
Fix: DeleteLaunchTemplateVersions' validation (.../ops/delete_launch_template_versions.rs).
Traces: ec2-launch-template-versions-delete-name-outside-charset#task#4 (cluster also covers ec2-launch-template-versions-delete-name-over-128#task#4).

Cause 5 of 6 - DescribeLaunchTemplateVersions, name over 128 / outside charset.
AWS: 400 `InvalidLaunchTemplateName.MalformedException`, same fixed message.
Emulator: 400 `ValidationError` with the constraint text.
Why: same as cause 2.
Fix: DescribeLaunchTemplateVersions' validation (.../ops/describe_launch_template_versions.rs).
Traces: ec2-launch-template-versions-describe-name-over-128#task#3 (cluster also covers ec2-launch-template-versions-name-outside-its-character-set-refused#task#3 and #task#4).

Cause 6 of 6 - ModifyLaunchTemplate, name over the length ceiling / bad pattern.
AWS: 400 `InvalidLaunchTemplateName.MalformedException`, same fixed message.
Emulator: 400 `ValidationError` with the constraint text.
Why: same as cause 2.
Fix: ModifyLaunchTemplate's validation (.../ops/modify_launch_template.rs).
Traces: ec2-modify-launch-template-name-length-ceiling#task#4 (cluster also covers ec2-modify-launch-template-name-pattern#task#4).

## Evidence
Replay of simparity-wire-aws-v1 (emulator up, 4870 steps, 498 mismatched).
Cause 1: expected code 'InvalidParameterValue' / message 'Launch template version description must be less than 256 characters.'; got 'ValidationError' / "1 validation error detected: Value '...' at 'versionDescription' failed to satisfy constraint: Member must have length less than or equal to 255". Status 400 both sides.
Causes 2-6: expected code 'InvalidLaunchTemplateName.MalformedException' / message 'A launch template name must be between 3 and 128 characters, and may contain letters, numbers, and the following characters: - ( ) . / _.'; got 'ValidationError' with the Smithy constraint text (length <= 128, or pattern ^[a-zA-Z0-9\\(\\)\\.\\-/_]+$) and the rejected name echoed. Status 400 both sides. Divergence keys: service=ec2|{CreateLaunchTemplate,CreateLaunchTemplateVersion,DeleteLaunchTemplate,DeleteLaunchTemplateVersions,DescribeLaunchTemplateVersions,ModifyLaunchTemplate}|status=400->400|keys=$.Response.Errors.Error.Code,$.Response.Errors.Error.Message.

## Steps to Reproduce
1. Replay fixture ec2-create-launch-template-version-description-over-max step task#1 (CreateLaunchTemplate with a 256+ character VersionDescription) and compare $.Response.Errors.Error.Code/Message.
2. Replay ec2-create-launch-template-version-length-ceilings#task#3, ec2-delete-launch-template-name-over-max#task#2, ec2-launch-template-versions-delete-name-outside-charset#task#4, ec2-launch-template-versions-describe-name-over-128#task#3 and ec2-modify-launch-template-name-length-ceiling#task#4: each sends a launchTemplateName longer than 128 characters or containing a character outside - ( ) . / _ and expects InvalidLaunchTemplateName.MalformedException.
