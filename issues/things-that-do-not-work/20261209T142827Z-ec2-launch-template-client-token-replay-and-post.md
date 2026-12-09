Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-create-launch-template-version-client-token-replay
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-create-launch-template-version-client-token-replay ec2-modify-launch-template-client-token-replay ec2-launch-template-versions-delete-name-outside-charset ec2-launch-template-versions-delete-name-over-128
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateLaunchTemplateVersion|4xx->2xx|$.Response
Issue-Key: ec2|CreateLaunchTemplateVersion|4xx->2xx|status
Issue-Key: ec2|ModifyLaunchTemplate|4xx->2xx|$.Response
Issue-Key: ec2|ModifyLaunchTemplate|4xx->2xx|status
Issue-Key: ec2|DescribeLaunchTemplates|2xx->2xx|$.DescribeLaunchTemplatesResponse.launchTemplates.item.defaultVersionNumber
Issue-Key: ec2|DescribeLaunchTemplateVersions|2xx->2xx|$.DescribeLaunchTemplateVersionsResponse.launchTemplateVersionSet
Issue-Commit: 71c93715de9875e1e90b67013efca69713ad07f3

# ec2 launch-template client-token replay and post-refusal version state diverge

> _Note: this issue was identified against the code base at commit `71c93715de9875e1e90b67013efca69713ad07f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLaunchTemplateVersion

## Description
The emulator does not remember launch-template client tokens, so a replayed token with different parameters is applied again instead of being refused, and the resulting state (default version, surviving versions) diverges. 4 causes.

Cause 1 of 4 - CreateLaunchTemplateVersion reuses a client token with different parameters.
AWS: Smithy: CreateLaunchTemplate/CreateLaunchTemplateVersion carry ClientToken with @idempotencyToken. When a token is replayed with a different request body EC2 answers HTTP 400 with code `IdempotentParameterMismatch` and message `Client token already used before`.
Emulator: HTTP 200 - the second call creates another version; no Response/error element at all.
Why: a retrying client silently creates duplicate launch-template versions instead of being told the token was reused.
Fix: client-token bookkeeping for the launch-template operations (services/service-com-amazonaws-ec2-amazonec2/src/ops/create_launch_template_version.rs and the launch-template state it writes).
Traces: ec2-create-launch-template-version-client-token-replay#task#7.

Cause 2 of 4 - ModifyLaunchTemplate reuses a client token with different parameters.
AWS: 400 with code `IdempotentParameterMismatch` and message `The specified client token has already been used before.`
Emulator: HTTP 200, the modification is applied again.
Why: same as cause 1; note AWS's wording for this operation differs from CreateLaunchTemplateVersion's, and both are requirements.
Fix: client-token bookkeeping in ModifyLaunchTemplate (.../ops/modify_launch_template.rs).
Traces: ec2-modify-launch-template-client-token-replay#task#10.

Cause 3 of 4 - defaultVersionNumber after the replayed modify.
AWS: because the replayed token is refused, the template's defaultVersionNumber is still `1` when read back with DescribeLaunchTemplates.
Emulator: reports `2` - the replayed modify moved the default version.
Why: the client's view of which version instances launch from is wrong, which changes what RunInstances does.
Fix: the launch-template default-version state, as a consequence of cause 2 (.../ops/describe_launch_templates.rs reads it).
Traces: ec2-modify-launch-template-client-token-replay#task#9.

Cause 4 of 4 - versions disappear after a refused delete.
AWS: after DeleteLaunchTemplateVersions is refused for a malformed template name, the versions are untouched: DescribeLaunchTemplateVersions returns the item (versionNumber 2, versionDescription 'second small', createdBy the caller ARN, launchTemplateData.instanceType t3.small, defaultVersion false, operator.managed false).
Emulator: `launchTemplateVersionSet` comes back empty - the refused request still removed the versions (or the versions were never recorded).
Why: a client that retries after a validation error finds its launch-template versions gone; a refused call must not mutate state.
Fix: DeleteLaunchTemplateVersions must validate before mutating, and DescribeLaunchTemplateVersions must report the surviving versions (.../ops/delete_launch_template_versions.rs).
Traces: ec2-launch-template-versions-delete-name-outside-charset#task#5 (cluster also covers ec2-launch-template-versions-delete-name-over-128#task#5).

## Evidence
Replay of simparity-wire-aws-v1:
- CreateLaunchTemplateVersion: expected 400 {Code: IdempotentParameterMismatch, Message: 'Client token already used before'}; got 200 with no Response element.
- ModifyLaunchTemplate: expected 400 {Code: IdempotentParameterMismatch, Message: 'The specified client token has already been used before.'}; got 200.
- DescribeLaunchTemplates: 'launchTemplates.item.defaultVersionNumber: value_mismatch (expected 1, got 2)'.
- DescribeLaunchTemplateVersions: 'launchTemplateVersionSet: type_mismatch (expected {item: {...versionNumber 2...}}, got '')'.

## Steps to Reproduce
1. Replay ec2-create-launch-template-version-client-token-replay#task#7 (same ClientToken, different version data).
2. Replay ec2-modify-launch-template-client-token-replay steps task#10 and task#9.
3. Replay ec2-launch-template-versions-delete-name-outside-charset#task#5 after its refused delete at task#4.
