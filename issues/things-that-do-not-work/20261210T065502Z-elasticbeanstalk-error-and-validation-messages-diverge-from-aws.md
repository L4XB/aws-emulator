Issue-Source: trace-sweep-divergence
Issue-Trace: elasticbeanstalk-create-application-version-build-enum-values
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticbeanstalk-create-application-version-build-enum-values elasticbeanstalk-compose-environments-application-name-length-bounds elasticbeanstalk-describe-configuration-options-resource-name-length elasticbeanstalk-describe-events-severity-enum-rejected elasticbeanstalk-list-platform-versions-max-records-minimum elasticbeanstalk-managed-actions-status-filter-enum
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk|CreateApplicationVersion|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticbeanstalk|ComposeEnvironments|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticbeanstalk|DescribeConfigurationOptions|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticbeanstalk|DescribeEvents|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticbeanstalk|ListPlatformVersions|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticbeanstalk|DescribeEnvironmentManagedActions|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 8ce53e381f2ad5a7638f23e37997f5a7e2c6cb56

# elasticbeanstalk error and validation messages diverge from AWS wording (6 causes)

> _Note: this issue was identified against the code base at commit `8ce53e381f2ad5a7638f23e37997f5a7e2c6cb56`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApplicationVersion

## Description
SIX net-new causes in the elasticbeanstalk emulator, all one shared fault: the emulator rejects the request with the right HTTP status and error code but builds the Error.Message text differently from AWS, so a client that reads or matches the message gets the wrong information. Every cluster below was reported with stub_path empty and owned_by empty, so no open issue carries their replay keys. SIX causes must be closed before submitting.

For an AWS constraint-violation message, the fixed text is '<N> validation error(s) detected: ' followed by one 'Value '<value>' at '<memberPath>' failed to satisfy constraint: <constraint phrase>' clause per violation, joined by '; '; the variable parts (N, the submitted value, the member path, the limit, the enum value list) come from the request and the model. Everything else below is quoted as AWS words it.

Cause 1 of 6: CreateApplicationVersion renders the enum value set of SourceBuildInformation.SourceType in model-declaration order rather than the order AWS prints.
AWS: Smithy: CreateApplicationVersion.SourceBuildInformation -> SourceBuildInformation.SourceType targets com.amazonaws.elasticbeanstalk#SourceType, whose declared values are [Git, Zip]; the message text itself is recorded behavior only. Recorded behavior (HTTP 400): "1 validation error detected: Value 'Tar' at 'sourceBuildInformation.sourceType' failed to satisfy constraint: Member must satisfy enum value set: [Zip, Git]" — the bracketed set is printed as [Zip, Git], which is NOT the model's declaration order.
Emulator: same status and same clause, but the set is printed as [Git, Zip] — the model's declaration order.
Why: the enum set in the message is the only place a client (or a human reading a log) learns the accepted values; a client that parses the bracket list and feeds the first entry back as a default sends 'Git' where AWS advertises 'Zip', and golden-output/regression tests on the message text fail.
Fix: the constraint-violation message builder must print each enum member list in the service's own fixed order rather than iterating the generated enum; belongs in the elasticbeanstalk input-validation/message-formatting component.
Traces: elasticbeanstalk-create-application-version-build-enum-values#task#1 (representative; cluster also covers task#2, task#3, task#4).

Cause 2 of 6: DescribeEvents renders the EventSeverity enum value set in model-declaration order rather than the order AWS prints.
AWS: Smithy: DescribeEvents.Severity targets EventSeverity, declared values [TRACE, DEBUG, INFO, WARN, ERROR, FATAL]; the message text is recorded behavior only. Recorded behavior (HTTP 400): "1 validation error detected: Value 'CRITICAL' at 'severity' failed to satisfy constraint: Member must satisfy enum value set: [FATAL, TRACE, WARN, ERROR, INFO, DEBUG]".
Emulator: prints the set as [TRACE, DEBUG, INFO, WARN, ERROR, FATAL], i.e. declaration order.
Why: same as Cause 1 — the advertised value set is wrong in ordering, so message-derived discovery and text assertions diverge.
Fix: same message builder as Cause 1, with the per-member fixed order for EventSeverity.
Traces: elasticbeanstalk-describe-events-severity-enum-rejected#task#2 (cluster also covers task#3).

Cause 3 of 6: DescribeEnvironmentManagedActions renders the ActionStatus enum value set in model-declaration order rather than the order AWS prints.
AWS: Smithy: DescribeEnvironmentManagedActions.Status targets ActionStatus, declared values [Scheduled, Pending, Running, Unknown]; message text recorded behavior only. Recorded behavior (HTTP 400): "1 validation error detected: Value 'Completed' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [Unknown, Scheduled, Pending, Running]".
Emulator: prints [Scheduled, Pending, Running, Unknown].
Why: same as Cause 1.
Fix: same message builder, with the fixed order for ActionStatus.
Traces: elasticbeanstalk-managed-actions-status-filter-enum#task#5 (cluster also covers task#6).

Cause 4 of 6: ComposeEnvironments reports only ONE validation error for an empty ApplicationName where AWS reports TWO, because the emulator never checks the member's pattern constraint.
AWS: Smithy: ComposeEnvironments.ApplicationName targets ApplicationName (@length 1..100); the model carries no @pattern for it, so the pattern rule is recorded behavior only. Recorded behavior (HTTP 400): an empty applicationName violates BOTH rules and the message is "2 validation errors detected: Value '' at 'applicationName' failed to satisfy constraint: Member must satisfy regular expression pattern: [^/]+; Value '' at 'applicationName' failed to satisfy constraint: Member must have length greater than or equal to 1" — i.e. the count prefix is the number of clauses, the pattern clause precedes the length clause, and the pattern is [^/]+.
Emulator: HTTP 400 with "1 validation error detected: Value '' at 'applicationName' failed to satisfy constraint: Member must have length greater than or equal to 1" — the pattern clause is missing and the count is 1.
Why: a client that submits a name containing '/' (which satisfies the length rule) is accepted by the emulator and rejected by AWS, so the emulator hides a whole class of invalid input; and any client reading the error count/clauses sees an incomplete report of what is wrong with its request.
Fix: add the [^/]+ pattern rule to the ApplicationName validator used by ComposeEnvironments (and the other operations taking that member), and emit its clause before the length clause with the clause count in the prefix; belongs in the elasticbeanstalk input validation plus the message builder.
Traces: elasticbeanstalk-compose-environments-application-name-length-bounds#task#1.

Cause 5 of 6: DescribeConfigurationOptions truncates the offending value in a constraint-violation message and appends a byte count.
AWS: Smithy: DescribeConfigurationOptions.Options -> OptionsSpecifierList of OptionSpecification, whose ResourceName is @length 1..256; the message text is recorded behavior only. Recorded behavior (HTTP 400): the message echoes the submitted value IN FULL, with the member path indexed as 'options.<1-based index>.member.resourceName' and the constraint phrase 'Member must have length less than or equal to 256'.
Emulator: HTTP 400 and the same clause, but the echoed value is cut off and the literal marker '... [257 bytes]' is appended in its place, so the message's variable part is not the request's value.
Why: the echoed value is how a client (or an operator reading a log) identifies WHICH of several submitted option specifications was rejected; a truncated value with a synthesized byte-count suffix is not a value the client ever sent, so programmatic matching and human diagnosis both fail — and the marker leaks an emulator-internal representation into an AWS error.
Fix: the constraint-violation message builder must interpolate the submitted value verbatim with no length cap or truncation marker; belongs in the elasticbeanstalk validation message builder.
Traces: elasticbeanstalk-describe-configuration-options-resource-name-length#task#7.

Cause 6 of 6: ListPlatformVersions rejects an unusable NextToken with its own wording instead of AWS's fixed message.
AWS: Smithy: ListPlatformVersions is @paginated (inputToken/outputToken NextToken, pageSize MaxRecords) and models ElasticBeanstalkServiceException (client error, HTTP 400); the message text is recorded behavior only. Recorded behavior (HTTP 400): the message is the fixed sentence "Pagination Token is invalid." — it has NO variable part and in particular does not echo the token.
Emulator: HTTP 400 with 'Invalid NextToken: <the submitted token>' — different fixed text plus an interpolated token the AWS message never contains.
Why: clients and tests branch on this message to distinguish an expired/garbled pagination token from other 400s; the different sentence defeats that, and echoing the token back changes the message for every run (the token value in the fixture is a per-run value, which is exactly why AWS's message carries none).
Fix: return the fixed sentence 'Pagination Token is invalid.' from the ListPlatformVersions pagination-token decoder's error path; belongs in that operation's handler/pagination-token validation.
Traces: elasticbeanstalk-list-platform-versions-max-records-minimum#task#3.

## Evidence
Cause 1 — fixture elasticbeanstalk-create-application-version-build-enum-values, step task#1 (cluster also covers task#2, task#3, task#4), CreateApplicationVersion, expected status 400 / actual status 400, verdict mismatch:
- $.ErrorResponse.Error.Message: value_mismatch — expected "1 validation error detected: Value 'Tar' at 'sourceBuildInformation.sourceType' failed to satisfy constraint: Member must satisfy enum value set: [Zip, Git]", got "1 validation error detected: Value 'Tar' at 'sourceBuildInformation.sourceType' failed to satisfy constraint: Member must satisfy enum value set: [Git, Zip]". Fixed text: everything but the bracketed set and the submitted value 'Tar'; the diverging part is the set's order.

Cause 2 — fixture elasticbeanstalk-describe-events-severity-enum-rejected, step task#2 (cluster also covers task#3), DescribeEvents, 400/400:
- $.ErrorResponse.Error.Message: expected "... Value 'CRITICAL' at 'severity' failed to satisfy constraint: Member must satisfy enum value set: [FATAL, TRACE, WARN, ERROR, INFO, DEBUG]", got "... [TRACE, DEBUG, INFO, WARN, ERROR, FATAL]".

Cause 3 — fixture elasticbeanstalk-managed-actions-status-filter-enum, step task#5 (cluster also covers task#6), DescribeEnvironmentManagedActions, 400/400:
- $.ErrorResponse.Error.Message: expected "... Value 'Completed' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [Unknown, Scheduled, Pending, Running]", got "... [Scheduled, Pending, Running, Unknown]".

Cause 4 — fixture elasticbeanstalk-compose-environments-application-name-length-bounds, step task#1, ComposeEnvironments, 400/400:
- $.ErrorResponse.Error.Message: expected "2 validation errors detected: Value '' at 'applicationName' failed to satisfy constraint: Member must satisfy regular expression pattern: [^/]+; Value '' at 'applicationName' failed to satisfy constraint: Member must have length greater than or equal to 1", got "1 validation error detected: Value '' at 'applicationName' failed to satisfy constraint: Member must have length greater than or equal to 1" — the pattern clause and the plural count are missing.

Cause 5 — fixture elasticbeanstalk-describe-configuration-options-resource-name-length, step task#7, DescribeConfigurationOptions, 400/400:
- $.ErrorResponse.Error.Message: expected the clause with the submitted 257-character resourceName echoed IN FULL ("1 validation error detected: Value 'NightlyScaleInwww...www' at 'options.1.member.resourceName' failed to satisfy constraint: Member must have length less than or equal to 256"), got the same clause with the value cut short and the marker "... [257 bytes]" appended before the closing quote. The 257-char value is the request's value; the marker is emulator-synthesized.

Cause 6 — fixture elasticbeanstalk-list-platform-versions-max-records-minimum, step task#3, ListPlatformVersions, 400/400:
- $.ErrorResponse.Error.Message: value_mismatch — expected 'Pagination Token is invalid.' (fixed text, no variable part), got 'Invalid NextToken: sim2real-probe-eb-token-679a4786' (different fixed text plus the per-run token interpolated).

## Steps to Reproduce
1. Boot the emulator from this checkout and point an AWS client at it (region us-west-2).
2. Cause 1: eb.create_application_version(ApplicationName=<app>, VersionLabel=<v>, SourceBuildInformation={SourceType:'Tar', SourceRepository:'S3', SourceLocation:'<bucket>/<key>'}) -> 400; the message's bracketed enum set reads [Git, Zip] instead of [Zip, Git].
3. Cause 2: eb.describe_events(Severity='CRITICAL') -> 400; the set reads [TRACE, DEBUG, INFO, WARN, ERROR, FATAL] instead of [FATAL, TRACE, WARN, ERROR, INFO, DEBUG].
4. Cause 3: eb.describe_environment_managed_actions(EnvironmentName=<env>, Status='Completed') -> 400; the set reads [Scheduled, Pending, Running, Unknown] instead of [Unknown, Scheduled, Pending, Running].
5. Cause 4: eb.compose_environments(ApplicationName='') -> 400 with a 1-error message; also try ApplicationName='a/b', which the emulator accepts and AWS rejects for the [^/]+ pattern.
6. Cause 5: eb.describe_configuration_options(ApplicationName=<app>, SolutionStackName=<stack>, Options=[{ResourceName:<257-character name>, Namespace:'aws:autoscaling:scheduledaction', OptionName:'MinSize'}]) -> 400; the echoed value is truncated and suffixed with '... [257 bytes]'.
7. Cause 6: eb.list_platform_versions(NextToken='<any unparseable token>') -> 400 with 'Invalid NextToken: <token>' instead of 'Pagination Token is invalid.'.
8. Re-replay the wire corpus and confirm elasticbeanstalk-create-application-version-build-enum-values#task#1..#task#4, elasticbeanstalk-describe-events-severity-enum-rejected#task#2 and #task#3, elasticbeanstalk-managed-actions-status-filter-enum#task#5 and #task#6, elasticbeanstalk-compose-environments-application-name-length-bounds#task#1, elasticbeanstalk-describe-configuration-options-resource-name-length#task#7 and elasticbeanstalk-list-platform-versions-max-records-minimum#task#3 all pass.
