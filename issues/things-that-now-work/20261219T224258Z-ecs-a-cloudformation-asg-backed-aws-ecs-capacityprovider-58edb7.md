Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence ecs.exec-disabled-task-session-rejected-while-enabled-streams
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: d1a844f83008eb0e659bedb46db4223a95e0a375

# ecs: a CloudFormation ASG-backed AWS::ECS::CapacityProvider never yields an ACTIVE, agent-connected container instance, so RunTask with its capacityProviderStrategy is never usable

> _Note: this issue was identified against the code base at commit `d1a844f83008eb0e659bedb46db4223a95e0a375`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeContainerInstances

## Description
Cause 1 of 1: a cluster whose capacity comes from a CloudFormation-provisioned, ASG-backed capacity provider (plus ClusterCapacityProviderAssociations) never registers a container instance, so the scenario never gets to RunTask with that capacityProviderStrategy.
  AWS: Smithy (ecs) — ContainerInstance.status documents the valid values REGISTERING, REGISTRATION_FAILED, ACTIVE, INACTIVE, DEREGISTERING, DRAINING, where 'The ACTIVE status indicates that the container instance can accept tasks', and ContainerInstance.agentConnected 'returns true if the agent is connected to Amazon ECS … Only instances connected to an agent can accept task placement requests'; ContainerInstance.capacityProviderName is 'The capacity provider that's associated with the container instance'. Recorded behavior: once the stack reaches CREATE_COMPLETE, an instance launched by the provider's Auto Scaling group joins the cluster — ListContainerInstances(cluster, status='ACTIVE') returns its ARN and DescribeContainerInstances reports status ACTIVE with agentConnected true — and a subsequent RunTask(cluster, taskDefinition, capacityProviderStrategy=[{capacityProvider, weight:1}]) returns a task with no entries in `failures` which then leaves PENDING.
  Emulator: ListContainerInstances(cluster, status='ACTIVE') returns no ARN for the whole run. The check polls every 2s (its own deadline 600s) for an ACTIVE, agent-connected instance and is killed: `the check timed out: its process outlived its 60s budget and was killed`, so RegisterTaskDefinition and the capacity-provider RunTask are never reached and the scenario produces no verdict. Hypothesis: the ASG-backed capacity provider is recorded but nothing registers an EC2 container instance into the cluster on its behalf; the replay output states only that the instance never appears.
  Why: every EC2/ASG capacity-provider workflow is unusable — a client that creates the provider through CloudFormation and waits for capacity (the documented way to tell that the provider can accept tasks) waits forever, and RunTask/CreateService with a capacityProviderStrategy can never place a task.
  Fix: the ECS capacity-provider and container-instance registration path in state — an ASG-backed capacity provider associated with a cluster must register a container instance for the group's launched instances, projecting status ACTIVE, agentConnected true and capacityProviderName, so RunTask with that capacityProviderStrategy places the task. Note: open issues 20261218T150504Z-ecs-a-cloudformation-provisioned-asg-backed-capacity-provider.md, 20261219T103423Z-ecs-a-cloudformation-provisioned-asg-backed-capacity-provider-de1159.md and 20261219T150317Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider.md describe the same scenario; the check still replays as failing and the suite did not mark it owned, so it is filed again with its replay key.
  Traces: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

## Evidence
Check ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.
Expected (AWS): after the CFN stack with AWS::ECS::CapacityProvider (ASG-backed) + ClusterCapacityProviderAssociations reaches CREATE_COMPLETE, ListContainerInstances(cluster, status='ACTIVE') returns an ARN and DescribeContainerInstances reports status 'ACTIVE' with agentConnected true; RunTask(cluster, taskDefinition, capacityProviderStrategy=[{capacityProvider, weight 1}]) answers with an empty `failures` list and the task leaves PENDING.
Actual (emulator): `the check timed out: its process outlived its 60s budget and was killed` inside _wait_container_instance_active — ListContainerInstances(status='ACTIVE') never returns any containerInstanceArns, so the assertion "no ACTIVE container instance arn returned for the ASG-backed capacity provider" and the whole RunTask leg are never reached.

## Steps to Reproduce
1. Read the ECS-optimized AMI id from SSM and pick a default subnet and security group.
2. CreateStack with an AWS::ECS::Cluster, an ASG-backed AWS::ECS::CapacityProvider and AWS::ECS::ClusterCapacityProviderAssociations; wait for CREATE_COMPLETE.
3. Poll ListContainerInstances(cluster=<cluster>, status='ACTIVE') and DescribeContainerInstances for an instance with status ACTIVE and agentConnected true.
4. Observe that no container instance ever registers (the poll runs until the runner kills the check).
5. RunTask(cluster, taskDefinition, capacityProviderStrategy=[{capacityProvider: <cp>, weight: 1}]) is never reached.
6. Replay: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.
