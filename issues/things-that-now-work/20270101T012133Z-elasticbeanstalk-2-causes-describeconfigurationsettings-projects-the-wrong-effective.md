Issue-Source: trace-sweep-divergence
Issue-Trace: elasticbeanstalk-configuration-template-lifecycle-and-validation
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticbeanstalk-configuration-template-lifecycle-and-validation elasticbeanstalk-environment-create-option-setting-reflected
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettingDetails.member[*]
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettings.member[*]
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettings.member[*].Value
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettingDetails.member[*].Namespace
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettingDetails.member[*].OptionName
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettingDetails.member[*].OptionSource
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettingDetails.member[*].OptionSource.Identifier
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettingDetails.member[*].OptionSource.Origin
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettingDetails.member[*].ResourceName
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettings.member[*].Namespace
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettings.member[*].OptionName
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettings.member[*].ResourceName
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: f4c2f78c8cbff2c0c7467172311a282de996f6e6

# elasticbeanstalk: 2 causes — DescribeConfigurationSettings projects the wrong effective option-setting set and never marks an API-supplied option as API-origin

> _Note: this issue was identified against the code base at commit `f4c2f78c8cbff2c0c7467172311a282de996f6e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConfigurationSettings

## Description
Two net-new causes, both in the option-setting projection DescribeConfigurationSettings serves. Both answer HTTP 200, so the divergence is entirely in the body: the ConfigurationSettings member's OptionSettings / OptionSettingDetails lists do not agree with AWS, neither in which (Namespace, OptionName, ResourceName) entries they carry nor in the OptionSource they attach to an entry.

Cause 1 of 2 — DescribeConfigurationSettings on a configuration template returns a different option catalog than AWS (fixture elasticbeanstalk-configuration-template-lifecycle-and-validation, steps task#6 and task#9).
AWS: Smithy: DescribeConfigurationSettings input {ApplicationName @required @length 1..100, TemplateName @length 1..100, EnvironmentName @length 4..40}; output ConfigurationSettings -> ConfigurationSettingsDescriptionList of ConfigurationSettingsDescription, whose OptionSettings member is a ConfigurationOptionSettingsList of ConfigurationOptionSetting{Namespace, OptionName, Value, ResourceName @length 1..256}. The query-protocol wire response additionally carries an OptionSettingDetails list alongside OptionSettings — that member is NOT in the model, so for it this is recorded behavior only. The recording (200) enumerates the solution stack's full effective option catalog: for each option the platform defines, one entry keyed by (Namespace, OptionName) plus ResourceName for the resource-scoped ones, in a stable order, with Value set to the effective value (the template override where one was supplied, otherwise the platform default) and OptionSource present only where the value has a non-default source.
Emulator: 200, but the lists it serves disagree with the recording at many positions in both OptionSettings and OptionSettingDetails. Entries the recording carries are not served at the position they are recorded at while entries of unrelated namespaces occupy those positions — e.g. where AWS reports an aws:autoscaling:launchconfiguration entry (an ImageId carrying the resolved AMI for the stack, scoped to ResourceName AWSEBAutoScalingLaunchConfiguration, a DisableIMDSv1, a LaunchTemplateTagPropagationEnabled, an SSHSourceRestriction carrying OptionSource{Identifier: Service, Origin: Service}) and an aws:autoscaling:asg 'Custom Availability Zones' scoped to AWSEBAutoScalingGroup, the emulator serves aws:cloudformation:template:parameter, aws:elasticbeanstalk:sns:topics and aws:elasticbeanstalk:sqsd entries there instead, and it attaches OptionSource to a different set of entries than the recording does (empty where AWS reports Service, Service where AWS reports none). The set and/or the order is wrong; the generated values in those entries (an AMI id, a Region) are environment-specific and are not themselves the requirement.
Why: a client reading a template's effective configuration — the AWS console, `eb config`, or any tool that diffs a template against a platform's defaults before calling UpdateEnvironment — resolves options that the emulator claims do not exist and misses options it claims do. Because OptionSource/Origin is what tells a caller whether a value was set by the API, by a template or by the service, a caller cannot tell which settings it actually owns, and a read-modify-write of a template silently drops or invents settings.
Fix: the DescribeConfigurationSettings handler's option-settings projection in the elasticbeanstalk service crate — the effective-settings resolver that merges the platform/solution-stack default option catalog with the template's overrides, and the ordering it emits the merged list in.
Traces: elasticbeanstalk-configuration-template-lifecycle-and-validation#task#6 (cluster representative), also task#9 of the same fixture.

Cause 2 of 2 — an option setting supplied to CreateEnvironment is not reflected back, and its OptionSource is not classified as API-origin (fixture elasticbeanstalk-environment-create-option-setting-reflected, step task#5).
AWS: Smithy: CreateEnvironment/UpdateEnvironment take OptionSettings as a ConfigurationOptionSettingsList; DescribeConfigurationSettings reports the environment's effective settings back through the same ConfigurationOptionSetting shape. Recorded behavior for the unmodelled OptionSettingDetails member: an option the caller passed at create time is reported back at its own (Namespace, OptionName) — in the recording aws:elasticbeanstalk:application:environment / SPRING_PROFILES_ACTIVE and aws:elasticbeanstalk:container:python / NumThreads — and carries OptionSource{Identifier: 'API', Origin: 'API'}, marking it as set through the API rather than inherited from the platform or a template; options the service itself set carry OptionSource{Identifier: 'Service', Origin: 'Service'} and untouched platform defaults carry no OptionSource at all.
Emulator: 200, but the caller-supplied options are absent from the position AWS reports them at — the emulator serves aws:cloudformation:template:parameter / StaticFiles and aws:cloudformation:template:parameter / EnvironmentVariables there — and its OptionSource classification is inverted relative to the recording: it serves '' (no source) where AWS reports Origin 'API', and Origin 'Service' where AWS reports no source at all.
Why: the single most common use of DescribeConfigurationSettings is to confirm that an option passed to CreateEnvironment/UpdateEnvironment took effect. Against this emulator that read-back never shows the caller's own setting, so a deploy tool concludes its configuration was rejected (or retries it forever), and anything that filters settings by Origin == 'API' to compute the user-owned subset gets an empty or wrong answer.
Fix: same component — the DescribeConfigurationSettings option-settings projection in the elasticbeanstalk service crate, specifically the merge of the environment's stored caller-supplied OptionSettings into the effective list and the OptionSource/Origin classifier that labels each entry API / Service / unset.
Traces: elasticbeanstalk-environment-create-option-setting-reflected#task#5.

Neither cause is covered by any open elasticbeanstalk issue: the open issues on this service concern the environment data plane, CNAME/EndpointURL publication, CloudFormation source-bundle deploys, the sqsd worker daemon and ListPlatformBranches lifecycle state (20261226T045957Z-elasticbeanstalk-listplatformbranches-reports-a-currently-supported-platform-branch.md) — none of them touches the configuration-settings projection.

## Evidence
Cause 1 — fixture elasticbeanstalk-configuration-template-lifecycle-and-validation, step task#6 (also task#9), DescribeConfigurationSettings, expected 200 / actual 200, body diverges:
  $.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.OptionSettingDetails.member[108]: missing (expected {'OptionSource': {'Identifier': 'Service', 'Origin': 'Service'}, 'Namespace': 'aws:autoscaling:launchconfiguration', 'OptionName': 'SSHSourceRestriction'}, got {'Namespace': 'aws:elasticbeanstalk:sns:topics', 'OptionName': 'Notification Endpoint', 'OptionSource': ''})
  ...OptionSettingDetails.member[113]: missing (expected {'OptionSource': '', 'Namespace': 'aws:autoscaling:launchconfiguration', 'OptionName': 'LaunchTemplateTagPropagationEnabled'}, got {'Namespace': 'aws:elasticbeanstalk:sqsd', 'OptionName': 'ErrorVisibilityTimeout', 'OptionSource': {'Identifier': 'Service', 'Origin': 'Service'}})
  ...OptionSettings.member[2]: missing (expected {'Namespace': 'aws:autoscaling:asg', 'ResourceName': 'AWSEBAutoScalingGroup', 'OptionName': 'Custom Availability Zones', 'Value': ''}, got {'Namespace': 'aws:cloudformation:template:parameter', 'OptionName': 'EnvironmentVariables'})
  ...OptionSettings.member[8]: missing (expected {'Namespace': 'aws:autoscaling:launchconfiguration', 'OptionName': 'DisableIMDSv1', 'Value': 'true'}, got {'ResourceName': 'AWSEBAutoScalingGroup', 'Namespace': 'aws:autoscaling:asg', 'OptionName': 'Availability Zones', 'Value': 'Any'})
  ...OptionSettings.member[11]: missing (expected {'Namespace': 'aws:autoscaling:launchconfiguration', 'ResourceName': 'AWSEBAutoScalingLaunchConfiguration', 'OptionName': 'ImageId', 'Value': '<resolved AMI id>'}, got an aws:autoscaling:asg entry)
  The cluster's divergence_key lists ~26 further diverging paths under OptionSettings/OptionSettingDetails for the same response.

Cause 2 — fixture elasticbeanstalk-environment-create-option-setting-reflected, step task#5, DescribeConfigurationSettings, expected 200 / actual 200:
  ...OptionSettingDetails.member[1].OptionSource: type_mismatch (expected {'Identifier': 'API', 'Origin': 'API'}, got '')
  ...OptionSettingDetails.member[1].Namespace: value_mismatch (expected 'aws:elasticbeanstalk:application:environment', got 'aws:cloudformation:template:parameter')
  ...OptionSettingDetails.member[1].OptionName: value_mismatch (expected 'SPRING_PROFILES_ACTIVE', got 'StaticFiles')
  ...OptionSettingDetails.member[2].Namespace: value_mismatch (expected 'aws:elasticbeanstalk:container:python', got 'aws:cloudformation:template:parameter')
  ...OptionSettingDetails.member[2].OptionName: value_mismatch (expected 'NumThreads', got 'EnvironmentVariables')
  ...OptionSettingDetails.member[3].OptionSource: type_mismatch (expected '', got {'Identifier': 'Service', 'Origin': 'Service'})
  ...OptionSettingDetails.member[3].OptionName: value_mismatch (expected 'StaticFiles', got 'AppSource')
  ...OptionSettingDetails.member[4].Namespace: value_mismatch (expected 'aws:elasticbeanstalk:container:python', got 'aws:cloudformation:template:parameter')
  The cluster's divergence_key lists diverging Namespace/OptionName/OptionSource/ResourceName paths across more than 150 OptionSettingDetails members of the same response.

Model cited: services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/smithy-model/com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice.json — DescribeConfigurationSettings, ConfigurationSettingsDescription, ConfigurationOptionSetting, ResourceName (@length 1..256). OptionSettingDetails and OptionSource are not modelled; their shape is taken from the recorded responses.

## Steps to Reproduce
1. git_clone() and replay_wire_corpus() against trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture elasticbeanstalk-configuration-template-lifecycle-and-validation and stop at step task#6 (repeats at task#9). The fixture creates an application and a configuration template from a solution stack, then calls DescribeConfigurationSettings with that ApplicationName/TemplateName. Compare the returned ConfigurationSettings.member.OptionSettings and OptionSettingDetails lists against the recording entry by entry, keyed on (Namespace, OptionName, ResourceName) rather than position, and compare each entry's OptionSource.
3. Cause 2: replay fixture elasticbeanstalk-environment-create-option-setting-reflected and stop at step task#5. The fixture creates an environment passing OptionSettings through the API, then calls DescribeConfigurationSettings for that environment. Look for the caller-supplied options in OptionSettingDetails and check that each carries OptionSource{Identifier: 'API', Origin: 'API'}, that service-set options carry Origin 'Service', and that untouched platform defaults carry no OptionSource.
4. Both steps answer 200, so diff the bodies, not the status.
