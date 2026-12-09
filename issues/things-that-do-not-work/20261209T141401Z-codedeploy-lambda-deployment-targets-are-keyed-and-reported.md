Issue-Source: trace-sweep-divergence
Issue-Trace: codedeploy-lambda-deployment-targets-listing-and-detail
Issue-Step: task#14
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codedeploy-lambda-deployment-targets-listing-and-detail codedeploy-lambda-linear-deployment-stop
Issue-Shape-Id: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Key: codedeploy|ListDeploymentTargets|2xx->2xx|$.targetIds[*]
Issue-Key: codedeploy|GetDeploymentTarget|2xx->4xx|$.deploymentTarget
Issue-Key: codedeploy|GetDeploymentTarget|2xx->4xx|status
Issue-Key: codedeploy|GetDeploymentTarget|2xx->4xx|$.deploymentTarget.lambdaTarget.lambdaFunctionInfo.targetVersionWeight
Issue-Key: codedeploy|GetDeployment|2xx->2xx|$.deploymentInfo.deploymentOverview.Failed
Issue-Key: codedeploy|GetDeployment|2xx->2xx|$.deploymentInfo.deploymentOverview.Skipped
Issue-Key: codedeploy|GetDeployment|2xx->2xx|$.deploymentInfo.rollbackInfo
Issue-Commit: 5580c611ba45c8f94725b728563a29fb29c380e6

# CodeDeploy Lambda deployment targets are keyed and reported without the alias, so target detail and progress are unreachable

> _Note: this issue was identified against the code base at commit `5580c611ba45c8f94725b728563a29fb29c380e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDeploymentTarget

## Description
This bundle has 4 causes in the Lambda deployment-target reporting path. Related open issue: 20261107T224322Z-codedeploy-lambda-deployments-reach-succeeded-without-shifting-the.md reports (from the behavioral suite) that a Lambda deployment reaches 'Succeeded' without moving the alias. That issue carries no wire fixture replay keys and the replay did not mark these clusters as owned by it, so they are filed here; a fixer closing either issue should re-replay the fixtures named below. Causes 3 and 4 below are plausibly downstream of that same missing traffic-shift machinery, but causes 1 and 2 are a separate identity/key defect in the target records themselves and must be closed on their own.

SHARED AWS GROUNDING. Smithy services/service-com-amazonaws-codedeploy-codedeploy-20141006/smithy-model/com-amazonaws-codedeploy-codedeploy-20141006.json (com.amazonaws.codedeploy#CodeDeploy_20141006): ListDeploymentTargets(deploymentId required) -> {targetIds: TargetIdList, nextToken}; GetDeploymentTarget(deploymentId required, targetId required) -> {deploymentTarget: DeploymentTarget}, errors include DeploymentTargetDoesNotExistException (400); GetDeployment(deploymentId required) -> {deploymentInfo: DeploymentInfo}. For a Lambda-platform deployment the DeploymentTarget carries deploymentTargetType 'LambdaTarget' and a lambdaTarget with lambdaFunctionInfo (functionName, functionAlias, currentVersion, targetVersion, targetVersionWeight), lifecycleEvents, status, targetArn and targetId. The AppSpec body is not modeled, so the AppSpec-driven parts below are recorded behavior only.

Cause 1 of 4 — ListDeploymentTargets omits the alias from the Lambda targetId. AWS: a Lambda deployment target is identified by the function AND the alias traffic is shifted on, so its targetId is '<functionName>:<functionAlias>' and its targetArn is the alias-qualified function ARN ('arn:aws:lambda:<region>:<account>:function:<functionName>:<functionAlias>'). ListDeploymentTargets returns those alias-qualified ids, and they are exactly the ids GetDeploymentTarget accepts. Emulator: returns the bare function name with no ':<alias>' suffix. Fix: the deployment-target records built by the codedeploy service for a Lambda deployment — the target's id (and ARN) must be composed from the function name and the AppSpec-named alias, not the function name alone. Traces: codedeploy-lambda-deployment-targets-listing-and-detail#task#14 (cluster also covers task#15).

Cause 2 of 4 — GetDeploymentTarget refuses the target of a deployment that has one. AWS: GetDeploymentTarget(deploymentId, targetId='<functionName>:<functionAlias>') for a completed Lambda deployment returns 200 with deploymentTarget.deploymentTargetType 'LambdaTarget' and a lambdaTarget whose lambdaFunctionInfo names the functionName, functionAlias, currentVersion and targetVersion with targetVersionWeight 1.0 after an all-at-once shift, whose status is 'Succeeded', whose targetArn is the alias-qualified ARN and whose lifecycleEvents list the Lambda hooks BeforeAllowTraffic, AllowTraffic and AfterAllowTraffic each with status 'Succeeded'. Emulator: HTTP 400 — no deploymentTarget is returned at all for the deployment's own target. Fix: the GetDeploymentTarget handler and the target store it reads, which must hold a Lambda target record under the alias-qualified id and serve its lambdaTarget detail. Traces: codedeploy-lambda-deployment-targets-listing-and-detail#task#17 (cluster also covers codedeploy-lambda-linear-deployment-stop#task#16).

Cause 3 of 4 — a linear Lambda deployment's targetVersionWeight never reaches its first increment. AWS: under a linear traffic-routing deployment config the shift proceeds in increments, so while the deployment is in progress GetDeploymentTarget reports deploymentTarget.lambdaTarget.lambdaFunctionInfo.targetVersionWeight at the configured increment (the fixture polls for the first linear step's weight) before it reaches 1.0 at completion. Emulator: the poll never observes any increment value and the call ends in HTTP 400 after 30 attempts, i.e. no intermediate weight is ever published (and per cause 2 the target detail is not served at all). Fix: the deployment state machine of the codedeploy service — a linear/canary Lambda deployment must publish the per-increment targetVersionWeight on its target record as it progresses. Traces: codedeploy-lambda-linear-deployment-stop#setup#13.

Cause 4 of 4 — GetDeployment after StopDeployment reports the stopped target as Skipped with no rollbackInfo. AWS: after a Lambda deployment is stopped mid-shift, GetDeployment's deploymentInfo.deploymentOverview counts the interrupted target under Failed (Failed 1, Skipped 0), and deploymentInfo carries a rollbackInfo member (present, empty when no rollback deployment was created). Emulator: reports Failed 0 and Skipped 1, and omits rollbackInfo entirely. Fix: the StopDeployment/terminal-status bookkeeping in the codedeploy deployment state machine — the overview counters and the rollbackInfo member of DeploymentInfo. Traces: codedeploy-lambda-linear-deployment-stop#task#15.

Why (all four): the deployment-target API is how a caller observes a rollout. With causes 1 and 2 the ids ListDeploymentTargets hands out are not ids GetDeploymentTarget accepts, so the listing cannot be drilled into at all — any client that lists then describes (the console flow, and every SDK paginate-then-describe loop) gets a 400 on an id the service itself just returned, and the ids are additionally wrong as identities because one function can host several aliases and the bare function name cannot distinguish them. With cause 3 a caller cannot observe traffic-shift progress, so canary/linear gating logic that waits for a weight never advances. With cause 4 a caller that stopped a deployment is told the target was Skipped rather than Failed and sees no rollbackInfo, so automation that classifies stopped deployments or looks for the rollback deployment takes the wrong branch.

Fix (all four): the Lambda deployment-target modelling and the deployment state machine of the codedeploy service in services/service-com-amazonaws-codedeploy-codedeploy-20141006 — target id/ARN composition (cause 1), the GetDeploymentTarget handler and its target store (cause 2), per-increment weight publication (cause 3), and the stop-path deploymentOverview counters plus the rollbackInfo member of the GetDeployment serializer (cause 4).

## Evidence
Replayed corpus simparity-wire-aws-v1; 4 clusters, all service=codedeploy, verdict=mismatch.

Cause 1 ListDeploymentTargets (codedeploy-lambda-deployment-targets-listing-and-detail#task#14, 2 steps, 200 -> 200): $.targetIds[0] expected '<functionName>:<alias>', got '<functionName>' (recorded instance: expected 'sim2real-probe-codedeploy-tgt-fn-003b9bf0:serving', got 'sim2real-probe-codedeploy-tgt-fn-003b9bf0'). The function name and alias are this run's values; the requirement is the ':<alias>' qualification.

Cause 2 GetDeploymentTarget (codedeploy-lambda-deployment-targets-listing-and-detail#task#17, 2 steps): status expected 200, got 400; $.deploymentTarget missing. Expected body shape: {deploymentTargetType:'LambdaTarget', lambdaTarget:{deploymentId, lambdaFunctionInfo:{currentVersion, functionAlias, functionName, targetVersion, targetVersionWeight:1.0}, lastUpdatedAt, lifecycleEvents:[BeforeAllowTraffic/AllowTraffic/AfterAllowTraffic each status 'Succeeded'], status:'Succeeded', targetArn:<alias-qualified function ARN>, targetId:'<functionName>:<alias>'}} (the recording's deploymentId d-PLU5A7AIZ, versions '1'/'2' and the account/region in the ARN are per-run values).

Cause 3 GetDeploymentTarget (codedeploy-lambda-linear-deployment-stop#setup#13): status expected 200, got 400; $.deploymentTarget.lambdaTarget.lambdaFunctionInfo.targetVersionWeight never in [0.1] after 30 poll attempts.

Cause 4 GetDeployment (codedeploy-lambda-linear-deployment-stop#task#15, 200 -> 200): $.deploymentInfo.deploymentOverview.Failed expected 1, got 0; $.deploymentInfo.deploymentOverview.Skipped expected 0, got 1; $.deploymentInfo.rollbackInfo missing (expected present).

## Steps to Reproduce
1. Boot the emulator. Create a Lambda function F, publish versions, create alias A.
2. codedeploy CreateApplication(computePlatform='Lambda'); CreateDeploymentGroup with a service role.
3. Cause 1/2: CreateDeployment with an AppSpec naming F, alias A, CurrentVersion V1, TargetVersion V2 using CodeDeployDefault.LambdaAllAtOnce; poll GetDeployment to terminal. Then ListDeploymentTargets(deploymentId=<d>) -> expect targetIds == ['F:A']; observe ['F']. Then GetDeploymentTarget(deploymentId=<d>, targetId='F:A') -> expect 200 with a LambdaTarget deploymentTarget; observe 400.
4. Cause 3: create a deployment config with a linear traffic routing config (e.g. 10% every minute), CreateDeployment with it, and poll GetDeploymentTarget for deploymentTarget.lambdaTarget.lambdaFunctionInfo.targetVersionWeight -> expect the first increment's weight to appear; observe no weight and a 400.
5. Cause 4: StopDeployment on that in-progress linear deployment, then GetDeployment(deploymentId=<d>) -> expect deploymentOverview.Failed == 1, Skipped == 0 and rollbackInfo present; observe Failed 0, Skipped 1, rollbackInfo absent.
6. Re-replay the fixtures in Issue-Trace/Issue-Step and Issue-Trace-Ids.
