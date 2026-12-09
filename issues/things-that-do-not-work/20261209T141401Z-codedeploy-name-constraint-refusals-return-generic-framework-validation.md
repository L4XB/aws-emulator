Issue-Source: trace-sweep-divergence
Issue-Trace: codedeploy-batch-get-application-revisions-input-refusals
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codedeploy-batch-get-application-revisions-input-refusals codedeploy-batch-get-applications-name-validation-errors codedeploy-create-deployment-group-config-name-format-rejected codedeploy-create-deployment-group-malformed-application-name codedeploy-create-deployment-group-without-service-role-rejected codedeploy-delete-deployment-group-malformed-application-name-rejected codedeploy-delete-deployment-group-name-over-limit codedeploy-get-application-revision-refusals codedeploy-get-deployment-group-name-validation codedeploy-list-deployments-application-name-format-refused codedeploy-list-deployments-group-name-characters-refused codedeploy-list-deployments-malformed-next-token-refused codedeploy-list-deployments-reversed-time-range-refused codedeploy-update-deployment-group-application-name-format-refused codedeploy-update-deployment-group-malformed-deployment-config-name-rejected codedeploy-update-deployment-group-current-name-missing-refused codedeploy-update-deployment-group-malformed-new-group-name-rejected codedeploy-update-deployment-group-processes-to-suspend-refused codedeploy-update-deployment-group-unsupported-deployment-style-rejected
Issue-Shape-Id: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Key: codedeploy|BatchGetApplicationRevisions|4xx->4xx|$.message
Issue-Key: codedeploy|BatchGetApplications|4xx->4xx|$.message
Issue-Key: codedeploy|CreateDeploymentGroup|4xx->4xx|$.message
Issue-Key: codedeploy|DeleteDeploymentGroup|4xx->4xx|$.message
Issue-Key: codedeploy|GetApplicationRevision|4xx->4xx|$.message
Issue-Key: codedeploy|GetDeploymentGroup|4xx->4xx|$.message
Issue-Key: codedeploy|ListDeployments|4xx->4xx|$.message
Issue-Key: codedeploy|UpdateDeploymentGroup|4xx->4xx|$.message
Issue-Key: codedeploy|UpdateDeploymentGroup|4xx->4xx|$.__type
Issue-Commit: 5580c611ba45c8f94725b728563a29fb29c380e6

# CodeDeploy name-constraint refusals return generic framework validation text instead of the service's own messages

> _Note: this issue was identified against the code base at commit `5580c611ba45c8f94725b728563a29fb29c380e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetApplicationRevisions

## Description
This bundle has 9 causes, all one shared fault: when a CodeDeploy input violates a @length or @pattern constraint (or a @required member is absent), the emulator serves the generic Smithy constraint-violation text ("Value '<v>' at '<member>' failed to satisfy constraint: Member must ...", and in one case the "N validation error detected: ..." ValidationException envelope) rather than the short, service-specific message CodeDeploy words for its own InvalidApplicationNameException / InvalidDeploymentConfigNameException / DeploymentGroupNameRequiredException. The HTTP status (400) is right in every cause; the message text (and in cause 9 the error code too) is wrong. Each cause below is a distinct operation/member whose validation path must be corrected, so all nine must be closed.

SHARED AWS GROUNDING. Smithy (services/service-com-amazonaws-codedeploy-codedeploy-20141006/smithy-model/com-amazonaws-codedeploy-codedeploy-20141006.json, com.amazonaws.codedeploy#CodeDeploy_20141006): ApplicationName, DeploymentGroupName and DeploymentConfigName all carry @length(min 1, max 100) and @pattern ^[A-Za-z0-9+=,.@_-]*$. CodeDeploy does NOT surface these as a generic constraint report: it maps a bad name to its own modeled error with a fixed sentence. The fixed texts are 'Application name contains invalid characters.', 'Application names have a maximum length of 100', 'Deployment Config name contains invalid characters.' and 'Deployment Group name is missing' — none of them interpolates the offending value or the member path, so there are no variable parts to fill in at all. The modeled error codes are InvalidApplicationNameException, InvalidDeploymentConfigNameException and DeploymentGroupNameRequiredException (all httpError 400, client). Where the bound differs from a literal, the rule is the modeled one: max length 100, pattern ^[A-Za-z0-9+=,.@_-]*$.

Cause 1 of 9 — BatchGetApplicationRevisions, applicationName pattern. AWS: Smithy BatchGetApplicationRevisions.applicationName -> ApplicationName @pattern ^[A-Za-z0-9+=,.@_-]*$; error InvalidApplicationNameException, 400. An applicationName containing a character outside the pattern (the recording uses a trailing '!') is refused 400 with message exactly 'Application name contains invalid characters.' Emulator: 400 with "Value '<applicationName>' at 'applicationName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[A-Za-z0-9+=,.@_-]*$". Fix: the BatchGetApplicationRevisions input validation. Traces: codedeploy-batch-get-application-revisions-input-refusals#task#4 (cluster also covers task#5).

Cause 2 of 9 — BatchGetApplications, applicationNames list member pattern. AWS: Smithy BatchGetApplications.applicationNames -> ApplicationsList of ApplicationName (same @pattern); error InvalidApplicationNameException, 400. A list entry with a space in it is refused 400, message exactly 'Application name contains invalid characters.' — AWS names neither the entry's index nor its value. Emulator: 400 with "Value '<entry>' at 'applicationNames.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[A-Za-z0-9+=,.@_-]*$", i.e. it leaks a member path a client never sees from CodeDeploy. Fix: the BatchGetApplications input validation. Traces: codedeploy-batch-get-applications-name-validation-errors#task#2 (cluster also covers task#3).

Cause 3 of 9 — CreateDeploymentGroup, deploymentConfigName pattern. AWS: Smithy CreateDeploymentGroup.deploymentConfigName -> DeploymentConfigName @pattern ^[A-Za-z0-9+=,.@_-]*$; error InvalidDeploymentConfigNameException, 400. A deploymentConfigName containing spaces is refused 400 with message exactly 'Deployment Config name contains invalid characters.' Emulator: 400 with "Value '<deploymentConfigName>' at 'deploymentConfigName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[A-Za-z0-9+=,.@_-]*$". Fix: the CreateDeploymentGroup input validation. Traces: codedeploy-create-deployment-group-config-name-format-rejected#task#6 (cluster also covers that fixture's task#7, codedeploy-create-deployment-group-malformed-application-name#task#1 and #task#2, and codedeploy-create-deployment-group-without-service-role-rejected#task#2).

Cause 4 of 9 — DeleteDeploymentGroup, applicationName length. AWS: Smithy DeleteDeploymentGroup.applicationName -> ApplicationName @length max 100; error InvalidApplicationNameException, 400. An applicationName longer than 100 characters is refused 400 with message exactly 'Application names have a maximum length of 100' (fixed text; the only value in it is the modeled bound 100). Emulator: 400 with "Value '<applicationName>' at 'applicationName' failed to satisfy constraint: Member must have length less than or equal to 100". Fix: the DeleteDeploymentGroup input validation. Traces: codedeploy-delete-deployment-group-malformed-application-name-rejected#task#1 (cluster also covers that fixture's task#4 and codedeploy-delete-deployment-group-name-over-limit#task#2).

Cause 5 of 9 — GetApplicationRevision, applicationName length. AWS: Smithy GetApplicationRevision.applicationName -> ApplicationName @length max 100; error InvalidApplicationNameException, 400; message exactly 'Application names have a maximum length of 100'. Emulator: 400 with the generic "... failed to satisfy constraint: Member must have length less than or equal to 100". Fix: the GetApplicationRevision input validation. Traces: codedeploy-get-application-revision-refusals#task#5 (cluster also covers task#6).

Cause 6 of 9 — GetDeploymentGroup, applicationName length. AWS: Smithy GetDeploymentGroup.applicationName -> ApplicationName @length max 100; error InvalidApplicationNameException, 400; message exactly 'Application names have a maximum length of 100'. Emulator: 400 with the generic constraint text. Fix: the GetDeploymentGroup input validation. Traces: codedeploy-get-deployment-group-name-validation#task#5 (cluster also covers task#7).

Cause 7 of 9 — ListDeployments, applicationName length. AWS: Smithy ListDeployments.applicationName -> ApplicationName @length max 100 (optional member, but still constrained); error InvalidApplicationNameException, 400; message exactly 'Application names have a maximum length of 100'. Emulator: 400 with the generic constraint text. Fix: the ListDeployments input validation. Traces: codedeploy-list-deployments-application-name-format-refused#task#2 (cluster also covers that fixture's task#3, codedeploy-list-deployments-group-name-characters-refused#task#1, codedeploy-list-deployments-malformed-next-token-refused#task#1 and codedeploy-list-deployments-reversed-time-range-refused#task#1).

Cause 8 of 9 — UpdateDeploymentGroup, applicationName length. AWS: Smithy UpdateDeploymentGroup.applicationName -> ApplicationName @length max 100; error InvalidApplicationNameException, 400; message exactly 'Application names have a maximum length of 100'. Emulator: 400 with the generic constraint text. Fix: the UpdateDeploymentGroup input validation. Traces: codedeploy-update-deployment-group-application-name-format-refused#task#2 (cluster also covers that fixture's task#3 and codedeploy-update-deployment-group-malformed-deployment-config-name-rejected#task#5 and #task#6).

Cause 9 of 9 — UpdateDeploymentGroup, currentDeploymentGroupName absent: wrong error CODE as well as wrong message. AWS: Smithy UpdateDeploymentGroup.currentDeploymentGroupName is @required; the modeled error for its absence is DeploymentGroupNameRequiredException (400) with message exactly 'Deployment Group name is missing' — CodeDeploy has a dedicated required-ness error and does not use a generic ValidationException. Emulator: 400 with __type 'ValidationException' and "1 validation error detected: Value null at 'currentDeploymentGroupName' failed to satisfy constraint: Member must not be null". Fix: the UpdateDeploymentGroup input validation — raise the service's own required-member error before the generic required-member check runs. Traces: codedeploy-update-deployment-group-current-name-missing-refused#task#2 (cluster also covers that fixture's task#3, codedeploy-update-deployment-group-malformed-new-group-name-rejected#task#5 and #task#6, codedeploy-update-deployment-group-processes-to-suspend-refused#task#4 and codedeploy-update-deployment-group-unsupported-deployment-style-rejected#task#5).

Why (all nine): the error message and, in cause 9, the error code are part of the API contract. Clients and tests that branch on CodeDeploy's documented sentences, or that assert on __type, see an error class CodeDeploy never returns; retry/classification logic keyed on InvalidApplicationNameException vs ValidationException takes the wrong branch, and the generic text leaks Smithy member paths ('applicationNames.1.member') that no real CodeDeploy response contains. It also inverts the information a user gets: AWS tells them which rule they broke, the emulator echoes their own input back.

Fix (all nine): the per-operation input validation layer of the codedeploy service in services/service-com-amazonaws-codedeploy-codedeploy-20141006 — the CodeDeploy name constraints must be checked by the operation's own validator, which raises the service's modeled error with its fixed sentence, instead of falling through to the shared Smithy constraint reporter.

## Evidence
Replayed corpus simparity-wire-aws-v1 against the booted emulator; 9 clusters, all service=codedeploy, verdict=mismatch, all status 400 expected and 400 observed (except cause 9, which also diverges on __type).

Cause 1 BatchGetApplicationRevisions (codedeploy-batch-get-application-revisions-input-refusals#task#4): $.message expected 'Application name contains invalid characters.', got "Value 'sim2real-probe-codedeploy-a450df28!' at 'applicationName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[A-Za-z0-9+=,.@_-]*$". (The 'sim2real-probe-codedeploy-a450df28!' value is this run's generated name, not part of the requirement.)

Cause 2 BatchGetApplications (codedeploy-batch-get-applications-name-validation-errors#task#2): $.message expected 'Application name contains invalid characters.', got "Value 'sim2real probe app' at 'applicationNames.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[A-Za-z0-9+=,.@_-]*$".

Cause 3 CreateDeploymentGroup (codedeploy-create-deployment-group-config-name-format-rejected#task#6): $.message expected 'Deployment Config name contains invalid characters.', got "Value 'CodeDeployDefault All At Once' at 'deploymentConfigName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[A-Za-z0-9+=,.@_-]*$". 5 steps affected.

Cause 4 DeleteDeploymentGroup (codedeploy-delete-deployment-group-malformed-application-name-rejected#task#1): $.message expected 'Application names have a maximum length of 100', got "Value '<101+ char name>' at 'applicationName' failed to satisfy constraint: Member must have length less than or equal to 100". 3 steps affected.

Cause 5 GetApplicationRevision (codedeploy-get-application-revision-refusals#task#5): $.message expected 'Application names have a maximum length of 100', got the same generic length text. 2 steps affected.

Cause 6 GetDeploymentGroup (codedeploy-get-deployment-group-name-validation#task#5): $.message expected 'Application names have a maximum length of 100', got the same generic length text. 2 steps affected.

Cause 7 ListDeployments (codedeploy-list-deployments-application-name-format-refused#task#2): $.message expected 'Application names have a maximum length of 100', got the same generic length text. 5 steps affected.

Cause 8 UpdateDeploymentGroup (codedeploy-update-deployment-group-application-name-format-refused#task#2): $.message expected 'Application names have a maximum length of 100', got the same generic length text. 4 steps affected.

Cause 9 UpdateDeploymentGroup (codedeploy-update-deployment-group-current-name-missing-refused#task#2): $.__type expected 'DeploymentGroupNameRequiredException', got 'ValidationException'; $.message expected 'Deployment Group name is missing', got "1 validation error detected: Value null at 'currentDeploymentGroupName' failed to satisfy constraint: Member must not be null". 6 steps affected.

## Steps to Reproduce
1. Boot the emulator and point an AWS SDK/CLI codedeploy client at it.
2. Cause 1: BatchGetApplicationRevisions(applicationName='anything!', revisions=[{revisionType:'S3',s3Location:{bucket:'b',key:'k',bundleType:'zip'}}]). Expect 400 InvalidApplicationNameException / 'Application name contains invalid characters.'
3. Cause 2: BatchGetApplications(applicationNames=['ok-name','name with spaces']). Expect 400 InvalidApplicationNameException / 'Application name contains invalid characters.' with no member path in the message.
4. Cause 3: CreateDeploymentGroup(applicationName=<existing app>, deploymentGroupName='dg', serviceRoleArn=<role>, deploymentConfigName='CodeDeployDefault All At Once'). Expect 400 InvalidDeploymentConfigNameException / 'Deployment Config name contains invalid characters.'
5. Causes 4-8: call DeleteDeploymentGroup, GetApplicationRevision, GetDeploymentGroup, ListDeployments and UpdateDeploymentGroup each with an applicationName of 101+ characters. Expect 400 InvalidApplicationNameException / 'Application names have a maximum length of 100' from each.
6. Cause 9: UpdateDeploymentGroup(applicationName=<existing app>) with currentDeploymentGroupName omitted. Expect 400 __type DeploymentGroupNameRequiredException / 'Deployment Group name is missing'; observe ValidationException / '1 validation error detected: ...' instead.
7. Re-replay the fixtures in Issue-Trace/Issue-Step and Issue-Trace-Ids to confirm all nine.
