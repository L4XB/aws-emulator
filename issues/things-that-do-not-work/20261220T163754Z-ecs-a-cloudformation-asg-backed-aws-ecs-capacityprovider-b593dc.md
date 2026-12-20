Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 852929fcbaebd87361218b43e0a562adfc9a2110

# ecs: a CloudFormation ASG-backed AWS::ECS::CapacityProvider estate is still unusable for RunTask — no ACTIVE agent-connected container instance ever appears and the placement scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `852929fcbaebd87361218b43e0a562adfc9a2110`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: an Auto Scaling group-backed ECS capacity provider provisioned by CloudFormation and associated with a cluster never yields an ACTIVE, agent-connected container instance, so RunTask with that capacityProviderStrategy has no placement candidate and the deploy -> place -> tear-down sequence never settles. Failing check: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

AWS:      Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113): RunTask takes capacityProviderStrategy (list of CapacityProviderStrategyItem) and returns RunTaskResponse {tasks:[Task], failures:[Failure]} with HTTP 200; its modeled refusals are ClusterNotFoundException / InvalidParameterException / ClientException (400), AccessDeniedException (403), ServerException (500) — none of which is what the emulator does here. CapacityProviderStrategyItem documents that only capacity providers already associated with a cluster and in ACTIVE or UPDATING status may be named in a strategy, and that an Auto Scaling group provider places tasks on that group's instances. ContainerInstance.status documents the REGISTERING -> ACTIVE lifecycle ("The ACTIVE status indicates that the container instance can accept tasks") and ContainerInstance.agentConnected documents that only agent-connected instances accept task placement requests. For an EC2-backed provider the returned Task carries launchType `EC2` and the containerInstanceArn of the instance it landed on, and reaches lastStatus `RUNNING`. The end-to-end estate is recorded behavior only: a stack holding AWS::ECS::Cluster, an IAM role + instance profile (AmazonEC2ContainerServiceforEC2Role), an EC2 LaunchTemplate whose UserData writes ECS_CLUSTER=<cluster> into /etc/ecs/ecs.config, an AutoScalingGroup at Min/Max/Desired 1, AWS::ECS::CapacityProvider (AutoScalingGroupProvider, ManagedScaling ENABLED, TargetCapacity 100, ManagedTerminationProtection DISABLED) and AWS::ECS::ClusterCapacityProviderAssociations reaches CREATE_COMPLETE; ListContainerInstances(status=ACTIVE)/DescribeContainerInstances then report one instance in that cluster with status ACTIVE and agentConnected true; RunTask with capacityProviderStrategy=[{capacityProvider:<name>, weight:1}] places a task on it; the cleanup DeleteStack reaches DELETE_COMPLETE.
Emulator: no step of that sequence completes. The replay reports `the check timed out: its process outlived its 60s budget and was killed` — no assertion reached, no response, no refusal. The check bounds every one of its own waits to the runner's remaining time (its `_budget_s` helper exists precisely so an exceeded wait raises its own message), so a bare budget kill means it was still blocked in one of the four waits that never return: the stack_create_complete wait, the ACTIVE/agentConnected container-instance poll, the task-placed poll, or the stack-delete wait. Hypothesis: the ASG's instance is never registered as a container instance of the cluster named in the launch template UserData, so the provider never holds capacity, RunTask can never place, and the stack settles in neither direction.
Why:      a client that provisions EC2 capacity the supported way — an ASG-backed capacity provider wired to a cluster by CloudFormation — can never run a task on it. RunTask neither places nor refuses, DescribeContainerInstances never reports an ACTIVE agent-connected instance, and the created stack can neither finish nor be deleted, stranding the resources it made. Because nothing is returned at all, there is no error code or message for the client to branch on; AWS would either place the task (200, Task.launchType `EC2`, lastStatus `RUNNING`) or refuse with a modeled 400 naming the cluster or the capacity provider.
Fix:      the ECS capacity-provider / container-instance state together with the CloudFormation resource handlers for AWS::ECS::CapacityProvider and AWS::ECS::ClusterCapacityProviderAssociations. An ASG-backed provider must register its group's instances as ACTIVE, agentConnected container instances of the associated cluster, make them placement candidates for RunTask with a capacityProviderStrategy (returned Task.launchType `EC2`, Task.containerInstanceArn that instance, lastStatus reaching `RUNNING`), and release the association on delete so the stack reaches DELETE_COMPLETE. Where capacity genuinely cannot be found, the RunTask handler must answer within the request rather than hang — either a Failure entry in the 200 response or one of the modeled 400s.
Traces:   ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task (suite heading `### ecs`).

Related OPEN issues that do NOT carry this check's replay key — the bare budget kill produces no traceback frame, so the replay marked this check neither ALREADY FILED nor OWNED and it is still failing: 20261218T150504Z-ecs-a-cloudformation-provisioned-asg-backed-capacity-provider.md, 20261219T103423Z-ecs-a-cloudformation-provisioned-asg-backed-capacity-provider-de1159.md, 20261219T150317Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider.md, 20261219T224258Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider-58edb7.md, 20261220T084925Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider-06fc9f.md and 20261220T142835Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider-e1a6ba.md all describe this same estate; 20261207T081619Z-ecs-a-service-whose-capacity-provider-strategy-can.md covers the CreateService variant, 20261114T034444Z-cloudformation-ecs-a-cloudformation-created-aws-ecs-capacityprovider-7961a4.md the provider being invisible to DescribeCapacityProviders, and 20261028T235427Z-cloudformation-ecs-the-cdk-l2-ecs-asg-capacity.md the CDK L2 variant. None of them carries this check's replay key, so none closes it.

## Evidence
Suite report, heading `### ecs` (549/636 passed, 86%, 86 failed):

  [mismatch] ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task
    Error: the check timed out: its process outlived its 60s budget and was killed

This is the ONLY failing check in the whole 1109-check run that the replay marked neither "ALREADY FILED" nor "OWNED by" (173 of the 174 failing checks carry an owning issue).

Expected (AWS / recording):
  - CreateStack(...) -> stack reaches CREATE_COMPLETE.
  - ListContainerInstances(cluster=<cluster>, status='ACTIVE') returns one ARN; DescribeContainerInstances on it reports status == 'ACTIVE' and agentConnected == true.
  - RunTask(cluster=<cluster>, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider:<provider>, weight:1}]) -> HTTP 200, failures == [], one task returned.
  - DescribeTasks(...) -> launchType == 'EC2', containerInstanceArn == that instance's ARN, lastStatus == 'RUNNING'.
  - Cleanup DeleteStack -> DELETE_COMPLETE.

Actual (emulator):
  - The scenario process is killed at the runner's wall-clock budget with no assertion reached: no ACTIVE agent-connected container instance, no placed task, no HTTP status, no error code and no error message at all. AWS would answer every one of these calls — either with the 200 bodies above or with a modeled refusal (ClusterNotFoundException / InvalidParameterException / ClientException, HTTP 400) whose fixed text names the cluster or capacity provider from the request.

Per-run values that are NOT part of the requirement: the 60 s budget figure, the minted cluster / capacity-provider / task-definition-family / stack names, the subnet, security-group and AMI ids resolved from the shared network and SSM, and every generated task/instance ARN. The requirement is that an ASG-backed provider's instances become ACTIVE, agentConnected container instances of the associated cluster and that RunTask places an `EC2` task on one of them.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Resolve a subnet and the default security group of the shared-network VPC, and the ECS-optimized AMI from SSM parameter /aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id.
3. CreateStack (Capabilities=[CAPABILITY_IAM], OnFailure=DELETE) with: AWS::ECS::Cluster; AWS::IAM::Role trusted by ec2.amazonaws.com with managed policy AmazonEC2ContainerServiceforEC2Role; AWS::IAM::InstanceProfile over it; AWS::EC2::LaunchTemplate (t3.micro, the AMI above, that instance profile, that security group, UserData `#!/bin/bash\necho ECS_CLUSTER=<cluster> >> /etc/ecs/ecs.config`); AWS::AutoScaling::AutoScalingGroup Min/Max/Desired 1 in that subnet; AWS::ECS::CapacityProvider over the ASG (ManagedScaling Status ENABLED, TargetCapacity 100, ManagedTerminationProtection DISABLED); AWS::ECS::ClusterCapacityProviderAssociations binding the provider to the cluster with it as the default strategy.
4. Wait for CREATE_COMPLETE, then poll ListContainerInstances(cluster, status='ACTIVE') and DescribeContainerInstances until one instance reports status ACTIVE and agentConnected true.
5. RegisterTaskDefinition (networkMode 'bridge', one essential container, image public.ecr.aws/docker/library/busybox:1.36, command ['sh','-c','sleep 300'], memory 128).
6. RunTask(cluster, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider:<provider>, weight:1}]) and DescribeTasks until lastStatus is RUNNING or STOPPED.
7. Observe that the sequence never settles and the scenario is killed at the runner's budget with no response at any step. Re-replay check ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task (ideally with an enlarged budget, to record which of the four waits — stack create, container-instance ACTIVE, task placed, stack delete — is the one that stalls).
