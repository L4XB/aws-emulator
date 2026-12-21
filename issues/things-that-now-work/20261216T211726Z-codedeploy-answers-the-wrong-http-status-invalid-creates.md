Issue-Source: trace-sweep-divergence
Issue-Trace: codedeploy-create-deployment-group-blue-termination-action-outside-enum
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codedeploy-create-deployment-group-blue-termination-action-outside-enum codedeploy-create-deployment-group-ready-action-enum-refusal codedeploy-create-deployment-mode-enum-edge codedeploy-create-deployment-processes-to-suspend-count-bound codedeploy-create-deployment-unsupported-process-to-suspend-rejected codedeploy-batch-get-deployment-targets-id-count-limit
Issue-Shape-Id: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Key: codedeploy|CreateDeploymentGroup|4xx->2xx|$.__type
Issue-Key: codedeploy|CreateDeploymentGroup|4xx->2xx|$.message
Issue-Key: codedeploy|CreateDeploymentGroup|4xx->2xx|status
Issue-Key: codedeploy|GetDeploymentGroup|4xx->2xx|$.__type
Issue-Key: codedeploy|GetDeploymentGroup|4xx->2xx|$.message
Issue-Key: codedeploy|GetDeploymentGroup|4xx->2xx|status
Issue-Key: codedeploy|CreateDeployment|4xx->2xx|$.__type
Issue-Key: codedeploy|CreateDeployment|4xx->2xx|$.message
Issue-Key: codedeploy|CreateDeployment|4xx->2xx|status
Issue-Key: codedeploy|ListDeployments|2xx->2xx|$.deployments[*]
Issue-Key: codedeploy|BatchGetDeploymentTargets|2xx->4xx|$.deploymentTargets
Issue-Key: codedeploy|BatchGetDeploymentTargets|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Trace-Services: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Commit: d34b5b5da31b5b49e51c4b081363ade26a1a1fe2

# CodeDeploy answers the wrong HTTP status: invalid creates are accepted and Lambda target reads refused

> _Note: this issue was identified against the code base at commit `d34b5b5da31b5b49e51c4b081363ade26a1a1fe2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeploymentGroup

## Description
This bundle has 5 causes, all one shared fault: the emulator answers these CodeDeploy operations with the wrong HTTP STATUS, not merely the wrong text. Two semantic refusals AWS performs are missing (the emulator returns 200 and creates the resource), two further steps then observe the resource that should not exist, and one read AWS answers 200 is refused 400. All five must be closed.

Cause 1 of 5 — CreateDeploymentGroup accepts deploymentOption WITH_TRAFFIC_CONTROL with no load balancer. AWS: Smithy CreateDeploymentGroup binds InvalidLoadBalancerInfoException (errorKind client, httpError 400) and takes deploymentStyle -> DeploymentStyle.deploymentOption plus loadBalancerInfo -> LoadBalancerInfo. When deploymentOption is WITH_TRAFFIC_CONTROL and loadBalancerInfo names neither an elbInfoList entry nor a targetGroupInfoList/targetGroupPairInfoList entry, AWS refuses the create with 400 __type InvalidLoadBalancerInfoException and message 'The specification for load balancing in the deployment group is invalid. The deploymentOption value is set to WITH_TRAFFIC_CONTROL, but no load balancer or target group has been specified in loadBalancerInfo.' — the whole sentence is fixed text; the only interpolated token is the deploymentOption value the request sent. Emulator: 200, and the deployment group is created. Fix: the CreateDeploymentGroup handler's semantic validation (the cross-member check between deploymentStyle and loadBalancerInfo, which has to run after per-member validation). Traces: codedeploy-create-deployment-group-blue-termination-action-outside-enum#task#6 (cluster also covers codedeploy-create-deployment-group-ready-action-enum-refusal#task#6).

Cause 2 of 5 — GetDeploymentGroup returns 200 for a deployment group that was never validly created. AWS: Smithy GetDeploymentGroup binds DeploymentGroupDoesNotExistException (client, 400); a name with no deployment group behind it is refused 400 with message 'No Deployment Group found for name: <deploymentGroupName>' — fixed text 'No Deployment Group found for name: ' plus the deploymentGroupName from the request. Because AWS refused the create in cause 1, the subsequent read is this 400. Emulator: 200 with a deploymentGroupInfo body. This is reachable independently of cause 1 wherever the create was refused, so the GetDeploymentGroup existence check itself is the component at fault alongside the create gate. Fix: the GetDeploymentGroup handler's existence lookup and the create gate of cause 1. Traces: codedeploy-create-deployment-group-blue-termination-action-outside-enum#task#7 (cluster also covers codedeploy-create-deployment-group-ready-action-enum-refusal#task#7).

Cause 3 of 5 — CreateDeployment accepts deploymentMode RESTART together with a revision. AWS: Smithy CreateDeployment.deploymentMode -> DeploymentMode (STANDARD, RESTART) and CreateDeployment.revision -> RevisionLocation; the operation binds InvalidRevisionException (client, 400). A restart deployment takes the deployment group's existing target revision, so supplying revision alongside deploymentMode=RESTART is refused 400 with __type InvalidRevisionException and the fixed sentence 'Revision should not be specified for a restart deployment, the target revision of the deployment group will be considered for deployment' (no request values appear in it). Emulator: 200, and a deployment id is issued. Fix: the CreateDeployment handler's semantic validation (the deploymentMode/revision cross-member check). Traces: codedeploy-create-deployment-mode-enum-edge#task#7 (cluster also covers codedeploy-create-deployment-processes-to-suspend-count-bound#task#7 and codedeploy-create-deployment-unsupported-process-to-suspend-rejected#task#8).

Cause 4 of 5 — ListDeployments then reports the deployment that should never have been created. AWS: Smithy ListDeployments returns deployments -> DeploymentsList; after the refusal of cause 3 the application/group has no such deployment, so the list comes back without it. Emulator: 200 with an extra entry in $.deployments (the id string is this run's generated deployment id and is not itself a requirement — the requirement is the ARITY: no deployment is listed for a create AWS refused). Fix: follows the cause 3 create gate, plus the ListDeployments state read that must not surface deployments the service never accepted. Traces: codedeploy-create-deployment-processes-to-suspend-count-bound#task#8.

Cause 5 of 5 — BatchGetDeploymentTargets refuses 400 a Lambda target read AWS answers 200. AWS: Smithy BatchGetDeploymentTargets takes @required deploymentId and @required targetIds -> TargetIdList and returns deploymentTargets -> DeploymentTargetList; for a Lambda deployment the target id is '<functionName>:<alias>' and the response carries deploymentTargetType 'LambdaTarget' with lambdaTarget.lambdaFunctionInfo (functionName, functionAlias, currentVersion, targetVersion, targetVersionWeight), its lifecycleEvents (BeforeAllowTraffic, AllowTraffic, AfterAllowTraffic) and status. Emulator: 400, with no deploymentTargets member at all, because it does not recognise the alias-qualified target id. Hypothesis: this is the same alias-keying defect that the open issue 20261209T141401Z-codedeploy-lambda-deployment-targets-are-keyed-and-reported.md records for ListDeploymentTargets/GetDeploymentTarget; that issue does NOT carry this BatchGetDeploymentTargets cluster's replay key, so it is filed here. Fix: the BatchGetDeploymentTargets handler and the deployment-target state keying for Lambda deployments. Traces: codedeploy-batch-get-deployment-targets-id-count-limit#task#15 (cluster also covers that fixture's task#16 and task#17).

Why (all five): a status divergence is the worst kind for a client. Causes 1 and 3 let an SDK call that AWS rejects succeed, so infrastructure code and tests that assert a misconfiguration is refused pass against the emulator and fail against AWS, and the emulator's state then contains a deployment group and a deployment AWS would never have. Causes 2 and 4 propagate that phantom state into reads, so a caller polling for the absence of a resource never sees it. Cause 5 is the mirror image: a legitimate progress read that AWS answers fails, so a client waiting on Lambda deployment targets errors out instead of observing the shift.

Fix (all five): the codedeploy service in services/service-com-amazonaws-codedeploy-codedeploy-20141006 — add the cross-member semantic gates to the CreateDeploymentGroup and CreateDeployment handlers (raising InvalidLoadBalancerInfoException / InvalidRevisionException before any state is written), and key Lambda deployment targets by their alias-qualified target id in the deployment-target state so BatchGetDeploymentTargets resolves them.

## Evidence
Replayed corpus simparity-wire-aws-v1 against the booted emulator (emulator_up=true, 1162 steps, 72 mismatched). 5 clusters, all service=codedeploy, verdict=mismatch, every one diverging on the HTTP status itself.

Cause 1 CreateDeploymentGroup (codedeploy-create-deployment-group-blue-termination-action-outside-enum#task#6, 2 steps affected): status expected 400, got 200; $.__type expected 'InvalidLoadBalancerInfoException', got None; $.message expected 'The specification for load balancing in the deployment group is invalid. The deploymentOption value is set to WITH_TRAFFIC_CONTROL, but no load balancer or target group has been specified in loadBalancerInfo.', got None.

Cause 2 GetDeploymentGroup (codedeploy-create-deployment-group-blue-termination-action-outside-enum#task#7, 2 steps): status expected 400, got 200; $.__type expected 'DeploymentGroupDoesNotExistException', got None; $.message expected 'No Deployment Group found for name: <deploymentGroupName>', got None (the recording's name 'sim2real-probe-cdbgterm-grp-e2acc1a1' is this run's generated value).

Cause 3 CreateDeployment (codedeploy-create-deployment-mode-enum-edge#task#7, 3 steps): status expected 400, got 200; $.__type expected 'InvalidRevisionException', got None; $.message expected 'Revision should not be specified for a restart deployment, the target revision of the deployment group will be considered for deployment', got None.

Cause 4 ListDeployments (codedeploy-create-deployment-processes-to-suspend-count-bound#task#8): status 200 both sides; $.deployments[0] extra (expected no entry, got a deployment id).

Cause 5 BatchGetDeploymentTargets (codedeploy-batch-get-deployment-targets-id-count-limit#task#15, 3 steps): status expected 200, got 400; $.deploymentTargets missing — expected one LambdaTarget entry with lambdaTarget.lambdaFunctionInfo {functionName, functionAlias, currentVersion '1', targetVersion '2', targetVersionWeight 1.0}, lifecycleEvents BeforeAllowTraffic/AllowTraffic/AfterAllowTraffic all Succeeded, status 'Succeeded' and an alias-qualified targetId/targetArn; got None.

## Steps to Reproduce
1. Boot the emulator and point an AWS SDK/CLI codedeploy client at it.
2. Cause 1: CreateApplication, then CreateDeploymentGroup(applicationName=<app>, deploymentGroupName=<grp>, serviceRoleArn=<role>, deploymentStyle={deploymentType:'BLUE_GREEN', deploymentOption:'WITH_TRAFFIC_CONTROL'}) with loadBalancerInfo omitted. Expect 400 InvalidLoadBalancerInfoException; observe 200 and a deploymentGroupId.
3. Cause 2: GetDeploymentGroup(applicationName=<app>, deploymentGroupName=<grp>) for that same name. Expect 400 DeploymentGroupDoesNotExistException / 'No Deployment Group found for name: <grp>'; observe 200.
4. Cause 3: CreateDeployment(applicationName=<app>, deploymentGroupName=<grp>, deploymentMode='RESTART', revision={revisionType:'S3', s3Location:{...}}). Expect 400 InvalidRevisionException / 'Revision should not be specified for a restart deployment, ...'; observe 200 and a deploymentId.
5. Cause 4: ListDeployments(applicationName=<app>, deploymentGroupName=<grp>) afterwards. Expect no deployment from step 4; observe one listed.
6. Cause 5: run a Lambda CodeDeploy deployment, then BatchGetDeploymentTargets(deploymentId=<id>, targetIds=['<functionName>:<alias>']). Expect 200 with a LambdaTarget entry; observe 400 with no deploymentTargets.
7. Re-replay the fixtures in Issue-Trace/Issue-Step and Issue-Trace-Ids to confirm all five.
