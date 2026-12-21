Issue-Source: trace-sweep-divergence
Issue-Trace: codedeploy-update-deployment-group-unsupported-deployment-style-rejected
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codedeploy-update-deployment-group-unsupported-deployment-style-rejected codedeploy-create-deployment-group-ready-action-enum-refusal codedeploy-continue-deployment-wait-type-enum-refusal codedeploy-lambda-deployment-targets-listing-and-detail
Issue-Shape-Id: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Key: codedeploy|UpdateDeploymentGroup|2xx->4xx|$
Issue-Key: codedeploy|UpdateDeploymentGroup|2xx->4xx|status
Issue-Key: codedeploy|GetDeploymentGroup|2xx->2xx|$.deploymentGroupInfo.deploymentStyle.deploymentOption
Issue-Key: codedeploy|CreateDeploymentGroup|4xx->4xx|$.__type
Issue-Key: codedeploy|ContinueDeployment|4xx->4xx|$.message
Issue-Key: codedeploy|GetDeploymentTarget|4xx->2xx|$.__type
Issue-Key: codedeploy|GetDeploymentTarget|4xx->2xx|$.message
Issue-Key: codedeploy|GetDeploymentTarget|4xx->2xx|status
Issue-Related: 20261209T141401Z-codedeploy-name-constraint-refusals-return-generic-framework-validation.md
Issue-Related: 20261216T211726Z-codedeploy-paraphrases-its-own-refusal-sentences-and-misclassifies.md
Issue-Finder-Service: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Trace-Services: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Commit: 6fcc27b5a97b282c9ecc2892db2ed2cfc1cd55ea

# CodeDeploy deployment-group and deployment-target gates pick the wrong check: misclassified refusals, a spurious load-balancer refusal and a stale deployment style (5 causes)

> _Note: this issue was identified against the code base at commit `6fcc27b5a97b282c9ecc2892db2ed2cfc1cd55ea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateDeploymentGroup

## Description
This bundle has 5 net-new root causes in the codedeploy service, all of them one shared fault: on the deployment-group and deployment-target surfaces the emulator evaluates the WRONG gate for the request in front of it — it raises a load-balancer refusal where the blue/green configuration is what is wrong, raises it again on an update AWS accepts (and then never applies that update), raises a wait-type refusal where the deployment's STATE is what is wrong, and skips the target-membership gate altogether. All five must be closed before submitting.

SHARED AWS GROUNDING. Smithy services/service-com-amazonaws-codedeploy-codedeploy-20141006/smithy-model/com-amazonaws-codedeploy-codedeploy-20141006.json (com.amazonaws.codedeploy#CodeDeploy_20141006). CreateDeploymentGroup/UpdateDeploymentGroup both bind InvalidBlueGreenDeploymentConfigurationException, InvalidLoadBalancerInfoException, InvalidDeploymentStyleException (all errorKind client, httpError 400) and carry deploymentStyle: DeploymentStyle{deploymentType, deploymentOption}, blueGreenDeploymentConfiguration: BlueGreenDeploymentConfiguration{terminateBlueInstancesOnDeploymentSuccess: BlueInstanceTerminationOption, deploymentReadyOption, greenFleetProvisioningOption} and loadBalancerInfo: LoadBalancerInfo. UpdateDeploymentGroup's output is UpdateDeploymentGroupOutput{hooksNotCleanedUp}. ContinueDeployment binds InvalidDeploymentStatusException ('The specified deployment status doesn't exist or cannot be determined.') and InvalidDeploymentWaitTypeException, both client/400. GetDeploymentTarget(deploymentId @required, targetId @required) binds DeploymentTargetDoesNotExistException, documented 'The provided target ID does not belong to the attempted deployment.' (client/400). GetDeploymentGroup returns deploymentGroupInfo: DeploymentGroupInfo, which carries the group's deploymentStyle.

Cause 1 of 5 — UpdateDeploymentGroup REFUSES a deployment-style update that AWS accepts, with InvalidLoadBalancerInfoException.
AWS: an UpdateDeploymentGroup that sets deploymentStyle.deploymentOption to WITH_TRAFFIC_CONTROL on an existing group succeeds — HTTP 200 with an empty JSON body ({}; hooksNotCleanedUp is absent when no Auto Scaling hooks are left behind). The load-balancer precondition is not evaluated from the request's loadBalancerInfo alone on an update: the group's already-stored load-balancing configuration is what applies, so an update that does not restate loadBalancerInfo is not a reason to refuse. Recorded behavior only for the accept-vs-refuse choice (the model states only the bound errors, and the recording shows 200 with {}).
Emulator: HTTP 400 with __type 'InvalidLoadBalancerInfoException' and message 'The specification for load balancing in the deployment group is invalid. The deploymentOption value is set to WITH_TRAFFIC_CONTROL, but no load balancer or target group has been specified in loadBalancerInfo.' (that whole sentence is fixed text the emulator emits; nothing in it comes from the request).
Why: a client cannot switch an existing deployment group onto traffic control at all — a request AWS accepts is rejected, so any set-up sequence that configures load balancing in one call and flips deploymentOption in the next fails against the emulator while succeeding against AWS.
Fix: the UpdateDeploymentGroup handler's validation — evaluate the WITH_TRAFFIC_CONTROL precondition against the group's merged (stored + requested) load-balancing configuration rather than against the request body in isolation, and let the update through when the stored group already satisfies it.
Traces: codedeploy-update-deployment-group-unsupported-deployment-style-rejected#task#8.

Cause 2 of 5 — after that refusal the group's deploymentStyle is never updated, so GetDeploymentGroup serves the stale deploymentOption.
AWS: once the update above is accepted, GetDeploymentGroup(applicationName, deploymentGroupName) reports deploymentGroupInfo.deploymentStyle.deploymentOption as the value the accepted update set, i.e. 'WITH_TRAFFIC_CONTROL' (HTTP 200). Recorded behavior only: the model types the member but does not state read-after-write, and the recording shows the updated value read back.
Emulator: HTTP 200 but deploymentGroupInfo.deploymentStyle.deploymentOption is still 'WITHOUT_TRAFFIC_CONTROL' — the stored group kept its pre-update style because the write was refused.
Why: a client that updates the style and then reads the group back to confirm sees the old value with no error in between, so it concludes the group is not traffic-controlled and takes the in-place code path for subsequent deployments.
Fix: the deployment-group state write in the UpdateDeploymentGroup handler — persist the new deploymentStyle on the accepted path; this is the state half of cause 1 and is only observable through the read, so it needs its own confirmation.
Traces: codedeploy-update-deployment-group-unsupported-deployment-style-rejected#task#9.

Cause 3 of 5 — CreateDeploymentGroup refuses an incomplete blue/green configuration with the LOAD-BALANCER error class instead of the blue/green one.
AWS: when a blue/green deployment group is created without the blue-instance termination behaviour, AWS refuses HTTP 400 with __type 'InvalidBlueGreenDeploymentConfigurationException' (documented 'The configuration for the blue/green deployment group was provided in an invalid format.') and the message 'Terminate blue instances on deployment success behaviour cannot be set to null for Blue Green deployments' — that sentence is entirely fixed text, with no value taken from the request. The blue/green configuration is checked before any load-balancer precondition, so InvalidLoadBalancerInfoException ('An invalid load balancer name, or no load balancer name, was specified.') is the wrong class for this input.
Emulator: HTTP 400 with __type 'InvalidLoadBalancerInfoException' and 'The specification for load balancing in the deployment group is invalid. The deploymentOption value is set to WITH_TRAFFIC_CONTROL, but no load balancer or target group has been specified in loadBalancerInfo.' — the same over-eager gate as cause 1, fired here ahead of the blue/green check.
Why: a client branching on __type to tell a bad blueGreenDeploymentConfiguration from a bad loadBalancerInfo is sent to fix the wrong field, and the message names a member the caller did not get wrong.
Fix: the CreateDeploymentGroup handler's validation ordering — run the blueGreenDeploymentConfiguration completeness check (terminateBlueInstancesOnDeploymentSuccess present for a BLUE_GREEN group) before the loadBalancerInfo precondition, and raise InvalidBlueGreenDeploymentConfigurationException with the service's sentence.
Traces: codedeploy-create-deployment-group-ready-action-enum-refusal#task#6.

Cause 4 of 5 — ContinueDeployment on a deployment that is not in progress returns the wrong error class and a paraphrased message.
AWS: when the named deployment is not in the InProgress state for the requested wait type, AWS refuses HTTP 400 with __type 'InvalidDeploymentStatusException' and message 'Deployment is not in InProgress state for continueDeployment operation on <deploymentWaitType>' — fixed text with the request's deploymentWaitType appended (e.g. TERMINATION_WAIT). The submitted wait type is a modelled DeploymentWaitType value, so InvalidDeploymentWaitTypeException is the wrong class for a state problem.
Emulator: HTTP 400 with __type 'InvalidDeploymentWaitTypeException' and 'The deployment <deploymentId> does not terminate the instances of its original environment, so it has no TERMINATION_WAIT to continue past' — the emulator's own sentence, with the generated deployment id interpolated (the id is a per-run value and no part of AWS's message).
Why: a client branching on __type treats a transient state condition as a malformed request, so wait/retry logic keyed on InvalidDeploymentStatusException never fires and the call is never re-attempted once the deployment does reach InProgress.
Fix: the ContinueDeployment handler — order the deployment-state check before the wait-type check and raise InvalidDeploymentStatusException with CodeDeploy's sentence.
NOTE on an open issue that does NOT cover this: 20261216T211726Z-codedeploy-paraphrases-its-own-refusal-sentences-and-misclassifies.md describes this same condition as its cause 1, but its recorded replay key covers only $.__type on this cluster; the replay now diverges on $.__type AND $.message together and the step is reported as not owned, so the key that issue carries does not re-exercise it. Close it here (or widen that issue's key) — fixing the class alone still leaves the message paraphrased.
Traces: codedeploy-continue-deployment-wait-type-enum-refusal#task#15 (cluster also covers that fixture's task#18).

Cause 5 of 5 — GetDeploymentTarget serves a target that is NOT part of the deployment instead of refusing it.
AWS: GetDeploymentTarget resolves targetId within the named deployment only; an id that is not one of that deployment's targets (here a different alias of the same Lambda function) is refused HTTP 400 with __type 'DeploymentTargetDoesNotExistException' and message 'The target <targetId> is not part of deployment <deploymentId>' — fixed text 'The target ' and ' is not part of deployment ', with the target id copied verbatim from the request and the deployment id from the request (both per-run values that fill the template).
Emulator: HTTP 200 with a deploymentTarget body and no __type/message at all — the membership gate is absent, so the deployment's own target is returned for whichever id is asked about.
Why: a client probing which targets a deployment touched is told every id it asks about was touched, and reads back status/lifecycle data belonging to a different target; a negative test for DeploymentTargetDoesNotExistException passes against the emulator and fails against AWS.
Fix: the GetDeploymentTarget handler's target resolution — compare the requested targetId with the deployment's target set and raise DeploymentTargetDoesNotExistException when it is not a member, instead of returning the deployment's sole target unconditionally.
NOTE on open issues that do NOT cover this: 20261221T012840Z-codedeploy-lambda-deployment-target-reads-resolve-any-target.md and 20261218T071012Z-codedeploy-lambda-deployment-target-reads-empty-targetids-message.md describe neighbouring defects on this surface (a malformed bare function name served, BatchGetDeploymentTargets answering foreign ids, a reworded empty-targetIds message) from the behavioral suite; neither carries this wire step's replay key, and this cluster is reported as not owned.
Traces: codedeploy-lambda-deployment-targets-listing-and-detail#task#18.

## Evidence
Replayed corpus simparity-wire-aws-v1 against the booted emulator (emulator_up=true, /__admin/health 200; 141 fixtures, 1162 steps, 1132 passed, 30 mismatched, score 97.4%). 12 divergence clusters, every one service=codedeploy, verdict=mismatch. Seven are marked owned_by an open issue and are skipped; the five below are the net-new ones.

Cause 1 — UpdateDeploymentGroup (codedeploy-update-deployment-group-unsupported-deployment-style-rejected#task#8, 1 step): status expected 200, got 400; body expected {} , got {'__type': 'InvalidLoadBalancerInfoException', 'message': 'The specification for load balancing in the deployment group is invalid. The deploymentOption value is set to WITH_TRAFFIC_CONTROL, but no load balancer or target group has been specified in loadBalancerInfo.'}.

Cause 2 — GetDeploymentGroup (codedeploy-update-deployment-group-unsupported-deployment-style-rejected#task#9, 1 step, status 200 on both sides): $.deploymentGroupInfo.deploymentStyle.deploymentOption expected 'WITH_TRAFFIC_CONTROL', got 'WITHOUT_TRAFFIC_CONTROL'.

Cause 3 — CreateDeploymentGroup (codedeploy-create-deployment-group-ready-action-enum-refusal#task#6, 1 step, status 400 on both sides): $.__type expected 'InvalidBlueGreenDeploymentConfigurationException', got 'InvalidLoadBalancerInfoException'; $.message expected 'Terminate blue instances on deployment success behaviour cannot be set to null for Blue Green deployments', got the WITH_TRAFFIC_CONTROL/loadBalancerInfo sentence quoted above.

Cause 4 — ContinueDeployment (codedeploy-continue-deployment-wait-type-enum-refusal#task#15, cluster covers task#15 and task#18, status 400 on both sides): $.__type expected 'InvalidDeploymentStatusException', got 'InvalidDeploymentWaitTypeException'; $.message expected 'Deployment is not in InProgress state for continueDeployment operation on TERMINATION_WAIT', got 'The deployment d-5JDW71J6Z does not terminate the instances of its original environment, so it has no TERMINATION_WAIT to continue past' (d-5JDW71J6Z is this run's generated deployment id, not part of any requirement).

Cause 5 — GetDeploymentTarget (codedeploy-lambda-deployment-targets-listing-and-detail#task#18, 1 step): status expected 400, got 200; $.__type expected 'DeploymentTargetDoesNotExistException', got None (absent); $.message expected 'The target arn:aws:lambda:us-west-2:000000000000:function:sim2real-probe-codedeploy-tgt-fn-ec6a8fe1:unshifted is not part of deployment d-8FUZXB5YO', got None. The function name, account, region and deployment id in that sentence are this run's values filling the template; the requirement is the 400, the class and the 'The target <targetId> is not part of deployment <deploymentId>' wording.

## Steps to Reproduce
1. Boot the emulator and point an AWS SDK/CLI codedeploy client (plus lambda/iam for cause 5) at it.
2. Cause 1: CreateApplication + CreateDeploymentGroup for a server group whose deploymentStyle.deploymentOption is WITHOUT_TRAFFIC_CONTROL, then UpdateDeploymentGroup(applicationName, currentDeploymentGroupName, deploymentStyle={deploymentType:..., deploymentOption:'WITH_TRAFFIC_CONTROL'}) as the fixture does. Expect HTTP 200 with body {}; observe 400 InvalidLoadBalancerInfoException.
3. Cause 2: immediately GetDeploymentGroup(applicationName, deploymentGroupName). Expect deploymentGroupInfo.deploymentStyle.deploymentOption == 'WITH_TRAFFIC_CONTROL'; observe 'WITHOUT_TRAFFIC_CONTROL'.
4. Cause 3: CreateDeploymentGroup for a BLUE_GREEN group whose blueGreenDeploymentConfiguration omits terminateBlueInstancesOnDeploymentSuccess. Expect 400 __type InvalidBlueGreenDeploymentConfigurationException / 'Terminate blue instances on deployment success behaviour cannot be set to null for Blue Green deployments'; observe 400 InvalidLoadBalancerInfoException with the loadBalancerInfo sentence.
5. Cause 4: on a deployment that is not a blue/green deployment terminating its original environment, call ContinueDeployment(deploymentId=<id>, deploymentWaitType='TERMINATION_WAIT'). Expect 400 InvalidDeploymentStatusException / 'Deployment is not in InProgress state for continueDeployment operation on TERMINATION_WAIT'; observe InvalidDeploymentWaitTypeException with the emulator's own sentence.
6. Cause 5: run a Lambda deployment that shifts alias 'live', then GetDeploymentTarget(deploymentId=<d>, targetId='<functionArn>:unshifted') naming an alias the deployment never shifted. Expect 400 DeploymentTargetDoesNotExistException / 'The target <targetId> is not part of deployment <deploymentId>'; observe HTTP 200 with a deploymentTarget body.
7. Re-replay the fixture steps in Issue-Trace/Issue-Step and Issue-Trace-Ids to confirm all five.
