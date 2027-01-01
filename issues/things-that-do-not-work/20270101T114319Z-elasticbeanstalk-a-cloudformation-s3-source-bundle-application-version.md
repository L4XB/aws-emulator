Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk.deploy-application-with-source-bundle-version-is-active elasticbeanstalk.deploy-environment-via-cloudformation-serves-traffic
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 5153d0ce867edfffa579477d6b39b825180ed504

# elasticbeanstalk: a CloudFormation S3-source-bundle application-version deploy never reaches a terminal reading — neither the stack status nor DescribeEnvironmentHealth ever settles

> _Note: this issue was identified against the code base at commit `5153d0ce867edfffa579477d6b39b825180ed504`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEnvironmentHealth

## Description
ONE net-new root cause in the elasticbeanstalk service, grounded in the only failing behavioral check of this replay that the report marked neither ALREADY FILED nor OWNED (30 of the 31 listed failures are OWNED by an open issue). Because the check is killed on the harness's 60 s process budget it emits no replay key, so it can never be marked OWNED and resurfaces unowned on every sweep; several OPEN issues describe this same stall and it must be closed ONCE, not once per issue — the list is under Fix.

=== Cause 1 of 1: a CloudFormation stack that creates an Elastic Beanstalk application version from a real S3 source bundle and launches an environment pinned to it never reaches a terminal reading — neither the stack status nor DescribeEnvironmentHealth ever settles. Failing check id: elasticbeanstalk.deploy-application-with-source-bundle-version-is-active ===

AWS: Smithy (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice) — DescribeEnvironmentHealth(EnvironmentName @length 4..40 | EnvironmentId, AttributeNames: EnvironmentHealthAttributes) answers 200 with Status from the EnvironmentHealth enum and a HealthStatus from the enhanced-health vocabulary; its only modelled errors are ElasticBeanstalkServiceException (client, httpError 400, defaulted) and InvalidRequestException (client, 400, awsQueryError InvalidRequestException), neither of which applies to a well-formed read of an existing environment. CreateApplicationVersion(ApplicationName required @length 1..100, VersionLabel required @length 1..100, SourceBundle: S3Location, Process: ApplicationVersionProccess) drives ApplicationVersionDescription.Status Processing -> Processed, and only fails with the modelled S3LocationNotInServiceRegionException / InsufficientPrivilegesException / TooManyApplicationVersionsException class; DescribeApplicationVersions and DescribeEnvironments declare no errors at all and answer 200 for a well-formed read. Recorded behavior: a stack carrying AWS::ElasticBeanstalk::Application + AWS::ElasticBeanstalk::ApplicationVersion{SourceBundle = an object in the CreateStorageLocation bucket} + a role trusting elasticbeanstalk.amazonaws.com + a role trusting ec2.amazonaws.com + AWS::IAM::InstanceProfile + a SingleInstance enhanced-health AWS::ElasticBeanstalk::Environment pinned to that VersionLabel reaches the TERMINAL stack status CREATE_COMPLETE; DescribeApplicationVersions then lists exactly one version whose VersionLabel is the label minted from that bundle and never the literal 'Sample Application'; DescribeEnvironments reports that same VersionLabel; and DescribeEnvironmentHealth(AttributeNames=['All']) settles on Status='Ready' with HealthStatus in ('Ok','Info'), and still reports that VersionLabel afterwards. How long each step takes, and the generated application/stack/environment/bucket names, the region, the account and the selected solution stack, are per-run values and are not requirements; that every one of these reads reaches a TERMINAL value is.

Emulator: no assertion in the check body is reached — the replay reports 'the check timed out: its process outlived its 60s budget and was killed'. The body can only block in its 2 s cfn.describe_stacks poll waiting for a terminal StackStatus (CREATE_COMPLETE / CREATE_FAILED / ROLLBACK_COMPLETE / ROLLBACK_FAILED) or in its 20 s eb.describe_environment_health poll waiting for Status='Ready' with HealthStatus in ('Ok','Info'). Nothing is refused: no HTTP status, no error code and no error message is emitted, so there is no diverging status/code/message to quote — the statable requirement is terminality, and the non-termination is the divergence.

Why: this is Elastic Beanstalk's primary end-to-end use (deploy a bundle, run it). A client gets neither success nor failure — a waiter never returns, and since nothing is refused there is no error code to branch on, so an orchestrator cannot distinguish 'still launching' from 'stuck forever' and can neither fail fast nor roll back.

Fix: the application-version state machine that must drive an S3 source bundle to the terminal Status 'Processed', the environment-launch path that consumes a VersionLabel and must carry the environment to Ready/Green, the DescribeEnvironmentHealth state that derives Status/HealthStatus, and the CloudFormation resource handlers for AWS::ElasticBeanstalk::ApplicationVersion and AWS::ElasticBeanstalk::Environment, which must drive their resources to a terminal state so the stack settles. These OPEN issues describe the SAME stall and should be closed once, wherever still open, rather than fixed separately: 20261226T020629Z-elasticbeanstalk-the-cloudformation-s3-source-bundle-application-version-bf823c.md, 20261226T164900Z-...-f2d849.md, 20261228T202657Z-...-r2.md, 20261229T093613Z-...-5ad6c6.md, 20261231T031958Z-...-62fecb.md, 20261231T042914Z-...-5211ec.md, 20261231T102523Z-elasticbeanstalk-the-cloudformation-s3-source-bundle-deploy-still.md, 20261231T183054Z-...-6fc44b.md, 20270101T091319Z-...-beff0d.md, 20270101T095834Z-...-c911ab--r2.md, and Cause 1 of 20261230T200045Z-elasticbeanstalk-2-causes-neither-the-cloudformation-s3-source.md. None of them carries this check's replay key (a budget-killed check emits none), which is why it resurfaces unowned and had to be filed again.

Traces: elasticbeanstalk.deploy-application-with-source-bundle-version-is-active.

## Evidence
Suite report: Total 219/251 passed (87.3%); Mismatched 31 | Errored 1 | Skipped 0 | Unloadable 0; per-service line '### elasticbeanstalk 179/191 (94%) 12 failed'. Of the listed failing checks, every one except the following is marked OWNED by an open issue.

#### [mismatch] elasticbeanstalk.deploy-application-with-source-bundle-version-is-active
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): cfn.create_stack(Capabilities=['CAPABILITY_IAM']) with Application + ApplicationVersion{SourceBundle:{S3Bucket:<CreateStorageLocation bucket>, S3Key:'<app>/bundle.zip'}} + an IAM role trusting elasticbeanstalk.amazonaws.com + an IAM role trusting ec2.amazonaws.com + InstanceProfile + Environment{VersionLabel: Ref AppVersion, EnvironmentType=SingleInstance, ServiceRole, IamInstanceProfile, aws:elasticbeanstalk:healthreporting:system/SystemType=enhanced} reaches the terminal StackStatus CREATE_COMPLETE; describe_application_versions(ApplicationName=<app>) returns exactly one version whose VersionLabel is not 'Sample Application'; describe_environments(ApplicationName=<app>, IncludeDeleted=False) reports exactly one environment carrying that VersionLabel; describe_environment_health(EnvironmentName=<env>, AttributeNames=['All']) returns 200 with Status='Ready' and HealthStatus in ('Ok','Info'); a final describe_environments still reports that VersionLabel.
Actual (emulator): the process is killed at its 60 s budget with NO assertion reached — blocked in the 2 s describe_stacks terminal-status poll and/or the 20 s describe_environment_health Status='Ready' poll. No HTTP status, no error code, no error message: nothing is refused, the sequence simply never terminates.

Same-run context: every other environment-lifecycle check under '### elasticbeanstalk', '### ec2__elasticbeanstalk' and '### elasticbeanstalk__sqs' in this replay either times out or is OWNED by an open 'environment instances are never replaced' / 'no data plane' / 'never reaches a terminal reading' issue, which places the stall in the application-version and environment state machines (and the CloudFormation handlers that wait on them) rather than in one serializer. Generated names, hosts, ports, the region, the account, the selected solution stack and per-run timings are per-run values and are not part of the requirement.

## Steps to Reproduce
Boot the emulator and point botocore clients (elasticbeanstalk, s3, cloudformation, iam) at it.

1. bucket = eb.create_storage_location()['S3Bucket']; s3.put_object(Bucket=bucket, Key='<app>/bundle.zip', Body=<zip containing package.json + app.js>).
2. Pick a non-Docker Node.js stack from eb.list_available_solution_stacks()['SolutionStacks'].
3. cfn.create_stack(StackName=<stack>, Capabilities=['CAPABILITY_IAM'], TemplateBody=<Application{ApplicationName:<app>} + ApplicationVersion{ApplicationName: Ref App, SourceBundle:{S3Bucket: bucket, S3Key:'<app>/bundle.zip'}} + IAM role trusting elasticbeanstalk.amazonaws.com + IAM role trusting ec2.amazonaws.com + InstanceProfile + Environment{ApplicationName: Ref App, VersionLabel: Ref AppVersion, SolutionStackName:<picked stack>, OptionSettings:[EnvironmentType=SingleInstance, ServiceRole, IamInstanceProfile, aws:elasticbeanstalk:healthreporting:system/SystemType=enhanced]}>).
4. Poll cfn.describe_stacks(StackName=<stack>) every 2 s — observe StackStatus never reaches CREATE_COMPLETE / CREATE_FAILED / ROLLBACK_COMPLETE / ROLLBACK_FAILED.
5. eb.describe_application_versions(ApplicationName=<app>) — expect exactly one version whose VersionLabel is not 'Sample Application'.
6. eb.describe_environments(ApplicationName=<app>, IncludeDeleted=False) — expect exactly one environment whose VersionLabel equals that label.
7. Poll eb.describe_environment_health(EnvironmentName=<env>, AttributeNames=['All']) every 20 s — observe Status never becomes 'Ready' with HealthStatus in ('Ok','Info'); nothing is refused and the caller hangs until its budget expires.

Then re-replay elasticbeanstalk.deploy-application-with-source-bundle-version-is-active.
