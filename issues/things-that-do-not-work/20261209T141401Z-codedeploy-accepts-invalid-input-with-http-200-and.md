Issue-Source: trace-sweep-divergence
Issue-Trace: codedeploy-batch-get-application-revisions-input-refusals
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codedeploy-batch-get-application-revisions-input-refusals codedeploy-create-deployment-group-ec2-tag-filter-rejected codedeploy-create-deployment-group-processes-to-suspend-refused codedeploy-create-deployment-group-unknown-auto-scaling-group codedeploy-list-application-revisions-empty-key-prefix-filter codedeploy-list-deployments-empty-external-id-refused codedeploy-update-deployment-group-incomplete-blue-green-configuration-rejected codedeploy-update-deployment-group-processes-to-suspend-refused codedeploy-update-deployment-group-target-validation-errors codedeploy-update-deployment-group-unknown-auto-scaling-group-refused codedeploy-zonal-deployment-config-validation
Issue-Shape-Id: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Key: codedeploy|BatchGetApplicationRevisions|4xx->2xx|$.__type
Issue-Key: codedeploy|BatchGetApplicationRevisions|4xx->2xx|$.message
Issue-Key: codedeploy|BatchGetApplicationRevisions|4xx->2xx|status
Issue-Key: codedeploy|CreateDeploymentGroup|4xx->2xx|$.__type
Issue-Key: codedeploy|CreateDeploymentGroup|4xx->2xx|$.message
Issue-Key: codedeploy|CreateDeploymentGroup|4xx->2xx|status
Issue-Key: codedeploy|GetDeploymentGroup|4xx->2xx|$.__type
Issue-Key: codedeploy|GetDeploymentGroup|4xx->2xx|$.message
Issue-Key: codedeploy|GetDeploymentGroup|4xx->2xx|status
Issue-Key: codedeploy|ListApplicationRevisions|4xx->2xx|$.__type
Issue-Key: codedeploy|ListApplicationRevisions|4xx->2xx|$.message
Issue-Key: codedeploy|ListApplicationRevisions|4xx->2xx|status
Issue-Key: codedeploy|ListDeployments|4xx->2xx|$.__type
Issue-Key: codedeploy|ListDeployments|4xx->2xx|$.message
Issue-Key: codedeploy|ListDeployments|4xx->2xx|status
Issue-Key: codedeploy|UpdateDeploymentGroup|4xx->2xx|$.__type
Issue-Key: codedeploy|UpdateDeploymentGroup|4xx->2xx|$.message
Issue-Key: codedeploy|UpdateDeploymentGroup|4xx->2xx|status
Issue-Key: codedeploy|CreateDeploymentConfig|4xx->2xx|$.__type
Issue-Key: codedeploy|CreateDeploymentConfig|4xx->2xx|$.message
Issue-Key: codedeploy|CreateDeploymentConfig|4xx->2xx|status
Issue-Key: codedeploy|GetDeploymentConfig|4xx->2xx|$.__type
Issue-Key: codedeploy|GetDeploymentConfig|4xx->2xx|$.message
Issue-Key: codedeploy|GetDeploymentConfig|4xx->2xx|status
Issue-Commit: 5580c611ba45c8f94725b728563a29fb29c380e6

# CodeDeploy accepts invalid input with HTTP 200 and persists state AWS refuses to create

> _Note: this issue was identified against the code base at commit `5580c611ba45c8f94725b728563a29fb29c380e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeploymentGroup

## Description
This bundle has 8 causes, all one shared fault: an input CodeDeploy refuses with a modeled 400 error is instead ACCEPTED by the emulator with HTTP 200 and no error body at all, and in two of the causes the resource the refused call should never have created is then readable afterwards. The validation is simply absent, so the response carries no $.__type and no $.message. The eight differ by operation and by which validation rule is missing, so all eight must be closed.

SHARED AWS GROUNDING. Smithy services/service-com-amazonaws-codedeploy-codedeploy-20141006/smithy-model/com-amazonaws-codedeploy-codedeploy-20141006.json (com.amazonaws.codedeploy#CodeDeploy_20141006); each error named below is bound to its operation in the model, errorKind client, httpError 400.

Cause 1 of 8 — BatchGetApplicationRevisions with an incomplete S3 revision location. AWS: BatchGetApplicationRevisions models InvalidRevisionException (400). An S3 revision location that does not carry all of bucket, key and bundleType is refused with InvalidRevisionException and message exactly 'Bucket, Key and BundleType must be specified' (fixed text). Emulator: HTTP 200 with no __type and no message. Fix: the BatchGetApplicationRevisions revision validation. Traces: codedeploy-batch-get-application-revisions-input-refusals#task#7.

Cause 2 of 8 — CreateDeploymentGroup with an EC2 tag filter missing its Value. AWS: CreateDeploymentGroup models InvalidEC2TagException (400). An ec2TagFilters entry whose Type is VALUE_ONLY or KEY_AND_VALUE but which carries no Value is refused with InvalidEC2TagException and message exactly 'A value must be provided for VALUE_ONLY and KEY_AND_VALUE EC2 Tags .' (reproduce AWS's text verbatim, including the space before the final period). Emulator: HTTP 200 — the group is created. Fix: the CreateDeploymentGroup ec2TagFilters validation, which must run before the group is persisted. Traces: codedeploy-create-deployment-group-ec2-tag-filter-rejected#task#6 (cluster also covers codedeploy-create-deployment-group-processes-to-suspend-refused#task#5 and codedeploy-create-deployment-group-unknown-auto-scaling-group#task#4).

Cause 3 of 8 — GetDeploymentGroup finds the group a refused CreateDeploymentGroup should not have created. AWS: GetDeploymentGroup models DeploymentGroupDoesNotExistException (400) with the template 'No Deployment Group found for name: <deploymentGroupName>' — fixed text 'No Deployment Group found for name: ' plus the deploymentGroupName from the request. Because AWS refused the creating call (cause 2 / the other invalid CreateDeploymentGroup inputs in these fixtures), the group does not exist and the follow-up read is a 400. Emulator: HTTP 200 with a deploymentGroupInfo for the group it wrongly created. This is the persistence consequence of the missing create-time validation; it is listed separately because a fixer must verify the read-back is a 400 once validation is restored, not just that the create fails. Fix: the CreateDeploymentGroup handler's ordering of validation versus state mutation (same component as cause 2). Traces: codedeploy-create-deployment-group-ec2-tag-filter-rejected#task#9 (cluster also covers codedeploy-create-deployment-group-processes-to-suspend-refused#task#6 and codedeploy-create-deployment-group-unknown-auto-scaling-group#task#5).

Cause 4 of 8 — ListApplicationRevisions with an empty s3KeyPrefix. AWS: ListApplicationRevisions models InvalidKeyPrefixFilterException (400); input member s3KeyPrefix -> S3Key. An s3KeyPrefix present but empty is refused with InvalidKeyPrefixFilterException and message exactly 'S3 object key prefix filter is specified but missing' (fixed text). Emulator: HTTP 200 with a normal listing. Fix: the ListApplicationRevisions filter validation. Traces: codedeploy-list-application-revisions-empty-key-prefix-filter#task#2.

Cause 5 of 8 — ListDeployments with an empty externalId. AWS: ListDeployments models InvalidExternalIdException (400); input member externalId -> ExternalId. An externalId present but empty is refused with InvalidExternalIdException and message exactly 'External Id can not be empty.' (fixed text, AWS's 'can not' as two words). Emulator: HTTP 200 with a normal listing. Fix: the ListDeployments input validation. Traces: codedeploy-list-deployments-empty-external-id-refused#task#1.

Cause 6 of 8 — UpdateDeploymentGroup with a blue/green configuration lacking deploymentReadyOption. AWS: UpdateDeploymentGroup models InvalidBlueGreenDeploymentConfigurationException (400); input member blueGreenDeploymentConfiguration -> BlueGreenDeploymentConfiguration. A blue/green configuration supplied without its deploymentReadyOption is refused with InvalidBlueGreenDeploymentConfigurationException and message exactly 'Deployment ready option cannot be null for blue green deployment' (fixed text). Emulator: HTTP 200 — the update is applied. Fix: the UpdateDeploymentGroup blueGreenDeploymentConfiguration validation. Traces: codedeploy-update-deployment-group-incomplete-blue-green-configuration-rejected#task#5 (cluster also covers that fixture's task#6, codedeploy-update-deployment-group-processes-to-suspend-refused#task#5, codedeploy-update-deployment-group-target-validation-errors#task#5 and #task#7, codedeploy-update-deployment-group-unknown-auto-scaling-group-refused#task#5).

Cause 7 of 8 — CreateDeploymentConfig with an out-of-range zonal minimum-healthy-hosts percentage. AWS: CreateDeploymentConfig models InvalidZonalDeploymentConfigurationException (400); input member zonalConfig -> ZonalConfig, which carries the per-zone minimum healthy hosts setting. When that setting's Type is 'FLEET_PERCENT' its Value must be positive and below 100; otherwise the call is refused with InvalidZonalDeploymentConfigurationException and message exactly "The value of the 'Minimum health hosts per zone' setting when configured with a 'Type' value of 'FLEET_PERCENT' must be positive and less than 100." (fixed text, including AWS's 'health hosts' spelling and the embedded single quotes). Emulator: HTTP 200 — the deployment config is created. Fix: the CreateDeploymentConfig zonalConfig validation. Traces: codedeploy-zonal-deployment-config-validation#task#3.

Cause 8 of 8 — GetDeploymentConfig finds the config a refused CreateDeploymentConfig should not have created. AWS: GetDeploymentConfig models DeploymentConfigDoesNotExistException (400) with the template 'No deployment configuration found for name: <deploymentConfigName>' — fixed text 'No deployment configuration found for name: ' plus the deploymentConfigName from the request. Since AWS refused the create in cause 7, this read is a 400. Emulator: HTTP 200 with a deploymentConfigInfo. As with cause 3 this is the persistence consequence and must be re-verified separately. Fix: the CreateDeploymentConfig handler's ordering of validation versus state mutation (same component as cause 7). Traces: codedeploy-zonal-deployment-config-validation#task#6.

Why (all eight): an input the emulator accepts is one a user can never detect as wrong. A client whose request AWS would reject gets a success and an object in a configuration AWS forbids — a deployment group with a half-specified tag filter or blue/green config, a deployment config with a nonsensical zonal percentage — so IaC and CI pipelines validate clean against the emulator and then fail on the first real deploy, which is the exact failure mode an emulator exists to prevent. Causes 3 and 8 make it worse than a silent accept: subsequent reads report the forbidden resource as real, so the divergence propagates into every later step that lists or describes it, and negative tests ('this configuration must be rejected') pass vacuously. For causes 4 and 5 the 200 is a filter the emulator silently ignores, so a caller receives an unfiltered listing it believes is filtered.

Fix (all eight): the missing input validation in each named operation's handler in the codedeploy service under services/service-com-amazonaws-codedeploy-codedeploy-20141006 — add the modeled check, raise the modeled error with AWS's message, and run it before any state is written (causes 2/3 and 7/8).

## Evidence
Replayed corpus simparity-wire-aws-v1; 8 clusters, all service=codedeploy, verdict=mismatch, each expected_status 400 but actual_status 200 with $.__type and $.message absent.

Cause 1 BatchGetApplicationRevisions (codedeploy-batch-get-application-revisions-input-refusals#task#7): status expected 400, got 200; $.__type missing (expected 'InvalidRevisionException'); $.message missing (expected 'Bucket, Key and BundleType must be specified').
Cause 2 CreateDeploymentGroup (codedeploy-create-deployment-group-ec2-tag-filter-rejected#task#6, 3 steps): status expected 400, got 200; $.__type missing (expected 'InvalidEC2TagException'); $.message missing (expected 'A value must be provided for VALUE_ONLY and KEY_AND_VALUE EC2 Tags .').
Cause 3 GetDeploymentGroup (codedeploy-create-deployment-group-ec2-tag-filter-rejected#task#9, 3 steps): status expected 400, got 200; $.__type missing (expected 'DeploymentGroupDoesNotExistException'); $.message missing (expected 'No Deployment Group found for name: <deploymentGroupName>'; the recording's instance names 'sim2real-probe-codedeploy-dg-92e5285d', a per-run generated name).
Cause 4 ListApplicationRevisions (codedeploy-list-application-revisions-empty-key-prefix-filter#task#2): status expected 400, got 200; expected __type 'InvalidKeyPrefixFilterException' / 'S3 object key prefix filter is specified but missing'.
Cause 5 ListDeployments (codedeploy-list-deployments-empty-external-id-refused#task#1): status expected 400, got 200; expected __type 'InvalidExternalIdException' / 'External Id can not be empty.'
Cause 6 UpdateDeploymentGroup (codedeploy-update-deployment-group-incomplete-blue-green-configuration-rejected#task#5, 6 steps): status expected 400, got 200; expected __type 'InvalidBlueGreenDeploymentConfigurationException' / 'Deployment ready option cannot be null for blue green deployment'.
Cause 7 CreateDeploymentConfig (codedeploy-zonal-deployment-config-validation#task#3): status expected 400, got 200; expected __type 'InvalidZonalDeploymentConfigurationException' / "The value of the 'Minimum health hosts per zone' setting when configured with a 'Type' value of 'FLEET_PERCENT' must be positive and less than 100."
Cause 8 GetDeploymentConfig (codedeploy-zonal-deployment-config-validation#task#6): status expected 400, got 200; expected __type 'DeploymentConfigDoesNotExistException' / 'No deployment configuration found for name: <deploymentConfigName>' (recording's instance: 'sim2real-probe-cdcfg-badpct-5a7f84e7', a per-run name).

## Steps to Reproduce
1. Boot the emulator; point a codedeploy client at it. Create an application <app> and a deployment group <dg> where needed.
2. Cause 1: BatchGetApplicationRevisions(applicationName=<app>, revisions=[{revisionType:'S3', s3Location:{bucket:'b'}}]) with key/bundleType omitted -> expect 400 InvalidRevisionException / 'Bucket, Key and BundleType must be specified'; observe 200.
3. Cause 2: CreateDeploymentGroup(applicationName=<app>, deploymentGroupName=<dg2>, serviceRoleArn=<role>, ec2TagFilters=[{Type:'KEY_AND_VALUE', Key:'stage'}]) with Value omitted -> expect 400 InvalidEC2TagException / 'A value must be provided for VALUE_ONLY and KEY_AND_VALUE EC2 Tags .'; observe 200.
4. Cause 3: then GetDeploymentGroup(applicationName=<app>, deploymentGroupName=<dg2>) -> expect 400 DeploymentGroupDoesNotExistException / 'No Deployment Group found for name: <dg2>'; observe 200 with the group.
5. Cause 4: ListApplicationRevisions(applicationName=<app>, s3KeyPrefix='') -> expect 400 InvalidKeyPrefixFilterException.
6. Cause 5: ListDeployments(externalId='') -> expect 400 InvalidExternalIdException / 'External Id can not be empty.'
7. Cause 6: UpdateDeploymentGroup(applicationName=<app>, currentDeploymentGroupName=<dg>, blueGreenDeploymentConfiguration={terminateBlueInstancesOnDeploymentSuccess:{...}}) with deploymentReadyOption omitted -> expect 400 InvalidBlueGreenDeploymentConfigurationException.
8. Cause 7: CreateDeploymentConfig(deploymentConfigName=<cfg>, computePlatform='Server', zonalConfig={minimumHealthyHostsPerZone:{type:'FLEET_PERCENT', value:0}}) -> expect 400 InvalidZonalDeploymentConfigurationException; observe 200.
9. Cause 8: then GetDeploymentConfig(deploymentConfigName=<cfg>) -> expect 400 DeploymentConfigDoesNotExistException / 'No deployment configuration found for name: <cfg>'; observe 200.
10. Re-replay the fixtures in Issue-Trace/Issue-Step and Issue-Trace-Ids.
