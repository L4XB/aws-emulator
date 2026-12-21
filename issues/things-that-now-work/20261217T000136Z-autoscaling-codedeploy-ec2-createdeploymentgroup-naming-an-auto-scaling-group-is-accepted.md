Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__codedeploy__ec2.deployment-group-auto-scaling-hook-without-put-lifecycle-hook-rejected
Issue-Key: autoscaling__codedeploy__ec2.deployment-group-auto-scaling-hook-without-put-lifecycle-hook-rejected|_refusal#30|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.codedeploy#CodeDeploy_20141006 com.amazonaws.ec2#AmazonEC2
Issue-Commit: e6bdf7bc09e99b7ec9f685bb2db162498aca3371

# CreateDeploymentGroup naming an Auto Scaling group is accepted although the service role cannot put lifecycle hooks (1 cause)

> _Note: this issue was identified against the code base at commit `e6bdf7bc09e99b7ec9f685bb2db162498aca3371`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeploymentGroup

## Description
This issue has 1 cause.

Cause 1 of 1 — CreateDeploymentGroup does not check that the service role may install the managed Auto Scaling lifecycle hook.
AWS: Smithy CreateDeploymentGroup takes @required serviceRoleArn -> Role and autoScalingGroups -> AutoScalingGroupNameList, and binds InvalidRoleException (errorKind client, httpError 400), documented as covering a service role that 'does not grant the appropriate permissions to Amazon EC2 Auto Scaling'. Recorded behavior: while the service role lacks autoscaling:PutLifecycleHook the create is refused 400 with __type InvalidRoleException and a message that names both the role ARN from the request and the single missing action, in the template `The service role <serviceRoleArn> doesn't have permission to perform the following operation: autoscaling:PutLifecycleHook` (fixed text around the two interpolated values); nothing is created — GetDeploymentGroup for that name is refused 400 DeploymentGroupDoesNotExistException / `No Deployment Group found for name: <deploymentGroupName>` and the Auto Scaling group carries no hook. Once the role is granted autoscaling:PutLifecycleHook the identical request succeeds and one hook named `CodeDeploy-managed-automatic-launch-deployment-hook-<deploymentGroupName without separators>-<uuid>` appears on the group (LifecycleTransition autoscaling:EC2_INSTANCE_LAUNCHING, HeartbeatTimeout 600, DefaultResult ABANDON, NotificationTargetARN an SQS queue in the request's region), and DeleteDeploymentGroup removes it and answers hooksNotCleanedUp = [].
Emulator: HTTP 200 with a deploymentGroupId; the role's Auto Scaling permissions are never consulted.
Why: a client cannot discover that its CodeDeploy service role is missing the Auto Scaling permissions — the create silently succeeds against the emulator and is rejected by AWS, and the emulator keeps a deployment group AWS would not have created.
Fix: the CreateDeploymentGroup handler's service-role permission check for the Auto Scaling hook actions, raised before any state is written (same component as the managed-hook installation).
Traces: autoscaling__codedeploy__ec2.deployment-group-auto-scaling-hook-without-put-lifecycle-hook-rejected.

## Evidence
Replayed the behavioral suite against the booted emulator: service autoscaling__codedeploy__ec2 0/1.

AssertionError: 'expected the call to be refused, but it succeeded: {'deploymentGroupId': '<uuid>', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}' — the check requires a refusal whose Code is InvalidRoleException and whose Message contains 'autoscaling:PutLifecycleHook' and the service role ARN. Expected HTTP 400; observed HTTP 200.

## Steps to Reproduce
1. Boot the emulator; create a VPC/subnet, a launch template and an Auto Scaling group (desired capacity 0).
2. Create an IAM role trusted by codedeploy.amazonaws.com holding every CodeDeploy/Auto Scaling action EXCEPT autoscaling:PutLifecycleHook.
3. CreateApplication(computePlatform='Server'), then CreateDeploymentGroup(applicationName=<app>, deploymentGroupName=<dg>, serviceRoleArn=<that role>, autoScalingGroups=[<asg>], deploymentStyle={IN_PLACE, WITHOUT_TRAFFIC_CONTROL}).
4. Expect 400 InvalidRoleException / 'The service role <arn> doesn't have permission to perform the following operation: autoscaling:PutLifecycleHook', no hook on the Auto Scaling group, and GetDeploymentGroup refused DeploymentGroupDoesNotExistException. Observe 200 with a deploymentGroupId.
5. Grant autoscaling:PutLifecycleHook and repeat: the create must now succeed and install exactly one managed launch hook.
6. Re-replay the check in trace_ids.
