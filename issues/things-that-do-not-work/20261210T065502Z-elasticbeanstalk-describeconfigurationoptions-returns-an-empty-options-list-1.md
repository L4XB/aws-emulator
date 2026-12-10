Issue-Source: trace-sweep-divergence
Issue-Trace: elasticbeanstalk-describe-configuration-options-resource-name-length
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticbeanstalk-describe-configuration-options-resource-name-length
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk|DescribeConfigurationOptions|2xx->2xx|$.DescribeConfigurationOptionsResponse.DescribeConfigurationOptionsResult.Options
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 8ce53e381f2ad5a7638f23e37997f5a7e2c6cb56

# elasticbeanstalk DescribeConfigurationOptions returns an empty Options list (1 cause)

> _Note: this issue was identified against the code base at commit `8ce53e381f2ad5a7638f23e37997f5a7e2c6cb56`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConfigurationOptions

## Description
ONE net-new cause in the elasticbeanstalk emulator. The cluster was reported with stub_path empty and owned_by empty, so no open issue carries its replay key.

Cause 1 of 1: DescribeConfigurationOptions answers HTTP 200 with no Options entries at all when the request narrows the result with an Options specification.
AWS: Smithy: DescribeConfigurationOptions(ApplicationName @length 1..100, TemplateName @length 1..100, EnvironmentName @length 4..40, SolutionStackName, PlatformArn, Options -> OptionsSpecifierList of OptionSpecification{ResourceName @length 1..256 'a unique resource name for a time-based scaling configuration option', Namespace, OptionName}) -> ConfigurationOptionsDescription{SolutionStackName, PlatformArn, Options -> ConfigurationOptionDescriptionsList}. Recorded behavior (HTTP 200): for each requested (ResourceName, Namespace, OptionName) specification that the platform defines, the response carries a ConfigurationOptionDescription with that option's metadata — Name, Namespace, ValueType, UserDefined, ChangeSeverity, Description and the type-appropriate bounds (e.g. MinValue/MaxValue for a scalar integer option) — so the Options list is non-empty whenever the specification names a real option of the platform.
Emulator: HTTP 200 with the Options member serialized as an empty value — the whole list is absent (type_mismatch where a list member was expected), so the requested option is reported as if the platform defined nothing. The particular option in the recording (namespace aws:autoscaling:scheduledaction, option MinSize, a scalar 0..10000 integer) is an example of the API's fixed vocabulary, not a per-run value.
Why: DescribeConfigurationOptions is the discovery call a client makes before it writes configuration: it reads an option's ValueType and bounds to validate a value, and its UserDefined/ChangeSeverity to decide whether a change restarts the environment. With an empty list the client concludes the option does not exist on the platform, so it skips or refuses the setting it meant to apply, and any generic configuration UI or IaC provider driven by this call renders nothing to configure. Note the open issue 20261124T160907Z-cloudformation-elasticbeanstalk-elastic-beanstalk-option-catalog-omits-aws-autoscaling-launchconfiguration.md names ONE option missing from the option catalog; this cause is that the operation returns NO options at all for a specification-narrowed request, which is different ground and is not covered by that issue's replay key.
Fix: the DescribeConfigurationOptions handler must resolve the request's Options specifications (and, with no specification, the platform's whole option set) against the solution-stack/platform option catalog and serialize one ConfigurationOptionDescription per matched option, including Namespace, Name, ValueType, UserDefined, ChangeSeverity, Description and the value bounds; belongs in that operation's handler, the service's option-catalog state and the ConfigurationOptionsDescription serializer.
Traces: elasticbeanstalk-describe-configuration-options-resource-name-length#task#5.

## Evidence
Fixture elasticbeanstalk-describe-configuration-options-resource-name-length, step task#5, DescribeConfigurationOptions, expected status 200 / actual status 200, verdict mismatch:
- $.DescribeConfigurationOptionsResponse.DescribeConfigurationOptionsResult.Options: type_mismatch — expected a list whose member is an option description, recorded as {'Name': 'MinSize', 'Namespace': 'aws:autoscaling:scheduledaction', 'ValueType': 'Scalar', 'MinValue': '0', 'MaxValue': '10000', 'UserDefined': 'false', 'ChangeSeverity': 'NoInterruption', 'Description': 'The minimum number of Amazon EC2 instances in the Auto Scaling group.'}; got '' (no list member serialized at all).
- Status, error-free framing and the rest of the response are correct; only the Options list is empty.

## Steps to Reproduce
1. Boot the emulator from this checkout and point an AWS client at it (region us-west-2).
2. eb.create_application(ApplicationName=<app>) -> 200.
3. eb.describe_configuration_options(ApplicationName=<app>, SolutionStackName=<a solution stack the emulator lists>, Options=[{'ResourceName': <a valid 1..256 resource name>, 'Namespace': 'aws:autoscaling:scheduledaction', 'OptionName': 'MinSize'}]) -> 200.
4. Observe that the response's Options list is empty, instead of carrying a ConfigurationOptionDescription for aws:autoscaling:scheduledaction/MinSize with ValueType 'Scalar', MinValue/MaxValue, UserDefined and ChangeSeverity.
5. Re-replay the wire corpus and confirm elasticbeanstalk-describe-configuration-options-resource-name-length#task#5 passes.
