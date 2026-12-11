Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codedeploy.update-ecs-deployment-group-ambiguous-traffic-route-rejected codedeploy.update-ecs-deployment-group-malformed-target-group-pair-rejected
Issue-Shape-Id: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Key: codedeploy.update-ecs-deployment-group-ambiguous-traffic-route-rejected|_refusal#51|AssertionError|raise AssertionError(f"expected UpdateDeploymentGroup to be refused, it returned {result!r}")
Issue-Key: codedeploy.update-ecs-deployment-group-malformed-target-group-pair-rejected|_refusal#45|AssertionError|raise AssertionError(f"expected UpdateDeploymentGroup to be refused, it returned {result!r}")
Issue-Finder-Service: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Trace-Services: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Commit: 452fa99ea45ece474da47cb642b9ded43b8c1f5e

# UpdateDeploymentGroup accepts malformed ECS loadBalancerInfo: neither the traffic-route rules (InvalidTrafficRoutingConfigurationException) nor the target-group-pair rules (InvalidTargetGroupPairException) are enforced (2 causes)

> _Note: this issue was identified against the code base at commit `452fa99ea45ece474da47cb642b9ded43b8c1f5e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateDeploymentGroup

## Description
Two net-new causes, both in UpdateDeploymentGroup's validation of loadBalancerInfo.targetGroupPairInfoList for an ECS blue/green deployment group. In both the emulator answers HTTP 200 with {'hooksNotCleanedUp': []} and stores the malformed configuration, where AWS refuses with a modeled 400 error and keeps the group's existing routes.

Cause 1 of 2 — traffic-route rules are not enforced. AWS: Smithy (services/service-com-amazonaws-codedeploy-codedeploy-20141006/smithy-model/com-amazonaws-codedeploy-codedeploy-20141006.json) binds InvalidTrafficRoutingConfigurationException to UpdateDeploymentGroup (errorKind client, httpError 400, doc: 'The configuration that specifies how traffic is routed during a deployment is invalid'), and TrafficRoute.listenerArns is documented as 'The Amazon Resource Name (ARN) of one listener ... This is an array of strings with a maximum size of one.' So a prodTrafficRoute carrying two listener ARNs is refused with InvalidTrafficRoutingConfigurationException and the message 'Production traffic route must have exactly one listener Arn' (fixed text; recorded behavior for the exact wording), and a testTrafficRoute whose listener ARN equals the production one is refused with InvalidTrafficRoutingConfigurationException and 'Production and test traffic routes must be different' (fixed text). After either refusal GetDeploymentGroup still reports the previously accepted prod/test routes. Emulator: UpdateDeploymentGroup(loadBalancerInfo={'targetGroupPairInfoList': [{'targetGroups': [blue, green], 'prodTrafficRoute': {'listenerArns': [prodListener, testListener]}}]}) returns 200 {'hooksNotCleanedUp': []} — replay: "expected UpdateDeploymentGroup to be refused, it returned {'hooksNotCleanedUp': []}" — so the two-listener production route is accepted and overwrites the stored routes; the identical-route case is never reached and is unverified. Failing check: codedeploy.update-ecs-deployment-group-ambiguous-traffic-route-rejected.

Cause 2 of 2 — target-group-pair rules are not enforced. AWS: the same model binds InvalidTargetGroupPairException to UpdateDeploymentGroup (errorKind client, httpError 400, doc: 'A target group pair associated with this deployment is not valid'); TargetGroupPairInfo.targetGroups is 'One pair of target groups' — one for the original task set, one for the replacement. So an ECS blue/green group refuses, each with InvalidTargetGroupPairException (400): a pair naming one target group and a pair naming three, with the message 'Target group pair must have exactly two target groups'; a pair carrying no prodTrafficRoute, with 'Target group pair must have production traffic route'; and a targetGroupPairInfoList holding two pairs, with 'The list of target group pairs must have exactly one pair'. All three sentences are fixed text (recorded behavior for the exact wording; the target group names and listener ARNs in a request are the variable inputs, not part of the message). After the refusals the group still holds its two target groups [blue, green] and its production route, and a legal update that merely reverses the pair order is accepted and reads back reversed. Emulator: the first such update — a pair naming only the blue target group — returns 200 {'hooksNotCleanedUp': []} (replay: "expected UpdateDeploymentGroup to be refused, it returned {'hooksNotCleanedUp': []}"), so none of the four pair rules is applied and all are persisted. Failing check: codedeploy.update-ecs-deployment-group-malformed-target-group-pair-rejected.

Why (both causes): a client cannot discover that its ECS blue/green routing configuration is invalid. The emulator reports success and then serves a deployment group whose stored loadBalancerInfo AWS would never hold — an ambiguous production route across two listeners, a pair with one or three target groups, a pair with no production route, or two pairs — so IaC/CI that validates against the emulator passes and then fails on the first real UpdateDeploymentGroup, and negative tests asserting 'this configuration must be rejected' pass vacuously. Worse than a silent accept: the malformed value replaces the group's previously valid routes, so every later GetDeploymentGroup and every deployment created from the group reads a configuration AWS forbids.

Fix (both causes): the UpdateDeploymentGroup handler's loadBalancerInfo validation in services/service-com-amazonaws-codedeploy-codedeploy-20141006 (src/ops/update_deployment_group.rs and the shared deployment-group validation it calls) — add the per-pair and per-route checks for an ECS blue/green group, raise the modeled InvalidTrafficRoutingConfigurationException / InvalidTargetGroupPairException with AWS's messages, and run them before any state is written so a refused call leaves the stored routes untouched. The same rules belong on CreateDeploymentGroup, which shares this validation.

Traces: codedeploy.update-ecs-deployment-group-ambiguous-traffic-route-rejected (cause 1), codedeploy.update-ecs-deployment-group-malformed-target-group-pair-rejected (cause 2). Related open issue 20261209T141401Z-codedeploy-accepts-invalid-input-with-http-200-and.md reports other missing UpdateDeploymentGroup validations (blue/green deploymentReadyOption) but carries neither of these rules nor these replay keys.

## Evidence
Suite simparity-behavioral-aws-v1: 151/160 passed; codedeploy 140/148 (95%), 8 failed.

[mismatch] codedeploy.update-ecs-deployment-group-ambiguous-traffic-route-rejected
  check_...py line 211: two_prod = _refusal(lambda: _update([listener_arn, test_listener_arn]))
  check_...py line 45: AssertionError: expected UpdateDeploymentGroup to be refused, it returned {'hooksNotCleanedUp': []}
  Expected (AWS): HTTP 400, code 'InvalidTrafficRoutingConfigurationException', message 'Production traffic route must have exactly one listener Arn'; and for a testTrafficRoute equal to the production route, 400 'InvalidTrafficRoutingConfigurationException' / 'Production and test traffic routes must be different'. Observed: HTTP 200 with {'hooksNotCleanedUp': []} and the malformed route stored.

[mismatch] codedeploy.update-ecs-deployment-group-malformed-target-group-pair-rejected
  check_...py line 194: one = _refusal(lambda: _update([{"targetGroups": [{"name": blue}], "prodTrafficRoute": {"listenerArns": [listener_arn]}}]))
  check_...py line 46: AssertionError: expected UpdateDeploymentGroup to be refused, it returned {'hooksNotCleanedUp': []}
  Expected (AWS): HTTP 400 'InvalidTargetGroupPairException' with 'Target group pair must have exactly two target groups' for a pair of one or three target groups; 'Target group pair must have production traffic route' for a pair with no prodTrafficRoute; 'The list of target group pairs must have exactly one pair' for two pairs. Observed: HTTP 200 with {'hooksNotCleanedUp': []} on the first case, so the remaining three cases and the post-refusal read-back were never reached.

Both checks first perform a legal UpdateDeploymentGroup that is accepted and reads back correctly, so the divergence is specific to the missing refusals, not to the operation as a whole.

## Steps to Reproduce
1. Boot the emulator. Create an ELBv2 load balancer with two listeners (prodListener, testListener) and two target groups (blue, green); create an ECS cluster, task definition and a service with deploymentController type CODE_DEPLOY.
2. codedeploy CreateApplication(computePlatform='ECS'); CreateDeploymentGroup(deploymentStyle={'deploymentType':'BLUE_GREEN','deploymentOption':'WITH_TRAFFIC_CONTROL'}, deploymentConfigName='CodeDeployDefault.ECSAllAtOnce', ecsServices=[...], loadBalancerInfo={'targetGroupPairInfoList':[{'targetGroups':[{'name':blue},{'name':green}],'prodTrafficRoute':{'listenerArns':[prodListener]}}]}).
3. Cause 1a: UpdateDeploymentGroup(..., loadBalancerInfo={'targetGroupPairInfoList':[{'targetGroups':[{'name':blue},{'name':green}],'prodTrafficRoute':{'listenerArns':[prodListener, testListener]}}]}) -> expect 400 InvalidTrafficRoutingConfigurationException / 'Production traffic route must have exactly one listener Arn'; observe 200 {'hooksNotCleanedUp': []}.
4. Cause 1b: same call with prodTrafficRoute.listenerArns=[prodListener] and testTrafficRoute.listenerArns=[prodListener] -> expect 400 InvalidTrafficRoutingConfigurationException / 'Production and test traffic routes must be different'.
5. Cause 2a: UpdateDeploymentGroup with a pair whose targetGroups is [{'name':blue}] (and again with three target groups) -> expect 400 InvalidTargetGroupPairException / 'Target group pair must have exactly two target groups'; observe 200.
6. Cause 2b: a pair with targetGroups [blue, green] and no prodTrafficRoute -> expect 400 InvalidTargetGroupPairException / 'Target group pair must have production traffic route'.
7. Cause 2c: targetGroupPairInfoList holding the same valid pair twice -> expect 400 InvalidTargetGroupPairException / 'The list of target group pairs must have exactly one pair'.
8. After each refusal, GetDeploymentGroup must still report the previously accepted targetGroups [blue, green] and prodTrafficRoute [prodListener]; a legal update reversing the pair order must be accepted and read back reversed.
9. Re-replay the two checks in trace_ids.
