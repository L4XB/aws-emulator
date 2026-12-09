Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-key-pair-create-time-utc-iso8601
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-key-pair-create-time-utc-iso8601 ec2-launch-template-versions-create-time-utc-iso8601 ec2-modify-launch-template-client-token-replay ec2-modify-launch-template-name-length-ceiling ec2-modify-launch-template-name-pattern
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeKeyPairs|2xx->2xx|$.DescribeKeyPairsResponse.keySet.item.createTime
Issue-Key: ec2|CreateLaunchTemplate|2xx->2xx|$.CreateLaunchTemplateResponse.launchTemplate.createTime
Issue-Key: ec2|CreateLaunchTemplateVersion|2xx->2xx|$.CreateLaunchTemplateVersionResponse.launchTemplateVersion.createTime
Issue-Key: ec2|DescribeLaunchTemplates|2xx->2xx|$.DescribeLaunchTemplatesResponse.launchTemplates.item.createTime
Issue-Key: ec2|DescribeLaunchTemplateVersions|2xx->2xx|$.DescribeLaunchTemplateVersionsResponse.launchTemplateVersionSet.item.createTime
Issue-Key: ec2|DeleteLaunchTemplate|2xx->2xx|$.DeleteLaunchTemplateResponse.launchTemplate.createTime
Issue-Key: ec2|ModifyLaunchTemplate|2xx->2xx|$.ModifyLaunchTemplateResponse.launchTemplate.createTime
Issue-Commit: 71c93715de9875e1e90b67013efca69713ad07f3

# ec2 timestamps serialized with sub-millisecond precision instead of AWS ISO-8601 milliseconds

> _Note: this issue was identified against the code base at commit `71c93715de9875e1e90b67013efca69713ad07f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeKeyPairs

## Description
EC2 (ec2Query protocol, XML) serializes every DateTime member as ISO-8601 UTC with exactly three fractional-second digits and a trailing `Z`, e.g. `2026-12-09T13:54:40.670Z`. The emulator emits a variable number of fractional digits (6 digits, and 5 when the last digit is zero), so every timestamp member fails the recorded timestamp shape. The failing value is not the point - the format is. 7 causes, one per operation that returns such a member.

Cause 1 of 7 - DescribeKeyPairs keySet.item.createTime.
AWS: ISO-8601 UTC with millisecond precision (`YYYY-MM-DDTHH:MM:SS.mmmZ`); the recording asserts the shape, not a literal instant.
Emulator: `2026-12-09T13:54:40.670097Z` - six fractional digits.
Why: clients and SDK date parsers that expect EC2's fixed-width millisecond form (and tests pinned to it) reject or mis-parse the value.
Fix: the timestamp serializer used by the ec2 response writers (services/service-com-amazonaws-ec2-amazonec2/src/ops/describe_key_pairs.rs and the shared DateTime formatting it calls).
Traces: ec2-key-pair-create-time-utc-iso8601#task#2.

Cause 2 of 7 - CreateLaunchTemplate launchTemplate.createTime: same format divergence (`...44.893426Z`). Fix: .../ops/create_launch_template.rs via the shared DateTime formatting. Traces: ec2-launch-template-versions-create-time-utc-iso8601#task#1.

Cause 3 of 7 - CreateLaunchTemplateVersion launchTemplateVersion.createTime: same (`...44.90996Z`, note only five digits - the width is not even stable). Fix: .../ops/create_launch_template_version.rs. Traces: ec2-launch-template-versions-create-time-utc-iso8601#task#2.

Cause 4 of 7 - DescribeLaunchTemplates launchTemplates.item.createTime: same. Fix: .../ops/describe_launch_templates.rs. Traces: ec2-launch-template-versions-create-time-utc-iso8601#task#3.

Cause 5 of 7 - DescribeLaunchTemplateVersions launchTemplateVersionSet.item.createTime: same. Fix: .../ops/describe_launch_template_versions.rs. Traces: ec2-launch-template-versions-create-time-utc-iso8601#task#4 (cluster also covers #task#5).

Cause 6 of 7 - DeleteLaunchTemplate launchTemplate.createTime: same. Fix: .../ops/delete_launch_template.rs. Traces: ec2-launch-template-versions-create-time-utc-iso8601#task#6.

Cause 7 of 7 - ModifyLaunchTemplate launchTemplate.createTime value and format.
AWS: recorded behavior only - the ModifyLaunchTemplate response carries `createTime` `1970-01-01T00:00:00.000Z` (the epoch, millisecond precision) rather than the template's creation instant.
Emulator: `2026-12-09T13:54:01.649203Z` - a current instant with six fractional digits, so both the value and the width diverge.
Why: a client that reads createTime from the modify response gets a different kind of value than AWS returns.
Fix: the ModifyLaunchTemplate response builder and the shared DateTime formatting (.../ops/modify_launch_template.rs).
Traces: ec2-modify-launch-template-client-token-replay#task#3 (cluster also covers #task#5, #task#7, #task#8, ec2-modify-launch-template-name-length-ceiling#task#3, ec2-modify-launch-template-name-pattern#task#3).

## Evidence
Replay of simparity-wire-aws-v1, status 200 on both sides; each cluster reports a timestamp member as value_mismatch against the recorded shape:
- DescribeKeyPairs keySet.item.createTime: got '2026-12-09T13:54:40.670097Z'.
- CreateLaunchTemplate / DescribeLaunchTemplates / DeleteLaunchTemplate launchTemplate(.item).createTime: got '2026-12-09T13:54:44.893426Z'.
- CreateLaunchTemplateVersion: got '2026-12-09T13:54:44.90996Z' (five fractional digits).
- DescribeLaunchTemplateVersions: got '2026-12-09T13:54:44.893426Z'.
- ModifyLaunchTemplate: expected '1970-01-01T00:00:00.000Z', got '2026-12-09T13:54:01.649203Z'.

## Steps to Reproduce
1. Replay ec2-key-pair-create-time-utc-iso8601#task#2 and inspect keySet.item.createTime: it must have exactly three fractional digits and end in Z.
2. Replay ec2-launch-template-versions-create-time-utc-iso8601 steps task#1, task#2, task#3, task#4 and task#6.
3. Replay ec2-modify-launch-template-client-token-replay#task#3 and compare launchTemplate.createTime.
