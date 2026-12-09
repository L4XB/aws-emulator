Issue-Source: trace-sweep-divergence
Issue-Trace: codedeploy-update-deployment-group-config-and-name-errors
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codedeploy-update-deployment-group-config-and-name-errors codedeploy-update-deployment-group-incomplete-blue-green-configuration-rejected codedeploy-update-deployment-group-malformed-deployment-config-name-rejected codedeploy-update-deployment-group-malformed-new-group-name-rejected codedeploy-update-deployment-group-processes-to-suspend-refused codedeploy-update-deployment-group-rename-onto-existing-name-refused codedeploy-update-deployment-group-tag-filters-with-tag-set-rejected codedeploy-update-deployment-group-target-validation-errors codedeploy-update-deployment-group-unknown-auto-scaling-group-refused codedeploy-update-deployment-group-unsupported-deployment-style-rejected
Issue-Shape-Id: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Key: codedeploy|UpdateDeploymentGroup|2xx->2xx|$
Issue-Key: codedeploy|GetDeploymentGroup|2xx->2xx|$.deploymentGroupInfo.blueGreenDeploymentConfiguration
Issue-Key: codedeploy|GetDeploymentGroup|2xx->2xx|$.deploymentGroupInfo.ec2TagFilters
Issue-Key: codedeploy|GetDeploymentGroup|2xx->2xx|$.deploymentGroupInfo.ec2TagFilters[*].Key
Issue-Key: codedeploy|GetDeploymentGroup|2xx->2xx|$.deploymentGroupInfo.loadBalancerInfo
Issue-Commit: 5580c611ba45c8f94725b728563a29fb29c380e6

# CodeDeploy deployment-group responses serialize empty members AWS omits and lose supplied target values

> _Note: this issue was identified against the code base at commit `5580c611ba45c8f94725b728563a29fb29c380e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDeploymentGroup

## Description
This bundle has 5 causes, all in the deployment-group response serializer and the state behind it: the emulator emits structure members AWS leaves out of the response entirely, and in one case drops a value the caller supplied while inventing an empty one it did not. Every cause is a 200/200 body divergence — the status is right, the body is not. The five differ by operation and member, so all five must be closed.

SHARED AWS GROUNDING. Smithy services/service-com-amazonaws-codedeploy-codedeploy-20141006/smithy-model/com-amazonaws-codedeploy-codedeploy-20141006.json (com.amazonaws.codedeploy#CodeDeploy_20141006): UpdateDeploymentGroup -> output {hooksNotCleanedUp: AutoScalingGroupList}; GetDeploymentGroup -> output {deploymentGroupInfo: DeploymentGroupInfo}, whose members include ec2TagFilters (EC2TagFilterList), ec2TagSet, loadBalancerInfo (LoadBalancerInfo, with elbInfoList) and blueGreenDeploymentConfiguration. None of these output members is @required and none carries a @default, so in the awsJson1_1 wire form AWS omits a member it has no value for rather than serializing an empty list or a placeholder struct. The recordings confirm that: the expected bodies have the member ABSENT.

Cause 1 of 5 — UpdateDeploymentGroup returns hooksNotCleanedUp when nothing was left uncleaned. AWS: UpdateDeploymentGroup's output member hooksNotCleanedUp lists the Auto Scaling groups whose lifecycle hooks could not be removed; when an update touches no Auto Scaling group, AWS returns an EMPTY JSON object '{}' and omits the member. Emulator: returns {'hooksNotCleanedUp': []}. Fix: the UpdateDeploymentGroup output serializer — omit an absent list rather than emitting []. Traces: codedeploy-update-deployment-group-config-and-name-errors#task#7 (cluster also covers codedeploy-update-deployment-group-incomplete-blue-green-configuration-rejected#task#8, codedeploy-update-deployment-group-malformed-deployment-config-name-rejected#task#9, codedeploy-update-deployment-group-malformed-new-group-name-rejected#task#8, codedeploy-update-deployment-group-processes-to-suspend-refused#task#6, codedeploy-update-deployment-group-rename-onto-existing-name-refused#task#8, codedeploy-update-deployment-group-tag-filters-with-tag-set-rejected#task#7, codedeploy-update-deployment-group-target-validation-errors#task#9, codedeploy-update-deployment-group-unknown-auto-scaling-group-refused#task#6, codedeploy-update-deployment-group-unsupported-deployment-style-rejected#task#8).

Cause 2 of 5 — GetDeploymentGroup reports a blueGreenDeploymentConfiguration AWS never stored. AWS: deploymentGroupInfo.blueGreenDeploymentConfiguration is present only when the group actually has one. In this fixture the preceding UpdateDeploymentGroup carried an incomplete blue/green configuration, which AWS refuses (InvalidBlueGreenDeploymentConfigurationException — see the companion issue on missing validation), so nothing is stored and the member is absent from the read-back. Emulator: returns blueGreenDeploymentConfiguration with a deploymentReadyOption it synthesized (actionOnTimeout plus a zero waitTimeInMinutes) — a value neither the caller nor AWS ever supplied. Fix: the deployment-group state in the codedeploy service must not default this struct, and the GetDeploymentGroup serializer must omit it when unset. Traces: codedeploy-update-deployment-group-incomplete-blue-green-configuration-rejected#task#7.

Cause 3 of 5 — GetDeploymentGroup emits ec2TagFilters: [] for a group that has none. AWS: deploymentGroupInfo.ec2TagFilters is omitted when the group carries no EC2 tag filters (here the group is configured with an ec2TagSet instead). Emulator: returns ec2TagFilters: []. Fix: the GetDeploymentGroup output serializer — omit an empty list instead of emitting it. Traces: codedeploy-update-deployment-group-tag-filters-with-tag-set-rejected#task#8.

Cause 4 of 5 — GetDeploymentGroup drops a supplied EC2 tag filter Key and invents an empty loadBalancerInfo. AWS: a deployment group updated with an ec2TagFilters entry reads back with that entry's Key exactly as supplied (deploymentGroupInfo.ec2TagFilters[0].Key), and loadBalancerInfo is omitted when no load balancer was configured. Emulator: ec2TagFilters[0].Key is absent from the read-back — the caller's tag key is lost — while loadBalancerInfo is present as {'elbInfoList': [{'name': ''}]}, an entry with an empty name the caller never provided. Fix: the UpdateDeploymentGroup state write for ec2TagFilters (it must retain the Key) plus the GetDeploymentGroup serializer for loadBalancerInfo. Traces: codedeploy-update-deployment-group-target-validation-errors#task#8.

Cause 5 of 5 — GetDeploymentGroup emits loadBalancerInfo with a placeholder ELB entry. AWS: deploymentGroupInfo.loadBalancerInfo is omitted when the group has no load-balancer configuration. Emulator: returns {'elbInfoList': [{'name': ''}]}. This is the same placeholder as in cause 4 on a different step and group state, so it is listed separately to be re-verified independently. Fix: the GetDeploymentGroup output serializer / the deployment-group state's loadBalancerInfo default. Traces: codedeploy-update-deployment-group-target-validation-errors#task#10.

Why (all five): a response member that AWS omits and the emulator emits changes what clients see. Strongly typed SDKs surface an empty list where AWS surfaces null/absent, so 'is a load balancer configured?' and 'does this group use tag filters or a tag set?' answer differently against the emulator than against AWS, and round-trip tooling (Terraform/CloudFormation drift detection, config diffing) reports spurious drift on every read. Cause 2 is worse: it reports a blue/green configuration as attached to a group that has none, so a caller believes a deployment style is configured when it is not. Cause 4 loses caller data outright — an EC2 tag filter Key that decides which instances a deployment targets is silently dropped, so a group that should select 'stage'-tagged instances reads back selecting nothing, and the invented empty ELB name claims a load balancer that does not exist.

Fix (all five): the deployment-group output serialization and the backing group state in the codedeploy service under services/service-com-amazonaws-codedeploy-codedeploy-20141006 — omit unset/empty optional members (hooksNotCleanedUp, ec2TagFilters, loadBalancerInfo, blueGreenDeploymentConfiguration) instead of emitting empty lists or synthesized structs, and persist the ec2TagFilters Key supplied on UpdateDeploymentGroup.

## Evidence
Replayed corpus simparity-wire-aws-v1; 5 clusters, all service=codedeploy, verdict=mismatch, expected_status 200 and actual_status 200 in every cause (body-only divergences).

Cause 1 UpdateDeploymentGroup (codedeploy-update-deployment-group-config-and-name-errors#task#7, 10 steps affected): $ expected {}, got {'hooksNotCleanedUp': []}.
Cause 2 GetDeploymentGroup (codedeploy-update-deployment-group-incomplete-blue-green-configuration-rejected#task#7): $.deploymentGroupInfo.blueGreenDeploymentConfiguration unexpected_present — expected absent, got {'deploymentReadyOption': {'actionOnTimeout': 'STOP_DEPLOYMENT', 'waitTimeInMinutes': 0}}.
Cause 3 GetDeploymentGroup (codedeploy-update-deployment-group-tag-filters-with-tag-set-rejected#task#8): $.deploymentGroupInfo.ec2TagFilters unexpected_present — expected absent, got [].
Cause 4 GetDeploymentGroup (codedeploy-update-deployment-group-target-validation-errors#task#8): $.deploymentGroupInfo.ec2TagFilters[0].Key missing (expected the Key the update supplied; the recording's instance is 'stage'), and $.deploymentGroupInfo.loadBalancerInfo unexpected_present — expected absent, got {'elbInfoList': [{'name': ''}]}.
Cause 5 GetDeploymentGroup (codedeploy-update-deployment-group-target-validation-errors#task#10): $.deploymentGroupInfo.loadBalancerInfo unexpected_present — expected absent, got {'elbInfoList': [{'name': ''}]}.

## Steps to Reproduce
1. Boot the emulator; point a codedeploy client at it. Create an application <app> and a deployment group <dg> with a service role.
2. Cause 1: UpdateDeploymentGroup(applicationName=<app>, currentDeploymentGroupName=<dg>, deploymentConfigName='CodeDeployDefault.OneAtATime') with no Auto Scaling groups involved -> expect the response body to be exactly {}; observe {'hooksNotCleanedUp': []}.
3. Cause 2: UpdateDeploymentGroup on <dg> with an incomplete blueGreenDeploymentConfiguration (no deploymentReadyOption), then GetDeploymentGroup(<app>, <dg>) -> expect deploymentGroupInfo to carry NO blueGreenDeploymentConfiguration; observe a synthesized deploymentReadyOption.
4. Cause 3: configure <dg> with an ec2TagSet (no ec2TagFilters), then GetDeploymentGroup -> expect ec2TagFilters absent; observe [].
5. Cause 4: UpdateDeploymentGroup on <dg> with ec2TagFilters=[{Key:'stage', Value:'prod', Type:'KEY_AND_VALUE'}] and no loadBalancerInfo, then GetDeploymentGroup -> expect ec2TagFilters[0].Key == 'stage' and loadBalancerInfo absent; observe the Key missing and loadBalancerInfo {'elbInfoList':[{'name':''}]}.
6. Cause 5: GetDeploymentGroup on a group with no load balancer configured -> expect loadBalancerInfo absent; observe the same placeholder ELB entry.
7. Re-replay the fixtures in Issue-Trace/Issue-Step and Issue-Trace-Ids.
