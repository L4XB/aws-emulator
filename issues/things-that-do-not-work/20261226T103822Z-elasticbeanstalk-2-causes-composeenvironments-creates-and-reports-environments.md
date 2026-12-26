Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk.e2e-compose-multi-tier-application-environments elasticbeanstalk.deploy-application-with-source-bundle-version-is-active elasticbeanstalk.deploy-environment-via-cloudformation-serves-traffic elasticbeanstalk.describe-instances-health-malformed-request-rejected elasticbeanstalk.describe-instances-health-unknown-environment-must-fail
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk.e2e-compose-multi-tier-application-environments|run#30|AssertionError|assert composed == {}, (
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 82e6fd0e95b4fe234caf1a0e9ac8523eff4d3e93

# elasticbeanstalk: 2 causes — ComposeEnvironments creates and reports environments for a doc-conformant manifest set instead of returning an empty Environments list, and the CloudFormation S3-source-bundle deploy still never reaches a terminal reading

> _Note: this issue was identified against the code base at commit `82e6fd0e95b4fe234caf1a0e9ac8523eff4d3e93`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ComposeEnvironments

## Description
TWO net-new root causes in the elasticbeanstalk service, both grounded in failing behavioral checks this replay marked neither ALREADY FILED nor OWNED. Both must be closed before this issue is submitted.

Cause 1 of 2: ComposeEnvironments accepts a two-tier env.yaml manifest set and actually composes the environments, reporting them in Environments, where AWS returns an empty Environments list and creates nothing. Failing check id: elasticbeanstalk.e2e-compose-multi-tier-application-environments

AWS: Smithy (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice) — ComposeEnvironments takes ApplicationName (@length 1..100), GroupName (@length 1..19) and VersionLabels, answers 200 with EnvironmentDescriptionsMessage {Environments, NextToken}, and models only InsufficientPrivilegesException (403) and TooManyEnvironmentsException (400). The model says nothing about which manifests compose, so this is recorded behavior only: against current solution stacks, a ComposeEnvironments call carrying two doc-conformant manifest versions (AWSConfigurationTemplateVersion 1.1.0.0, SolutionStack, EnvironmentName, EnvironmentTier WebServer/Standard and Worker/SQS-HTTP, EnvironmentLinks) returns 200 with an EMPTY Environments list and creates NEITHER environment — a subsequent DescribeEnvironments(ApplicationName=<app>, EnvironmentNames=[<front>, <worker>], IncludeDeleted=False) finds no environments under the names the manifests requested. The request is not refused; it is a 200 that composes nothing.

Emulator: the same call returns 200 with one Environments entry per supplied version label — in the replay, a mapping of VersionLabel to EnvironmentName where each requested tier appears with the name derived from the manifest group (one entry per version label passed in VersionLabels), i.e. the emulator composed both tiers. The concrete labels/names in the replay output are this run's generated values and are not part of the requirement; the requirement is that the list is empty and nothing is created.

Why: a client that uses ComposeEnvironments as AWS behaves today sees it as a no-op and falls back to CreateEnvironment per tier; against the emulator it instead finds environments it never created through its own path, so the same application ends up with duplicate/unmanaged environments, its environment-name namespace is consumed, and a teardown that only terminates what it created leaks environments.

Fix: the ComposeEnvironments handler and the manifest (env.yaml) path it drives — it must answer 200 with an empty Environments list and create no environment state, rather than fabricating EnvironmentDescription entries and environment records from the version labels.

Traces: elasticbeanstalk.e2e-compose-multi-tier-application-environments

Cause 2 of 2: a CloudFormation stack that creates an Elastic Beanstalk application, an application version built from a real S3 source bundle, and an enhanced-health SingleInstance environment reaches no terminal reading at all — neither the stack status nor DescribeEnvironmentHealth ever settles. Failing check id: elasticbeanstalk.deploy-application-with-source-bundle-version-is-active

AWS: Smithy — DescribeEnvironmentHealth takes EnvironmentName (@length 4..40) or EnvironmentId plus AttributeNames, and answers 200 with Status from the EnvironmentHealth vocabulary and HealthStatus from the enhanced-health vocabulary (NoData, Unknown, Pending, Ok, Info, Warning, Degraded, Severe, Suspended); its only modelled errors, ElasticBeanstalkServiceException (400) and InvalidRequestException (400), do not apply to a well-formed read of an existing environment, so such a read is a 200. Recorded behavior for the rest of the sequence: the stack reaches the terminal status CREATE_COMPLETE; DescribeApplicationVersions lists exactly the one created version, whose VersionLabel is the created label and never the literal 'Sample Application'; DescribeEnvironments reports that same VersionLabel on the environment; and DescribeEnvironmentHealth(AttributeNames=['All']) settles on Status='Ready' with HealthStatus in ('Ok','Info'). How long each step takes is per-run and is NOT the requirement; that each reaches a TERMINAL reading is.

Emulator: no assertion in the check body is reached — the replay reports 'the check timed out: its process outlived its 60s budget and was killed'. The body can only block in its 2 s describe_stacks poll for a terminal StackStatus or its 20 s describe_environment_health poll for Status='Ready' with HealthStatus in ('Ok','Info'). No HTTP status, error code or message is produced: nothing is refused, the sequence simply never terminates.

Why: the service's primary end-to-end use — put a bundle in the CreateStorageLocation bucket, create the application version from it, launch an environment on that VersionLabel, wait for it to report healthy and running that version — yields neither success nor failure. A client waiter never returns, and with nothing refused there is no error code to branch on, so an orchestrator cannot tell 'still launching' from 'stuck forever' and can neither fail fast nor roll back.

Fix: the application-version state machine that must drive an S3 source bundle to a deployable (PROCESSED) version, the environment launch that consumes a VersionLabel, the DescribeEnvironmentHealth state that derives Status/HealthStatus, and the CloudFormation resource handlers for AWS::ElasticBeanstalk::ApplicationVersion and AWS::ElasticBeanstalk::Environment, which must drive their resources to a terminal state so the stack settles.

OVERLAP, stated plainly for Cause 2: several OPEN issues describe this same stall and name this same check id — 20261226T020629Z-elasticbeanstalk-the-cloudformation-s3-source-bundle-application-version-bf823c.md, 20261226T003941Z-elasticbeanstalk-the-cloudformation-s3-source-bundle-application-version-c911ab.md, 20261225T175513Z-elasticbeanstalk-2-causes-listplatformversions-serves-aws-owned-summaries.md (Cause 2 of 2), 20261225T131717Z-elasticbeanstalk-the-cloudformation-s3-source-bundle-application-version-2bd2ee.md, 20261225T072747Z-elasticbeanstalk-the-cloudformation-s3-source-bundle-application-version.md and 20261225T120000Z-elasticbeanstalk-3-causes-cname-agreement-bundle-deploy-and-managed-update-refusal.md (its bundle-deploy cause). A timeout yields no replay key, so this check can never be marked OWNED and resurfaces on every sweep; the sweep rules require filing it. If any of those issues is still open, close this cause there ONCE rather than fixing it several times over. Cause 1 (ComposeEnvironments) is NOT described by any open issue.

Traces: elasticbeanstalk.deploy-application-with-source-bundle-version-is-active

## Evidence
Suite report (Total: 217/245 passed, 88.6%; ### elasticbeanstalk 181/191 (95%), 10 failed):

#### [mismatch] elasticbeanstalk.e2e-compose-multi-tier-application-environments
  AssertionError: ComposeEnvironments reported environments for a doc-conformant two-tier manifest set ({'front-<group>': 'front-<group>', 'worker-<group>': 'worker-<group>'}) -- if this stack's ComposeEnvironments support has been restored, this check's contract (asserting the withdrawal) is stale ...
  (the '<group>' token above is this run's generated group id; only the shape — one Environments entry per supplied VersionLabel — is the divergence)

Expected (AWS), Cause 1: eb.compose_environments(ApplicationName=<app>, GroupName=<group>, VersionLabels=[<front version>, <worker version>]) returns 200 with Environments == [] and creates nothing; eb.describe_environments(ApplicationName=<app>, EnvironmentNames=[<front env>, <worker env>], IncludeDeleted=False) then returns Environments == [].
Actual (emulator), Cause 1: 200 with one EnvironmentDescription per supplied version label, i.e. both tiers composed. The check's positive control — a plain CreateEnvironment on the SAME solution stack and IAM prerequisites — had already reached Ready, so this is the ComposeEnvironments manifest path specifically, not an unhealthy account.

#### [mismatch] elasticbeanstalk.deploy-application-with-source-bundle-version-is-active
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS), Cause 2: create_stack(Capabilities=['CAPABILITY_IAM']) with Application + ApplicationVersion{SourceBundle: s3://<CreateStorageLocation bucket>/<app>/bundle.zip} + an elasticbeanstalk.amazonaws.com service role + an ec2.amazonaws.com instance role and instance profile + a SingleInstance Environment{VersionLabel: Ref AppVersion, SystemType=enhanced} reaches the terminal stack status CREATE_COMPLETE; describe_application_versions returns exactly one version whose VersionLabel is not 'Sample Application'; describe_environments reports that VersionLabel on the environment; describe_environment_health(AttributeNames=['All']) returns 200 with Status='Ready' and HealthStatus in ('Ok','Info').
Actual (emulator), Cause 2: the check process is killed at its budget with NO assertion reached — blocked in the 2 s describe_stacks terminal-status poll and/or the 20 s describe_environment_health poll. No HTTP status, no error code and no error message are emitted; nothing is refused, so there is no diverging code/message to quote, only a non-terminating sequence.

## Steps to Reproduce
Boot the emulator and point botocore clients (elasticbeanstalk, s3, cloudformation) at it.

Cause 1 — ComposeEnvironments:
1. eb.create_application(ApplicationName=<app>).
2. bucket = eb.create_storage_location()['S3Bucket']; pick a Node.js solution stack from eb.list_available_solution_stacks().
3. Upload two manifest-only source bundles (each a zip containing env.yaml) and create two application versions from them: a WebServer/Standard manifest (AWSConfigurationTemplateVersion: 1.1.0.0, SolutionStack, EnvironmentName: front+, EnvironmentTier Name WebServer/Type Standard, EnvironmentLinks WORKERQUEUE -> worker+) and a Worker/SQS-HTTP manifest (EnvironmentName: worker+, EnvironmentTier Name Worker/Type SQS/HTTP).
4. As a positive control, eb.create_environment(...) on the same solution stack and IAM option settings and wait for Status 'Ready'.
5. resp = eb.compose_environments(ApplicationName=<app>, GroupName=<group>, VersionLabels=[<front version>, <worker version>]) — observe resp['Environments'] is NON-empty (one entry per version label) instead of empty.
6. eb.describe_environments(ApplicationName=<app>, EnvironmentNames=['front-<group>', 'worker-<group>'], IncludeDeleted=False) — observe environments exist that AWS would never have created.

Cause 2 — CloudFormation S3-source-bundle deploy:
1. bucket = eb.create_storage_location()['S3Bucket']; s3.put_object(Bucket=bucket, Key='<app>/bundle.zip', Body=<zip containing package.json + app.js>).
2. Pick a non-Docker Node.js stack from eb.list_available_solution_stacks()['SolutionStacks'].
3. cfn.create_stack(StackName=<stack>, Capabilities=['CAPABILITY_IAM'], TemplateBody=<Application + ApplicationVersion{SourceBundle:{S3Bucket:bucket,S3Key:'<app>/bundle.zip'}} + IAM role trusting elasticbeanstalk.amazonaws.com + IAM role trusting ec2.amazonaws.com + InstanceProfile + Environment{VersionLabel: Ref AppVersion, EnvironmentType=SingleInstance, ServiceRole, IamInstanceProfile, aws:elasticbeanstalk:healthreporting:system/SystemType=enhanced}>).
4. Poll cfn.describe_stacks(StackName=<stack>) every 2 s — observe StackStatus never becomes terminal (CREATE_COMPLETE / CREATE_FAILED / ROLLBACK_COMPLETE / ROLLBACK_FAILED).
5. Poll eb.describe_environment_health(EnvironmentName=<the stack's environment>, AttributeNames=['All']) — observe Status never becomes 'Ready' with HealthStatus in ('Ok','Info').

Then re-replay both check ids in trace_ids.
