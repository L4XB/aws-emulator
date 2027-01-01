Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk.deploy-application-with-source-bundle-version-is-active elasticbeanstalk.deploy-environment-via-cloudformation-serves-traffic elasticbeanstalk.describe-instances-health-malformed-request-rejected elasticbeanstalk.describe-instances-health-unknown-environment-must-fail
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 9949c67db410473bc5b918c035ab5c45c0fa4169

# elasticbeanstalk: the CloudFormation S3-source-bundle deploy still reaches no terminal reading — neither the stack status nor DescribeEnvironmentHealth ever settles, and the check is killed at its budget

> _Note: this issue was identified against the code base at commit `9949c67db410473bc5b918c035ab5c45c0fa4169`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEnvironmentHealth

## Description
ONE net-new root cause, grounded in the single failing check under '### elasticbeanstalk' that the replay report marked neither ALREADY FILED nor OWNED. This check is killed on the harness's 60 s budget, so it emits no replay key and can never be marked OWNED; it resurfaces unowned on every sweep and is filed here as required.

=== Cause 1 of 1: a CloudFormation stack that deploys an application version built from a real S3 source bundle and an environment pinned to it never reaches a terminal reading — neither the stack status nor the environment's health settles. Failing check id: elasticbeanstalk.deploy-application-with-source-bundle-version-is-active ===

AWS: Smithy (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice) — DescribeApplicationVersions (ApplicationName @length 1..100, VersionLabels; NO modelled errors) and DescribeEnvironments (ApplicationName @length 1..100, EnvironmentNames, IncludeDeleted; NO modelled errors) both answer 200 for a well-formed read. DescribeEnvironmentHealth (EnvironmentName @length 4..40 or EnvironmentId, AttributeNames) answers 200 with Status drawn from the environment-health status vocabulary and HealthStatus from the enhanced-health vocabulary; its only modelled errors are ElasticBeanstalkServiceException (client, httpError 400 defaulted) and InvalidRequestException (client, 400), neither of which applies to a well-formed read of an existing environment. EnvironmentDescription.Status is the EnvironmentStatus enum [Aborting, Launching, Updating, LinkingFrom, LinkingTo, Ready, Terminating, Terminated]. Recorded behavior: a stack carrying AWS::ElasticBeanstalk::Application + AWS::ElasticBeanstalk::ApplicationVersion{SourceBundle = an object in the CreateStorageLocation bucket} + a role trusting elasticbeanstalk.amazonaws.com + a role trusting ec2.amazonaws.com + AWS::IAM::InstanceProfile + a SingleInstance enhanced-health AWS::ElasticBeanstalk::Environment pinned to that VersionLabel reaches the TERMINAL stack status CREATE_COMPLETE; DescribeApplicationVersions then lists exactly one version whose VersionLabel is the label minted from that bundle and never the literal 'Sample Application'; DescribeEnvironments reports that same VersionLabel on exactly one environment; and DescribeEnvironmentHealth(AttributeNames=['All']) settles on Status='Ready' with HealthStatus in ('Ok','Info'). How long each step takes, and the generated application/stack/environment/bucket names, the region, the account and the selected Node.js solution stack, are per-run values and are not requirements; that each read reaches a TERMINAL value is.

Emulator: no assertion in the check body is reached — the replay reports 'the check timed out: its process outlived its 60s budget and was killed'. The body can only block in its 2 s cfn.describe_stacks poll waiting for a terminal StackStatus (CREATE_COMPLETE / CREATE_FAILED / ROLLBACK_COMPLETE / ROLLBACK_FAILED) or in its 20 s eb.describe_environment_health poll waiting for Status='Ready' with HealthStatus in ('Ok','Info'). Nothing is refused: no HTTP status, no error code and no error message is emitted, so there is no diverging status/code/message to quote — the statable requirement is terminality, and the non-termination is the divergence.

Why: this is Elastic Beanstalk's primary end-to-end use. A client gets neither success nor failure — a waiter never returns, and because nothing is refused there is no error code to branch on, so an orchestrator cannot tell 'still launching' from 'stuck forever' and can neither fail fast nor roll back. A CloudFormation consumer is left with a stack permanently in CREATE_IN_PROGRESS that it can neither finish nor cleanly delete.

Fix: the application-version state machine that must drive an S3 source bundle to a terminal Status, the environment-launch path that consumes a VersionLabel and must carry the environment to Ready, the DescribeEnvironmentHealth state that derives Status/HealthStatus, and the CloudFormation resource handlers for AWS::ElasticBeanstalk::ApplicationVersion and AWS::ElasticBeanstalk::Environment, which must drive their resources to a terminal state so the stack settles.

Note for the fixer: this exact check id is already listed by several OPEN issues describing the same stall — 20261230T200045Z-elasticbeanstalk-2-causes-neither-the-cloudformation-s3-source.md (its Cause 1), 20261231T031958Z-elasticbeanstalk-the-cloudformation-s3-source-bundle-application-version-62fecb.md and 20261231T042914Z-elasticbeanstalk-the-cloudformation-s3-source-bundle-application-version-5211ec.md. None of them carries this check's replay key (a budget-killed check emits none), which is why the report did not mark it OWNED and it had to be filed again. Close the stall ONCE, wherever it is still open, rather than fixing it several times.

Traces: elasticbeanstalk.deploy-application-with-source-bundle-version-is-active.

## Evidence
Suite report: Total 212/251 passed (84.5%); Mismatched 38 | Errored 1 | Skipped 0 | Unloadable 0. Per-service line '### elasticbeanstalk 172/191 (90%) 19 failed'; of the listed elasticbeanstalk failures, every other one is marked OWNED by an open issue and this is the only one marked neither ALREADY FILED nor OWNED.

#### [mismatch] elasticbeanstalk.deploy-application-with-source-bundle-version-is-active
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): bucket = eb.create_storage_location()['S3Bucket']; s3.put_object(Bucket=bucket, Key='<app>/bundle.zip', Body=<zip with package.json + app.js>); cfn.create_stack(Capabilities=['CAPABILITY_IAM']) with Application{ApplicationName:<app>} + ApplicationVersion{ApplicationName: Ref App, SourceBundle:{S3Bucket: bucket, S3Key:'<app>/bundle.zip'}} + a role trusting elasticbeanstalk.amazonaws.com + a role trusting ec2.amazonaws.com + InstanceProfile + Environment{VersionLabel: Ref AppVersion, EnvironmentType=SingleInstance, ServiceRole, IamInstanceProfile, aws:elasticbeanstalk:healthreporting:system/SystemType=enhanced} reaches the terminal StackStatus CREATE_COMPLETE; describe_application_versions(ApplicationName=<app>) returns exactly one version whose VersionLabel is not 'Sample Application'; describe_environments(ApplicationName=<app>, IncludeDeleted=False) reports exactly one environment carrying that VersionLabel; describe_environment_health(EnvironmentName=<env>, AttributeNames=['All']) returns 200 with Status='Ready' and HealthStatus in ('Ok','Info'); a final describe_environments still reports that VersionLabel.
Actual (emulator): the check process is killed at its 60 s budget with NO assertion reached — it is blocked in the 2 s describe_stacks terminal-status poll and/or the 20 s describe_environment_health Status='Ready' poll. No HTTP status, no error code and no error message is produced: nothing is refused, the sequence simply never terminates, so there is no diverging message wording to quote.

Same-run context: every other environment-lifecycle check under '### elasticbeanstalk', '### ec2__elasticbeanstalk' and '### elasticbeanstalk__sqs' in this replay either times out the same way or is OWNED by an open 'environment never reaches Ready' / 'no data plane' issue, which places the stall in the application-version and environment state machines rather than in one serializer. Generated names, the region, the account, the selected solution stack and per-run timings are per-run values and are not part of any requirement.

## Steps to Reproduce
Boot the emulator and point botocore clients (elasticbeanstalk, s3, cloudformation, iam) at it.
1. bucket = eb.create_storage_location()['S3Bucket']; s3.put_object(Bucket=bucket, Key='<app>/bundle.zip', Body=<zip containing package.json and app.js>).
2. Pick a non-Docker Node.js stack from eb.list_available_solution_stacks()['SolutionStacks'].
3. cfn.create_stack(StackName=<stack>, Capabilities=['CAPABILITY_IAM'], TemplateBody=<Application{ApplicationName:<app>} + ApplicationVersion{ApplicationName: Ref App, SourceBundle:{S3Bucket: bucket, S3Key:'<app>/bundle.zip'}} + IAM role trusting elasticbeanstalk.amazonaws.com with the EnhancedHealth and ManagedUpdatesCustomerRolePolicy managed policies + IAM role trusting ec2.amazonaws.com with AWSElasticBeanstalkWebTier + InstanceProfile + Environment{ApplicationName: Ref App, VersionLabel: Ref AppVersion, SolutionStackName:<picked stack>, OptionSettings:[EnvironmentType=SingleInstance, ServiceRole, IamInstanceProfile, aws:elasticbeanstalk:healthreporting:system/SystemType=enhanced]}>).
4. Poll cfn.describe_stacks(StackName=<stack>) every 2 s — observe StackStatus never reaches CREATE_COMPLETE / CREATE_FAILED / ROLLBACK_COMPLETE / ROLLBACK_FAILED.
5. eb.describe_application_versions(ApplicationName=<app>) — expect exactly one version whose VersionLabel is not 'Sample Application'.
6. eb.describe_environments(ApplicationName=<app>, IncludeDeleted=False) — expect exactly one environment whose VersionLabel equals that label.
7. Poll eb.describe_environment_health(EnvironmentName=<env>, AttributeNames=['All']) every 20 s — observe Status never becomes 'Ready' with HealthStatus in ('Ok','Info'); nothing is refused and the caller hangs until its budget expires.
8. Re-replay elasticbeanstalk.deploy-application-with-source-bundle-version-is-active.
