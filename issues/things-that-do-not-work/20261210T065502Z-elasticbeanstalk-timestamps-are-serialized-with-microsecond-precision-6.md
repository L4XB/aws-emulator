Issue-Source: trace-sweep-divergence
Issue-Trace: application-dates-iso8601-utc
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: application-dates-iso8601-utc application-version-dates-iso8601-utc configuration-template-dates-iso8601-utc
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk|CreateApplication|2xx->2xx|$.CreateApplicationResponse.CreateApplicationResult.Application.DateCreated
Issue-Key: elasticbeanstalk|CreateApplication|2xx->2xx|$.CreateApplicationResponse.CreateApplicationResult.Application.DateUpdated
Issue-Key: elasticbeanstalk|DescribeApplications|2xx->2xx|$.DescribeApplicationsResponse.DescribeApplicationsResult.Applications.member.DateCreated
Issue-Key: elasticbeanstalk|DescribeApplications|2xx->2xx|$.DescribeApplicationsResponse.DescribeApplicationsResult.Applications.member.DateUpdated
Issue-Key: elasticbeanstalk|CreateApplicationVersion|2xx->2xx|$.CreateApplicationVersionResponse.CreateApplicationVersionResult.ApplicationVersion.DateCreated
Issue-Key: elasticbeanstalk|CreateApplicationVersion|2xx->2xx|$.CreateApplicationVersionResponse.CreateApplicationVersionResult.ApplicationVersion.DateUpdated
Issue-Key: elasticbeanstalk|DescribeApplicationVersions|2xx->2xx|$.DescribeApplicationVersionsResponse.DescribeApplicationVersionsResult.ApplicationVersions.member.DateCreated
Issue-Key: elasticbeanstalk|DescribeApplicationVersions|2xx->2xx|$.DescribeApplicationVersionsResponse.DescribeApplicationVersionsResult.ApplicationVersions.member.DateUpdated
Issue-Key: elasticbeanstalk|CreateConfigurationTemplate|2xx->2xx|$.CreateConfigurationTemplateResponse.CreateConfigurationTemplateResult.DateCreated
Issue-Key: elasticbeanstalk|CreateConfigurationTemplate|2xx->2xx|$.CreateConfigurationTemplateResponse.CreateConfigurationTemplateResult.DateUpdated
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.DateCreated
Issue-Key: elasticbeanstalk|DescribeConfigurationSettings|2xx->2xx|$.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.DateUpdated
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 8ce53e381f2ad5a7638f23e37997f5a7e2c6cb56

# elasticbeanstalk timestamps are serialized with microsecond precision (6 causes)

> _Note: this issue was identified against the code base at commit `8ce53e381f2ad5a7638f23e37997f5a7e2c6cb56`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApplication

## Description
SIX net-new causes in the elasticbeanstalk emulator, all one shared fault: every timestamp member the Query/XML responses carry (DateCreated / DateUpdated on applications, application versions and configuration templates) is serialized with a 6-digit fractional-second field, which is not the ISO8601 dateTime form Elastic Beanstalk emits, so the fixtures' shape assertion on those members fails. All six clusters were reported with stub_path empty and owned_by empty, so no open issue carries their replay keys. SIX causes must be closed before submitting.

Shared AWS behavior (applies to all six causes): Smithy: awsQuery protocol; ApplicationDescription.DateCreated targets com.amazonaws.elasticbeanstalk#CreationDate (type timestamp, doc "The date when the application was created") and DateUpdated targets UpdateDate (timestamp); ApplicationVersionDescription and ConfigurationSettingsDescription carry the same two timestamp members. The model pins no @timestampFormat, so the awsQuery/XML default date-time form applies. Recorded behavior: every one of these members is an ISO8601 UTC instant with a Z designator and a THREE-digit (millisecond) fractional-second field, e.g. YYYY-MM-DDThh:mm:ss.SSSZ. The instant itself is a per-run value and is not the requirement; the lexical form is.

Shared emulator behavior: the member is emitted as an ISO8601 UTC instant with a SIX-digit fractional-second field (microseconds), e.g. '2026-12-10T06:48:38.911565Z'. Status is 200 in every case, the member is present and the surrounding XML is correct — only the fractional-second width diverges, so each step is a value/shape mismatch rather than a missing field.

Shared why: a client parses these with a strict date-time parser generated from the model (the AWS SDKs' awsQuery date-time parser accepts the millisecond form). A 6-digit fraction either fails to parse, truncates, or round-trips to a different string, so DateCreated/DateUpdated comparisons, "newest version" sorting and change detection break on responses that otherwise look healthy. Clients also re-send these values back in filters, where the widened fraction is rejected.

Shared fix: the service's timestamp-to-wire helper (the awsQuery/XML serializer used by the elasticbeanstalk response serializers) must format timestamp members with millisecond precision and a Z suffix, instead of rendering the stored instant with its full sub-second precision. One change in that serializer closes all six causes; it belongs in the elasticbeanstalk response serializer / shared timestamp formatting helper, not in each handler.

Cause 1 of 6: CreateApplication — Application.DateCreated and Application.DateUpdated in the CreateApplicationResponse carry a 6-digit fraction. Trace: fixture application-dates-iso8601-utc, step task#1.
Cause 2 of 6: DescribeApplications — Applications.member.DateCreated/DateUpdated carry a 6-digit fraction, so the value read back is as unparseable as the one returned at create time. Trace: fixture application-dates-iso8601-utc, step task#2.
Cause 3 of 6: CreateApplicationVersion — ApplicationVersion.DateCreated/DateUpdated carry a 6-digit fraction. Trace: fixture application-version-dates-iso8601-utc, step task#4.
Cause 4 of 6: DescribeApplicationVersions — ApplicationVersions.member.DateCreated/DateUpdated carry a 6-digit fraction. Trace: fixture application-version-dates-iso8601-utc, step task#5.
Cause 5 of 6: CreateConfigurationTemplate — CreateConfigurationTemplateResult.DateCreated/DateUpdated carry a 6-digit fraction. Trace: fixture configuration-template-dates-iso8601-utc, step task#4.
Cause 6 of 6: DescribeConfigurationSettings — ConfigurationSettings.member.DateCreated/DateUpdated carry a 6-digit fraction. Trace: fixture configuration-template-dates-iso8601-utc, step task#5.

## Evidence
Cause 1 — fixture application-dates-iso8601-utc, step task#1, CreateApplication, expected status 200 / actual status 200, verdict mismatch:
- $.CreateApplicationResponse.CreateApplicationResult.Application.DateCreated: value_mismatch (expected '<shaped-not-asserted>' — i.e. the fixture asserts the member's ISO8601-UTC shape, not a literal instant — got '2026-12-10T06:48:38.911565Z')
- $.CreateApplicationResponse.CreateApplicationResult.Application.DateUpdated: same mismatch, same value.

Cause 2 — fixture application-dates-iso8601-utc, step task#2, DescribeApplications, 200/200:
- $.DescribeApplicationsResponse.DescribeApplicationsResult.Applications.member.DateCreated and .DateUpdated: value_mismatch (expected '<shaped-not-asserted>', got '2026-12-10T06:48:38.911565Z').

Cause 3 — fixture application-version-dates-iso8601-utc, step task#4, CreateApplicationVersion, 200/200:
- $.CreateApplicationVersionResponse.CreateApplicationVersionResult.ApplicationVersion.DateCreated and .DateUpdated: value_mismatch (expected '<shaped-not-asserted>', got '2026-12-10T06:48:37.199116Z').

Cause 4 — fixture application-version-dates-iso8601-utc, step task#5, DescribeApplicationVersions, 200/200:
- $.DescribeApplicationVersionsResponse.DescribeApplicationVersionsResult.ApplicationVersions.member.DateCreated and .DateUpdated: value_mismatch (expected '<shaped-not-asserted>', got '2026-12-10T06:48:37.199116Z').

Cause 5 — fixture configuration-template-dates-iso8601-utc, step task#4, CreateConfigurationTemplate, 200/200:
- $.CreateConfigurationTemplateResponse.CreateConfigurationTemplateResult.DateCreated and .DateUpdated: value_mismatch (expected '<shaped-not-asserted>', got '2026-12-10T06:48:36.160037Z').

Cause 6 — fixture configuration-template-dates-iso8601-utc, step task#5, DescribeConfigurationSettings, 200/200:
- $.DescribeConfigurationSettingsResponse.DescribeConfigurationSettingsResult.ConfigurationSettings.member.DateCreated and .DateUpdated: value_mismatch (expected '<shaped-not-asserted>', got '2026-12-10T06:48:36.160037Z').

In all six, the clock value itself is per-run and irrelevant; the diverging requirement is the 3-digit (millisecond) fractional-second width of the ISO8601 UTC form, versus the emulator's 6 digits.

## Steps to Reproduce
1. Boot the emulator from this checkout and point an AWS client at it (region us-west-2).
2. Causes 1-2: eb.create_application(ApplicationName=<app>) -> 200; read Application.DateCreated/DateUpdated: the fractional part has 6 digits. eb.describe_applications(ApplicationNames=[<app>]) -> 200; same 6-digit fraction.
3. Causes 3-4: eb.create_application_version(ApplicationName=<app>, VersionLabel=<v>, SourceBundle=..., Process=False) -> 200 and eb.describe_application_versions(ApplicationName=<app>) -> 200; ApplicationVersion.DateCreated/DateUpdated show the 6-digit fraction.
4. Causes 5-6: eb.create_configuration_template(ApplicationName=<app>, TemplateName=<tpl>, SolutionStackName=<stack>) -> 200 and eb.describe_configuration_settings(ApplicationName=<app>, TemplateName=<tpl>) -> 200; DateCreated/DateUpdated show the 6-digit fraction.
5. Compare each value against the ISO8601 millisecond form 'YYYY-MM-DDThh:mm:ss.SSSZ'.
6. Re-replay the wire corpus and confirm application-dates-iso8601-utc#task#1 and #task#2, application-version-dates-iso8601-utc#task#4 and #task#5, and configuration-template-dates-iso8601-utc#task#4 and #task#5 all pass.
