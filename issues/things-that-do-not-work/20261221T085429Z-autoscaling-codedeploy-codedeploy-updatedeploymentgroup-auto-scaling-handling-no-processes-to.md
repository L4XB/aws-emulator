Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__codedeploy.removing-asg-while-processes-to-suspend-set-rejected autoscaling__codedeploy.update-deployment-group-empty-asg-list-detaches-the-launch-hook autoscaling__codedeploy.update-deployment-group-naming-its-asg-reinstalls-a-deleted-launch-hook
Issue-Key: autoscaling__codedeploy.removing-asg-while-processes-to-suspend-set-rejected|_refusal#13|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: autoscaling__codedeploy.update-deployment-group-empty-asg-list-detaches-the-launch-hook|run#14|KeyError|assert resp["hooksNotCleanedUp"] == [], (
Issue-Key: autoscaling__codedeploy.update-deployment-group-naming-its-asg-reinstalls-a-deleted-launch-hook|_until#21|Timeout|time.sleep(1.0)
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Commit: 7cb5295c171bd840ad9a562605c77539d7e9c961

# CodeDeploy UpdateDeploymentGroup Auto Scaling handling: no processes-to-suspend precondition, hooksNotCleanedUp omitted, and a re-named group's launch hook is never reinstalled (3 causes)

> _Note: this issue was identified against the code base at commit `7cb5295c171bd840ad9a562605c77539d7e9c961`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateDeploymentGroup

## Description
This bundle has 3 net-new root causes, all in the codedeploy service's UpdateDeploymentGroup handling of Auto Scaling groups. All three must be closed before submitting.

These three checks are listed in the open issue 20261217T000136Z-autoscaling-codedeploy-codedeploy-auto-scaling-integration-no-managed-launch-hook.md, but they no longer fail where that issue records them (they used to raise KeyError 'hook' on deploymentGroupInfo.autoScalingGroups[].hook). They now get past the hook-installation step and fail further along, on the causes below, which that issue does not describe. Its replay keys no longer cover them, so they are filed here; the hook-installation cause itself stays with that issue.

Cause 1 of 3 — UpdateDeploymentGroup removes the last Auto Scaling group from a deployment group that still has ec2DeploymentOptions.autoScalingGroupProcessesToSuspend set, instead of refusing.
AWS: Smithy UpdateDeploymentGroup takes autoScalingGroups -> AutoScalingGroupNameList and ec2DeploymentOptions -> EC2DeploymentOptions{autoScalingGroupProcessesToSuspend}, and binds InvalidAutoScalingGroupProcessToSuspendException (errorKind client, httpError 400). Recorded behavior: an update that empties autoScalingGroups while autoScalingGroupProcessesToSuspend is still non-empty is refused 400 with error code InvalidAutoScalingGroupProcessToSuspendException and the fixed sentence `autoScalingGroupProcessesToSuspend applies only to instances in an Auto Scaling group, and the deployment group has no Auto Scaling groups. Add an Auto Scaling group to the deployment group or remove autoScalingGroupProcessesToSuspend, and then try again.` — the message is entirely fixed text, it interpolates no request or state values. The refused update must change nothing: the deployment group still records its Auto Scaling group and the group still carries its managed launch hook. Clearing both in one call (autoScalingGroups=[] together with ec2DeploymentOptions.autoScalingGroupProcessesToSuspend=[]) then succeeds and deregisters the group. (The Smithy documentation of this exception describes only the invalid-process-name case; the recorded behavior shows the service also uses this class for the processes-set-with-no-group case.)
Emulator: HTTP 200 with an empty body (content-type application/x-amz-json-1.1, content-length 2) — the update is accepted and applied.
Why: a client that relies on CodeDeploy to guard this combination silently ends up with a deployment group that suspends Auto Scaling processes it can never apply, and a misconfiguration test that fails against AWS passes against the emulator.
Fix: the UpdateDeploymentGroup handler's cross-member validation of autoScalingGroups against ec2DeploymentOptions.autoScalingGroupProcessesToSuspend, raised before any state is written.
Traces: autoscaling__codedeploy.removing-asg-while-processes-to-suspend-set-rejected.

Cause 2 of 3 — UpdateDeploymentGroup's response omits the modeled hooksNotCleanedUp member.
AWS: Smithy UpdateDeploymentGroupOutput has exactly one member, hooksNotCleanedUp -> AutoScalingGroupList, documented as 'If the output contains no data, and the corresponding deployment group contained at least one Auto Scaling group, CodeDeploy successfully removed all corresponding Auto Scaling lifecycle event hooks ... If the output contains data, CodeDeploy could not remove some Auto Scaling lifecycle event hooks'. Recorded behavior: an update that deregisters an Auto Scaling group whose managed launch hook is removed cleanly answers 200 with hooksNotCleanedUp present and empty.
Emulator: the response body is `{}`; hooksNotCleanedUp is absent, so reading it raises KeyError 'hooksNotCleanedUp'.
Why: hooksNotCleanedUp is the only way a client learns that CodeDeploy could not detach some managed lifecycle hooks from the deregistered Auto Scaling groups; with the member missing, a client cannot distinguish 'all hooks removed' from 'some left behind' and a typed SDK read of the field fails outright.
Fix: the UpdateDeploymentGroup serializer/handler — always emit hooksNotCleanedUp, populated with the Auto Scaling groups whose hooks could not be detached (empty when all were).
Traces: autoscaling__codedeploy.update-deployment-group-empty-asg-list-detaches-the-launch-hook, autoscaling__codedeploy.removing-asg-while-processes-to-suspend-set-rejected.

Cause 3 of 3 — naming an Auto Scaling group again in UpdateDeploymentGroup does not reinstall a managed launch hook that was deleted from the group out of band, so the check never reaches a verdict.
AWS: Smithy UpdateDeploymentGroup takes autoScalingGroups, and GetDeploymentGroup reports deploymentGroupInfo.autoScalingGroups[] with both name and hook. Recorded behavior: when a deployment group's Auto Scaling group has its CodeDeploy-managed launch hook deleted directly through autoscaling:DeleteLifecycleHook, an UpdateDeploymentGroup that names the same group again reinstalls exactly one hook on the EC2_INSTANCE_LAUNCHING transition under the name the deployment group then records in autoScalingGroups[].hook, with DefaultResult ABANDON; DescribeLifecycleHooks on the group converges to that single hook within seconds.
Emulator: the scenario never converges — the check exhausts the harness's 60s budget ('Check timed out after 60.0s') while polling DescribeLifecycleHooks for the group's launch hooks after the re-naming update, so the reinstalled hook never appears (and its DefaultResult is therefore never observable). Hypothesis: UpdateDeploymentGroup treats a group that is already recorded as a no-op and never re-puts the managed hook, so an out-of-band deletion is never repaired.
Why: a client that repairs a deployment group by re-naming its Auto Scaling group is told the update succeeded while the group is left with no launch hook, so instances scaled out into it are never held at the launching transition and never get the automatic deployment.
Fix: the UpdateDeploymentGroup handler's reconciliation of the named Auto Scaling groups — re-put the managed launch hook for every named group whose recorded hook is no longer present on the group, and record the hook name it installed.
Traces: autoscaling__codedeploy.update-deployment-group-naming-its-asg-reinstalls-a-deleted-launch-hook.

## Evidence
Replayed the behavioral suite (simparity-behavioral-aws-v1) against the booted emulator: 581/637 passed; service autoscaling__codedeploy 3/10 (7 failed, of which 4 are owned by 20261217T000136Z-autoscaling-codedeploy-codedeploy-auto-scaling-integration-no-managed-launch-hook.md and are not re-filed here).

Cause 1 — [mismatch] autoscaling__codedeploy.removing-asg-while-processes-to-suspend-set-rejected:
  AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', 'content-length': '2', ...}}}
  Expected: HTTP 400, Error.Code 'InvalidAutoScalingGroupProcessToSuspendException', Error.Message 'autoScalingGroupProcessesToSuspend applies only to instances in an Auto Scaling group, and the deployment group has no Auto Scaling groups. Add an Auto Scaling group to the deployment group or remove autoScalingGroupProcessesToSuspend, and then try again.' (all fixed text; no values from the request or state appear in it).
  Observed: HTTP 200, body '{}', and the deployment group's autoScalingGroups emptied.

Cause 2 — [error] autoscaling__codedeploy.update-deployment-group-empty-asg-list-detaches-the-launch-hook:
  KeyError: 'hooksNotCleanedUp' at `assert resp["hooksNotCleanedUp"] == []` on the UpdateDeploymentGroup(autoScalingGroups=[]) response. Expected hooksNotCleanedUp present and empty; observed the member absent from a '{}' body. The same read also follows the second (successful) update in the cause-1 check.

Cause 3 — [mismatch] autoscaling__codedeploy.update-deployment-group-naming-its-asg-reinstalls-a-deleted-launch-hook:
  'Check timed out after 60.0s'. The check deletes the recorded managed hook via autoscaling:DeleteLifecycleHook, re-names the same Auto Scaling group in UpdateDeploymentGroup, then polls DescribeLifecycleHooks (filtered to LifecycleTransition autoscaling:EC2_INSTANCE_LAUNCHING) for the name GetDeploymentGroup records in autoScalingGroups[0].hook, and finally asserts that hook's DefaultResult == 'ABANDON'. The scenario never settles inside the budget, so no reinstalled hook was ever observed.

## Steps to Reproduce
1. Boot the emulator and point AWS SDK codedeploy + autoscaling clients at it.
2. Create an empty Auto Scaling group (MinSize/MaxSize/DesiredCapacity 0) from a launch template, a CodeDeploy application (computePlatform Server) and a service role CodeDeploy can assume.
3. Cause 1: CreateDeploymentGroup naming that Auto Scaling group with ec2DeploymentOptions={'autoScalingGroupProcessesToSuspend': ['Terminate']}. Then call UpdateDeploymentGroup(applicationName, currentDeploymentGroupName, autoScalingGroups=[]). Expect HTTP 400 InvalidAutoScalingGroupProcessToSuspendException with the sentence quoted in the evidence, and the membership plus the group's launch hook unchanged; observe HTTP 200 '{}' and the membership emptied. Then call UpdateDeploymentGroup(autoScalingGroups=[], ec2DeploymentOptions={'autoScalingGroupProcessesToSuspend': []}) and expect that one to succeed.
4. Cause 2: on any UpdateDeploymentGroup that deregisters an Auto Scaling group (autoScalingGroups=[]), read hooksNotCleanedUp from the response. Expect it present and equal to []; observe KeyError — the body is '{}'.
5. Cause 3: with the deployment group naming the Auto Scaling group, read deploymentGroupInfo.autoScalingGroups[0].hook, delete that hook with autoscaling:DeleteLifecycleHook, wait until DescribeLifecycleHooks shows no EC2_INSTANCE_LAUNCHING hook, then UpdateDeploymentGroup(autoScalingGroups=[<same group>]). Expect exactly one launch hook back on the group under the name the deployment group now records, with DefaultResult ABANDON; observe no hook ever reappears (the check exhausts its 60s budget).
6. Re-replay the checks in trace_ids.
